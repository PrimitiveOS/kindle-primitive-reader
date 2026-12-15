//! Layout metadata for the visible text of a StarDict HTML field.
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
};

use html5ever::{
    LocalName,
    tokenizer::{Tag, TagKind},
};
use parley::{BaseDirection, Language};

const MAX_DEPTH: usize = 32;
const MAX_TRANSITIONS: usize = 2048;
const MAX_PARAGRAPHS: usize = 512;
const MAX_LINKS: usize = 64;
const MAX_IMAGES: usize = 32;
const MAX_MARKER_IMAGES: usize = 32;
const MAX_TEXT_DECORATIONS: usize = 2048;
const MAX_BLOCK_PADDING_SCOPES: usize = 1024;
const MAX_IMAGE_REFERENCE_BYTES: usize = 1024;
const MAX_CSS_VARIABLES: usize = 128;
const MAX_CSS_DYNAMIC_RULES: usize = 128;
const MAX_CSS_VARIABLE_BYTES: usize = 1024;
const MAX_CSS_VARIABLE_VALUE_BYTES: usize = 4096;
const MAX_CSS_VARIABLE_DECLARATIONS: usize = 128;
const MAX_CSS_VARIABLE_DEPTH: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Article {
    pub(crate) paragraphs: Vec<Paragraph>,
    pub(crate) links: Vec<Link>,
    pub(crate) images: Vec<Image>,
    pub(crate) marker_images: Vec<MarkerImage>,
    pub(crate) text_decorations: Vec<TextDecorationSpan>,
    pub(crate) text_backgrounds: Vec<TextBackgroundSpan>,
    pub(crate) text_colors: Vec<TextColorSpan>,
    pub(crate) text_weights: Vec<TextWeightSpan>,
    pub(crate) text_italics: Vec<TextItalicSpan>,
    pub(crate) text_font_scales: Vec<TextFontScaleSpan>,
    pub(crate) text_baseline_shifts: Vec<TextBaselineShiftSpan>,
    pub(crate) block_paddings: Vec<BlockPadding>,
    pub(crate) block_borders: Vec<BlockBorder>,
    pub(crate) inline_borders: Vec<InlineBorderSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlockPadding {
    pub(crate) range: Range<usize>,
    pub(crate) top: Option<BlockSpacing>,
    pub(crate) right: Option<BlockSpacing>,
    pub(crate) bottom: Option<BlockSpacing>,
    pub(crate) left: Option<BlockSpacing>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlockBorder {
    pub(crate) range: Range<usize>,
    pub(crate) edges: [Option<BorderEdge>; 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InlineBorderSpan {
    pub(crate) range: Range<usize>,
    pub(crate) edges: [Option<BorderEdge>; 4],
    pub(crate) margins: [Option<BlockSpacing>; 4],
    pub(crate) padding: [Option<BlockSpacing>; 4],
    pub(crate) direction: Option<BaseDirection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BorderEdge {
    pub(crate) width: BlockSpacing,
    pub(crate) style: BorderStyle,
    pub(crate) gray: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BorderStyle {
    Solid,
    Dotted,
    Dashed,
    Double,
    Groove,
    Ridge,
    Inset,
    Outset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Alignment {
    Left,
    Right,
    Center,
    Justify,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextAlignLast {
    /// CSS `inherit` and `unset` leave the current inherited value in place.
    Inherit,
    Auto,
    Alignment(Alignment),
    AlignmentIfNotFirst(Alignment),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImageDimension {
    Pixels(u16),
    Percent(u16),
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextIndent {
    /// CSS pixels, stored in hundredths to retain fractional declarations.
    Pixels(i32),
    /// Font-relative units, stored in hundredths (`1em` is `100`).
    Em(i32),
    /// Percent of the available line width, stored in hundredths (`1%` is `100`).
    Percent(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockSpacing {
    /// CSS pixels, stored in hundredths to retain fractional declarations.
    Pixels(i32),
    /// Font-relative units, stored in hundredths (`1em` is `100`).
    Em(i32),
    /// Percent of the available block width, stored in hundredths (`1%` is `100`).
    Percent(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FontSize {
    /// An absolute size relative to Reader's default dictionary text size, in
    /// hundredths of a percent.
    pub(crate) scale: u16,
    /// Relative sizes multiply the inherited size; absolute CSS sizes replace it.
    pub(crate) relative: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineHeight {
    /// Use Reader's existing normal dictionary line spacing.
    Normal,
    /// A unitless CSS multiplier, inherited as a multiplier.
    Factor(u32),
    /// An absolute line box, represented as a multiple of the default
    /// dictionary font size so user-selected dictionary sizing still applies.
    Length(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TextTransform {
    #[default]
    None,
    Capitalize,
    Uppercase,
    Lowercase,
    FullWidth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextDecoration {
    pub(crate) underline: bool,
    pub(crate) overline: bool,
    pub(crate) line_through: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextDecorationSpan {
    pub(crate) range: Range<usize>,
    pub(crate) decoration: TextDecoration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextColorSpan {
    pub(crate) range: Range<usize>,
    /// CSS color converted to the grayscale ink used by the Kindle renderer.
    pub(crate) ink: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextBackgroundSpan {
    pub(crate) range: Range<usize>,
    /// CSS background color converted to grayscale for the E Ink renderer.
    pub(crate) gray: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextWeightSpan {
    pub(crate) range: Range<usize>,
    pub(crate) bold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextItalicSpan {
    pub(crate) range: Range<usize>,
    pub(crate) italic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextFontScaleSpan {
    pub(crate) range: Range<usize>,
    /// Absolute CSS scale against Reader's default dictionary text size.
    pub(crate) scale: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextBaselineShiftSpan {
    pub(crate) range: Range<usize>,
    pub(crate) shift: BaselineShift,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BaselineShift {
    /// Accumulated font-relative shift; 10,000 units equal one user-selected em.
    pub(crate) font: i32,
    /// Accumulated CSS pixel shift in hundredths of a pixel.
    pub(crate) pixels: i32,
    /// Accumulated line-height-relative shift; 10,000 units equal 100%.
    pub(crate) percent: i32,
    /// CSS inline alignment modes are resolved after wrapping, when the line's
    /// actual font-size range and height are known.
    pub(crate) alignment: Option<InlineVerticalAlignment>,
    pub(crate) parent_font_scale: u16,
    pub(crate) element_font_scale: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InlineVerticalAlignment {
    Middle,
    Top,
    Bottom,
    TextTop,
    TextBottom,
}

impl TextDecoration {
    fn include(&mut self, decoration: Self) {
        self.underline |= decoration.underline;
        self.overline |= decoration.overline;
        self.line_through |= decoration.line_through;
    }
}

#[derive(Clone, Copy, Debug)]
enum CssLineHeight {
    Normal,
    Factor(u32),
    Em(u32),
    Rem(u32),
    Pixels(u32),
    Percent(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ImageSize {
    width: Option<ImageDimension>,
    height: Option<ImageDimension>,
}

#[derive(Clone, Copy, Debug)]
struct CssValue<T> {
    value: T,
    important: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct BorderComponents {
    width: Option<CssValue<BlockSpacing>>,
    style: Option<CssValue<Option<BorderStyle>>>,
    color: Option<CssValue<Option<u8>>>,
}

impl BorderComponents {
    fn resolve(self, current_color: u8) -> Option<BorderEdge> {
        let width = self
            .width
            .map_or(BlockSpacing::Pixels(300), |value| value.value);
        let style = self.style?.value?;
        if parsed_zero(width) {
            return None;
        }
        let gray = self
            .color
            .map(|value| value.value)
            .unwrap_or(None)
            .unwrap_or(current_color);
        Some(BorderEdge {
            width,
            style,
            gray: Some(gray),
        })
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct CssRules {
    rules: Vec<CssRule>,
}

#[derive(Clone, Debug)]
struct CssRule {
    selector: Selector,
    raw_declarations: Arc<[RawCssDeclaration]>,
    display_none: Option<CssValue<bool>>,
    preserve_whitespace: Option<CssValue<bool>>,
    alignment: Option<CssValue<Alignment>>,
    alignment_last: Option<CssValue<TextAlignLast>>,
    vertical_align: Option<CssValue<VerticalAlign>>,
    direction: Option<CssValue<BaseDirection>>,
    list_style_type: Option<CssValue<ListMarkerStyle>>,
    list_style_position: Option<CssValue<ListMarkerPosition>>,
    list_style_image: Option<CssValue<Option<String>>>,
    color: Option<CssValue<u8>>,
    background_color: Option<CssValue<u8>>,
    font_weight: Option<CssValue<bool>>,
    font_style: Option<CssValue<bool>>,
    text_decoration: Option<CssValue<TextDecoration>>,
    text_transform: Option<CssValue<TextTransform>>,
    text_indent: Option<CssValue<TextIndent>>,
    margin_top: Option<CssValue<BlockSpacing>>,
    margin_right: Option<CssValue<BlockSpacing>>,
    margin_bottom: Option<CssValue<BlockSpacing>>,
    margin_left: Option<CssValue<BlockSpacing>>,
    padding_top: Option<CssValue<BlockSpacing>>,
    padding_right: Option<CssValue<BlockSpacing>>,
    padding_bottom: Option<CssValue<BlockSpacing>>,
    padding_left: Option<CssValue<BlockSpacing>>,
    borders: [BorderComponents; 4],
    font_size: Option<CssValue<FontSize>>,
    line_height: Option<CssValue<CssLineHeight>>,
    image_width: Option<CssValue<ImageDimension>>,
    image_height: Option<CssValue<ImageDimension>>,
    order: usize,
}

#[derive(Clone, Debug)]
struct RawCssDeclaration {
    property: String,
    value: String,
    important: bool,
    order: usize,
}

#[derive(Clone, Debug, Default)]
struct Selector {
    parts: Vec<CompoundSelector>,
    combinators: Vec<Combinator>,
    specificity: (usize, usize, usize),
}

#[derive(Clone, Debug, Default)]
struct CompoundSelector {
    element: Option<String>,
    universal: bool,
    id: Option<String>,
    classes: Vec<String>,
    root_pseudo: bool,
    root_type_synthetic: bool,
}

#[derive(Clone, Copy, Debug)]
enum Combinator {
    Descendant,
    Child,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VerticalAlign {
    Baseline,
    Super,
    Sub,
    Middle,
    Top,
    Bottom,
    TextTop,
    TextBottom,
    Offset(VerticalOffset),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VerticalOffset {
    Pixels(i32),
    Em(i32),
    Rem(i32),
    Percent(i32),
    Calc {
        pixels: i32,
        em: i32,
        rem: i32,
        percent: i32,
    },
}

#[derive(Clone, Debug, Default)]
struct SelectorElement {
    name: String,
    id: Option<String>,
    classes: BTreeSet<String>,
}

fn variable_target_property(property: &str) -> bool {
    matches!(
        property.to_ascii_lowercase().as_str(),
        "display"
            | "white-space"
            | "text-align"
            | "text-align-last"
            | "-epub-text-align-last"
            | "vertical-align"
            | "direction"
            | "list-style"
            | "list-style-type"
            | "list-style-image"
            | "list-style-position"
            | "color"
            | "background"
            | "background-color"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-decoration-line"
            | "text-transform"
            | "text-indent"
            | "font-size"
            | "line-height"
            | "width"
            | "height"
    ) || supported_border_property(property)
        || supported_spacing_property(property)
}

fn supported_spacing_property(property: &str) -> bool {
    matches!(
        property.to_ascii_lowercase().as_str(),
        "margin"
            | "margin-top"
            | "margin-right"
            | "margin-bottom"
            | "margin-left"
            | "padding"
            | "padding-top"
            | "padding-right"
            | "padding-bottom"
            | "padding-left"
    )
}

fn parse_block_spacing_declaration(
    property: &str,
    value: &str,
) -> Option<[Option<BlockSpacing>; 4]> {
    let mut edges = [None; 4];
    match property.to_ascii_lowercase().as_str() {
        "margin" => edges = parse_block_margins(value)?.map(Some),
        "margin-top" => edges[0] = Some(parse_block_spacing(value)?),
        "margin-right" => edges[1] = Some(parse_block_spacing(value)?),
        "margin-bottom" => edges[2] = Some(parse_block_spacing(value)?),
        "margin-left" => edges[3] = Some(parse_block_spacing(value)?),
        "padding" => edges = parse_block_paddings(value)?.map(Some),
        "padding-top" => edges[0] = Some(parse_block_padding(value)?),
        "padding-right" => edges[1] = Some(parse_block_padding(value)?),
        "padding-bottom" => edges[2] = Some(parse_block_padding(value)?),
        "padding-left" => edges[3] = Some(parse_block_padding(value)?),
        _ => return None,
    }
    Some(edges)
}

fn supported_border_property(property: &str) -> bool {
    let property = property.to_ascii_lowercase();
    property == "border"
        || property == "border-width"
        || property == "border-style"
        || property == "border-color"
        || border_side_property(&property, "").is_some()
        || border_side_property(&property, "-width").is_some()
        || border_side_property(&property, "-style").is_some()
        || border_side_property(&property, "-color").is_some()
}

fn resolve_css_variables(value: &str, variables: &BTreeMap<String, String>) -> Option<String> {
    fn expand(
        value: &str,
        variables: &BTreeMap<String, String>,
        stack: &mut Vec<String>,
        depth: usize,
    ) -> Option<String> {
        if value.len() > MAX_CSS_VARIABLE_VALUE_BYTES || depth > MAX_CSS_VARIABLE_DEPTH {
            return None;
        }
        let mut output = String::with_capacity(value.len());
        let mut cursor = 0;
        while let Some(start) = find_var_function(value, cursor) {
            output.push_str(&value[cursor..start]);
            let open = start.checked_add(3)?;
            let end = matching_parenthesis(value, open)?;
            let arguments = &value[open + 1..end];
            let (name, fallback) = split_var_arguments(arguments);
            let name = name.trim();
            if !valid_custom_property_name(name) {
                return None;
            }
            let replacement = if !stack.iter().any(|active| active == name) {
                variables.get(name).and_then(|raw| {
                    stack.push(name.to_owned());
                    let resolved = expand(raw, variables, stack, depth + 1);
                    stack.pop();
                    resolved
                })
            } else {
                None
            }
            .or_else(|| {
                fallback.and_then(|fallback| expand(fallback.trim(), variables, stack, depth + 1))
            })?;
            output.push_str(&replacement);
            if output.len() > MAX_CSS_VARIABLE_VALUE_BYTES {
                return None;
            }
            cursor = end.checked_add(1)?;
        }
        output.push_str(&value[cursor..]);
        (output.len() <= MAX_CSS_VARIABLE_VALUE_BYTES).then_some(output)
    }

    expand(value, variables, &mut Vec::new(), 0)
}

fn find_var_function(value: &str, start: usize) -> Option<usize> {
    let bytes = value.as_bytes();
    if bytes.len() < 4 || start > bytes.len().saturating_sub(4) {
        return None;
    }
    (start..=bytes.len() - 4).find(|&index| {
        let at_identifier_start = index == 0
            || !bytes[index - 1].is_ascii_alphanumeric()
                && bytes[index - 1] != b'-'
                && bytes[index - 1] != b'_';
        at_identifier_start && bytes[index..index + 4].eq_ignore_ascii_case(b"var(")
    })
}

fn matching_parenthesis(value: &str, open: usize) -> Option<usize> {
    let mut depth = 1_u8;
    let mut quote = None;
    let mut escaped = false;
    for (relative, ch) in value.get(open + 1..)?.char_indices() {
        let index = open + 1 + relative;
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            }
            continue;
        }
        if matches!(ch, '\'' | '"') {
            quote = Some(ch);
        } else if ch == '(' {
            depth = depth.checked_add(1)?;
        } else if ch == ')' {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

fn split_var_arguments(value: &str) -> (&str, Option<&str>) {
    let mut depth = 0_u8;
    for (index, ch) in value.char_indices() {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => return (&value[..index], Some(&value[index + 1..])),
            _ => {}
        }
    }
    (value, None)
}

fn valid_custom_property_name(name: &str) -> bool {
    name.starts_with("--")
        && name.len() > 2
        && name.len() <= MAX_CSS_VARIABLE_BYTES
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
}

impl CssRules {
    pub(super) fn parse(css: &str) -> Self {
        let mut uncommented = String::with_capacity(css.len());
        let mut rest = css;
        while let Some(start) = rest.find("/*") {
            uncommented.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find("*/") else {
                return Self::default();
            };
            rest = &after[end + 2..];
        }
        uncommented.push_str(rest);

        let mut rules = Self::default();
        let mut order = 0;
        let mut raw_rule_budget = MAX_CSS_DYNAMIC_RULES;
        for block in uncommented.split('}') {
            let Some((selectors, declarations)) = block.split_once('{') else {
                continue;
            };
            let mut alignment = None;
            let mut alignment_last = None;
            let mut vertical_align = None;
            let mut display_none = None;
            let mut preserve_whitespace = None;
            let mut direction = None;
            let mut list_style_type = None;
            let mut list_style_position = None;
            let mut list_style_image = None;
            let mut color = None;
            let mut background_color = None;
            let mut font_weight = None;
            let mut font_style = None;
            let mut text_decoration = None;
            let mut text_transform = None;
            let mut text_indent = None;
            let mut margin_top = None;
            let mut margin_right = None;
            let mut margin_bottom = None;
            let mut margin_left = None;
            let mut padding_top = None;
            let mut padding_right = None;
            let mut padding_bottom = None;
            let mut padding_left = None;
            let mut borders = [BorderComponents::default(); 4];
            let mut font_size = None;
            let mut line_height = None;
            let mut image_width = None;
            let mut image_height = None;
            let mut raw_declarations = Vec::new();
            let has_variable_target = declarations.split(';').any(|declaration| {
                declaration
                    .split_once(':')
                    .is_some_and(|(property, value)| {
                        variable_target_property(property.trim())
                            && find_var_function(value, 0).is_some()
                    })
            });
            for (declaration_order, declaration) in declarations.split(';').enumerate() {
                let Some((property, declared_value)) = declaration.split_once(':') else {
                    continue;
                };
                let property_name = property.trim();
                if (property_name.starts_with("--")
                    || (has_variable_target && variable_target_property(property_name)))
                    && raw_declarations.len() < MAX_CSS_VARIABLE_DECLARATIONS
                    && property_name.len() <= MAX_CSS_VARIABLE_BYTES
                    && declared_value.len() <= MAX_CSS_VARIABLE_VALUE_BYTES
                {
                    raw_declarations.push(RawCssDeclaration {
                        property: property_name.to_owned(),
                        value: declared_value
                            .split('!')
                            .next()
                            .unwrap_or(declared_value)
                            .trim()
                            .to_owned(),
                        important: value_has_important(declaration),
                        order: declaration_order,
                    });
                }
                let important = value_has_important(declared_value);
                if property.trim().eq_ignore_ascii_case("display") {
                    if let Some(value) = parse_display_none(declared_value) {
                        cascade_value(&mut display_none, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("white-space") {
                    if let Some(value) = parse_white_space(declared_value) {
                        cascade_value(&mut preserve_whitespace, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("text-align") {
                    if let Some(value) = parse_alignment(declared_value) {
                        cascade_value(&mut alignment, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("text-align-last")
                    || property
                        .trim()
                        .eq_ignore_ascii_case("-epub-text-align-last")
                {
                    if let Some(value) = parse_text_align_last(declared_value) {
                        cascade_value(&mut alignment_last, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("vertical-align") {
                    if let Some(value) = parse_vertical_align(declared_value) {
                        cascade_value(&mut vertical_align, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("direction") {
                    if let Some(value) = parse_direction(declared_value) {
                        cascade_value(&mut direction, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("list-style") {
                    if let Some((marker, position, image)) =
                        parse_css_list_shorthand(declared_value)
                    {
                        cascade_value(&mut list_style_type, marker, important);
                        cascade_value(&mut list_style_position, position, important);
                        cascade_value(&mut list_style_image, image, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("list-style-type") {
                    if let Some(value) = parse_css_list_marker(declared_value) {
                        cascade_value(&mut list_style_type, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("list-style-image") {
                    if let Some(value) = parse_css_list_image(declared_value) {
                        cascade_value(&mut list_style_image, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("list-style-position") {
                    if let Some(value) = parse_css_list_position(declared_value) {
                        cascade_value(&mut list_style_position, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("color") {
                    if let Some(value) = parse_color(declared_value) {
                        cascade_value(&mut color, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("background-color")
                    || property.trim().eq_ignore_ascii_case("background")
                {
                    if let Some(value) = parse_background_color(declared_value) {
                        cascade_value(&mut background_color, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("font-weight") {
                    if let Some(value) = parse_font_weight(declared_value) {
                        cascade_value(&mut font_weight, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("font-style") {
                    if let Some(value) = parse_font_style(declared_value) {
                        cascade_value(&mut font_style, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("text-decoration")
                    || property.trim().eq_ignore_ascii_case("text-decoration-line")
                {
                    if let Some(value) = parse_text_decoration(declared_value) {
                        cascade_value(&mut text_decoration, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("text-transform") {
                    if let Some(value) = parse_text_transform(declared_value) {
                        cascade_value(&mut text_transform, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("text-indent") {
                    if let Some(value) = parse_text_indent(declared_value) {
                        cascade_value(&mut text_indent, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("margin-top") {
                    if let Some(value) = parse_block_spacing(declared_value) {
                        cascade_value(&mut margin_top, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("margin-right") {
                    if let Some(value) = parse_block_spacing(declared_value) {
                        cascade_value(&mut margin_right, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("margin-bottom") {
                    if let Some(value) = parse_block_spacing(declared_value) {
                        cascade_value(&mut margin_bottom, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("margin-left") {
                    if let Some(value) = parse_block_spacing(declared_value) {
                        cascade_value(&mut margin_left, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("margin")
                    && let Some([top, right, bottom, left]) = parse_block_margins(declared_value)
                {
                    cascade_value(&mut margin_top, top, important);
                    cascade_value(&mut margin_right, right, important);
                    cascade_value(&mut margin_bottom, bottom, important);
                    cascade_value(&mut margin_left, left, important);
                } else if property.trim().eq_ignore_ascii_case("padding-top") {
                    if let Some(value) = parse_block_padding(declared_value) {
                        cascade_value(&mut padding_top, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("padding-right") {
                    if let Some(value) = parse_block_padding(declared_value) {
                        cascade_value(&mut padding_right, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("padding-bottom") {
                    if let Some(value) = parse_block_padding(declared_value) {
                        cascade_value(&mut padding_bottom, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("padding-left") {
                    if let Some(value) = parse_block_padding(declared_value) {
                        cascade_value(&mut padding_left, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("padding")
                    && let Some([top, right, bottom, left]) = parse_block_paddings(declared_value)
                {
                    cascade_value(&mut padding_top, top, important);
                    cascade_value(&mut padding_right, right, important);
                    cascade_value(&mut padding_bottom, bottom, important);
                    cascade_value(&mut padding_left, left, important);
                } else if apply_border_declaration(
                    &mut borders,
                    property.trim(),
                    declared_value,
                    important,
                ) {
                } else if property.trim().eq_ignore_ascii_case("font-size") {
                    if let Some(value) = parse_font_size(declared_value) {
                        cascade_value(&mut font_size, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("line-height") {
                    if let Some(value) = parse_line_height(declared_value) {
                        cascade_value(&mut line_height, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("width") {
                    if let Some(value) = parse_css_dimension(declared_value) {
                        cascade_value(&mut image_width, value, important);
                    }
                } else if property.trim().eq_ignore_ascii_case("height")
                    && let Some(value) = parse_css_dimension(declared_value)
                {
                    cascade_value(&mut image_height, value, important);
                }
            }
            if display_none.is_none()
                && preserve_whitespace.is_none()
                && alignment.is_none()
                && alignment_last.is_none()
                && vertical_align.is_none()
                && direction.is_none()
                && list_style_type.is_none()
                && list_style_position.is_none()
                && list_style_image.is_none()
                && color.is_none()
                && background_color.is_none()
                && font_weight.is_none()
                && font_style.is_none()
                && text_decoration.is_none()
                && text_transform.is_none()
                && text_indent.is_none()
                && margin_top.is_none()
                && margin_right.is_none()
                && margin_bottom.is_none()
                && margin_left.is_none()
                && padding_top.is_none()
                && padding_right.is_none()
                && padding_bottom.is_none()
                && padding_left.is_none()
                && borders.iter().all(|border| {
                    border.width.is_none() && border.style.is_none() && border.color.is_none()
                })
                && font_size.is_none()
                && line_height.is_none()
                && image_width.is_none()
                && image_height.is_none()
                && raw_declarations.is_empty()
            {
                continue;
            }
            let raw_declarations: Arc<[RawCssDeclaration]> = raw_declarations.into();
            for selector in selectors.split(',').map(str::trim) {
                let Some(selector) = Selector::parse(selector) else {
                    continue;
                };
                if rules.rules.len() < 2048 {
                    let raw_declarations = if raw_declarations.is_empty() || raw_rule_budget > 0 {
                        if !raw_declarations.is_empty() {
                            raw_rule_budget -= 1;
                        }
                        Arc::clone(&raw_declarations)
                    } else {
                        Arc::from(Vec::<RawCssDeclaration>::new())
                    };
                    rules.rules.push(CssRule {
                        selector,
                        raw_declarations,
                        display_none,
                        preserve_whitespace,
                        alignment,
                        alignment_last,
                        vertical_align,
                        direction,
                        list_style_type,
                        list_style_position,
                        list_style_image: list_style_image.clone(),
                        color,
                        background_color,
                        font_weight,
                        font_style,
                        text_decoration,
                        text_transform,
                        text_indent,
                        margin_top,
                        margin_right,
                        margin_bottom,
                        margin_left,
                        padding_top,
                        padding_right,
                        padding_bottom,
                        padding_left,
                        borders,
                        font_size,
                        line_height,
                        image_width,
                        image_height,
                        order,
                    });
                    order += 1;
                }
            }
        }
        rules
    }

    pub(super) fn append(&mut self, mut other: Self) {
        for mut rule in other.rules.drain(..) {
            if self.rules.len() >= 2048 {
                break;
            }
            rule.order = self.rules.len();
            self.rules.push(rule);
        }
    }

    fn element_custom_properties(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        inline_style: Option<&str>,
        root_variables: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let mut values = ancestors
            .last()
            .map(|frame| frame.variables.clone())
            .unwrap_or_else(|| root_variables.clone());
        let mut winners =
            BTreeMap::<String, ((bool, (usize, usize, usize), usize, usize), String)>::new();
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            for declaration in rule.raw_declarations.iter() {
                if !declaration.property.starts_with("--") {
                    continue;
                }
                let rank = (
                    declaration.important,
                    rule.selector.specificity,
                    rule.order,
                    declaration.order,
                );
                let entry = winners.entry(declaration.property.clone());
                match entry {
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert((rank, declaration.value.clone()));
                    }
                    std::collections::btree_map::Entry::Occupied(mut entry)
                        if rank > entry.get().0 =>
                    {
                        entry.insert((rank, declaration.value.clone()));
                    }
                    _ => {}
                }
            }
        }
        if let Some(inline_style) =
            inline_style.filter(|style| style.len() <= MAX_CSS_VARIABLE_VALUE_BYTES * 8)
        {
            for (declaration_order, declaration) in inline_style.split(';').enumerate() {
                let Some((property, value)) = declaration.split_once(':') else {
                    continue;
                };
                let property = property.trim();
                if !property.starts_with("--")
                    || property.len() > MAX_CSS_VARIABLE_BYTES
                    || value.len() > MAX_CSS_VARIABLE_VALUE_BYTES
                {
                    continue;
                }
                let rank = (
                    value_has_important(declaration),
                    (usize::MAX, 0, 0),
                    usize::MAX,
                    declaration_order,
                );
                let value = value.split('!').next().unwrap_or(value).trim().to_owned();
                let entry = winners.entry(property.to_owned());
                match entry {
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert((rank, value));
                    }
                    std::collections::btree_map::Entry::Occupied(mut entry)
                        if rank > entry.get().0 =>
                    {
                        entry.insert((rank, value));
                    }
                    _ => {}
                }
            }
        }
        for (name, (_, value)) in winners {
            if value.eq_ignore_ascii_case("initial") {
                values.remove(&name);
            } else if !matches!(
                value.to_ascii_lowercase().as_str(),
                "inherit" | "unset" | "revert" | "revert-layer"
            ) && (values.contains_key(&name) || values.len() < MAX_CSS_VARIABLES)
            {
                values.insert(name, value);
            }
        }
        values
    }

    fn element_variable_value<T>(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
        property: &str,
        typed_value: fn(&CssRule) -> Option<CssValue<T>>,
        parse_value: fn(&str) -> Option<T>,
    ) -> Option<CssValue<T>> {
        let mut winner = None;
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            let has_raw_value = rule
                .raw_declarations
                .iter()
                .any(|declaration| declaration.property.eq_ignore_ascii_case(property));
            if !has_raw_value && let Some(value) = typed_value(rule) {
                let rank = (value.important, rule.selector.specificity, rule.order, 0);
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((rank, value));
                }
            }
            for declaration in rule.raw_declarations.iter() {
                if !declaration.property.eq_ignore_ascii_case(property) {
                    continue;
                }
                let Some(value) = resolve_css_variables(&declaration.value, variables)
                    .and_then(|value| parse_value(&value))
                else {
                    continue;
                };
                let rank = (
                    declaration.important,
                    rule.selector.specificity,
                    rule.order,
                    declaration.order,
                );
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((
                        rank,
                        CssValue {
                            value,
                            important: declaration.important,
                        },
                    ));
                }
            }
        }
        winner.map(|(_, value)| value)
    }

    fn element_variable_value_for_properties<T>(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
        properties: &[&str],
        typed_value: fn(&CssRule) -> Option<CssValue<T>>,
        parse_value: fn(&str, &str) -> Option<T>,
    ) -> Option<CssValue<T>> {
        let mut winner = None;
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            let has_raw_value = rule.raw_declarations.iter().any(|declaration| {
                properties
                    .iter()
                    .any(|property| declaration.property.eq_ignore_ascii_case(property))
            });
            if !has_raw_value && let Some(value) = typed_value(rule) {
                let rank = (value.important, rule.selector.specificity, rule.order, 0);
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((rank, value));
                }
            }
            for declaration in rule.raw_declarations.iter() {
                if !properties
                    .iter()
                    .any(|property| declaration.property.eq_ignore_ascii_case(property))
                {
                    continue;
                }
                let Some(value) = resolve_css_variables(&declaration.value, variables)
                    .and_then(|value| parse_value(&declaration.property, &value))
                else {
                    continue;
                };
                let rank = (
                    declaration.important,
                    rule.selector.specificity,
                    rule.order,
                    declaration.order,
                );
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((
                        rank,
                        CssValue {
                            value,
                            important: declaration.important,
                        },
                    ));
                }
            }
        }
        winner.map(|(_, value)| value)
    }

    fn root_alignment(&self) -> Option<Alignment> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.alignment?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value.value)
    }

    fn root_alignment_last(&self) -> Option<TextAlignLast> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.alignment_last?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value.value)
    }

    fn root_preserve_whitespace(&self) -> Option<CssValue<bool>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.preserve_whitespace?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn root_direction(&self) -> Option<BaseDirection> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.direction?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value.value)
    }

    fn root_list_style_type(&self) -> Option<ListMarkerStyle> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.list_style_type?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value.value)
    }

    fn root_list_style_position(&self) -> Option<ListMarkerPosition> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.list_style_position?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value.value)
    }

    fn root_list_style_image(&self) -> Option<CssValue<Option<String>>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.list_style_image.clone()?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn root_color(&self) -> Option<CssValue<u8>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.color?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn root_background_color(&self) -> Option<CssValue<u8>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.background_color?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn root_font_weight(&self) -> Option<CssValue<bool>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.font_weight?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn root_font_style(&self) -> Option<CssValue<bool>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.font_style?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn root_text_decoration(&self) -> Option<TextDecoration> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.text_decoration?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value.value)
    }

    fn root_text_transform(&self) -> Option<CssValue<TextTransform>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.text_transform?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn root_text_indent(&self) -> Option<TextIndent> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.text_indent?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value.value)
    }

    fn root_line_height(&self) -> Option<CssValue<CssLineHeight>> {
        let body = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        self.rules
            .iter()
            .filter_map(|rule| {
                let value = rule.line_height?;
                (rule.selector.parts.len() == 1 && rule.selector.matches(&body, &[])).then_some((
                    value,
                    rule.selector.specificity,
                    rule.order,
                ))
            })
            .max_by_key(|(value, specificity, order)| (value.important, *specificity, *order))
            .map(|(value, _, _)| value)
    }

    fn element_alignment(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<(Alignment, bool)> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "text-align",
            |rule| rule.alignment,
            parse_alignment,
        )
        .map(|value| (value.value, value.important))
    }

    fn element_alignment_last(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<TextAlignLast>> {
        self.element_variable_value_for_properties(
            element,
            ancestors,
            variables,
            &["text-align-last", "-epub-text-align-last"],
            |rule| rule.alignment_last,
            parse_text_align_last_property,
        )
    }

    fn element_vertical_align(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<VerticalAlign>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "vertical-align",
            |rule| rule.vertical_align,
            parse_vertical_align,
        )
    }

    fn element_display_none(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<bool>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "display",
            |rule| rule.display_none,
            parse_display_none,
        )
    }

    fn element_preserve_whitespace(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<bool>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "white-space",
            |rule| rule.preserve_whitespace,
            parse_white_space,
        )
    }

    fn element_direction(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<BaseDirection>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "direction",
            |rule| rule.direction,
            parse_direction,
        )
    }

    fn element_list_style_type(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<ListMarkerStyle>> {
        self.element_variable_value_for_properties(
            element,
            ancestors,
            variables,
            &["list-style", "list-style-type"],
            |rule| rule.list_style_type,
            parse_list_type_property,
        )
    }

    fn element_list_style_position(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<ListMarkerPosition>> {
        self.element_variable_value_for_properties(
            element,
            ancestors,
            variables,
            &["list-style", "list-style-position"],
            |rule| rule.list_style_position,
            parse_list_position_property,
        )
    }

    fn element_list_style_image(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<Option<String>>> {
        self.element_variable_value_for_properties(
            element,
            ancestors,
            variables,
            &["list-style", "list-style-image"],
            |rule| rule.list_style_image.clone(),
            parse_list_image_property,
        )
    }

    fn element_color(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<u8>> {
        let mut winner = None;
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            if !rule
                .raw_declarations
                .iter()
                .any(|declaration| declaration.property.eq_ignore_ascii_case("color"))
                && let Some(value) = rule.color
            {
                let rank = (value.important, rule.selector.specificity, rule.order, 0);
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((rank, value));
                }
            }
            for declaration in rule.raw_declarations.iter() {
                if !declaration.property.eq_ignore_ascii_case("color") {
                    continue;
                }
                let Some(resolved) = resolve_css_variables(&declaration.value, variables) else {
                    continue;
                };
                let Some(value) = parse_color(&resolved) else {
                    continue;
                };
                let rank = (
                    declaration.important,
                    rule.selector.specificity,
                    rule.order,
                    declaration.order,
                );
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((
                        rank,
                        CssValue {
                            value,
                            important: declaration.important,
                        },
                    ));
                }
            }
        }
        winner.map(|(_, value)| value)
    }

    fn element_background_color(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<u8>> {
        let mut winner = None;
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            let has_raw_background = rule.raw_declarations.iter().any(|declaration| {
                declaration.property.eq_ignore_ascii_case("background")
                    || declaration
                        .property
                        .eq_ignore_ascii_case("background-color")
            });
            if !has_raw_background && let Some(value) = rule.background_color {
                let rank = (value.important, rule.selector.specificity, rule.order, 0);
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((rank, value));
                }
            }
            for declaration in rule.raw_declarations.iter() {
                if !declaration.property.eq_ignore_ascii_case("background")
                    && !declaration
                        .property
                        .eq_ignore_ascii_case("background-color")
                {
                    continue;
                }
                let Some(resolved) = resolve_css_variables(&declaration.value, variables) else {
                    continue;
                };
                let Some(value) = parse_background_color(&resolved) else {
                    continue;
                };
                let rank = (
                    declaration.important,
                    rule.selector.specificity,
                    rule.order,
                    declaration.order,
                );
                if winner.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                    winner = Some((
                        rank,
                        CssValue {
                            value,
                            important: declaration.important,
                        },
                    ));
                }
            }
        }
        winner.map(|(_, value)| value)
    }

    fn element_font_weight(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<bool>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "font-weight",
            |rule| rule.font_weight,
            parse_font_weight,
        )
    }

    fn element_font_style(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<bool>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "font-style",
            |rule| rule.font_style,
            parse_font_style,
        )
    }

    fn element_text_decoration(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<TextDecoration>> {
        self.element_variable_value_for_properties(
            element,
            ancestors,
            variables,
            &["text-decoration", "text-decoration-line"],
            |rule| rule.text_decoration,
            parse_text_decoration_property,
        )
    }

    fn element_text_transform(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<TextTransform>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "text-transform",
            |rule| rule.text_transform,
            parse_text_transform,
        )
    }

    fn element_text_indent(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<TextIndent>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "text-indent",
            |rule| rule.text_indent,
            parse_text_indent,
        )
    }

    fn element_block_margins(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> [Option<CssValue<BlockSpacing>>; 4] {
        type Rank = (bool, (usize, usize, usize), usize, usize);
        let mut winners = [None::<(Rank, CssValue<BlockSpacing>)>; 4];
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            let has_raw_margins = rule.raw_declarations.iter().any(|declaration| {
                matches!(
                    declaration.property.to_ascii_lowercase().as_str(),
                    "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left"
                )
            });
            if !has_raw_margins {
                for (edge, value) in [
                    rule.margin_top,
                    rule.margin_right,
                    rule.margin_bottom,
                    rule.margin_left,
                ]
                .into_iter()
                .enumerate()
                {
                    let Some(value) = value else { continue };
                    let rank = (value.important, rule.selector.specificity, rule.order, 0);
                    if winners[edge]
                        .as_ref()
                        .is_none_or(|(previous, _)| rank > *previous)
                    {
                        winners[edge] = Some((rank, value));
                    }
                }
            }
            for declaration in rule.raw_declarations.iter() {
                if !matches!(
                    declaration.property.to_ascii_lowercase().as_str(),
                    "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left"
                ) {
                    continue;
                }
                let Some(value) = resolve_css_variables(&declaration.value, variables) else {
                    continue;
                };
                let Some(edges) = parse_block_spacing_declaration(&declaration.property, &value)
                else {
                    continue;
                };
                for (edge, spacing) in edges.into_iter().enumerate() {
                    let Some(spacing) = spacing else { continue };
                    let rank = (
                        declaration.important,
                        rule.selector.specificity,
                        rule.order,
                        declaration.order,
                    );
                    if winners[edge]
                        .as_ref()
                        .is_none_or(|(previous, _)| rank > *previous)
                    {
                        winners[edge] = Some((
                            rank,
                            CssValue {
                                value: spacing,
                                important: declaration.important,
                            },
                        ));
                    }
                }
            }
        }
        winners.map(|winner| winner.map(|(_, value)| value))
    }

    fn element_block_padding(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> [Option<CssValue<BlockSpacing>>; 4] {
        type Rank = (bool, (usize, usize, usize), usize, usize);
        let mut winners = [None::<(Rank, CssValue<BlockSpacing>)>; 4];
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            let has_raw_padding = rule.raw_declarations.iter().any(|declaration| {
                matches!(
                    declaration.property.to_ascii_lowercase().as_str(),
                    "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left"
                )
            });
            if !has_raw_padding {
                for (edge, value) in [
                    rule.padding_top,
                    rule.padding_right,
                    rule.padding_bottom,
                    rule.padding_left,
                ]
                .into_iter()
                .enumerate()
                {
                    let Some(value) = value else { continue };
                    let rank = (value.important, rule.selector.specificity, rule.order, 0);
                    if winners[edge]
                        .as_ref()
                        .is_none_or(|(previous, _)| rank > *previous)
                    {
                        winners[edge] = Some((rank, value));
                    }
                }
            }
            for declaration in rule.raw_declarations.iter() {
                if !matches!(
                    declaration.property.to_ascii_lowercase().as_str(),
                    "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left"
                ) {
                    continue;
                }
                let Some(value) = resolve_css_variables(&declaration.value, variables) else {
                    continue;
                };
                let Some(edges) = parse_block_spacing_declaration(&declaration.property, &value)
                else {
                    continue;
                };
                for (edge, spacing) in edges.into_iter().enumerate() {
                    let Some(spacing) = spacing else { continue };
                    let rank = (
                        declaration.important,
                        rule.selector.specificity,
                        rule.order,
                        declaration.order,
                    );
                    if winners[edge]
                        .as_ref()
                        .is_none_or(|(previous, _)| rank > *previous)
                    {
                        winners[edge] = Some((
                            rank,
                            CssValue {
                                value: spacing,
                                important: declaration.important,
                            },
                        ));
                    }
                }
            }
        }
        winners.map(|winner| winner.map(|(_, value)| value))
    }

    fn element_block_borders(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> [BorderComponents; 4] {
        type Rank = (bool, (usize, usize, usize), usize, usize);
        let mut result = [BorderComponents::default(); 4];
        let mut width_ranks = [None::<Rank>; 4];
        let mut style_ranks = [None::<Rank>; 4];
        let mut color_ranks = [None::<Rank>; 4];
        for rule in &self.rules {
            if !rule.selector.matches(element, ancestors) {
                continue;
            }
            let has_raw_border = rule
                .raw_declarations
                .iter()
                .any(|declaration| supported_border_property(&declaration.property));
            if !has_raw_border {
                for side in 0..4 {
                    let rank = |important| (important, rule.selector.specificity, rule.order, 0);
                    if let Some(value) = rule.borders[side].width
                        && width_ranks[side].is_none_or(|previous| rank(value.important) > previous)
                    {
                        width_ranks[side] = Some(rank(value.important));
                        result[side].width = Some(value);
                    }
                    if let Some(value) = rule.borders[side].style
                        && style_ranks[side].is_none_or(|previous| rank(value.important) > previous)
                    {
                        style_ranks[side] = Some(rank(value.important));
                        result[side].style = Some(value);
                    }
                    if let Some(value) = rule.borders[side].color
                        && color_ranks[side].is_none_or(|previous| rank(value.important) > previous)
                    {
                        color_ranks[side] = Some(rank(value.important));
                        result[side].color = Some(value);
                    }
                }
            }
            for declaration in rule.raw_declarations.iter() {
                if !supported_border_property(&declaration.property) {
                    continue;
                }
                let Some(value) = resolve_css_variables(&declaration.value, variables) else {
                    continue;
                };
                let mut parsed = [BorderComponents::default(); 4];
                if !apply_border_declaration(
                    &mut parsed,
                    &declaration.property,
                    &value,
                    declaration.important,
                ) {
                    continue;
                }
                let rank = (
                    declaration.important,
                    rule.selector.specificity,
                    rule.order,
                    declaration.order,
                );
                for side in 0..4 {
                    if let Some(value) = parsed[side].width
                        && width_ranks[side].is_none_or(|previous| rank > previous)
                    {
                        width_ranks[side] = Some(rank);
                        result[side].width = Some(value);
                    }
                    if let Some(value) = parsed[side].style
                        && style_ranks[side].is_none_or(|previous| rank > previous)
                    {
                        style_ranks[side] = Some(rank);
                        result[side].style = Some(value);
                    }
                    if let Some(value) = parsed[side].color
                        && color_ranks[side].is_none_or(|previous| rank > previous)
                    {
                        color_ranks[side] = Some(rank);
                        result[side].color = Some(value);
                    }
                }
            }
        }
        result
    }

    fn element_font_size(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<FontSize>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "font-size",
            |rule| rule.font_size,
            parse_font_size,
        )
    }

    fn element_line_height(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> Option<CssValue<CssLineHeight>> {
        self.element_variable_value(
            element,
            ancestors,
            variables,
            "line-height",
            |rule| rule.line_height,
            parse_line_height,
        )
    }

    fn element_image_dimensions(
        &self,
        element: &SelectorElement,
        ancestors: &[Frame],
        variables: &BTreeMap<String, String>,
    ) -> (
        Option<CssValue<ImageDimension>>,
        Option<CssValue<ImageDimension>>,
    ) {
        let width = self.element_variable_value(
            element,
            ancestors,
            variables,
            "width",
            |rule| rule.image_width,
            parse_css_dimension,
        );
        let height = self.element_variable_value(
            element,
            ancestors,
            variables,
            "height",
            |rule| rule.image_height,
            parse_css_dimension,
        );
        (width, height)
    }
}

impl Selector {
    fn parse(source: &str) -> Option<Self> {
        let bytes = source.as_bytes();
        let mut index = 0;
        let mut parts = Vec::new();
        let mut combinators = Vec::new();
        let mut pending = None;
        let mut specificity = (0, 0, 0);

        while index < bytes.len() {
            let before_space = index;
            while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                index += 1;
            }
            if index > before_space && !parts.is_empty() && pending.is_none() {
                pending = Some(Combinator::Descendant);
            }
            if index == bytes.len() {
                break;
            }
            if bytes[index] == b'>' {
                if parts.is_empty() || matches!(pending, Some(Combinator::Child)) {
                    return None;
                }
                pending = Some(Combinator::Child);
                index += 1;
                continue;
            }

            let start = index;
            while bytes
                .get(index)
                .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'>')
            {
                index += 1;
            }
            let compound = CompoundSelector::parse(&source[start..index])?;
            if let Some(previous) = pending.take() {
                combinators.push(previous);
            } else if !parts.is_empty() {
                combinators.push(Combinator::Descendant);
            }
            if compound.id.is_some() {
                specificity.0 += 1;
            }
            specificity.1 += compound.classes.len() + compound.root_pseudo as usize;
            specificity.2 +=
                usize::from(compound.element.is_some() && !compound.root_type_synthetic);
            parts.push(compound);
        }
        if parts.is_empty() || pending.is_some() || combinators.len() + 1 != parts.len() {
            return None;
        }
        Some(Self {
            parts,
            combinators,
            specificity,
        })
    }

    fn matches(&self, element: &SelectorElement, ancestors: &[Frame]) -> bool {
        let last = self.parts.len() - 1;
        if !self.parts[last].matches(element) {
            return false;
        }
        let mut before = ancestors.len();
        for index in (0..last).rev() {
            match self.combinators[index] {
                Combinator::Child => {
                    let Some(parent) = before.checked_sub(1) else {
                        return false;
                    };
                    if !self.parts[index].matches(&ancestors[parent].selector) {
                        return false;
                    }
                    before = parent;
                }
                Combinator::Descendant => {
                    let Some(parent) = (0..before)
                        .rev()
                        .find(|parent| self.parts[index].matches(&ancestors[*parent].selector))
                    else {
                        return false;
                    };
                    before = parent;
                }
            }
        }
        true
    }
}

impl CompoundSelector {
    fn parse(source: &str) -> Option<Self> {
        if source.is_empty() || !source.is_ascii() {
            return None;
        }
        let bytes = source.as_bytes();
        let mut index = 0;
        let mut selector = Self::default();
        if bytes.first() == Some(&b'*') {
            selector.universal = true;
            index += 1;
        } else if bytes.first().is_some_and(|byte| is_css_ident(*byte)) {
            let start = index;
            while bytes.get(index).is_some_and(|byte| is_css_ident(*byte)) {
                index += 1;
            }
            selector.element = Some(source[start..index].to_ascii_lowercase());
        }
        while index < bytes.len() {
            let marker = bytes[index];
            if marker == b':' {
                if selector.root_pseudo
                    || !source[index..].starts_with(":root")
                    || selector
                        .element
                        .as_ref()
                        .is_some_and(|name| !name.eq_ignore_ascii_case("html"))
                {
                    return None;
                }
                if selector.element.is_none() {
                    selector.root_type_synthetic = true;
                }
                selector.element = Some("html".to_owned());
                selector.root_pseudo = true;
                index += ":root".len();
                continue;
            }
            if marker != b'.' && marker != b'#' {
                return None;
            }
            index += 1;
            let start = index;
            while bytes.get(index).is_some_and(|byte| is_css_ident(*byte)) {
                index += 1;
            }
            if start == index {
                return None;
            }
            let name = source[start..index].to_owned();
            if marker == b'.' {
                selector.classes.push(name);
            } else if selector.id.replace(name).is_some() {
                return None;
            }
        }
        (selector.universal
            || selector.element.is_some()
            || selector.id.is_some()
            || !selector.classes.is_empty()
            || selector.root_pseudo)
            .then_some(selector)
    }

    fn matches(&self, element: &SelectorElement) -> bool {
        self.element
            .as_ref()
            .is_none_or(|name| name.eq_ignore_ascii_case(&element.name))
            && self
                .id
                .as_ref()
                .is_none_or(|id| element.id.as_ref() == Some(id))
            && self
                .classes
                .iter()
                .all(|class| element.classes.contains(class))
    }
}

impl SelectorElement {
    fn from_tag(tag: &Tag) -> Self {
        let mut element = Self {
            name: tag.name.to_string(),
            ..Self::default()
        };
        for attribute in &tag.attrs {
            match &*attribute.name.local {
                "id" => element.id = Some(attribute.value.to_string()),
                "class" => element
                    .classes
                    .extend(attribute.value.split_ascii_whitespace().map(str::to_owned)),
                _ => {}
            }
        }
        element
    }
}

fn is_css_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

fn parse_alignment(value: &str) -> Option<Alignment> {
    match value
        .split('!')
        .next()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "left" => Some(Alignment::Left),
        "right" => Some(Alignment::Right),
        "center" => Some(Alignment::Center),
        "justify" => Some(Alignment::Justify),
        "start" => Some(Alignment::Start),
        "end" => Some(Alignment::End),
        _ => None,
    }
}

fn parse_text_align_last(value: &str) -> Option<TextAlignLast> {
    match value
        .split('!')
        .next()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "inherit" | "unset" => Some(TextAlignLast::Inherit),
        "initial" => Some(TextAlignLast::Auto),
        "auto" => Some(TextAlignLast::Auto),
        "-cr-left-if-not-first" => Some(TextAlignLast::AlignmentIfNotFirst(Alignment::Left)),
        "-cr-right-if-not-first" => Some(TextAlignLast::AlignmentIfNotFirst(Alignment::Right)),
        "-cr-center-if-not-first" => Some(TextAlignLast::AlignmentIfNotFirst(Alignment::Center)),
        "-cr-justify-if-not-first" => Some(TextAlignLast::AlignmentIfNotFirst(Alignment::Justify)),
        "-cr-start-if-not-first" => Some(TextAlignLast::AlignmentIfNotFirst(Alignment::Start)),
        "-cr-end-if-not-first" => Some(TextAlignLast::AlignmentIfNotFirst(Alignment::End)),
        value => parse_alignment(value).map(TextAlignLast::Alignment),
    }
}

fn parse_text_align_last_property(_property: &str, value: &str) -> Option<TextAlignLast> {
    parse_text_align_last(value)
}

fn parse_list_type_property(property: &str, value: &str) -> Option<ListMarkerStyle> {
    if property.eq_ignore_ascii_case("list-style") {
        parse_css_list_shorthand(value).map(|(marker, _, _)| marker)
    } else {
        parse_css_list_marker(value)
    }
}

fn parse_list_position_property(property: &str, value: &str) -> Option<ListMarkerPosition> {
    if property.eq_ignore_ascii_case("list-style") {
        parse_css_list_shorthand(value).map(|(_, position, _)| position)
    } else {
        parse_css_list_position(value)
    }
}

fn parse_list_image_property(property: &str, value: &str) -> Option<Option<String>> {
    if property.eq_ignore_ascii_case("list-style") {
        parse_css_list_shorthand(value).map(|(_, _, image)| image)
    } else {
        parse_css_list_image(value)
    }
}

fn parse_text_decoration_property(_property: &str, value: &str) -> Option<TextDecoration> {
    parse_text_decoration(value)
}

fn parse_vertical_align(value: &str) -> Option<VerticalAlign> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    if value == "0" {
        return Some(VerticalAlign::Offset(VerticalOffset::Pixels(0)));
    }
    if let Some(expression) = value
        .strip_prefix("calc(")
        .and_then(|expression| expression.strip_suffix(')'))
    {
        return parse_vertical_calc(expression).map(VerticalAlign::Offset);
    }
    match value.as_str() {
        "baseline" => return Some(VerticalAlign::Baseline),
        "super" => return Some(VerticalAlign::Super),
        "sub" => return Some(VerticalAlign::Sub),
        "middle" => return Some(VerticalAlign::Middle),
        "top" => return Some(VerticalAlign::Top),
        "bottom" => return Some(VerticalAlign::Bottom),
        "text-top" => return Some(VerticalAlign::TextTop),
        "text-bottom" => return Some(VerticalAlign::TextBottom),
        _ => {}
    }
    let (number, unit) = if let Some(number) = value.strip_suffix("px") {
        (number.trim(), "px")
    } else if let Some(number) = value.strip_suffix("rem") {
        (number.trim(), "rem")
    } else if let Some(number) = value.strip_suffix("em") {
        (number.trim(), "em")
    } else if let Some(number) = value.strip_suffix('%') {
        (number.trim(), "%")
    } else {
        return None;
    };
    let amount = number.parse::<f32>().ok()?;
    if !amount.is_finite() || !(-1_000.0..=1_000.0).contains(&amount) {
        return None;
    }
    let value = match unit {
        "px" => (amount * 100.0).round() as i32,
        "rem" => (amount * 10_000.0).round() as i32,
        "em" => (amount * 10_000.0).round() as i32,
        _ => (amount * 100.0).round() as i32,
    };
    Some(VerticalAlign::Offset(match unit {
        "px" => VerticalOffset::Pixels(value),
        "rem" => VerticalOffset::Rem(value),
        "em" => VerticalOffset::Em(value),
        _ => VerticalOffset::Percent(value),
    }))
}

fn parse_vertical_calc(expression: &str) -> Option<VerticalOffset> {
    if expression.len() > 256 {
        return None;
    }
    let mut parser = VerticalCalcParser {
        bytes: expression.as_bytes(),
        index: 0,
        steps: 0,
    };
    let value = parser.parse_sum(0)?;
    parser.skip_whitespace();
    if parser.index != parser.bytes.len() {
        return None;
    }
    let components = match value {
        CssCalcValue::Length(components) => components,
        CssCalcValue::Number(0.0) => [0.0; 4],
        CssCalcValue::Number(_) => return None,
    };
    let scaled = [
        (components[0] * 100.0).round(),
        (components[1] * 10_000.0).round(),
        (components[2] * 10_000.0).round(),
        (components[3] * 100.0).round(),
    ];
    let [pixels, em, rem, percent] = scaled.map(|component| {
        (component.is_finite() && i32::MIN as f64 <= component && component <= i32::MAX as f64)
            .then_some(component as i32)
    });
    Some(VerticalOffset::Calc {
        pixels: pixels?,
        em: em?,
        rem: rem?,
        percent: percent?,
    })
}

#[derive(Clone, Copy)]
enum CssCalcValue {
    Number(f64),
    /// Coefficients for px, em, rem and percent, in that order.
    Length([f64; 4]),
}

impl CssCalcValue {
    fn bounded(self) -> Option<Self> {
        let bounded = |value: f64, limit: f64| value.is_finite() && value.abs() <= limit;
        match self {
            Self::Number(value) if bounded(value, 1_000_000.0) => Some(self),
            Self::Length(values) if values.into_iter().all(|value| bounded(value, 16_000.0)) => {
                Some(self)
            }
            _ => None,
        }
    }

    fn add(self, other: Self, subtract: bool) -> Option<Self> {
        let sign = if subtract { -1.0 } else { 1.0 };
        let result = match (self, other) {
            (Self::Number(left), Self::Number(right)) => Self::Number(left + sign * right),
            (Self::Length(left), Self::Length(right)) => {
                Self::Length(std::array::from_fn(|index| {
                    left[index] + sign * right[index]
                }))
            }
            // CSS `calc()` accepts a unitless zero alongside a length-percentage.
            (Self::Number(0.0), Self::Length(right)) => {
                Self::Length(std::array::from_fn(|index| sign * right[index]))
            }
            (Self::Length(left), Self::Number(0.0)) => Self::Length(left),
            _ => return None,
        };
        result.bounded()
    }

    fn multiply(self, other: Self) -> Option<Self> {
        let result = match (self, other) {
            (Self::Number(left), Self::Number(right)) => Self::Number(left * right),
            (Self::Number(factor), Self::Length(values))
            | (Self::Length(values), Self::Number(factor)) => {
                Self::Length(values.map(|value| value * factor))
            }
            (Self::Length(_), Self::Length(_)) => return None,
        };
        result.bounded()
    }

    fn divide(self, other: Self) -> Option<Self> {
        let (left, right) = match other {
            Self::Number(value) if value != 0.0 => (self, value),
            _ => return None,
        };
        let result = match left {
            Self::Number(value) => Self::Number(value / right),
            Self::Length(values) => Self::Length(values.map(|value| value / right)),
        };
        result.bounded()
    }
}

struct VerticalCalcParser<'a> {
    bytes: &'a [u8],
    index: usize,
    steps: u8,
}

impl VerticalCalcParser<'_> {
    fn skip_whitespace(&mut self) {
        while self
            .bytes
            .get(self.index)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.index += 1;
        }
    }

    fn step(&mut self) -> Option<()> {
        self.steps = self.steps.checked_add(1)?;
        (self.steps <= 64).then_some(())
    }

    fn parse_sum(&mut self, depth: u8) -> Option<CssCalcValue> {
        if depth > 8 {
            return None;
        }
        let mut value = self.parse_product(depth)?;
        loop {
            let before_whitespace = self.index;
            self.skip_whitespace();
            let had_whitespace = self.index > before_whitespace;
            let subtract = match self.bytes.get(self.index) {
                Some(&b'+') => false,
                Some(&b'-') => true,
                _ => break,
            };
            if !had_whitespace {
                return None;
            }
            self.step()?;
            self.index += 1;
            if !self
                .bytes
                .get(self.index)
                .is_some_and(u8::is_ascii_whitespace)
            {
                return None;
            }
            self.skip_whitespace();
            if matches!(self.bytes.get(self.index), Some(&b'+') | Some(&b'-')) {
                return None;
            }
            value = value.add(self.parse_product(depth)?, subtract)?;
        }
        Some(value)
    }

    fn parse_product(&mut self, depth: u8) -> Option<CssCalcValue> {
        let mut value = self.parse_primary(depth)?;
        loop {
            let before_whitespace = self.index;
            self.skip_whitespace();
            let divide = match self.bytes.get(self.index) {
                Some(&b'*') => false,
                Some(&b'/') => true,
                _ => {
                    self.index = before_whitespace;
                    break;
                }
            };
            self.step()?;
            self.index += 1;
            let right = self.parse_primary(depth)?;
            value = if divide {
                value.divide(right)?
            } else {
                value.multiply(right)?
            };
        }
        Some(value)
    }

    fn parse_primary(&mut self, depth: u8) -> Option<CssCalcValue> {
        if depth > 8 {
            return None;
        }
        self.skip_whitespace();
        self.step()?;
        if self.bytes.get(self.index) == Some(&b'(') {
            self.index += 1;
            let value = self.parse_sum(depth + 1)?;
            self.skip_whitespace();
            if self.bytes.get(self.index) != Some(&b')') {
                return None;
            }
            self.index += 1;
            return Some(value);
        }
        if self
            .bytes
            .get(self.index..self.index.saturating_add(4))
            .is_some_and(|name| name.eq_ignore_ascii_case(b"calc"))
        {
            self.index += 4;
            if self.bytes.get(self.index) != Some(&b'(') {
                return None;
            }
            self.index += 1;
            let value = self.parse_sum(depth + 1)?;
            self.skip_whitespace();
            if self.bytes.get(self.index) != Some(&b')') {
                return None;
            }
            self.index += 1;
            return Some(value);
        }

        let start = self.index;
        if matches!(self.bytes.get(self.index), Some(&b'+') | Some(&b'-')) {
            self.index += 1;
        }
        let mut digits = 0;
        while self.bytes.get(self.index).is_some_and(u8::is_ascii_digit) {
            digits += 1;
            self.index += 1;
        }
        if self.bytes.get(self.index) == Some(&b'.') {
            self.index += 1;
            while self.bytes.get(self.index).is_some_and(u8::is_ascii_digit) {
                digits += 1;
                self.index += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        let number = std::str::from_utf8(self.bytes.get(start..self.index)?)
            .ok()?
            .parse::<f64>()
            .ok()?;
        if !number.is_finite() || number.abs() > 1_000.0 {
            return None;
        }
        let unit_start = self.index;
        while self
            .bytes
            .get(self.index)
            .is_some_and(u8::is_ascii_alphabetic)
        {
            self.index += 1;
        }
        let unit = if self.bytes.get(self.index) == Some(&b'%') {
            self.index += 1;
            "%"
        } else {
            std::str::from_utf8(self.bytes.get(unit_start..self.index)?).ok()?
        };
        match unit {
            "px" => Some(CssCalcValue::Length([number, 0.0, 0.0, 0.0])),
            "em" => Some(CssCalcValue::Length([0.0, number, 0.0, 0.0])),
            "rem" => Some(CssCalcValue::Length([0.0, 0.0, number, 0.0])),
            "%" => Some(CssCalcValue::Length([0.0, 0.0, 0.0, number])),
            "" if number == 0.0 => Some(CssCalcValue::Length([0.0; 4])),
            "" => Some(CssCalcValue::Number(number)),
            _ => None,
        }
    }
}

fn vertical_shift_for(
    parent_shift: BaselineShift,
    parent_font_scale: u16,
    element_font_scale: u16,
    alignment: VerticalAlign,
) -> BaselineShift {
    let amount = i32::from(parent_font_scale);
    match alignment {
        VerticalAlign::Baseline => parent_shift,
        VerticalAlign::Super => BaselineShift {
            font: parent_shift
                .font
                .saturating_add(amount.saturating_mul(2_500) / 10_000),
            ..parent_shift
        },
        VerticalAlign::Sub => BaselineShift {
            font: parent_shift
                .font
                .saturating_sub(amount.saturating_mul(8_000) / 10_000),
            ..parent_shift
        },
        VerticalAlign::Middle => BaselineShift {
            alignment: Some(InlineVerticalAlignment::Middle),
            parent_font_scale,
            element_font_scale,
            ..parent_shift
        },
        VerticalAlign::Top => BaselineShift {
            alignment: Some(InlineVerticalAlignment::Top),
            parent_font_scale,
            element_font_scale,
            ..parent_shift
        },
        VerticalAlign::Bottom => BaselineShift {
            alignment: Some(InlineVerticalAlignment::Bottom),
            parent_font_scale,
            element_font_scale,
            ..parent_shift
        },
        VerticalAlign::TextTop => BaselineShift {
            alignment: Some(InlineVerticalAlignment::TextTop),
            parent_font_scale,
            element_font_scale,
            ..parent_shift
        },
        VerticalAlign::TextBottom => BaselineShift {
            alignment: Some(InlineVerticalAlignment::TextBottom),
            parent_font_scale,
            element_font_scale,
            ..parent_shift
        },
        VerticalAlign::Offset(VerticalOffset::Pixels(pixels)) => BaselineShift {
            pixels: parent_shift.pixels.saturating_add(pixels),
            ..parent_shift
        },
        VerticalAlign::Offset(VerticalOffset::Em(em)) => BaselineShift {
            font: parent_shift
                .font
                .saturating_add(i32::from(element_font_scale).saturating_mul(em) / 10_000),
            ..parent_shift
        },
        VerticalAlign::Offset(VerticalOffset::Rem(rem)) => BaselineShift {
            font: parent_shift.font.saturating_add(rem),
            ..parent_shift
        },
        VerticalAlign::Offset(VerticalOffset::Percent(percent)) => BaselineShift {
            percent: parent_shift.percent.saturating_add(percent),
            ..parent_shift
        },
        VerticalAlign::Offset(VerticalOffset::Calc {
            pixels,
            em,
            rem,
            percent,
        }) => BaselineShift {
            font: parent_shift
                .font
                .saturating_add(i32::from(element_font_scale).saturating_mul(em) / 10_000)
                .saturating_add(rem),
            pixels: parent_shift.pixels.saturating_add(pixels),
            percent: parent_shift.percent.saturating_add(percent),
            ..parent_shift
        },
    }
}

/// Preserve authored spaces and indentation for preformatted dictionary text.
/// `nowrap` is deliberately not treated as preformatted because the Reader
/// wraps text to the Kindle viewport instead of allowing horizontal clipping.
fn parse_white_space(value: &str) -> Option<bool> {
    match value
        .split('!')
        .next()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "normal" | "pre-line" | "nowrap" => Some(false),
        "pre" | "pre-wrap" => Some(true),
        _ => None,
    }
}

fn parse_direction(value: &str) -> Option<BaseDirection> {
    match value
        .split('!')
        .next()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "ltr" => Some(BaseDirection::Ltr),
        "rtl" => Some(BaseDirection::Rtl),
        _ => None,
    }
}

/// Convert bounded CSS colors used by dictionary themes to the grayscale ink
/// supported by the E Ink canvas. Alpha is composited over the popup's white
/// paper color. CSS custom-property references are expanded against the
/// article's inherited variable environment before reaching this parser.
fn parse_color(value: &str) -> Option<u8> {
    let value = value.trim();
    if value.len() > 64 {
        return None;
    }
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    let (red, green, blue, alpha) = if let Some(hex) = value.strip_prefix('#') {
        let (red, green, blue, alpha) = cssparser::color::parse_hash_color(hex.as_bytes()).ok()?;
        (red, green, blue, f64::from(alpha))
    } else if value == "transparent" {
        (0, 0, 0, 0.0)
    } else if let Some(rgb) = color_function(&value, &["rgb", "rgba"]) {
        let (channels, alpha) = color_function_parts(rgb)?;
        if channels.len() != 3 {
            return None;
        }
        (
            parse_color_component(channels[0])?,
            parse_color_component(channels[1])?,
            parse_color_component(channels[2])?,
            alpha,
        )
    } else if let Some(hsl) = color_function(&value, &["hsl", "hsla"]) {
        let (channels, alpha) = color_function_parts(hsl)?;
        if channels.len() != 3 {
            return None;
        }
        let (red, green, blue) = parse_hsl_color(channels[0], channels[1], channels[2])?;
        (red, green, blue, alpha)
    } else {
        let (red, green, blue) = cssparser::color::parse_named_color(&value).ok()?;
        (red, green, blue, 1.0)
    };
    let red = composite_color(red, alpha);
    let green = composite_color(green, alpha);
    let blue = composite_color(blue, alpha);
    Some(
        ((299 * u32::from(red) + 587 * u32::from(green) + 114 * u32::from(blue) + 500) / 1000)
            as u8,
    )
}

fn color_function<'a>(value: &'a str, names: &[&str]) -> Option<&'a str> {
    let open = value.find('(')?;
    let name = value[..open].trim();
    if !names
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
    {
        return None;
    }
    value.get(open + 1..)?.strip_suffix(')')
}

fn color_function_parts(value: &str) -> Option<(Vec<&str>, f64)> {
    if value.contains(',') {
        let parts = value.split(',').map(str::trim).collect::<Vec<_>>();
        if !(3..=4).contains(&parts.len()) {
            return None;
        }
        let alpha = parts
            .get(3)
            .map_or(Some(1.0), |value| parse_alpha_component(value))?;
        return Some((parts[..3].to_vec(), alpha));
    }
    let (channels, alpha) = if let Some((channels, alpha)) = value.split_once('/') {
        (
            channels.split_ascii_whitespace().collect::<Vec<_>>(),
            parse_alpha_component(alpha.trim())?,
        )
    } else {
        (value.split_ascii_whitespace().collect::<Vec<_>>(), 1.0)
    };
    (channels.len() == 3).then_some((channels, alpha))
}

fn parse_alpha_component(value: &str) -> Option<f64> {
    let alpha = if let Some(percent) = value.strip_suffix('%') {
        percent.trim().parse::<f64>().ok()? / 100.0
    } else {
        value.parse::<f64>().ok()?
    };
    (alpha.is_finite() && (0.0..=1.0).contains(&alpha)).then_some(alpha)
}

fn composite_color(channel: u8, alpha: f64) -> u8 {
    (f64::from(channel) * alpha + 255.0 * (1.0 - alpha))
        .round()
        .clamp(0.0, 255.0) as u8
}

fn parse_hsl_color(hue: &str, saturation: &str, lightness: &str) -> Option<(u8, u8, u8)> {
    let hue = parse_css_hue(hue)?;
    let saturation = saturation.strip_suffix('%')?.trim().parse::<f64>().ok()? / 100.0;
    let lightness = lightness.strip_suffix('%')?.trim().parse::<f64>().ok()? / 100.0;
    if !saturation.is_finite()
        || !lightness.is_finite()
        || !(0.0..=1.0).contains(&saturation)
        || !(0.0..=1.0).contains(&lightness)
    {
        return None;
    }
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = (hue / 60.0).rem_euclid(6.0);
    let secondary = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (red, green, blue) = match sector.floor() as u8 {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    let offset = lightness - chroma / 2.0;
    let channel = |value: f64| ((value + offset) * 255.0).round().clamp(0.0, 255.0) as u8;
    Some((channel(red), channel(green), channel(blue)))
}

fn parse_css_hue(value: &str) -> Option<f64> {
    let value = value.trim();
    let degrees = if let Some(value) = value.strip_suffix("deg") {
        value.trim().parse::<f64>().ok()?
    } else if let Some(value) = value.strip_suffix("grad") {
        value.trim().parse::<f64>().ok()? * 0.9
    } else if let Some(value) = value.strip_suffix("turn") {
        value.trim().parse::<f64>().ok()? * 360.0
    } else if let Some(value) = value.strip_suffix("rad") {
        value.trim().parse::<f64>().ok()?.to_degrees()
    } else {
        value.parse::<f64>().ok()?
    };
    degrees.is_finite().then_some(degrees.rem_euclid(360.0))
}

fn parse_color_component(value: &str) -> Option<u8> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        let percent = percent.trim().parse::<f64>().ok()?;
        if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
            return None;
        }
        Some((percent * 2.55).round() as u8)
    } else {
        let channel = value.parse::<f64>().ok()?;
        (channel.is_finite() && (0.0..=255.0).contains(&channel)).then_some(channel.round() as u8)
    }
}

fn parse_text_decoration(value: &str) -> Option<TextDecoration> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    if value == "none" {
        return Some(TextDecoration::default());
    }
    let mut decoration = TextDecoration::default();
    for token in value.split_ascii_whitespace() {
        match token {
            "underline" => decoration.underline = true,
            "overline" => decoration.overline = true,
            "line-through" => decoration.line_through = true,
            _ => return None,
        }
    }
    (decoration != TextDecoration::default()).then_some(decoration)
}

/// The dictionary renderer has regular and bold faces. Map the CSS weight range
/// onto those two available weights while preserving normal/bold cascade rules.
fn parse_font_weight(value: &str) -> Option<bool> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    match value.as_str() {
        "normal" | "lighter" => Some(false),
        "bold" | "bolder" => Some(true),
        _ => {
            let weight = value.parse::<u16>().ok()?;
            (100..=900).contains(&weight).then_some(weight >= 600)
        }
    }
}

/// Map CSS italic and oblique to the renderer's matching italic face.
fn parse_font_style(value: &str) -> Option<bool> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    match value.split_ascii_whitespace().next()? {
        "normal" => Some(false),
        "italic" | "oblique" => Some(true),
        _ => None,
    }
}

fn parse_text_indent(value: &str) -> Option<TextIndent> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    let (number, unit, limit) = if let Some(number) = value.strip_suffix("px") {
        (number.trim(), "px", 10_000.)
    } else if let Some(number) = value.strip_suffix("em") {
        (number.trim(), "em", 100.)
    } else if let Some(number) = value.strip_suffix('%') {
        (number.trim(), "%", 1_000.)
    } else if value == "0" {
        return Some(TextIndent::Pixels(0));
    } else {
        return None;
    };
    let amount = number.parse::<f32>().ok()?;
    if !amount.is_finite() || amount.abs() > limit {
        return None;
    }
    let hundredths = (amount * 100.).round() as i32;
    Some(if unit == "px" {
        TextIndent::Pixels(hundredths)
    } else if unit == "em" {
        TextIndent::Em(hundredths)
    } else {
        TextIndent::Percent(hundredths)
    })
}

fn parse_block_spacing(value: &str) -> Option<BlockSpacing> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    if value == "0" {
        return Some(BlockSpacing::Pixels(0));
    }
    let (number, unit, limit) = if let Some(number) = value.strip_suffix("px") {
        (number.trim(), "px", 10_000.)
    } else if let Some(number) = value.strip_suffix("em") {
        (number.trim(), "em", 100.)
    } else if let Some(number) = value.strip_suffix('%') {
        (number.trim(), "%", 1_000.)
    } else {
        return None;
    };
    let amount = number.parse::<f32>().ok()?;
    if !amount.is_finite() || !(-limit..=limit).contains(&amount) {
        return None;
    }
    let hundredths = (amount * 100.).round() as i32;
    Some(match unit {
        "px" => BlockSpacing::Pixels(hundredths),
        "em" => BlockSpacing::Em(hundredths),
        _ => BlockSpacing::Percent(hundredths),
    })
}

fn parse_block_margins(value: &str) -> Option<[BlockSpacing; 4]> {
    let value = value.split('!').next()?.trim();
    let values = value
        .split_ascii_whitespace()
        .map(parse_block_spacing)
        .collect::<Option<Vec<_>>>()?;
    if values.is_empty() || values.len() > 4 {
        return None;
    }
    let top = values[0];
    let right = *values.get(1).unwrap_or(&top);
    let bottom = *values.get(2).unwrap_or(&top);
    let left = *values.get(3).unwrap_or(&right);
    Some([top, right, bottom, left])
}

fn parse_block_padding(value: &str) -> Option<BlockSpacing> {
    let spacing = parse_block_spacing(value)?;
    match spacing {
        BlockSpacing::Pixels(value) | BlockSpacing::Em(value) | BlockSpacing::Percent(value)
            if value >= 0 =>
        {
            Some(spacing)
        }
        _ => None,
    }
}

fn parse_block_paddings(value: &str) -> Option<[BlockSpacing; 4]> {
    let value = value.split('!').next()?.trim();
    let values = value
        .split_ascii_whitespace()
        .map(parse_block_padding)
        .collect::<Option<Vec<_>>>()?;
    if values.is_empty() || values.len() > 4 {
        return None;
    }
    let top = values[0];
    let right = *values.get(1).unwrap_or(&top);
    let bottom = *values.get(2).unwrap_or(&top);
    let left = *values.get(3).unwrap_or(&right);
    Some([top, right, bottom, left])
}

/// Parse the bounded CSS border shorthand used by dictionary blocks. The
/// components remain separate so CSS longhands and shorthands cascade in
/// declaration order before the final border is computed.
fn parse_css_border_shorthand(
    value: &str,
) -> Option<(BlockSpacing, Option<BorderStyle>, Option<u8>)> {
    let value = value.split('!').next()?.trim();
    let tokens = css_value_tokens(value)?;
    if tokens.is_empty() {
        return None;
    }
    let mut width: Option<BlockSpacing> = None;
    let mut style: Option<Option<BorderStyle>> = None;
    let mut gray: Option<Option<u8>> = None;
    for token in tokens {
        let lower = token.to_ascii_lowercase();
        if let Some(parsed_style) = parse_border_style_token(&lower) {
            if style.replace(parsed_style).is_some() {
                return None;
            }
            continue;
        }
        if let Some(parsed_width) = parse_border_width_token(&lower) {
            if width.replace(parsed_width).is_some() {
                return None;
            }
            continue;
        }
        if lower == "currentcolor" {
            if gray.is_some() {
                return None;
            }
            gray = Some(None);
            continue;
        }
        if let Some(parsed) = parse_color(token) {
            if gray.replace(Some(parsed)).is_some() {
                return None;
            }
            continue;
        }
        return None;
    }
    Some((
        width.unwrap_or(BlockSpacing::Pixels(300)),
        style.flatten(),
        gray.flatten(),
    ))
}

fn parse_border_width_token(value: &str) -> Option<BlockSpacing> {
    let lower = value.to_ascii_lowercase();
    let value = match lower.as_str() {
        "thin" => return Some(BlockSpacing::Pixels(100)),
        "medium" => return Some(BlockSpacing::Pixels(300)),
        "thick" => return Some(BlockSpacing::Pixels(500)),
        _ => value,
    };
    let parsed = parse_block_spacing(value)?;
    (!matches!(parsed, BlockSpacing::Percent(_)) && parsed_nonnegative(parsed)).then_some(parsed)
}

fn parse_border_width(value: &str) -> Option<BlockSpacing> {
    let tokens = css_value_tokens(value.split('!').next()?.trim())?;
    (tokens.len() == 1)
        .then(|| parse_border_width_token(tokens[0]))
        .flatten()
}

fn parse_border_widths(value: &str) -> Option<[BlockSpacing; 4]> {
    let tokens = css_value_tokens(value.split('!').next()?.trim())?;
    let values = tokens
        .iter()
        .map(|token| parse_border_width_token(token))
        .collect::<Option<Vec<_>>>()?;
    expand_css_four(&values)
}

fn parse_border_style_token(value: &str) -> Option<Option<BorderStyle>> {
    match value.to_ascii_lowercase().as_str() {
        "none" | "hidden" => Some(None),
        "solid" => Some(Some(BorderStyle::Solid)),
        "dotted" => Some(Some(BorderStyle::Dotted)),
        "dashed" => Some(Some(BorderStyle::Dashed)),
        "double" => Some(Some(BorderStyle::Double)),
        "groove" => Some(Some(BorderStyle::Groove)),
        "ridge" => Some(Some(BorderStyle::Ridge)),
        "inset" => Some(Some(BorderStyle::Inset)),
        "outset" => Some(Some(BorderStyle::Outset)),
        _ => None,
    }
}

fn parse_border_styles(value: &str) -> Option<[Option<BorderStyle>; 4]> {
    let tokens = css_value_tokens(value.split('!').next()?.trim())?;
    let values = tokens
        .iter()
        .map(|token| parse_border_style_token(token))
        .collect::<Option<Vec<_>>>()?;
    expand_css_four(&values)
}

fn parse_border_color_token(value: &str) -> Option<Option<u8>> {
    if value.eq_ignore_ascii_case("currentcolor") {
        Some(None)
    } else {
        parse_color(value).map(Some)
    }
}

fn parse_border_colors(value: &str) -> Option<[Option<u8>; 4]> {
    let tokens = css_value_tokens(value.split('!').next()?.trim())?;
    let values = tokens
        .iter()
        .map(|token| parse_border_color_token(token))
        .collect::<Option<Vec<_>>>()?;
    expand_css_four(&values)
}

fn expand_css_four<T: Copy>(values: &[T]) -> Option<[T; 4]> {
    if values.is_empty() || values.len() > 4 {
        return None;
    }
    let top = values[0];
    let right = *values.get(1).unwrap_or(&top);
    let bottom = *values.get(2).unwrap_or(&top);
    let left = *values.get(3).unwrap_or(&right);
    Some([top, right, bottom, left])
}

fn apply_border_declaration(
    borders: &mut [BorderComponents; 4],
    property: &str,
    value: &str,
    important: bool,
) -> bool {
    let property = property.to_ascii_lowercase();
    let (side, kind) = if property == "border" {
        (None, "shorthand")
    } else if let Some(side) = border_side_property(&property, "") {
        (Some(side), "shorthand")
    } else if property == "border-width" {
        (None, "width")
    } else if property == "border-style" {
        (None, "style")
    } else if property == "border-color" {
        (None, "color")
    } else if let Some(side) = border_side_property(&property, "-width") {
        (Some(side), "width")
    } else if let Some(side) = border_side_property(&property, "-style") {
        (Some(side), "style")
    } else if let Some(side) = border_side_property(&property, "-color") {
        (Some(side), "color")
    } else {
        return false;
    };

    let mut apply = |side: usize,
                     width: Option<BlockSpacing>,
                     style: Option<Option<BorderStyle>>,
                     color: Option<Option<u8>>| {
        if let Some(width) = width {
            cascade_value(&mut borders[side].width, width, important);
        }
        if let Some(style) = style {
            cascade_value(&mut borders[side].style, style, important);
        }
        if let Some(color) = color {
            cascade_value(&mut borders[side].color, color, important);
        }
    };
    match kind {
        "shorthand" => {
            if let Some((width, style, color)) = parse_css_border_shorthand(value) {
                let sides = side.map_or([0, 1, 2, 3], |side| [side; 4]);
                for side in sides.into_iter().take(if side.is_some() { 1 } else { 4 }) {
                    apply(side, Some(width), Some(style), Some(color));
                }
            }
        }
        "width" => {
            let parsed = if side.is_some() {
                parse_border_width(value).map(|value| [value; 4])
            } else {
                parse_border_widths(value)
            };
            if let Some(values) = parsed {
                let sides = side.map_or([0, 1, 2, 3], |side| [side; 4]);
                for (index, target) in
                    sides
                        .into_iter()
                        .enumerate()
                        .take(if side.is_some() { 1 } else { 4 })
                {
                    apply(target, Some(values[index]), None, None);
                }
            }
        }
        "style" => {
            let parsed = if side.is_some() {
                css_value_tokens(value.split('!').next().unwrap_or_default().trim())
                    .filter(|tokens| tokens.len() == 1)
                    .and_then(|tokens| parse_border_style_token(tokens[0]))
                    .map(|value| [value; 4])
            } else {
                parse_border_styles(value)
            };
            if let Some(values) = parsed {
                let sides = side.map_or([0, 1, 2, 3], |side| [side; 4]);
                for (index, target) in
                    sides
                        .into_iter()
                        .enumerate()
                        .take(if side.is_some() { 1 } else { 4 })
                {
                    apply(target, None, Some(values[index]), None);
                }
            }
        }
        "color" => {
            let parsed = if side.is_some() {
                css_value_tokens(value.split('!').next().unwrap_or_default().trim())
                    .filter(|tokens| tokens.len() == 1)
                    .and_then(|tokens| parse_border_color_token(tokens[0]))
                    .map(|value| [value; 4])
            } else {
                parse_border_colors(value)
            };
            if let Some(values) = parsed {
                let sides = side.map_or([0, 1, 2, 3], |side| [side; 4]);
                for (index, target) in
                    sides
                        .into_iter()
                        .enumerate()
                        .take(if side.is_some() { 1 } else { 4 })
                {
                    apply(target, None, None, Some(values[index]));
                }
            }
        }
        _ => unreachable!(),
    }
    true
}

fn border_side_property(property: &str, suffix: &str) -> Option<usize> {
    let name = property.strip_prefix("border-")?.strip_suffix(suffix)?;
    let side = if name == "top" {
        0
    } else if name == "right" {
        1
    } else if name == "bottom" {
        2
    } else if name == "left" {
        3
    } else {
        return None;
    };
    Some(side)
}

fn css_value_tokens(value: &str) -> Option<Vec<&str>> {
    let mut tokens = Vec::new();
    let mut start = None;
    let mut depth = 0_u8;
    for (index, ch) in value.char_indices() {
        if ch.is_ascii_whitespace() && depth == 0 {
            if let Some(start) = start.take() {
                tokens.push(&value[start..index]);
            }
            continue;
        }
        start.get_or_insert(index);
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    if let Some(start) = start {
        tokens.push(&value[start..]);
    }
    Some(tokens)
}

fn parsed_nonnegative(value: BlockSpacing) -> bool {
    match value {
        BlockSpacing::Pixels(value) | BlockSpacing::Em(value) | BlockSpacing::Percent(value) => {
            value >= 0
        }
    }
}

fn parsed_zero(value: BlockSpacing) -> bool {
    match value {
        BlockSpacing::Pixels(value) | BlockSpacing::Em(value) | BlockSpacing::Percent(value) => {
            value == 0
        }
    }
}

fn parse_font_size(value: &str) -> Option<FontSize> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    let keyword = match value.as_str() {
        "xx-small" => Some((5_000, false)),
        "x-small" => Some((6_000, false)),
        "small" => Some((7_500, false)),
        "medium" => Some((10_000, false)),
        "large" => Some((12_500, false)),
        "x-large" => Some((15_000, false)),
        "xx-large" => Some((20_000, false)),
        "smaller" => Some((8_300, true)),
        "larger" => Some((12_000, true)),
        _ => None,
    };
    if let Some((scale, relative)) = keyword {
        return Some(FontSize { scale, relative });
    }
    if value == "0" {
        return None;
    }

    let (number, unit, relative) = if let Some(number) = value.strip_suffix("rem") {
        (number.trim(), "rem", false)
    } else if let Some(number) = value.strip_suffix("em") {
        (number.trim(), "em", true)
    } else if let Some(number) = value.strip_suffix('%') {
        (number.trim(), "%", true)
    } else if let Some(number) = value.strip_suffix("px") {
        (number.trim(), "px", false)
    } else {
        return None;
    };
    let amount = number.parse::<f32>().ok()?;
    let maximum = match unit {
        // Relative sizes remain useful above 144%/1.44em; cap them at the
        // point where even the smallest supported parent reaches the article
        // font-size ceiling.
        "%" => 600.0,
        "em" => 6.0,
        // Absolute sizes stop at the article ceiling itself.
        "rem" => 3.0,
        "px" => 48.0,
        _ => return None,
    };
    if !amount.is_finite() || amount <= 0.0 || amount > maximum {
        return None;
    }
    let scale = match unit {
        "em" => amount * 10_000.0,
        "%" => amount * 100.0,
        // rem is relative to the dictionary root's default size. CSS's
        // initial `medium` size is 16 px, so map 16 px to Reader's default.
        "rem" => amount * 10_000.0,
        "px" => amount / 16.0 * 10_000.0,
        _ => return None,
    }
    .round()
    .clamp(1_000.0, 60_000.0) as u16;
    Some(FontSize { scale, relative })
}

fn parse_line_height(value: &str) -> Option<CssLineHeight> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    if value == "normal" {
        return Some(CssLineHeight::Normal);
    }
    let (number, unit) = if let Some(number) = value.strip_suffix("rem") {
        (number.trim(), "rem")
    } else if let Some(number) = value.strip_suffix("px") {
        (number.trim(), "px")
    } else if let Some(number) = value.strip_suffix("em") {
        (number.trim(), "em")
    } else if let Some(number) = value.strip_suffix('%') {
        (number.trim(), "%")
    } else {
        (value.as_str(), "number")
    };
    let amount = number.parse::<f32>().ok()?;
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    let scale = match unit {
        // `rem` and `px` use CSS's initial 16 px medium size as Reader's
        // default dictionary font reference.
        "rem" if amount <= 12.0 => (amount * 10_000.0).round() as u32,
        "px" if (amount / 16.0) <= 12.0 => (amount / 16.0 * 10_000.0).round() as u32,
        "em" if amount <= 4.0 => (amount * 10_000.0).round() as u32,
        "%" if amount <= 400.0 => (amount * 100.0).round() as u32,
        "number" if (0.5..=4.0).contains(&amount) => (amount * 10_000.0).round() as u32,
        _ => return None,
    };
    if scale < 5_000 {
        return None;
    }
    Some(match unit {
        "rem" => CssLineHeight::Rem(scale),
        "px" => CssLineHeight::Pixels(scale),
        "em" => CssLineHeight::Em(scale),
        "%" => CssLineHeight::Percent(scale),
        _ => CssLineHeight::Factor(scale),
    })
}

fn resolve_line_height(font_scale: u16, value: CssLineHeight) -> LineHeight {
    match value {
        CssLineHeight::Normal => LineHeight::Normal,
        CssLineHeight::Factor(scale) => LineHeight::Factor(scale),
        CssLineHeight::Em(scale) | CssLineHeight::Percent(scale) => {
            LineHeight::Length((scale * u32::from(font_scale) / 10_000).clamp(5_000, 120_000))
        }
        CssLineHeight::Rem(scale) | CssLineHeight::Pixels(scale) => {
            LineHeight::Length(scale.clamp(5_000, 120_000))
        }
    }
}

fn apply_font_size(parent_scale: u16, font_size: FontSize) -> u16 {
    let scale = if font_size.relative {
        u32::from(parent_scale) * u32::from(font_size.scale) / 10_000
    } else {
        u32::from(font_size.scale)
    };
    scale.clamp(5_000, 30_000) as u16
}

fn parse_css_dimension(value: &str) -> Option<ImageDimension> {
    let value = value.split('!').next()?.trim().to_ascii_lowercase();
    if value == "auto" {
        return Some(ImageDimension::Auto);
    }
    if let Some(percent) = value.strip_suffix('%') {
        return percent
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|percent| *percent <= 1000)
            .map(ImageDimension::Percent);
    }
    let Some(pixels) = value.strip_suffix("px") else {
        return (value == "0").then_some(ImageDimension::Pixels(0));
    };
    let pixels = pixels.trim();
    pixels
        .parse::<u16>()
        .ok()
        .filter(|pixels| *pixels <= 10_000)
        .map(ImageDimension::Pixels)
}

fn parse_attribute_dimension(value: &str) -> Option<ImageDimension> {
    value
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|pixels| *pixels <= 10_000)
        .map(ImageDimension::Pixels)
        .or_else(|| parse_css_dimension(value))
}

fn cascade_value<T>(slot: &mut Option<CssValue<T>>, value: T, important: bool) {
    if slot
        .as_ref()
        .is_none_or(|existing| !existing.important || important)
    {
        *slot = Some(CssValue { value, important });
    }
}

fn resolve_image_dimension(
    attribute: Option<ImageDimension>,
    stylesheet: Option<CssValue<ImageDimension>>,
    inline: Option<CssValue<ImageDimension>>,
) -> Option<ImageDimension> {
    match (stylesheet, inline) {
        (Some(sheet), Some(inline)) if sheet.important && !inline.important => Some(sheet.value),
        (_, Some(inline)) => Some(inline.value),
        (Some(sheet), None) => Some(sheet.value),
        (None, None) => attribute,
    }
}

fn inline_image_dimensions(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> (
    Option<CssValue<ImageDimension>>,
    Option<CssValue<ImageDimension>>,
) {
    let width = inline_variable_css_value(tag, variables, "width", parse_css_dimension);
    let height = inline_variable_css_value(tag, variables, "height", parse_css_dimension);
    (width, height)
}

fn image_size(
    tag: &Tag,
    css: &CssRules,
    ancestors: &[Frame],
    variables: &BTreeMap<String, String>,
) -> ImageSize {
    let selector = SelectorElement::from_tag(tag);
    let (stylesheet_width, stylesheet_height) =
        css.element_image_dimensions(&selector, ancestors, variables);
    let (inline_width, inline_height) = inline_image_dimensions(tag, variables);
    let attribute = |name: &str| {
        tag.attrs
            .iter()
            .find(|attr| &*attr.name.local == name)
            .and_then(|attr| parse_attribute_dimension(&attr.value))
    };
    ImageSize {
        width: resolve_image_dimension(attribute("width"), stylesheet_width, inline_width),
        height: resolve_image_dimension(attribute("height"), stylesheet_height, inline_height),
    }
}

fn inline_display_none(tag: &Tag, variables: &BTreeMap<String, String>) -> Option<CssValue<bool>> {
    inline_variable_css_value(tag, variables, "display", parse_display_none)
}

fn element_is_display_none(
    tag: &Tag,
    css: &CssRules,
    ancestors: &[Frame],
    variables: &BTreeMap<String, String>,
) -> bool {
    let selector = SelectorElement::from_tag(tag);
    let mut display_none = css.element_display_none(&selector, ancestors, variables);
    if let Some(inline) = inline_display_none(tag, variables)
        && display_none.is_none_or(|stylesheet| !stylesheet.important || inline.important)
    {
        display_none = Some(inline);
    }
    display_none.map_or_else(
        || tag.attrs.iter().any(|attr| &*attr.name.local == "hidden"),
        |value| value.value,
    )
}

fn inline_alignment(tag: &Tag, variables: &BTreeMap<String, String>) -> Option<(Alignment, bool)> {
    inline_variable_css_value(tag, variables, "text-align", parse_alignment)
        .map(|value| (value.value, value.important))
}

fn inline_text_align_last(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<TextAlignLast>> {
    inline_variable_css_value_for_properties(
        tag,
        variables,
        &["text-align-last", "-epub-text-align-last"],
        parse_text_align_last_property,
    )
}

fn inline_variable_css_value<T>(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
    property_name: &str,
    parse_value: fn(&str) -> Option<T>,
) -> Option<CssValue<T>> {
    let style = tag.attrs.iter().find(|attr| &*attr.name.local == "style")?;
    let mut result = None;
    for declaration in style.value.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        if property.trim().eq_ignore_ascii_case(property_name)
            && let Some(value) =
                resolve_css_variables(value.split('!').next().unwrap_or(value).trim(), variables)
                    .and_then(|value| parse_value(&value))
        {
            cascade_value(&mut result, value, value_has_important(declaration));
        }
    }
    result
}

fn inline_variable_css_value_for_properties<T>(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
    properties: &[&str],
    parse_value: fn(&str, &str) -> Option<T>,
) -> Option<CssValue<T>> {
    let style = tag.attrs.iter().find(|attr| &*attr.name.local == "style")?;
    let mut result = None;
    for declaration in style.value.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        let property = property.trim();
        if !properties
            .iter()
            .any(|candidate| property.eq_ignore_ascii_case(candidate))
        {
            continue;
        }
        let Some(value) =
            resolve_css_variables(value.split('!').next().unwrap_or(value).trim(), variables)
                .and_then(|value| parse_value(property, &value))
        else {
            continue;
        };
        cascade_value(&mut result, value, value_has_important(declaration));
    }
    result
}

fn inline_vertical_align(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<VerticalAlign>> {
    inline_variable_css_value(tag, variables, "vertical-align", parse_vertical_align)
}

fn inline_list_style_type(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<ListMarkerStyle>> {
    inline_variable_css_value_for_properties(
        tag,
        variables,
        &["list-style", "list-style-type"],
        parse_list_type_property,
    )
}

fn inline_list_style_position(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<ListMarkerPosition>> {
    inline_variable_css_value_for_properties(
        tag,
        variables,
        &["list-style", "list-style-position"],
        parse_list_position_property,
    )
}

fn inline_list_style_image(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<Option<String>>> {
    inline_variable_css_value_for_properties(
        tag,
        variables,
        &["list-style", "list-style-image"],
        parse_list_image_property,
    )
}

fn inline_preserve_whitespace(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<bool>> {
    inline_variable_css_value(tag, variables, "white-space", parse_white_space)
}

fn inline_direction(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<BaseDirection>> {
    inline_variable_css_value(tag, variables, "direction", parse_direction)
}

fn inline_color(tag: &Tag, variables: &BTreeMap<String, String>) -> Option<CssValue<u8>> {
    let style = tag.attrs.iter().find(|attr| &*attr.name.local == "style")?;
    let mut color = None;
    for declaration in style.value.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        if property.trim().eq_ignore_ascii_case("color")
            && let Some(value) =
                resolve_css_variables(value.split('!').next().unwrap_or(value).trim(), variables)
                    .and_then(|value| parse_color(&value))
        {
            cascade_value(&mut color, value, value_has_important(declaration));
        }
    }
    color
}

fn inline_background_color(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<u8>> {
    let style = tag.attrs.iter().find(|attr| &*attr.name.local == "style")?;
    let mut background = None;
    for declaration in style.value.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        if (property.trim().eq_ignore_ascii_case("background-color")
            || property.trim().eq_ignore_ascii_case("background"))
            && let Some(value) =
                resolve_css_variables(value.split('!').next().unwrap_or(value).trim(), variables)
                    .and_then(|value| parse_background_color(&value))
        {
            cascade_value(&mut background, value, value_has_important(declaration));
        }
    }
    background
}

fn parse_background_color(value: &str) -> Option<u8> {
    if let Some(color) = parse_color(value) {
        return Some(color);
    }
    let value = value.split('!').next()?.trim();
    let mut colors = Vec::new();
    let mut start = None;
    let mut depth = 0_u8;
    for (index, ch) in value.char_indices() {
        if ch.is_ascii_whitespace() && depth == 0 {
            if let Some(start) = start.take() {
                colors.push(&value[start..index]);
            }
            continue;
        }
        start.get_or_insert(index);
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    if let Some(start) = start {
        colors.push(&value[start..]);
    }
    colors.into_iter().find_map(parse_color)
}

fn inline_font_weight(tag: &Tag, variables: &BTreeMap<String, String>) -> Option<CssValue<bool>> {
    inline_variable_css_value(tag, variables, "font-weight", parse_font_weight)
}

fn inline_font_style(tag: &Tag, variables: &BTreeMap<String, String>) -> Option<CssValue<bool>> {
    inline_variable_css_value(tag, variables, "font-style", parse_font_style)
}

fn inline_text_decoration(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<TextDecoration>> {
    inline_variable_css_value_for_properties(
        tag,
        variables,
        &["text-decoration", "text-decoration-line"],
        parse_text_decoration_property,
    )
}

fn inline_text_transform(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<TextTransform>> {
    inline_variable_css_value(tag, variables, "text-transform", parse_text_transform)
}

fn inline_text_indent(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<TextIndent>> {
    inline_variable_css_value(tag, variables, "text-indent", parse_text_indent)
}

fn inline_block_margins(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> [Option<CssValue<BlockSpacing>>; 4] {
    let Some(style) = tag.attrs.iter().find(|attr| &*attr.name.local == "style") else {
        return [None; 4];
    };
    let mut margins = [None; 4];
    for declaration in style.value.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        if let Some(value) =
            resolve_css_variables(value.split('!').next().unwrap_or(value).trim(), variables)
            && let Some(edges) = parse_block_spacing_declaration(property.trim(), &value)
        {
            for (slot, value) in margins.iter_mut().zip(edges) {
                if let Some(value) = value {
                    cascade_value(slot, value, value_has_important(declaration));
                }
            }
        }
    }
    margins
}

fn inline_block_padding(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> [Option<CssValue<BlockSpacing>>; 4] {
    let Some(style) = tag.attrs.iter().find(|attr| &*attr.name.local == "style") else {
        return [None; 4];
    };
    let mut padding = [None; 4];
    for declaration in style.value.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        if let Some(value) =
            resolve_css_variables(value.split('!').next().unwrap_or(value).trim(), variables)
            && let Some(edges) = parse_block_spacing_declaration(property.trim(), &value)
        {
            for (slot, value) in padding.iter_mut().zip(edges) {
                if let Some(value) = value {
                    cascade_value(slot, value, value_has_important(declaration));
                }
            }
        }
    }
    padding
}

fn inline_block_borders(tag: &Tag, variables: &BTreeMap<String, String>) -> [BorderComponents; 4] {
    let Some(style) = tag.attrs.iter().find(|attr| &*attr.name.local == "style") else {
        return [BorderComponents::default(); 4];
    };
    let mut borders = [BorderComponents::default(); 4];
    for declaration in style.value.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        let important = value_has_important(declaration);
        let value = value.split('!').next().unwrap_or(value).trim();
        let Some(value) = resolve_css_variables(value, variables) else {
            continue;
        };
        apply_border_declaration(&mut borders, property.trim(), &value, important);
    }
    borders
}

fn inline_font_size(tag: &Tag, variables: &BTreeMap<String, String>) -> Option<CssValue<FontSize>> {
    inline_variable_css_value(tag, variables, "font-size", parse_font_size)
}

fn inline_line_height(
    tag: &Tag,
    variables: &BTreeMap<String, String>,
) -> Option<CssValue<CssLineHeight>> {
    inline_variable_css_value(tag, variables, "line-height", parse_line_height)
}

fn value_has_important(value: &str) -> bool {
    value.to_ascii_lowercase().contains("!important")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Link {
    pub(crate) range: Range<usize>,
    pub(crate) target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Image {
    pub(crate) offset: usize,
    pub(crate) resource: String,
    pub(crate) bitmap: Option<image::GrayImage>,
    pub(crate) width: Option<ImageDimension>,
    pub(crate) height: Option<ImageDimension>,
    pub(crate) background: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MarkerImage {
    pub(crate) resource: String,
    pub(crate) bitmap: Option<image::GrayImage>,
}

impl Article {
    pub(super) fn is_empty(&self) -> bool {
        self.paragraphs.is_empty()
            && self.links.is_empty()
            && self.images.is_empty()
            && self.marker_images.is_empty()
            && self.text_decorations.is_empty()
            && self.text_backgrounds.is_empty()
            && self.text_colors.is_empty()
            && self.text_weights.is_empty()
            && self.text_italics.is_empty()
            && self.text_font_scales.is_empty()
            && self.text_baseline_shifts.is_empty()
            && self.block_paddings.is_empty()
            && self.block_borders.is_empty()
            && self.inline_borders.is_empty()
    }

    pub(super) fn append(&mut self, other: Self, offset: usize) {
        let marker_image_offset = self.marker_images.len();
        let marker_image_limit = MAX_MARKER_IMAGES.saturating_sub(marker_image_offset);
        let limit = MAX_PARAGRAPHS.saturating_sub(self.paragraphs.len());
        let block_scope_offset = self
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.block_scope)
            .max()
            .unwrap_or_default();
        self.paragraphs.extend(
            other
                .paragraphs
                .into_iter()
                .take(limit)
                .map(|mut paragraph| {
                    paragraph.range.start += offset;
                    paragraph.range.end += offset;
                    paragraph.marker_image = paragraph.marker_image.and_then(|index| {
                        (index < marker_image_limit)
                            .then_some(marker_image_offset.saturating_add(index))
                    });
                    if paragraph.block_scope != 0 {
                        paragraph.block_scope =
                            paragraph.block_scope.saturating_add(block_scope_offset);
                    }
                    paragraph
                }),
        );
        let limit = MAX_LINKS.saturating_sub(self.links.len());
        self.links
            .extend(other.links.into_iter().take(limit).map(|mut link| {
                link.range.start += offset;
                link.range.end += offset;
                link
            }));
        let limit = MAX_IMAGES.saturating_sub(self.images.len());
        self.images
            .extend(other.images.into_iter().take(limit).map(|mut image| {
                image.offset += offset;
                image
            }));
        let limit = MAX_BLOCK_PADDING_SCOPES.saturating_sub(self.block_paddings.len());
        self.block_paddings
            .extend(
                other
                    .block_paddings
                    .into_iter()
                    .take(limit)
                    .map(|mut padding| {
                        padding.range.start += offset;
                        padding.range.end += offset;
                        padding
                    }),
            );
        let limit = MAX_BLOCK_PADDING_SCOPES.saturating_sub(self.block_borders.len());
        self.block_borders.extend(
            other
                .block_borders
                .into_iter()
                .take(limit)
                .map(|mut border| {
                    border.range.start += offset;
                    border.range.end += offset;
                    border
                }),
        );
        let limit = MAX_BLOCK_PADDING_SCOPES.saturating_sub(self.inline_borders.len());
        self.inline_borders
            .extend(
                other
                    .inline_borders
                    .into_iter()
                    .take(limit)
                    .map(|mut border| {
                        border.range.start += offset;
                        border.range.end += offset;
                        border
                    }),
            );
        self.marker_images
            .extend(other.marker_images.into_iter().take(marker_image_limit));
        let limit = MAX_TEXT_DECORATIONS.saturating_sub(self.text_decorations.len());
        self.text_decorations
            .extend(
                other
                    .text_decorations
                    .into_iter()
                    .take(limit)
                    .map(|mut span| {
                        span.range.start += offset;
                        span.range.end += offset;
                        span
                    }),
            );
        let limit = MAX_TEXT_DECORATIONS.saturating_sub(self.text_backgrounds.len());
        self.text_backgrounds
            .extend(
                other
                    .text_backgrounds
                    .into_iter()
                    .take(limit)
                    .map(|mut span| {
                        span.range.start += offset;
                        span.range.end += offset;
                        span
                    }),
            );
        let limit = MAX_TEXT_DECORATIONS.saturating_sub(self.text_colors.len());
        self.text_colors
            .extend(other.text_colors.into_iter().take(limit).map(|mut span| {
                span.range.start += offset;
                span.range.end += offset;
                span
            }));
        let limit = MAX_TEXT_DECORATIONS.saturating_sub(self.text_weights.len());
        self.text_weights
            .extend(other.text_weights.into_iter().take(limit).map(|mut span| {
                span.range.start += offset;
                span.range.end += offset;
                span
            }));
        let limit = MAX_TEXT_DECORATIONS.saturating_sub(self.text_italics.len());
        self.text_italics
            .extend(other.text_italics.into_iter().take(limit).map(|mut span| {
                span.range.start += offset;
                span.range.end += offset;
                span
            }));
        let limit = MAX_TEXT_DECORATIONS.saturating_sub(self.text_font_scales.len());
        self.text_font_scales
            .extend(
                other
                    .text_font_scales
                    .into_iter()
                    .take(limit)
                    .map(|mut span| {
                        span.range.start += offset;
                        span.range.end += offset;
                        span
                    }),
            );
        let limit = MAX_TEXT_DECORATIONS.saturating_sub(self.text_baseline_shifts.len());
        self.text_baseline_shifts
            .extend(
                other
                    .text_baseline_shifts
                    .into_iter()
                    .take(limit)
                    .map(|mut span| {
                        span.range.start += offset;
                        span.range.end += offset;
                        span
                    }),
            );
    }
}

fn push_text_decoration(
    decorations: &mut Vec<TextDecorationSpan>,
    source: Range<usize>,
    decoration: TextDecoration,
    visible_positions: &[(usize, usize)],
    output: &str,
) {
    if decorations.len() >= MAX_TEXT_DECORATIONS {
        return;
    }
    let first = visible_positions.partition_point(|(at, _)| *at < source.start);
    let after_last = visible_positions.partition_point(|(at, _)| *at < source.end);
    if first >= after_last {
        return;
    }
    let start = visible_positions[first].1;
    let last = visible_positions[after_last - 1].1;
    let Some(character) = output.get(last..).and_then(|text| text.chars().next()) else {
        return;
    };
    let end = last + character.len_utf8();
    if start < end {
        decorations.push(TextDecorationSpan {
            range: start..end,
            decoration,
        });
    }
}

fn push_text_color(
    colors: &mut Vec<TextColorSpan>,
    source: Range<usize>,
    ink: u8,
    visible_positions: &[(usize, usize)],
    output: &str,
) {
    if colors.len() >= MAX_TEXT_DECORATIONS {
        return;
    }
    let first = visible_positions.partition_point(|(at, _)| *at < source.start);
    let after_last = visible_positions.partition_point(|(at, _)| *at < source.end);
    if first >= after_last {
        return;
    }
    let start = visible_positions[first].1;
    let last = visible_positions[after_last - 1].1;
    let Some(character) = output.get(last..).and_then(|text| text.chars().next()) else {
        return;
    };
    let end = last + character.len_utf8();
    if start < end {
        colors.push(TextColorSpan {
            range: start..end,
            ink,
        });
    }
}

fn push_text_background(
    backgrounds: &mut Vec<TextBackgroundSpan>,
    source: Range<usize>,
    gray: u8,
    visible_positions: &[(usize, usize)],
    output: &str,
) {
    if backgrounds.len() >= MAX_TEXT_DECORATIONS {
        return;
    }
    let first = visible_positions.partition_point(|(at, _)| *at < source.start);
    let after_last = visible_positions.partition_point(|(at, _)| *at < source.end);
    if first >= after_last {
        return;
    }
    let start = visible_positions[first].1;
    let last = visible_positions[after_last - 1].1;
    let Some(character) = output.get(last..).and_then(|text| text.chars().next()) else {
        return;
    };
    let end = last + character.len_utf8();
    if start < end {
        backgrounds.push(TextBackgroundSpan {
            range: start..end,
            gray,
        });
    }
}

fn push_text_weight(
    weights: &mut Vec<TextWeightSpan>,
    source: Range<usize>,
    bold: bool,
    visible_positions: &[(usize, usize)],
    output: &str,
) {
    if weights.len() >= MAX_TEXT_DECORATIONS {
        return;
    }
    let first = visible_positions.partition_point(|(at, _)| *at < source.start);
    let after_last = visible_positions.partition_point(|(at, _)| *at < source.end);
    if first >= after_last {
        return;
    }
    let start = visible_positions[first].1;
    let last = visible_positions[after_last - 1].1;
    let Some(character) = output.get(last..).and_then(|text| text.chars().next()) else {
        return;
    };
    let end = last + character.len_utf8();
    if start < end {
        weights.push(TextWeightSpan {
            range: start..end,
            bold,
        });
    }
}

fn push_text_italic(
    italics: &mut Vec<TextItalicSpan>,
    source: Range<usize>,
    italic: bool,
    visible_positions: &[(usize, usize)],
    output: &str,
) {
    if italics.len() >= MAX_TEXT_DECORATIONS {
        return;
    }
    let first = visible_positions.partition_point(|(at, _)| *at < source.start);
    let after_last = visible_positions.partition_point(|(at, _)| *at < source.end);
    if first >= after_last {
        return;
    }
    let start = visible_positions[first].1;
    let last = visible_positions[after_last - 1].1;
    let Some(character) = output.get(last..).and_then(|text| text.chars().next()) else {
        return;
    };
    let end = last + character.len_utf8();
    if start < end {
        italics.push(TextItalicSpan {
            range: start..end,
            italic,
        });
    }
}

fn push_text_font_scale(
    font_scales: &mut Vec<TextFontScaleSpan>,
    source: Range<usize>,
    scale: u16,
    visible_positions: &[(usize, usize)],
    output: &str,
) {
    if font_scales.len() >= MAX_TEXT_DECORATIONS {
        return;
    }
    let first = visible_positions.partition_point(|(at, _)| *at < source.start);
    let after_last = visible_positions.partition_point(|(at, _)| *at < source.end);
    if first >= after_last {
        return;
    }
    let start = visible_positions[first].1;
    let last = visible_positions[after_last - 1].1;
    let Some(character) = output.get(last..).and_then(|text| text.chars().next()) else {
        return;
    };
    let end = last + character.len_utf8();
    if start < end {
        font_scales.push(TextFontScaleSpan {
            range: start..end,
            scale,
        });
    }
}

fn push_text_baseline_shift(
    shifts: &mut Vec<TextBaselineShiftSpan>,
    source: Range<usize>,
    shift: BaselineShift,
    visible_positions: &[(usize, usize)],
    output: &str,
) {
    if shifts.len() >= MAX_TEXT_DECORATIONS {
        return;
    }
    let first = visible_positions.partition_point(|(at, _)| *at < source.start);
    let after_last = visible_positions.partition_point(|(at, _)| *at < source.end);
    if first >= after_last {
        return;
    }
    let start = visible_positions[first].1;
    let last = visible_positions[after_last - 1].1;
    let Some(character) = output.get(last..).and_then(|text| text.chars().next()) else {
        return;
    };
    let end = last + character.len_utf8();
    if start < end {
        shifts.push(TextBaselineShiftSpan {
            range: start..end,
            shift,
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Paragraph {
    pub(crate) range: Range<usize>,
    pub(crate) block_scope: usize,
    pub(crate) preserve_whitespace: bool,
    pub(crate) indent: u8,
    pub(crate) list_item: bool,
    pub(crate) marker: Option<Marker>,
    pub(crate) marker_image: Option<usize>,
    pub(crate) marker_position: ListMarkerPosition,
    pub(crate) direction: Option<BaseDirection>,
    pub(crate) text_decoration: TextDecoration,
    pub(crate) background: Option<u8>,
    pub(crate) color: Option<u8>,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) language: Option<Language>,
    pub(crate) alignment: Option<Alignment>,
    pub(crate) alignment_last: Option<TextAlignLast>,
    pub(crate) baseline_shift: BaselineShift,
    pub(crate) text_indent: Option<TextIndent>,
    pub(crate) margin_top: Option<BlockSpacing>,
    pub(crate) margin_right: Option<BlockSpacing>,
    pub(crate) margin_bottom: Option<BlockSpacing>,
    pub(crate) margin_left: Option<BlockSpacing>,
    pub(crate) font_scale: u16,
    pub(crate) line_height: Option<LineHeight>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Marker {
    Number(u16),
    DecimalLeadingZero(u16),
    LowerAlpha(u16),
    UpperAlpha(u16),
    LowerRoman(u16),
    UpperRoman(u16),
    LowerGreek(u16),
    Armenian(u16),
    Georgian(u16),
    Bullet,
    Circle,
    Square,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Style {
    block_scope: usize,
    indent: u8,
    item: Option<(usize, Option<Marker>)>,
    item_marker_image: Option<usize>,
    list_style_type: Option<ListMarkerStyle>,
    list_style_position: ListMarkerPosition,
    list_style_image: Option<usize>,
    preserve_whitespace: bool,
    hidden: bool,
    direction: Option<BaseDirection>,
    text_decoration: TextDecoration,
    text_transform: TextTransform,
    background: Option<u8>,
    background_block: bool,
    color: Option<u8>,
    bold: bool,
    italic: bool,
    language: Option<Language>,
    alignment: Option<Alignment>,
    alignment_last: Option<TextAlignLast>,
    baseline_shift: BaselineShift,
    text_indent: Option<TextIndent>,
    margin_top: Option<BlockSpacing>,
    margin_right: Option<BlockSpacing>,
    margin_bottom: Option<BlockSpacing>,
    margin_left: Option<BlockSpacing>,
    padding_top: Option<BlockSpacing>,
    padding_right: Option<BlockSpacing>,
    padding_bottom: Option<BlockSpacing>,
    padding_left: Option<BlockSpacing>,
    block_borders: [Option<BorderEdge>; 4],
    padding_context_depth: u8,
    font_scale: u16,
    line_height: Option<LineHeight>,
    text_indent_scope: usize,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            block_scope: 0,
            indent: 0,
            item: None,
            item_marker_image: None,
            list_style_type: None,
            list_style_position: ListMarkerPosition::Outside,
            list_style_image: None,
            preserve_whitespace: false,
            hidden: false,
            direction: None,
            text_decoration: TextDecoration::default(),
            text_transform: TextTransform::None,
            background: None,
            background_block: false,
            color: None,
            bold: false,
            italic: false,
            language: None,
            alignment: None,
            alignment_last: None,
            baseline_shift: BaselineShift::default(),
            text_indent: None,
            margin_top: None,
            margin_right: None,
            margin_bottom: None,
            margin_left: None,
            padding_top: None,
            padding_right: None,
            padding_bottom: None,
            padding_left: None,
            block_borders: [None; 4],
            padding_context_depth: 0,
            font_scale: 10_000,
            line_height: None,
            text_indent_scope: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListMarkerStyle {
    Decimal,
    DecimalLeadingZero,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
    LowerGreek,
    Armenian,
    Georgian,
    Disc,
    Circle,
    Square,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ListMarkerPosition {
    Inside,
    #[default]
    Outside,
}

impl ListMarkerStyle {
    fn ordered(value: &str) -> Option<Self> {
        match value {
            "1" => Some(Self::Decimal),
            "a" => Some(Self::LowerAlpha),
            "A" => Some(Self::UpperAlpha),
            "i" => Some(Self::LowerRoman),
            "I" => Some(Self::UpperRoman),
            _ => None,
        }
    }

    fn unordered(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("disc") {
            Some(Self::Disc)
        } else if value.eq_ignore_ascii_case("circle") {
            Some(Self::Circle)
        } else if value.eq_ignore_ascii_case("square") {
            Some(Self::Square)
        } else {
            None
        }
    }

    fn css(value: &str) -> Option<Self> {
        value
            .split('!')
            .next()?
            .split_ascii_whitespace()
            .find_map(|token| match token.to_ascii_lowercase().as_str() {
                "decimal" => Some(Self::Decimal),
                "decimal-leading-zero" => Some(Self::DecimalLeadingZero),
                "lower-alpha" | "lower-latin" => Some(Self::LowerAlpha),
                "upper-alpha" | "upper-latin" => Some(Self::UpperAlpha),
                "lower-roman" => Some(Self::LowerRoman),
                "upper-roman" => Some(Self::UpperRoman),
                "lower-greek" => Some(Self::LowerGreek),
                "armenian" => Some(Self::Armenian),
                "georgian" => Some(Self::Georgian),
                "disc" => Some(Self::Disc),
                "circle" => Some(Self::Circle),
                "square" => Some(Self::Square),
                "none" => Some(Self::None),
                _ => None,
            })
    }

    fn marker(self, value: u16) -> Option<Marker> {
        match self {
            Self::Decimal => Some(Marker::Number(value)),
            Self::DecimalLeadingZero => Some(Marker::DecimalLeadingZero(value)),
            Self::LowerAlpha => Some(Marker::LowerAlpha(value)),
            Self::UpperAlpha => Some(Marker::UpperAlpha(value)),
            Self::LowerRoman => Some(Marker::LowerRoman(value)),
            Self::UpperRoman => Some(Marker::UpperRoman(value)),
            Self::LowerGreek => Some(Marker::LowerGreek(value)),
            Self::Armenian => Some(Marker::Armenian(value)),
            Self::Georgian => Some(Marker::Georgian(value)),
            Self::Disc => Some(Marker::Bullet),
            Self::Circle => Some(Marker::Circle),
            Self::Square => Some(Marker::Square),
            Self::None => None,
        }
    }
}

fn parse_css_list_marker(value: &str) -> Option<ListMarkerStyle> {
    ListMarkerStyle::css(value)
}

fn parse_css_list_shorthand(
    value: &str,
) -> Option<(ListMarkerStyle, ListMarkerPosition, Option<String>)> {
    let mut marker = None;
    let mut position = None;
    let mut image = None;
    let mut image_specified = false;
    let mut none_count = 0;
    for token in css_list_tokens(value)? {
        if token
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url("))
        {
            if image_specified {
                return None;
            }
            image = Some(parse_css_url_resource(token)?);
            image_specified = true;
        } else if let Some(parsed) = parse_css_list_position(token) {
            position = Some(parsed);
        } else if token.eq_ignore_ascii_case("none") {
            none_count += 1;
        } else if let Some(parsed) = parse_css_list_marker(token) {
            if marker.is_some() {
                return None;
            }
            marker = Some(parsed);
        } else {
            return None;
        }
    }
    if marker.is_none() && image.is_none() && position.is_none() && none_count == 0 {
        return None;
    }
    while none_count > 0 {
        if marker.is_none() {
            marker = Some(ListMarkerStyle::None);
        } else if !image_specified {
            image_specified = true;
            image = None;
        } else {
            return None;
        }
        none_count -= 1;
    }
    Some((
        marker.unwrap_or(ListMarkerStyle::Disc),
        position.unwrap_or_default(),
        image,
    ))
}

fn parse_css_list_image(value: &str) -> Option<Option<String>> {
    let tokens = css_list_tokens(value)?;
    if tokens.len() != 1 {
        return None;
    }
    if tokens[0].eq_ignore_ascii_case("none") {
        Some(None)
    } else {
        parse_css_url_resource(tokens[0]).map(Some)
    }
}

fn css_list_tokens(value: &str) -> Option<Vec<&str>> {
    let mut remaining = value.split('!').next()?.trim();
    let mut tokens = Vec::new();
    while !remaining.is_empty() {
        let length = if remaining
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url("))
        {
            css_url_token_length(remaining)?
        } else {
            remaining
                .find(char::is_whitespace)
                .unwrap_or(remaining.len())
        };
        if length == 0 {
            return None;
        }
        tokens.push(&remaining[..length]);
        remaining = remaining[length..].trim_start();
    }
    Some(tokens)
}

fn css_url_token_length(value: &str) -> Option<usize> {
    if !value.get(..4)?.eq_ignore_ascii_case("url(") {
        return None;
    }
    let mut quote = None;
    let mut escaped = false;
    for (offset, character) in value[4..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if let Some(open_quote) = quote {
            if character == open_quote {
                quote = None;
            }
        } else if character == '\'' || character == '"' {
            quote = Some(character);
        } else if character == ')' {
            return Some(4 + offset + character.len_utf8());
        }
    }
    None
}

fn parse_css_url_resource(token: &str) -> Option<String> {
    let length = css_url_token_length(token)?;
    if length != token.len() {
        return None;
    }
    let content = token.get(4..length - 1)?.trim();
    let content = match content.chars().next()? {
        '\'' => content.strip_prefix('\'')?.strip_suffix('\'')?,
        '"' => content.strip_prefix('"')?.strip_suffix('"')?,
        _ => content,
    };
    image_resource(content)
}

fn parse_css_list_position(value: &str) -> Option<ListMarkerPosition> {
    value
        .split('!')
        .next()?
        .split_ascii_whitespace()
        .find_map(|token| match token.to_ascii_lowercase().as_str() {
            "inside" => Some(ListMarkerPosition::Inside),
            "outside" => Some(ListMarkerPosition::Outside),
            _ => None,
        })
}

fn parse_text_transform(value: &str) -> Option<TextTransform> {
    match value
        .split('!')
        .next()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "none" => Some(TextTransform::None),
        "capitalize" => Some(TextTransform::Capitalize),
        "uppercase" => Some(TextTransform::Uppercase),
        "lowercase" => Some(TextTransform::Lowercase),
        "full-width" => Some(TextTransform::FullWidth),
        _ => None,
    }
}

fn parse_display_none(value: &str) -> Option<bool> {
    match value
        .split('!')
        .next()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "none" => Some(true),
        "block" | "inline" | "inline-block" | "list-item" | "run-in" | "flow-root" | "table"
        | "inline-table" | "table-row-group" | "table-header-group" | "table-footer-group"
        | "table-row" | "table-cell" | "table-column-group" | "table-column" | "table-caption"
        | "flex" | "inline-flex" | "grid" | "inline-grid" | "contents" | "inherit" | "initial"
        | "unset" | "revert" | "revert-layer" => Some(false),
        _ => None,
    }
}

enum List {
    Ordered { next: u16 },
    Unordered,
}

struct Frame {
    name: LocalName,
    selector: SelectorElement,
    variables: BTreeMap<String, String>,
    style: Style,
    list: Option<List>,
    padding_scope: Option<(usize, [Option<BlockSpacing>; 4])>,
    border_scope: Option<(usize, [Option<BorderEdge>; 4])>,
    inline_border_scope: Option<(
        usize,
        [Option<BorderEdge>; 4],
        [Option<BlockSpacing>; 4],
        [Option<BlockSpacing>; 4],
        Option<BaseDirection>,
    )>,
}

pub(super) struct Tracker {
    root: Style,
    root_variables: BTreeMap<String, String>,
    frames: Vec<Frame>,
    transitions: Vec<(usize, Style)>,
    next_item: usize,
    next_block_scope: usize,
    next_text_indent_scope: usize,
    overflow: bool,
    links: Vec<Link>,
    open_link: Option<(usize, Option<String>)>,
    images: Vec<(usize, String, ImageSize, Option<u8>)>,
    marker_images: Vec<String>,
    block_paddings: Vec<(Range<usize>, [Option<BlockSpacing>; 4])>,
    block_borders: Vec<(Range<usize>, [Option<BorderEdge>; 4])>,
    inline_borders: Vec<(
        Range<usize>,
        [Option<BorderEdge>; 4],
        [Option<BlockSpacing>; 4],
        [Option<BlockSpacing>; 4],
        Option<BaseDirection>,
    )>,
    css: CssRules,
}

pub(super) fn language(tag: &str) -> Option<Language> {
    (tag.len() <= crate::source::MAX_LANGUAGE_BYTES)
        .then(|| Language::parse(tag).ok())
        .flatten()
}

/// Source offsets where Lithuanian lowercase inserts a dot above before an
/// additional combining accent, following Unicode SpecialCasing's
/// `lt More_Above` rule for I, J, and I-ogonek.
fn lithuanian_more_above_offsets(text: &str, enabled: &[bool]) -> Vec<usize> {
    use icu_properties::{CodePointMapData, props::CanonicalCombiningClass};

    if !text
        .chars()
        .any(|character| matches!(character, 'I' | 'J' | 'Į'))
    {
        return Vec::new();
    }
    let classes = CodePointMapData::<CanonicalCombiningClass>::new();
    let mut offsets = Vec::new();
    for (index, (offset, character)) in text.char_indices().enumerate() {
        if !enabled.get(index).copied().unwrap_or(false) || !matches!(character, 'I' | 'J' | 'Į') {
            continue;
        }
        let more_above = text[offset + character.len_utf8()..]
            .chars()
            .find_map(|next| match classes.get(next) {
                CanonicalCombiningClass::Above => Some(true),
                CanonicalCombiningClass::NotReordered => Some(false),
                _ => None,
            })
            .unwrap_or(false);
        if more_above {
            offsets.push(offset);
        }
    }
    offsets
}

/// Source offsets of combining dots above to remove during Lithuanian uppercasing,
/// following Unicode SpecialCasing's `After_Soft_Dotted` context.
fn lithuanian_after_soft_dotted_offsets(text: &str, enabled: &[bool]) -> Vec<usize> {
    use icu_properties::props::SoftDotted;
    use icu_properties::{CodePointMapData, CodePointSetData, props::CanonicalCombiningClass};

    if !text.contains('\u{0307}') {
        return Vec::new();
    }
    let classes = CodePointMapData::<CanonicalCombiningClass>::new();
    let soft_dotted = CodePointSetData::new::<SoftDotted>();
    let characters = text.char_indices().collect::<Vec<_>>();
    let mut offsets = Vec::new();
    for (index, (offset, character)) in characters.iter().copied().enumerate() {
        if character != '\u{0307}' || !enabled.get(index).copied().unwrap_or(false) {
            continue;
        }
        for (_, previous) in characters[..index].iter().rev().copied() {
            match classes.get(previous) {
                // An intervening above accent blocks After_Soft_Dotted.
                CanonicalCombiningClass::Above => break,
                CanonicalCombiningClass::NotReordered => {
                    if soft_dotted.contains(previous) {
                        offsets.push(offset);
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    offsets
}

/// Source offsets to lowercase as dotted `i`, and source offsets of the dot
/// above to remove, for Turkish and Azerbaijani `Before_Dot` / `After_I`.
fn turkic_dot_mappings(text: &str, enabled: &[bool]) -> (Vec<usize>, Vec<usize>) {
    use icu_properties::{CodePointMapData, props::CanonicalCombiningClass};

    if !text.contains('I') {
        return (Vec::new(), Vec::new());
    }
    let classes = CodePointMapData::<CanonicalCombiningClass>::new();
    let characters = text.char_indices().collect::<Vec<_>>();
    let mut dotted_i = Vec::new();
    let mut removed_dot = Vec::new();
    for (index, (offset, character)) in characters.iter().copied().enumerate() {
        if character != 'I' || !enabled.get(index).copied().unwrap_or(false) {
            continue;
        }
        for (next_index, (next_offset, next)) in
            characters.iter().copied().enumerate().skip(index + 1)
        {
            if !enabled.get(next_index).copied().unwrap_or(false) {
                break;
            }
            match classes.get(next) {
                CanonicalCombiningClass::Above => {
                    if next == '\u{0307}' {
                        dotted_i.push(offset);
                        removed_dot.push(next_offset);
                    }
                    break;
                }
                CanonicalCombiningClass::NotReordered => break,
                _ => {}
            }
        }
    }
    (dotted_i, removed_dot)
}

fn reference(href: &str) -> Option<String> {
    let Some(encoded) = href.strip_prefix("bword://") else {
        // KOReader treats a target without a protocol as a literal headword
        // in the dictionary that provided this definition. Keep percent
        // characters in those literal entries rather than URL-decoding them.
        let word = href.trim();
        return (!word.is_empty()
            && word.len() <= super::MAX_WORD_BYTES
            && !word.contains("://")
            && !word.chars().any(char::is_control))
        .then(|| word.to_owned());
    };
    if encoded.len() > super::MAX_WORD_BYTES * 3 {
        return None;
    }
    let mut bytes = encoded.as_bytes().iter();
    while let Some(&byte) = bytes.next() {
        if byte == b'%' && !(bytes.next()?.is_ascii_hexdigit() && bytes.next()?.is_ascii_hexdigit())
        {
            return None;
        }
    }
    let decoded = percent_encoding::percent_decode_str(encoded)
        .decode_utf8()
        .ok()?;
    if decoded.chars().any(char::is_control) {
        return None;
    }
    let word = decoded.trim();
    (!word.is_empty() && word.len() <= super::MAX_WORD_BYTES && !word.contains("://"))
        .then(|| word.to_owned())
}

fn article_style_element(name: &str) -> bool {
    // Track selector ancestry and inherited hidden state for arbitrary HTML
    // containers, while excluding void elements that have no matching end tag.
    !matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "command"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "menuitem"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

pub(super) fn block_spacing_element(name: &str) -> bool {
    matches!(
        name,
        "html"
            | "body"
            | "button"
            | "canvas"
            | "datalist"
            | "details"
            | "dialog"
            | "dir"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "div"
            | "section"
            | "article"
            | "p"
            | "dl"
            | "dt"
            | "dd"
            | "ol"
            | "ul"
            | "li"
            | "blockquote"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "footer"
            | "form"
            | "frame"
            | "frameset"
            | "hgroup"
            | "iframe"
            | "legend"
            | "listing"
            | "main"
            | "aside"
            | "map"
            | "marquee"
            | "multicol"
            | "nav"
            | "noembed"
            | "noframes"
            | "noscript"
            | "optgroup"
            | "output"
            | "plaintext"
            | "search"
            | "select"
            | "summary"
            | "template"
            | "textarea"
            | "video"
            | "xmp"
            | "address"
            | "pre"
    )
}

fn image_resource(src: &str) -> Option<String> {
    let src = src.trim();
    if src.is_empty() || src.len() > MAX_IMAGE_REFERENCE_BYTES {
        return None;
    }
    let mut escapes = src.as_bytes().iter();
    while let Some(&byte) = escapes.next() {
        if byte == b'%'
            && !(escapes.next()?.is_ascii_hexdigit() && escapes.next()?.is_ascii_hexdigit())
        {
            return None;
        }
    }
    let decoded = percent_encoding::percent_decode_str(src)
        .decode_utf8()
        .ok()?;
    if decoded.is_empty()
        || decoded.len() > MAX_IMAGE_REFERENCE_BYTES
        || decoded.chars().any(char::is_control)
        || decoded.contains(['\\', ':'])
    {
        return None;
    }
    let mut components = std::path::Path::new(decoded.as_ref())
        .components()
        .peekable();
    if matches!(components.peek(), Some(std::path::Component::Normal(name)) if *name == "res") {
        components.next();
    }
    let mut resource = std::path::PathBuf::new();
    for component in components {
        match component {
            std::path::Component::Normal(name) => resource.push(name),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    (!resource.as_os_str().is_empty())
        .then(|| resource.to_str().map(str::to_owned))
        .flatten()
}

impl Tracker {
    pub(super) fn new(language: Option<Language>, css: CssRules) -> Self {
        let root_selector = SelectorElement {
            name: "html".to_owned(),
            ..SelectorElement::default()
        };
        let root_variables =
            css.element_custom_properties(&root_selector, &[], None, &BTreeMap::new());
        let body_selector = SelectorElement {
            name: "body".to_owned(),
            ..SelectorElement::default()
        };
        let body_variables =
            css.element_custom_properties(&body_selector, &[], None, &root_variables);
        let root_list_style_image = css
            .element_list_style_image(&body_selector, &[], &body_variables)
            .or_else(|| css.root_list_style_image());
        let root_alignment = css
            .element_alignment(&body_selector, &[], &body_variables)
            .map(|(alignment, _)| alignment)
            .or_else(|| css.root_alignment());
        let root_alignment_last = css
            .element_alignment_last(&body_selector, &[], &body_variables)
            .map(|value| value.value)
            .or_else(|| css.root_alignment_last())
            .filter(|value| *value != TextAlignLast::Inherit);
        let root_background = css
            .element_background_color(&body_selector, &[], &body_variables)
            .map(|value| value.value)
            .or_else(|| css.root_background_color().map(|value| value.value));
        let root_line_height = css
            .element_line_height(&body_selector, &[], &body_variables)
            .map(|value| value.value)
            .or_else(|| css.root_line_height().map(|value| value.value));
        let mut tracker = Self {
            root: Style {
                preserve_whitespace: css
                    .element_preserve_whitespace(&body_selector, &[], &body_variables)
                    .or_else(|| css.root_preserve_whitespace())
                    .is_some_and(|value| value.value),
                language,
                direction: css
                    .element_direction(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_direction()),
                list_style_type: css
                    .element_list_style_type(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_list_style_type()),
                list_style_position: css
                    .element_list_style_position(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_list_style_position())
                    .unwrap_or(ListMarkerPosition::Outside),
                list_style_image: None,
                color: css
                    .element_color(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_color().map(|value| value.value)),
                background: root_background,
                background_block: root_background.is_some(),
                bold: css
                    .element_font_weight(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_font_weight().map(|value| value.value))
                    .unwrap_or(false),
                italic: css
                    .element_font_style(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_font_style().map(|value| value.value))
                    .unwrap_or(false),
                text_decoration: css
                    .element_text_decoration(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_text_decoration())
                    .unwrap_or_default(),
                text_transform: css
                    .element_text_transform(&body_selector, &[], &body_variables)
                    .or_else(|| css.root_text_transform())
                    .map_or(TextTransform::None, |value| value.value),
                alignment: root_alignment,
                alignment_last: root_alignment_last,
                text_indent: css
                    .element_text_indent(&body_selector, &[], &body_variables)
                    .map(|value| value.value)
                    .or_else(|| css.root_text_indent()),
                font_scale: css
                    .element_font_size(&body_selector, &[], &body_variables)
                    .map_or(10_000, |value| apply_font_size(10_000, value.value)),
                line_height: root_line_height.map(|value| resolve_line_height(10_000, value)),
                hidden: css
                    .element_display_none(&body_selector, &[], &body_variables)
                    .is_some_and(|value| value.value),
                ..Style::default()
            },
            root_variables,
            frames: Vec::new(),
            transitions: Vec::new(),
            next_item: 0,
            next_block_scope: 1,
            next_text_indent_scope: 1,
            overflow: false,
            links: Vec::new(),
            open_link: None,
            images: Vec::new(),
            marker_images: Vec::new(),
            block_paddings: Vec::new(),
            block_borders: Vec::new(),
            inline_borders: Vec::new(),
            css,
        };
        if let Some(image) = root_list_style_image {
            tracker.root.list_style_image = tracker.intern_marker_image(image.value);
        }
        tracker
    }

    fn intern_marker_image(&mut self, resource: Option<String>) -> Option<usize> {
        let resource = resource?;
        if let Some(index) = self
            .marker_images
            .iter()
            .position(|existing| existing == &resource)
        {
            return Some(index);
        }
        if self.marker_images.len() >= MAX_MARKER_IMAGES {
            return None;
        }
        let index = self.marker_images.len();
        self.marker_images.push(resource);
        Some(index)
    }

    fn style(&self) -> Style {
        self.frames.last().map_or(self.root, |frame| frame.style)
    }

    fn variables_for_tag(&self, tag: &Tag) -> BTreeMap<String, String> {
        let selector = SelectorElement::from_tag(tag);
        let inline_style = tag
            .attrs
            .iter()
            .find(|attr| &*attr.name.local == "style")
            .map(|attr| attr.value.as_ref());
        self.css.element_custom_properties(
            &selector,
            &self.frames,
            inline_style,
            &self.root_variables,
        )
    }

    pub(super) fn hides_tag(&self, tag: &Tag) -> bool {
        let variables = self.variables_for_tag(tag);
        self.style().hidden || element_is_display_none(tag, &self.css, &self.frames, &variables)
    }

    pub(super) fn tag(&mut self, tag: &Tag, offset: usize) {
        if !self.overflow && &*tag.name == "img" {
            let selector = SelectorElement::from_tag(tag);
            let inline_style = tag
                .attrs
                .iter()
                .find(|attr| &*attr.name.local == "style")
                .map(|attr| attr.value.as_ref());
            let variables = self.css.element_custom_properties(
                &selector,
                &self.frames,
                inline_style,
                &self.root_variables,
            );
            let hidden = self.style().hidden
                || element_is_display_none(tag, &self.css, &self.frames, &variables);
            if tag.kind == TagKind::StartTag
                && !hidden
                && self.images.len() < MAX_IMAGES
                && let Some(src) = tag.attrs.iter().find(|attr| &*attr.name.local == "src")
                && let Some(resource) = image_resource(&src.value)
            {
                let attr_background = tag
                    .attrs
                    .iter()
                    .find(|attr| &*attr.name.local == "bgcolor")
                    .and_then(|attr| parse_color(&attr.value));
                let mut background = attr_background.or(self.style().background);
                let mut css_background =
                    self.css
                        .element_background_color(&selector, &self.frames, &variables);
                if let Some(inline) = inline_background_color(tag, &variables)
                    && css_background
                        .is_none_or(|stylesheet| !stylesheet.important || inline.important)
                {
                    css_background = Some(inline);
                }
                if let Some(css_background) = css_background {
                    background = Some(css_background.value);
                }
                self.images.push((
                    offset,
                    resource,
                    image_size(tag, &self.css, &self.frames, &variables),
                    background,
                ));
            }
            return;
        }
        if !self.overflow && &*tag.name == "a" {
            self.close_link(offset);
            if tag.kind == TagKind::StartTag
                && !tag.self_closing
                && self.links.len() < MAX_LINKS
                && let Some(href) = tag.attrs.iter().find(|attr| &*attr.name.local == "href")
            {
                self.open_link = Some((offset, reference(&href.value)));
            }
        }
        if self.overflow || !article_style_element(tag.name.as_ref()) {
            return;
        }
        let previous = self.style();
        match tag.kind {
            TagKind::StartTag if !tag.self_closing => self.open(tag, offset),
            TagKind::EndTag => {
                if let Some(index) = self.frames.iter().rposition(|frame| frame.name == tag.name) {
                    self.close_padding_frames(index, offset);
                    self.close_border_frames(index, offset);
                    self.close_inline_border_frames(index, offset);
                    self.frames.truncate(index);
                }
            }
            _ => return,
        }
        let style = self.style();
        if style != previous {
            if let Some(last) = self.transitions.last_mut()
                && last.0 == offset
            {
                last.1 = style;
            } else if self.transitions.len() < MAX_TRANSITIONS {
                self.transitions.push((offset, style));
            } else {
                self.overflow = true;
            }
        }
    }

    fn close_padding_frames(&mut self, first: usize, end: usize) {
        let scopes = self
            .frames
            .iter()
            .skip(first)
            .filter_map(|frame| frame.padding_scope)
            .filter(|(start, edges)| *start < end && edges.iter().any(Option::is_some))
            .collect::<Vec<_>>();
        for (start, edges) in scopes {
            if self.block_paddings.len() >= MAX_BLOCK_PADDING_SCOPES {
                self.overflow = true;
                return;
            }
            self.block_paddings.push((start..end, edges));
        }
    }

    fn close_border_frames(&mut self, first: usize, end: usize) {
        let scopes = self
            .frames
            .iter()
            .skip(first)
            .filter_map(|frame| frame.border_scope)
            .filter(|(start, edges)| *start < end && edges.iter().any(Option::is_some))
            .collect::<Vec<_>>();
        for (start, edges) in scopes {
            if self.block_borders.len() >= MAX_BLOCK_PADDING_SCOPES {
                self.overflow = true;
                return;
            }
            self.block_borders.push((start..end, edges));
        }
    }

    fn close_inline_border_frames(&mut self, first: usize, end: usize) {
        let scopes = self
            .frames
            .iter()
            .skip(first)
            .filter_map(|frame| frame.inline_border_scope)
            .filter(|(start, edges, margins, padding, _)| {
                *start < end
                    && (edges.iter().any(Option::is_some)
                        || margins.iter().any(Option::is_some)
                        || padding.iter().any(Option::is_some))
            })
            .collect::<Vec<_>>();
        for (start, edges, margins, padding, direction) in scopes {
            if self.inline_borders.len() >= MAX_BLOCK_PADDING_SCOPES {
                self.overflow = true;
                return;
            }
            self.inline_borders
                .push((start..end, edges, margins, padding, direction));
        }
    }

    fn close_link(&mut self, end: usize) {
        if let Some((start, target)) = self.open_link.take()
            && start < end
        {
            self.links.push(Link {
                range: start..end,
                target,
            });
        }
    }

    fn open(&mut self, tag: &Tag, offset: usize) {
        let attr = |name: &str| {
            tag.attrs
                .iter()
                .find(|attr| &*attr.name.local == name)
                .map(|attr| attr.value.as_ref())
        };
        let number = |name| attr(name).and_then(|value| value.parse::<u16>().ok());
        let mut list_item_parent = None;
        if &*tag.name == "li" {
            if let Some(index) = self.frames.iter().rposition(|frame| frame.list.is_some()) {
                // HTML allows an omitted </li> before the next sibling item.
                self.close_padding_frames(index + 1, offset);
                self.close_border_frames(index + 1, offset);
                self.close_inline_border_frames(index + 1, offset);
                self.frames.truncate(index + 1);
                list_item_parent = Some(index);
            }
        }
        if self.frames.len() == MAX_DEPTH {
            self.overflow = true;
            return;
        }
        let parent_style = self.style();
        let selector = SelectorElement::from_tag(tag);
        let variables = self.css.element_custom_properties(
            &selector,
            &self.frames,
            attr("style"),
            &self.root_variables,
        );
        let mut style = parent_style;
        style.block_borders = [None; 4];
        if let Some(index) = list_item_parent {
            let item_type = match self.frames[index].list.as_ref() {
                Some(List::Ordered { .. }) => attr("type").and_then(ListMarkerStyle::ordered),
                Some(List::Unordered) => attr("type").and_then(ListMarkerStyle::unordered),
                None => None,
            };
            if let Some(item_type) = item_type {
                style.list_style_type = Some(item_type);
            }
        }
        match tag.name.as_ref() {
            "ol" => {
                style.list_style_type = Some(
                    attr("type")
                        .and_then(ListMarkerStyle::ordered)
                        .unwrap_or(ListMarkerStyle::Decimal),
                );
            }
            "ul" => {
                style.list_style_type = Some(
                    attr("type")
                        .and_then(ListMarkerStyle::unordered)
                        .unwrap_or(ListMarkerStyle::Disc),
                );
            }
            _ => {}
        }
        let block_margins = block_spacing_element(tag.name.as_ref());
        if block_margins {
            style.block_scope = 0;
            style.margin_top = None;
            style.margin_right = None;
            style.margin_bottom = None;
            style.margin_left = None;
            style.padding_top = None;
            style.padding_right = None;
            style.padding_bottom = None;
            style.padding_left = None;
        }
        match tag.name.as_ref() {
            "b" | "strong" => style.bold = true,
            "i" | "em" => style.italic = true,
            "sup" => {
                style.font_scale = apply_font_size(
                    style.font_scale,
                    FontSize {
                        scale: 7_000,
                        relative: true,
                    },
                );
                style.baseline_shift = vertical_shift_for(
                    parent_style.baseline_shift,
                    parent_style.font_scale,
                    style.font_scale,
                    VerticalAlign::Super,
                );
            }
            "sub" => {
                style.font_scale = apply_font_size(
                    style.font_scale,
                    FontSize {
                        scale: 7_000,
                        relative: true,
                    },
                );
                style.baseline_shift = vertical_shift_for(
                    parent_style.baseline_shift,
                    parent_style.font_scale,
                    style.font_scale,
                    VerticalAlign::Sub,
                );
            }
            "u" | "ins" => style.text_decoration.underline = true,
            "s" | "del" | "strike" => style.text_decoration.line_through = true,
            _ => {}
        }
        if &*tag.name == "pre" {
            style.preserve_whitespace = true;
        }
        if &*tag.name == "font"
            && let Some(color) = attr("color").and_then(parse_color)
        {
            style.color = Some(color);
        }
        if let Some(background) = attr("bgcolor").and_then(parse_color) {
            style.background = Some(background);
            style.background_block = block_spacing_element(tag.name.as_ref());
        }
        if let Some(value) = attr("lang").or_else(|| attr("xml:lang")) {
            style.language = language(value);
        }
        if let Some(value) = attr("dir") {
            style.direction = if value.eq_ignore_ascii_case("ltr") {
                Some(BaseDirection::Ltr)
            } else if value.eq_ignore_ascii_case("rtl") {
                Some(BaseDirection::Rtl)
            } else if value.eq_ignore_ascii_case("auto") {
                Some(BaseDirection::Auto)
            } else {
                style.direction
            };
        }
        style.hidden |= element_is_display_none(tag, &self.css, &self.frames, &variables);
        let mut list_style_type =
            self.css
                .element_list_style_type(&selector, &self.frames, &variables);
        if let Some(inline) = inline_list_style_type(tag, &variables)
            && list_style_type.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            list_style_type = Some(inline);
        }
        if let Some(list_style_type) = list_style_type {
            style.list_style_type = Some(list_style_type.value);
        }
        let mut list_style_position =
            self.css
                .element_list_style_position(&selector, &self.frames, &variables);
        if let Some(inline) = inline_list_style_position(tag, &variables)
            && list_style_position
                .is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            list_style_position = Some(inline);
        }
        if let Some(list_style_position) = list_style_position {
            style.list_style_position = list_style_position.value;
        }
        let mut list_style_image =
            self.css
                .element_list_style_image(&selector, &self.frames, &variables);
        if let Some(inline) = inline_list_style_image(tag, &variables)
            && list_style_image
                .as_ref()
                .is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            list_style_image = Some(inline);
        }
        if let Some(list_style_image) = list_style_image {
            style.list_style_image = self.intern_marker_image(list_style_image.value);
        }
        let mut preserve_whitespace =
            self.css
                .element_preserve_whitespace(&selector, &self.frames, &variables);
        if let Some(inline) = inline_preserve_whitespace(tag, &variables)
            && preserve_whitespace
                .is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            preserve_whitespace = Some(inline);
        }
        if let Some(preserve_whitespace) = preserve_whitespace {
            style.preserve_whitespace = preserve_whitespace.value;
        }
        let mut color = self.css.element_color(&selector, &self.frames, &variables);
        if let Some(inline) = inline_color(tag, &variables)
            && color.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            color = Some(inline);
        }
        if let Some(color) = color {
            style.color = Some(color.value);
        }
        let mut background_color =
            self.css
                .element_background_color(&selector, &self.frames, &variables);
        if let Some(inline) = inline_background_color(tag, &variables)
            && background_color.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            background_color = Some(inline);
        }
        if let Some(background) = background_color {
            style.background = Some(background.value);
            style.background_block = block_spacing_element(tag.name.as_ref());
        }
        let mut font_weight = self
            .css
            .element_font_weight(&selector, &self.frames, &variables);
        if let Some(inline) = inline_font_weight(tag, &variables)
            && font_weight.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            font_weight = Some(inline);
        }
        if let Some(font_weight) = font_weight {
            style.bold = font_weight.value;
        }
        let mut font_style = self
            .css
            .element_font_style(&selector, &self.frames, &variables);
        if let Some(inline) = inline_font_style(tag, &variables)
            && font_style.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            font_style = Some(inline);
        }
        if let Some(font_style) = font_style {
            style.italic = font_style.value;
        }
        let mut direction = self
            .css
            .element_direction(&selector, &self.frames, &variables);
        if let Some(inline) = inline_direction(tag, &variables)
            && direction.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            direction = Some(inline);
        }
        if let Some(direction) = direction {
            style.direction = Some(direction.value);
        }
        let mut text_decoration =
            self.css
                .element_text_decoration(&selector, &self.frames, &variables);
        if let Some(inline) = inline_text_decoration(tag, &variables)
            && text_decoration.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            text_decoration = Some(inline);
        }
        if let Some(decoration) = text_decoration {
            style.text_decoration.include(decoration.value);
        }
        let mut text_transform =
            self.css
                .element_text_transform(&selector, &self.frames, &variables);
        if let Some(inline) = inline_text_transform(tag, &variables)
            && text_transform.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            text_transform = Some(inline);
        }
        if let Some(text_transform) = text_transform {
            style.text_transform = text_transform.value;
        }
        let mut alignment = self
            .css
            .element_alignment(&selector, &self.frames, &variables);
        if let Some(inline) = inline_alignment(tag, &variables)
            && alignment.is_none_or(|(_, important)| !important || inline.1)
        {
            alignment = Some(inline);
        }
        if let Some((alignment, _)) = alignment {
            style.alignment = Some(alignment);
        }
        let mut alignment_last =
            self.css
                .element_alignment_last(&selector, &self.frames, &variables);
        if let Some(inline) = inline_text_align_last(tag, &variables)
            && alignment_last.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            alignment_last = Some(inline);
        }
        if let Some(alignment_last) = alignment_last
            && alignment_last.value != TextAlignLast::Inherit
        {
            style.alignment_last = Some(alignment_last.value);
        }
        let mut text_indent = self
            .css
            .element_text_indent(&selector, &self.frames, &variables);
        if let Some(inline) = inline_text_indent(tag, &variables)
            && text_indent.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            text_indent = Some(inline);
        }
        if let Some(text_indent) = text_indent {
            style.text_indent = Some(text_indent.value);
        }
        let mut font_size = self
            .css
            .element_font_size(&selector, &self.frames, &variables);
        if let Some(inline) = inline_font_size(tag, &variables)
            && font_size.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            font_size = Some(inline);
        }
        if let Some(font_size) = font_size {
            style.font_scale = apply_font_size(style.font_scale, font_size.value);
        }
        let mut vertical_align =
            self.css
                .element_vertical_align(&selector, &self.frames, &variables);
        if let Some(inline) = inline_vertical_align(tag, &variables)
            && vertical_align.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            vertical_align = Some(inline);
        }
        if let Some(vertical_align) = vertical_align {
            style.baseline_shift = vertical_shift_for(
                parent_style.baseline_shift,
                parent_style.font_scale,
                style.font_scale,
                vertical_align.value,
            );
        }
        let mut line_height = self
            .css
            .element_line_height(&selector, &self.frames, &variables);
        if let Some(inline) = inline_line_height(tag, &variables)
            && line_height.is_none_or(|stylesheet| !stylesheet.important || inline.important)
        {
            line_height = Some(inline);
        }
        if let Some(line_height) = line_height {
            style.line_height = Some(resolve_line_height(style.font_scale, line_height.value));
        }
        if style.text_indent.is_some() && block_spacing_element(tag.name.as_ref()) {
            style.text_indent_scope = self.next_text_indent_scope;
            self.next_text_indent_scope = self.next_text_indent_scope.saturating_add(1);
        }
        let mut borders = self
            .css
            .element_block_borders(&selector, &self.frames, &variables);
        for (edge, inline) in borders
            .iter_mut()
            .zip(inline_block_borders(tag, &variables))
        {
            if let Some(inline) = inline.width
                && edge
                    .width
                    .is_none_or(|value| !value.important || inline.important)
            {
                edge.width = Some(inline);
            }
            if let Some(inline) = inline.style
                && edge
                    .style
                    .is_none_or(|value| !value.important || inline.important)
            {
                edge.style = Some(inline);
            }
            if let Some(inline) = inline.color
                && edge
                    .color
                    .is_none_or(|value| !value.important || inline.important)
            {
                edge.color = Some(inline);
            }
        }
        let resolved_borders = borders.map(|edge| edge.resolve(style.color.unwrap_or(0)));
        let inline_border_scope = if block_margins {
            None
        } else {
            let mut margins = self
                .css
                .element_block_margins(&selector, &self.frames, &variables);
            for (edge, inline) in margins
                .iter_mut()
                .zip(inline_block_margins(tag, &variables))
            {
                if let Some(inline) = inline
                    && edge.is_none_or(|stylesheet| !stylesheet.important || inline.important)
                {
                    *edge = Some(inline);
                }
            }
            let margins = margins.map(|edge| edge.map(|value| value.value));
            let mut padding = self
                .css
                .element_block_padding(&selector, &self.frames, &variables);
            for (edge, inline) in padding
                .iter_mut()
                .zip(inline_block_padding(tag, &variables))
            {
                if let Some(inline) = inline
                    && edge.is_none_or(|stylesheet| !stylesheet.important || inline.important)
                {
                    *edge = Some(inline);
                }
            }
            let padding = padding.map(|edge| edge.map(|value| value.value));
            (resolved_borders.iter().any(Option::is_some)
                || margins.iter().any(Option::is_some)
                || padding.iter().any(Option::is_some))
            .then_some((offset, resolved_borders, margins, padding, style.direction))
        };
        if block_margins {
            let mut margins = self
                .css
                .element_block_margins(&selector, &self.frames, &variables);
            let inline_margins = inline_block_margins(tag, &variables);
            for (margin, inline) in margins.iter_mut().zip(inline_margins) {
                if let Some(inline) = inline
                    && margin.is_none_or(|stylesheet| !stylesheet.important || inline.important)
                {
                    *margin = Some(inline);
                }
            }
            style.margin_top = margins[0].map(|value| value.value);
            style.margin_right = margins[1].map(|value| value.value);
            style.margin_bottom = margins[2].map(|value| value.value);
            style.margin_left = margins[3].map(|value| value.value);
            let mut padding = self
                .css
                .element_block_padding(&selector, &self.frames, &variables);
            let inline_padding = inline_block_padding(tag, &variables);
            for (edge, inline) in padding.iter_mut().zip(inline_padding) {
                if let Some(inline) = inline
                    && edge.is_none_or(|stylesheet| !stylesheet.important || inline.important)
                {
                    *edge = Some(inline);
                }
            }
            style.padding_top = padding[0].map(|value| value.value);
            style.padding_right = padding[1].map(|value| value.value);
            style.padding_bottom = padding[2].map(|value| value.value);
            style.padding_left = padding[3].map(|value| value.value);
            if padding.iter().any(Option::is_some) {
                style.padding_context_depth = style.padding_context_depth.saturating_add(1);
            }
            if margins.iter().any(|margin| margin.is_some())
                || padding.iter().any(|edge| edge.is_some())
                || resolved_borders.iter().any(Option::is_some)
            {
                style.block_scope = self.next_block_scope;
                self.next_block_scope = self.next_block_scope.saturating_add(1);
            }
            // `border_scope` is captured below after all computed style fields
            // have been resolved.
            style.block_borders = resolved_borders;
        }
        if let Some(index) = list_item_parent {
            let marker = match self.frames[index].list.as_mut() {
                Some(List::Ordered { next }) => {
                    let current = number("value").unwrap_or(*next);
                    *next = current.saturating_add(1);
                    style
                        .list_style_type
                        .unwrap_or(ListMarkerStyle::Decimal)
                        .marker(current)
                }
                Some(List::Unordered) => style
                    .list_style_type
                    .unwrap_or(ListMarkerStyle::Disc)
                    .marker(0),
                None => None,
            };
            style.item = Some((self.next_item, marker));
            style.item_marker_image = style.list_style_image;
            self.next_item += 1;
        }
        let list = match tag.name.as_ref() {
            "ol" => Some(List::Ordered {
                next: number("start").unwrap_or(1),
            }),
            "ul" => Some(List::Unordered),
            _ => None,
        };
        if matches!(tag.name.as_ref(), "blockquote" | "dd")
            || (list.is_some() && style.item.is_some())
        {
            style.indent = style.indent.saturating_add(1);
        }
        let padding_edges = [
            style.padding_top,
            style.padding_right,
            style.padding_bottom,
            style.padding_left,
        ];
        let padding_scope = (block_margins && padding_edges.iter().any(Option::is_some))
            .then_some((offset, padding_edges));
        let border_scope = (block_margins && style.block_borders.iter().any(Option::is_some))
            .then_some((offset, style.block_borders));
        self.frames.push(Frame {
            name: tag.name.clone(),
            selector,
            variables,
            style,
            list,
            padding_scope,
            border_scope,
            inline_border_scope,
        });
    }

    /// Apply display filtering and inherited CSS casing before visible text
    /// normalization, remapping parser offsets so links and image anchors stay
    /// attached when content is removed or Unicode casing expands a character.
    fn transform_source_text(&mut self, source: &str) -> Option<String> {
        let has_hidden_content =
            self.root.hidden || self.transitions.iter().any(|(_, style)| style.hidden);
        let has_text_transform = self.root.text_transform != TextTransform::None
            || self
                .transitions
                .iter()
                .any(|(_, style)| style.text_transform != TextTransform::None);
        if !has_hidden_content && !has_text_transform {
            return None;
        }

        let mut transformed = String::with_capacity(source.len());
        let mut remapped_offsets = vec![0; source.len().saturating_add(1)];
        let mut remapped_transitions = Vec::with_capacity(self.transitions.len());
        let mut transitions = self.transitions.iter().peekable();
        let mut style = self.root;
        let root_language = self.root.language;
        let case_locale = |style: Style| {
            style
                .language
                .or(root_language)
                .map(|language| language.as_str().parse())
                .unwrap_or_else(|| "und".parse())
        };
        let mut locale = case_locale(style);
        let mapper = icu_casemap::CaseMapper::new();
        let capitalize = self.root.text_transform == TextTransform::Capitalize
            || self
                .transitions
                .iter()
                .any(|(_, style)| style.text_transform == TextTransform::Capitalize);
        let has_lowercase = self.root.text_transform == TextTransform::Lowercase
            || self
                .transitions
                .iter()
                .any(|(_, style)| style.text_transform == TextTransform::Lowercase);
        let has_uppercase = self.root.text_transform == TextTransform::Uppercase
            || self
                .transitions
                .iter()
                .any(|(_, style)| style.text_transform == TextTransform::Uppercase);
        let mut visible_source = String::with_capacity(source.len());
        let mut visible_offsets = Vec::new();
        let mut visible_lithuanian_lowercase = Vec::new();
        let mut visible_lithuanian_uppercase = Vec::new();
        let mut visible_turkic_lowercase = Vec::new();
        let mut visibility_style = self.root;
        let mut visibility_transitions = self.transitions.iter().peekable();
        for (offset, character) in source.char_indices() {
            while visibility_transitions
                .peek()
                .is_some_and(|(at, _)| *at <= offset)
            {
                visibility_style = visibility_transitions.next().unwrap().1;
            }
            if !visibility_style.hidden {
                visible_offsets.push((visible_source.len(), offset));
                visible_source.push(character);
                let language = visibility_style.language.or(root_language);
                visible_lithuanian_lowercase.push(
                    visibility_style.text_transform == TextTransform::Lowercase
                        && language.is_some_and(|language| {
                            language
                                .as_str()
                                .split(|character| matches!(character, '-' | '_'))
                                .next()
                                .is_some_and(|language| language.eq_ignore_ascii_case("lt"))
                        }),
                );
                visible_lithuanian_uppercase.push(
                    visibility_style.text_transform == TextTransform::Uppercase
                        && language.is_some_and(|language| {
                            language
                                .as_str()
                                .split(|character| matches!(character, '-' | '_'))
                                .next()
                                .is_some_and(|language| language.eq_ignore_ascii_case("lt"))
                        }),
                );
                visible_turkic_lowercase.push(
                    visibility_style.text_transform == TextTransform::Lowercase
                        && language.is_some_and(|language| {
                            language
                                .as_str()
                                .split(|character| matches!(character, '-' | '_'))
                                .next()
                                .is_some_and(|language| {
                                    language.eq_ignore_ascii_case("tr")
                                        || language.eq_ignore_ascii_case("az")
                                })
                        }),
                );
            }
        }
        let mut lithuanian_dot_offsets =
            lithuanian_more_above_offsets(&visible_source, &visible_lithuanian_lowercase)
                .into_iter()
                .filter_map(|visible_offset| {
                    visible_offsets
                        .binary_search_by_key(&visible_offset, |(visible, _)| *visible)
                        .ok()
                        .map(|index| visible_offsets[index].1)
                })
                .peekable();
        let mut lithuanian_removed_dot = (if has_uppercase {
            lithuanian_after_soft_dotted_offsets(&visible_source, &visible_lithuanian_uppercase)
        } else {
            Vec::new()
        })
        .into_iter()
        .filter_map(|visible_offset| {
            visible_offsets
                .binary_search_by_key(&visible_offset, |(visible, _)| *visible)
                .ok()
                .map(|index| visible_offsets[index].1)
        })
        .peekable();
        let (mut turkic_dotted_i, mut turkic_removed_dot) =
            turkic_dot_mappings(&visible_source, &visible_turkic_lowercase);
        let remap_visible_offsets = |offsets: Vec<usize>| {
            offsets
                .into_iter()
                .filter_map(|visible_offset| {
                    visible_offsets
                        .binary_search_by_key(&visible_offset, |(visible, _)| *visible)
                        .ok()
                        .map(|index| visible_offsets[index].1)
                })
                .collect::<Vec<_>>()
        };
        turkic_dotted_i = remap_visible_offsets(turkic_dotted_i);
        turkic_removed_dot = remap_visible_offsets(turkic_removed_dot);
        let mut turkic_dotted_i = turkic_dotted_i.into_iter().peekable();
        let mut turkic_removed_dot = turkic_removed_dot.into_iter().peekable();
        // Unicode lowercasing of Greek capital sigma depends on the surrounding
        // visible cased text. ICU's scalar mapping cannot see that context, so
        // retain the final-sigma source offsets before applying scalar mappings.
        let mut final_sigma_offsets = Vec::new();
        if has_lowercase && visible_source.contains('Σ') {
            use icu_properties::{
                CodePointSetData,
                props::{CaseIgnorable, Cased},
            };

            let cased = CodePointSetData::new::<Cased>();
            let case_ignorable = CodePointSetData::new::<CaseIgnorable>();
            let mut preceding_cased = false;
            let mut sigma_context = Vec::new();
            for (offset, character) in visible_source.char_indices() {
                if character == 'Σ' {
                    sigma_context.push((offset, preceding_cased));
                }
                if !case_ignorable.contains(character) {
                    preceding_cased = cased.contains(character);
                }
            }

            let mut following_cased = false;
            let mut sigma_index = sigma_context.len();
            for (offset, character) in visible_source.char_indices().rev() {
                if character == 'Σ' {
                    sigma_index -= 1;
                    if sigma_context[sigma_index].1 && !following_cased {
                        final_sigma_offsets.push(offset);
                    }
                }
                if !case_ignorable.contains(character) {
                    following_cased = cased.contains(character);
                }
            }
            final_sigma_offsets.reverse();
            final_sigma_offsets = final_sigma_offsets
                .into_iter()
                .filter_map(|visible_offset| {
                    visible_offsets
                        .binary_search_by_key(&visible_offset, |(visible, _)| *visible)
                        .ok()
                        .map(|index| visible_offsets[index].1)
                })
                .collect();
        }
        let mut final_sigma_index = 0;
        let mut capitalize_starts = vec![false; if capitalize { source.len() } else { 0 }];
        if capitalize {
            for word in crate::selection::word_ranges(&visible_source) {
                if let Ok(index) =
                    visible_offsets.binary_search_by_key(&word.start, |(visible, _)| *visible)
                    && let Some(start) = capitalize_starts.get_mut(visible_offsets[index].1)
                {
                    *start = true;
                }
            }
        }

        for (offset, character) in source.char_indices() {
            while transitions.peek().is_some_and(|(at, _)| *at <= offset) {
                let (at, next_style) = transitions.next().unwrap();
                style = *next_style;
                locale = case_locale(style);
                remapped_transitions.push((transformed.len(), style));
                remapped_offsets[*at..=offset].fill(transformed.len());
            }

            let start = transformed.len();
            remapped_offsets[offset..offset + character.len_utf8()].fill(start);
            if style.hidden {
                remapped_offsets[offset + character.len_utf8()] = transformed.len();
                continue;
            }
            if turkic_removed_dot
                .peek()
                .is_some_and(|dot_offset| *dot_offset == offset)
            {
                remapped_offsets[offset + character.len_utf8()] = transformed.len();
                turkic_removed_dot.next();
                continue;
            }
            if lithuanian_removed_dot
                .peek()
                .is_some_and(|dot_offset| *dot_offset == offset)
            {
                remapped_offsets[offset + character.len_utf8()] = transformed.len();
                lithuanian_removed_dot.next();
                continue;
            }
            let final_sigma = if character == 'Σ'
                && final_sigma_offsets.get(final_sigma_index) == Some(&offset)
            {
                final_sigma_index += 1;
                true
            } else {
                false
            };
            match style.text_transform {
                TextTransform::Uppercase | TextTransform::Lowercase => {
                    if style.text_transform == TextTransform::Lowercase
                        && character == 'I'
                        && turkic_dotted_i
                            .peek()
                            .is_some_and(|i_offset| *i_offset == offset)
                    {
                        transformed.push('i');
                        turkic_dotted_i.next();
                    } else if style.text_transform == TextTransform::Lowercase
                        && character == 'Σ'
                        && final_sigma
                    {
                        transformed.push('ς');
                    } else {
                        let mut encoded = [0; 4];
                        let scalar = character.encode_utf8(&mut encoded);
                        let mapped = locale.as_ref().ok().map(|locale| {
                            if style.text_transform == TextTransform::Uppercase {
                                mapper.uppercase_to_string(scalar, locale)
                            } else {
                                mapper.lowercase_to_string(scalar, locale)
                            }
                        });
                        if let Some(mapped) = mapped {
                            transformed.push_str(mapped.as_ref());
                        } else if style.text_transform == TextTransform::Uppercase {
                            transformed.extend(character.to_uppercase());
                        } else {
                            transformed.extend(character.to_lowercase());
                        }
                    }
                }
                TextTransform::Capitalize if capitalize_starts[offset] => {
                    let mut encoded = [0; 4];
                    let scalar = character.encode_utf8(&mut encoded);
                    if let Some(locale) = locale.as_ref().ok() {
                        transformed.push_str(mapper.uppercase_to_string(scalar, locale).as_ref());
                    } else {
                        transformed.extend(character.to_uppercase());
                    }
                }
                // Pinned CRE accepts this value but intentionally leaves the
                // source text unchanged to avoid altering CJK rendering.
                TextTransform::FullWidth => transformed.push(character),
                _ => transformed.push(character),
            }
            if lithuanian_dot_offsets
                .peek()
                .is_some_and(|lithuanian_offset| *lithuanian_offset == offset)
            {
                transformed.push('\u{0307}');
                lithuanian_dot_offsets.next();
            }
            remapped_offsets[offset + character.len_utf8()] = transformed.len();
        }

        while let Some((at, next_style)) = transitions.next() {
            style = *next_style;
            remapped_transitions.push((transformed.len(), style));
            remapped_offsets[*at..].fill(transformed.len());
        }

        let remap = |offset: usize| remapped_offsets[offset.min(source.len())];
        for link in &mut self.links {
            link.range = remap(link.range.start)..remap(link.range.end);
        }
        if let Some((start, _)) = self.open_link.as_mut() {
            *start = remap(*start);
        }
        self.links.retain(|link| link.range.start < link.range.end);
        for (offset, ..) in &mut self.images {
            *offset = remap(*offset);
        }
        for (range, _) in &mut self.block_paddings {
            range.start = remap(range.start);
            range.end = remap(range.end);
        }
        self.block_paddings
            .retain(|(range, _)| range.start < range.end);
        for (range, _) in &mut self.block_borders {
            range.start = remap(range.start);
            range.end = remap(range.end);
        }
        self.block_borders
            .retain(|(range, _)| range.start < range.end);
        for (range, _, _, _, _) in &mut self.inline_borders {
            range.start = remap(range.start);
            range.end = remap(range.end);
        }
        self.inline_borders
            .retain(|(range, _, _, _, _)| range.start < range.end);
        self.transitions = remapped_transitions;
        Some(transformed)
    }

    pub(super) fn finish(mut self, text: &str) -> (String, Article) {
        self.close_padding_frames(0, text.len());
        self.close_border_frames(0, text.len());
        self.close_inline_border_frames(0, text.len());
        if self.overflow {
            let transformed_text = self.transform_source_text(text);
            return (
                super::display_text(transformed_text.as_deref().unwrap_or(text)),
                Article::default(),
            );
        }
        let transformed_text = self.transform_source_text(text);
        let text = transformed_text.as_deref().unwrap_or(text);
        self.close_link(text.len());
        let mut output = String::new();
        let mut paragraphs = Vec::new();
        let mut links: Vec<Link> = Vec::new();
        let mut images = Vec::new();
        let mut text_decorations = Vec::new();
        let mut text_backgrounds = Vec::new();
        let mut text_colors = Vec::new();
        let mut text_weights = Vec::new();
        let mut text_italics = Vec::new();
        let mut text_font_scales = Vec::new();
        let mut text_baseline_shifts = Vec::new();
        let mut source_visible_ranges = Vec::new();
        let mut source_images = self.images.into_iter().peekable();
        let mut last = None;
        let mut source_links = self.links.into_iter().enumerate().peekable();
        let mut marked = BTreeSet::new();
        let mut transitions = self.transitions.into_iter().peekable();
        let mut style = self.root;
        let mut has_output_line = false;
        let mut last_text_indent_scope = None;
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            let line_offset = start;
            let line_end = line_offset + line.len();
            let first = start + line.len() - line.trim_start().len();
            start += line.len();
            while transitions
                .peek()
                .is_some_and(|event| event.0 <= line_offset)
            {
                style = transitions.next().unwrap().1;
            }
            let line_start_style = style;
            while transitions.peek().is_some_and(|event| event.0 <= first) {
                style = transitions.next().unwrap().1;
            }
            let line_style = style;
            let mut visible_positions = Vec::new();
            let mut map_source = |source: usize, visible: Range<usize>| {
                let at = line_offset + source;
                visible_positions.push((at, visible.start));
                source_visible_ranges.push((at, visible.clone()));
                while source_links
                    .peek()
                    .is_some_and(|(_, link)| link.range.end <= at)
                {
                    source_links.next();
                }
                let Some((index, link)) = source_links
                    .peek()
                    .filter(|(_, link)| link.range.contains(&at))
                else {
                    return;
                };
                if last == Some(*index) {
                    links.last_mut().unwrap().range.end = visible.end;
                } else {
                    links.push(Link {
                        range: visible,
                        target: link.target.clone(),
                    });
                    last = Some(*index);
                }
            };
            let preserve_whitespace =
                line_start_style.preserve_whitespace || line_style.preserve_whitespace;
            let range = if preserve_whitespace {
                Some(super::push_preformatted_display_line(
                    &mut output,
                    line,
                    has_output_line,
                    &mut map_source,
                ))
            } else {
                super::push_display_line_with_previous(
                    &mut output,
                    line,
                    has_output_line,
                    &mut map_source,
                )
            };
            drop(map_source);
            let Some(range) = range else {
                while transitions.peek().is_some_and(|event| event.0 < line_end) {
                    style = transitions.next().unwrap().1;
                }
                while source_images
                    .peek()
                    .is_some_and(|(offset, _, _, _)| *offset <= line_offset + line.len())
                {
                    let (_, resource, size, background) = source_images.next().unwrap();
                    images.push(Image {
                        offset: output.len(),
                        resource,
                        bitmap: None,
                        width: size.width,
                        height: size.height,
                        background,
                    });
                }
                continue;
            };
            has_output_line |= range.start < range.end;
            let mut source_style = line_style;
            let mut source_cursor = first;
            while transitions.peek().is_some_and(|event| event.0 < line_end) {
                let (at, next_style) = transitions.next().unwrap();
                if source_cursor < at
                    && !source_style.background_block
                    && let Some(gray) = source_style.background
                {
                    push_text_background(
                        &mut text_backgrounds,
                        source_cursor..at,
                        gray,
                        &visible_positions,
                        &output,
                    );
                }
                if source_cursor < at && source_style.text_decoration != line_style.text_decoration
                {
                    push_text_decoration(
                        &mut text_decorations,
                        source_cursor..at,
                        source_style.text_decoration,
                        &visible_positions,
                        &output,
                    );
                }
                if source_cursor < at && source_style.color != line_style.color {
                    if let Some(ink) = source_style.color {
                        push_text_color(
                            &mut text_colors,
                            source_cursor..at,
                            ink,
                            &visible_positions,
                            &output,
                        );
                    }
                }
                if source_cursor < at && source_style.bold != line_style.bold {
                    push_text_weight(
                        &mut text_weights,
                        source_cursor..at,
                        source_style.bold,
                        &visible_positions,
                        &output,
                    );
                }
                if source_cursor < at && source_style.italic != line_style.italic {
                    push_text_italic(
                        &mut text_italics,
                        source_cursor..at,
                        source_style.italic,
                        &visible_positions,
                        &output,
                    );
                }
                if source_cursor < at && source_style.font_scale != line_style.font_scale {
                    push_text_font_scale(
                        &mut text_font_scales,
                        source_cursor..at,
                        source_style.font_scale,
                        &visible_positions,
                        &output,
                    );
                }
                if source_cursor < at && source_style.baseline_shift != line_style.baseline_shift {
                    push_text_baseline_shift(
                        &mut text_baseline_shifts,
                        source_cursor..at,
                        source_style.baseline_shift,
                        &visible_positions,
                        &output,
                    );
                }
                source_style = next_style;
                source_cursor = at;
            }
            if source_cursor < line_end
                && !source_style.background_block
                && let Some(gray) = source_style.background
            {
                push_text_background(
                    &mut text_backgrounds,
                    source_cursor..line_end,
                    gray,
                    &visible_positions,
                    &output,
                );
            }
            if source_cursor < line_end
                && source_style.text_decoration != line_style.text_decoration
            {
                push_text_decoration(
                    &mut text_decorations,
                    source_cursor..line_end,
                    source_style.text_decoration,
                    &visible_positions,
                    &output,
                );
            }
            if source_cursor < line_end && source_style.color != line_style.color {
                if let Some(ink) = source_style.color {
                    push_text_color(
                        &mut text_colors,
                        source_cursor..line_end,
                        ink,
                        &visible_positions,
                        &output,
                    );
                }
            }
            if source_cursor < line_end && source_style.bold != line_style.bold {
                push_text_weight(
                    &mut text_weights,
                    source_cursor..line_end,
                    source_style.bold,
                    &visible_positions,
                    &output,
                );
            }
            if source_cursor < line_end && source_style.italic != line_style.italic {
                push_text_italic(
                    &mut text_italics,
                    source_cursor..line_end,
                    source_style.italic,
                    &visible_positions,
                    &output,
                );
            }
            if source_cursor < line_end && source_style.font_scale != line_style.font_scale {
                push_text_font_scale(
                    &mut text_font_scales,
                    source_cursor..line_end,
                    source_style.font_scale,
                    &visible_positions,
                    &output,
                );
            }
            if source_cursor < line_end && source_style.baseline_shift != line_style.baseline_shift
            {
                push_text_baseline_shift(
                    &mut text_baseline_shifts,
                    source_cursor..line_end,
                    source_style.baseline_shift,
                    &visible_positions,
                    &output,
                );
            }
            style = source_style;
            while source_images
                .peek()
                .is_some_and(|(offset, _, _, _)| *offset <= line_offset + line.len())
            {
                let (source, resource, size, background) = source_images.next().unwrap();
                let offset = visible_positions
                    .iter()
                    .find(|(at, _)| *at >= source)
                    .map_or(range.end, |(_, visible)| *visible);
                images.push(Image {
                    offset,
                    resource,
                    bitmap: None,
                    width: size.width,
                    height: size.height,
                    background,
                });
            }
            let has_block_box = self.block_paddings.iter().any(|(scope, edges)| {
                scope.start < line_end
                    && line_offset < scope.end
                    && edges.iter().any(Option::is_some)
            }) || self.block_borders.iter().any(|(scope, edges)| {
                scope.start < line_end
                    && line_offset < scope.end
                    && edges.iter().any(Option::is_some)
            });
            if ((range.is_empty() || line_style == Style::default())
                && !preserve_whitespace
                && !has_block_box)
                || paragraphs.len() >= MAX_PARAGRAPHS
            {
                continue;
            }
            let text_indent = (last_text_indent_scope != Some(line_style.text_indent_scope))
                .then_some(line_style.text_indent)
                .flatten();
            last_text_indent_scope = Some(line_style.text_indent_scope);
            let item_marker = line_style.item.and_then(|(id, marker)| {
                marked
                    .insert(id)
                    .then_some((marker, line_style.item_marker_image))
            });
            paragraphs.push(Paragraph {
                range,
                block_scope: line_style.block_scope,
                preserve_whitespace,
                indent: line_style.indent,
                list_item: line_style.item.is_some(),
                marker: item_marker.and_then(|(marker, _)| marker),
                marker_image: item_marker.and_then(|(_, image)| image),
                marker_position: line_style.list_style_position,
                direction: line_style.direction,
                text_decoration: line_style.text_decoration,
                background: line_style
                    .background_block
                    .then_some(line_style.background)
                    .flatten(),
                color: line_style.color,
                bold: line_style.bold,
                italic: line_style.italic,
                language: line_style.language,
                alignment: line_style.alignment,
                alignment_last: line_style.alignment_last,
                baseline_shift: line_style.baseline_shift,
                text_indent,
                margin_top: line_style.margin_top,
                margin_right: line_style.margin_right,
                margin_bottom: line_style.margin_bottom,
                margin_left: line_style.margin_left,
                font_scale: line_style.font_scale,
                line_height: line_style.line_height,
            });
        }
        for (_, resource, size, background) in source_images {
            images.push(Image {
                offset: output.len(),
                resource,
                bitmap: None,
                width: size.width,
                height: size.height,
                background,
            });
        }
        for link in &mut links {
            let visible = &output[link.range.clone()];
            let leading = visible.len() - visible.trim_start().len();
            let trimmed_len = visible.trim().len();
            link.range = link.range.start.saturating_add(leading)
                ..link.range.start.saturating_add(leading + trimmed_len);
        }
        links.retain(|link| link.range.start < link.range.end);
        let block_paddings = self
            .block_paddings
            .into_iter()
            .filter_map(|(source_range, [top, right, bottom, left])| {
                let mut visible_start = None;
                let mut visible_end = 0;
                for (source, visible) in &source_visible_ranges {
                    if source_range.contains(source) && visible.start < visible.end {
                        visible_start = Some(
                            visible_start
                                .map_or(visible.start, |start: usize| start.min(visible.start)),
                        );
                        visible_end = visible_end.max(visible.end);
                    }
                }
                let start = visible_start?;
                let range = start..visible_end;
                (range.start < range.end).then_some(BlockPadding {
                    range,
                    top,
                    right,
                    bottom,
                    left,
                })
            })
            .collect();
        let block_borders = self
            .block_borders
            .into_iter()
            .filter_map(|(source_range, edges)| {
                let mut visible_start = None;
                let mut visible_end = 0;
                for (source, visible) in &source_visible_ranges {
                    if source_range.contains(source) && visible.start < visible.end {
                        visible_start = Some(
                            visible_start
                                .map_or(visible.start, |start: usize| start.min(visible.start)),
                        );
                        visible_end = visible_end.max(visible.end);
                    }
                }
                let start = visible_start?;
                let range = start..visible_end;
                (range.start < range.end).then_some(BlockBorder { range, edges })
            })
            .collect();
        let mut inline_borders: Vec<_> = self
            .inline_borders
            .into_iter()
            .filter_map(|(source_range, edges, margins, padding, direction)| {
                let mut visible_start = None;
                let mut visible_end = 0;
                for (source, visible) in &source_visible_ranges {
                    if source_range.contains(source) && visible.start < visible.end {
                        visible_start = Some(
                            visible_start
                                .map_or(visible.start, |start: usize| start.min(visible.start)),
                        );
                        visible_end = visible_end.max(visible.end);
                    }
                }
                let start = visible_start?;
                let range = start..visible_end;
                (range.start < range.end).then_some(InlineBorderSpan {
                    range,
                    edges,
                    margins,
                    padding,
                    direction,
                })
            })
            .collect();
        inline_borders.sort_by_key(|border| std::cmp::Reverse(border.range.len()));
        (
            output,
            Article {
                paragraphs,
                links,
                images,
                marker_images: self
                    .marker_images
                    .into_iter()
                    .map(|resource| MarkerImage {
                        resource,
                        bitmap: None,
                    })
                    .collect(),
                text_decorations,
                text_backgrounds,
                text_colors,
                text_weights,
                text_italics,
                text_font_scales,
                text_baseline_shifts,
                block_paddings,
                block_borders,
                inline_borders,
            },
        )
    }
}

#[cfg(test)]
mod vertical_align_tests {
    use super::{VerticalAlign, VerticalOffset, parse_vertical_align};

    #[test]
    fn vertical_align_keywords_and_signed_units_parse() {
        for (value, expected) in [
            ("baseline", VerticalAlign::Baseline),
            ("super", VerticalAlign::Super),
            ("sub", VerticalAlign::Sub),
            ("middle", VerticalAlign::Middle),
            ("top", VerticalAlign::Top),
            ("bottom", VerticalAlign::Bottom),
            ("text-top", VerticalAlign::TextTop),
            ("text-bottom", VerticalAlign::TextBottom),
            (
                "-1.25px",
                VerticalAlign::Offset(VerticalOffset::Pixels(-125)),
            ),
            ("0.5em", VerticalAlign::Offset(VerticalOffset::Em(5_000))),
            (
                "1.25rem",
                VerticalAlign::Offset(VerticalOffset::Rem(12_500)),
            ),
            (
                "-12.5%",
                VerticalAlign::Offset(VerticalOffset::Percent(-1_250)),
            ),
        ] {
            assert_eq!(parse_vertical_align(value), Some(expected), "{value}");
        }
        assert_eq!(parse_vertical_align("1"), None);
        assert_eq!(parse_vertical_align("1001px"), None);
    }

    #[test]
    fn vertical_align_calc_sums_bounded_css_lengths() {
        assert_eq!(
            parse_vertical_align("calc(1em + 2px - 5%)"),
            Some(VerticalAlign::Offset(VerticalOffset::Calc {
                pixels: 200,
                em: 10_000,
                rem: 0,
                percent: -500,
            }))
        );
        assert_eq!(
            parse_vertical_align("calc(1rem - 0.5em + 2px)"),
            Some(VerticalAlign::Offset(VerticalOffset::Calc {
                pixels: 200,
                em: -5_000,
                rem: 10_000,
                percent: 0,
            }))
        );
        assert_eq!(
            parse_vertical_align("calc(1em * 2 / 4)"),
            Some(VerticalAlign::Offset(VerticalOffset::Calc {
                pixels: 0,
                em: 5_000,
                rem: 0,
                percent: 0,
            }))
        );
        assert_eq!(
            parse_vertical_align("calc(calc(1em + 2px) * 2)"),
            Some(VerticalAlign::Offset(VerticalOffset::Calc {
                pixels: 400,
                em: 20_000,
                rem: 0,
                percent: 0,
            }))
        );
    }

    #[test]
    fn vertical_align_calc_rejects_unsupported_or_unbounded_expressions() {
        assert_eq!(parse_vertical_align("calc(1em * 2px)"), None);
        assert_eq!(parse_vertical_align("calc(1em / 0)"), None);
        assert_eq!(parse_vertical_align("calc(1em+2px)"), None);
        assert_eq!(parse_vertical_align("calc(1001px)"), None);
        assert_eq!(parse_vertical_align("calc(1em - -2px)"), None);
    }
}
