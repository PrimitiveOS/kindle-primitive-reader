//! Bounded presentation-MathML layout for reflowable books.
//!
//! Formulas are converted to self-contained SVG paths, then use Reader's existing bounded
//! SVG-to-e-ink image pipeline. A configured Math-role font may provide OpenType MATH metrics;
//! bundled STIX Two Math supplies the consistent fallback.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) const MATH_FONT: &[u8] = include_bytes!("../assets/fonts/STIXTwoMath-Regular.ttf");
const MATHML_NAMESPACE: &str = "http://www.w3.org/1998/Math/MathML";
const MAX_MATHML_BYTES: usize = 64 * 1024;
const MAX_NORMALIZED_MATHML_BYTES: usize = 512 * 1024;
const MAX_MATHML_NODES: usize = 8 * 1024;
const MAX_MATHML_DEPTH: usize = 64;
const MAX_LAYOUT_ITEMS: usize = 2 * 1024;
const MAX_LAYOUT_EXTENT: f32 = 32_768.0;
const MAX_SVG_BYTES: usize = crate::svg_image::MAX_SVG_BYTES;
const MAX_ALT_BYTES: usize = 128;
const MAX_CUSTOM_FONT_BYTES: u64 = 64 * 1024 * 1024;
const MENCLOSE_MARKER: formulary::Color = formulary::Color {
    r: 0x7d,
    g: 0x31,
    b: 0xe9,
    a: 0,
};
const MENCLOSE_BORDER_MARKER: formulary::Color = formulary::Color {
    r: 0x12,
    g: 0xd3,
    b: 0x6a,
    a: 0,
};
const MENCLOSE_MARKER_SIZE: f32 = 13.579;

/// User-selected Math-role font, loaded lazily only when the chapter has MathML.
#[derive(Clone)]
pub(crate) enum MathFontSource {
    File { path: PathBuf, face_index: u32 },
    Snapshot { bytes: Arc<[u8]>, face_index: u32 },
}

impl MathFontSource {
    pub(crate) fn load(&self) -> Option<(Arc<[u8]>, u32)> {
        let (bytes, face_index) = match self {
            Self::File { path, face_index } => {
                let metadata = std::fs::metadata(path).ok()?;
                if !metadata.is_file()
                    || metadata.len() == 0
                    || metadata.len() > MAX_CUSTOM_FONT_BYTES
                {
                    return None;
                }
                let bytes = std::fs::read(path).ok()?;
                if bytes.len() as u64 != metadata.len() {
                    return None;
                }
                (Arc::<[u8]>::from(bytes), *face_index)
            }
            Self::Snapshot { bytes, face_index } => {
                if bytes.is_empty() || bytes.len() as u64 > MAX_CUSTOM_FONT_BYTES {
                    return None;
                }
                (Arc::clone(bytes), *face_index)
            }
        };
        Some((bytes, face_index))
    }
}

/// Lay out a presentation MathML root with OpenType MATH data and return its outlined SVG.
///
/// The byte, node, depth, layout-item, extent and output bounds prevent a hostile or accidental
/// giant formula from consuming an unbounded amount of memory or raster time.
pub(crate) fn render_to_svg(markup: &str, font_size: f32) -> crate::Result<String> {
    render_to_svg_with_font(markup, font_size, None)
}

pub(crate) fn render_to_svg_with_font(
    markup: &str,
    font_size: f32,
    math_font: Option<(&[u8], u32)>,
) -> crate::Result<String> {
    render_formula(markup, font_size, math_font).map(|(svg, _)| svg)
}

/// Where the formula's baseline lies in its rendered SVG, as a fraction of the
/// SVG's height from the top. Inline formulas sit on the text baseline there,
/// so a fraction's denominator hangs below the line as in CREngine.
pub(crate) fn baseline_fraction(
    markup: &str,
    font_size: f32,
    math_font: Option<(&[u8], u32)>,
) -> Option<f32> {
    render_formula(markup, font_size, math_font)
        .ok()
        .map(|(_, fraction)| fraction)
}

/// `formulary`'s SVG keeps this margin around the layout box.
const SVG_MARGIN: f32 = 2.0;

fn render_formula(
    markup: &str,
    font_size: f32,
    math_font: Option<(&[u8], u32)>,
) -> crate::Result<(String, f32)> {
    if markup.len() > MAX_MATHML_BYTES {
        return Err(invalid("MathML formula exceeds its size limit"));
    }

    // Preflight before handing input to the layout engine: keep XML nesting and node count
    // bounded independently of the document-level XHTML parser.
    let document = roxmltree::Document::parse(markup)?;
    let root = document.root_element();
    if root.tag_name().name() != "math" {
        return Err(invalid("MathML root element is not <math>"));
    }
    let mut nodes = 0usize;
    for node in root.descendants().filter(|node| node.is_element()) {
        nodes = nodes.saturating_add(1);
        if nodes > MAX_MATHML_NODES {
            return Err(invalid("MathML formula has too many elements"));
        }
        if node
            .ancestors()
            .filter(|ancestor| ancestor.is_element())
            .count()
            > MAX_MATHML_DEPTH
        {
            return Err(invalid("MathML formula is nested too deeply"));
        }
    }

    let (normalized, nested_enclosures) = normalize_mathml_compat_markup(markup, root)?;
    let mut tree =
        formulary::parse(&normalized).map_err(|_| invalid("MathML formula could not be parsed"))?;
    for child in &mut tree.children {
        hyphen_minus_operators(child);
        combining_accents(child);
    }
    let nested_enclosure_colors = if nested_enclosures.is_empty() {
        Vec::new()
    } else {
        let colors = normalize_menclose_styles(&mut tree);
        if colors.len() != nested_enclosures.len() {
            return Err(invalid("MathML enclosure layout mapping is inconsistent"));
        }
        colors
    };
    let font = math_font
        .and_then(|(bytes, face_index)| formulary::MathFont::new(bytes, face_index).ok())
        .or_else(|| formulary::MathFont::new(MATH_FONT, 0).ok())
        .ok_or_else(|| invalid("The bundled math font is invalid"))?;
    let size = if font_size.is_finite() {
        font_size.clamp(6.0, 120.0)
    } else {
        16.0
    };
    let mut layout = formulary::layout(&tree, &font, &formulary::LayoutOptions { font_size: size });
    if !nested_enclosures.is_empty() {
        apply_nested_menclose_frames(&mut layout, &nested_enclosures, &nested_enclosure_colors)?;
    }
    let menclose = outer_menclose_notation(root);
    if menclose.has_frame()
        && layout.items.len().saturating_add(menclose.rule_count()) <= MAX_LAYOUT_ITEMS
    {
        add_outer_menclose_frame(&mut layout, size, menclose);
    }
    if layout.items.len() > MAX_LAYOUT_ITEMS
        || !layout.width.is_finite()
        || !layout.ascent.is_finite()
        || !layout.descent.is_finite()
        || layout.width.abs() > MAX_LAYOUT_EXTENT
        || layout.ascent.abs() > MAX_LAYOUT_EXTENT
        || layout.descent.abs() > MAX_LAYOUT_EXTENT
    {
        return Err(invalid("MathML formula layout exceeds its limits"));
    }
    for item in &layout.items {
        let bounded = |value: f32| value.is_finite() && value.abs() <= MAX_LAYOUT_EXTENT;
        let valid = match item {
            formulary::Item::Glyph {
                x,
                y,
                size,
                advance,
                ..
            } => bounded(*x) && bounded(*y) && bounded(*size) && bounded(*advance),
            formulary::Item::Rule { x, y, w, h, .. }
            | formulary::Item::Background { x, y, w, h, .. } => {
                bounded(*x) && bounded(*y) && bounded(*w) && bounded(*h)
            }
            _ => false,
        };
        if !valid {
            return Err(invalid("MathML formula has invalid display coordinates"));
        }
    }

    let svg = formulary::svg::to_svg(&layout, &font);
    if svg.len() > MAX_SVG_BYTES {
        return Err(invalid("Rendered MathML formula exceeds its size limit"));
    }
    let height = layout.ascent + layout.descent + 2.0 * SVG_MARGIN;
    let fraction = if height > 0.0 {
        ((SVG_MARGIN + layout.ascent) / height).clamp(0.0, 1.0)
    } else {
        1.0
    };
    Ok((svg, fraction))
}

/// MathML Core draws an `<mo>` holding U+002D HYPHEN-MINUS as U+2212 MINUS
/// SIGN, as CREngine does.
fn hyphen_minus_operators(node: &mut formulary::ast::Node) {
    visit_nodes(node, &mut |node| {
        if let formulary::ast::Node::Operator { text, .. } = node
            && text == "-"
        {
            *text = "\u{2212}".to_owned();
        }
    });
}

/// A spacing accent over a base (`<mover accent="true"><mi>x</mi><mo>^</mo>`)
/// sits at its own height, so OpenType MATH placement, which raises an accent
/// only by how far the base exceeds AccentBaseHeight, draws it on the letter.
/// The combining form is designed for that placement; CREngine and browsers
/// draw such accents above the base.
fn combining_accents(node: &mut formulary::ast::Node) {
    use formulary::ast::Node;
    visit_nodes(node, &mut |node| {
        let Node::UnderOver {
            over: Some(over),
            accent: Some(true),
            ..
        } = node
        else {
            return;
        };
        let operator = match over.as_mut() {
            Node::Row(children) if children.len() == 1 => &mut children[0],
            other => other,
        };
        if let Node::Operator { text, .. } = operator {
            let mut characters = text.chars();
            let combining = match (characters.next(), characters.next()) {
                (Some(character), None) => match character {
                    '^' | '\u{2C6}' => Some('\u{302}'),
                    '~' | '\u{2DC}' => Some('\u{303}'),
                    '\u{AF}' | '\u{2C9}' => Some('\u{304}'),
                    '\u{203E}' => Some('\u{305}'),
                    '\u{2D8}' => Some('\u{306}'),
                    '\u{2D9}' => Some('\u{307}'),
                    '\u{A8}' => Some('\u{308}'),
                    '\u{2DA}' => Some('\u{30A}'),
                    '\u{2C7}' => Some('\u{30C}'),
                    '\u{B4}' => Some('\u{301}'),
                    '`' => Some('\u{300}'),
                    '\u{2192}' => Some('\u{20D7}'),
                    '\u{2190}' => Some('\u{20D6}'),
                    '\u{2194}' => Some('\u{20E1}'),
                    _ => None,
                },
                _ => None,
            };
            if let Some(combining) = combining {
                *text = combining.to_string();
            }
        }
    });
}

/// Visit `node` and every node below it, parents first.
fn visit_nodes(node: &mut formulary::ast::Node, visit: &mut dyn FnMut(&mut formulary::ast::Node)) {
    use formulary::ast::Node;
    visit(node);
    match node {
        Node::Styled { children, .. }
        | Node::Row(children)
        | Node::Sqrt(children)
        | Node::Phantom(children)
        | Node::Padded { children, .. } => children
            .iter_mut()
            .for_each(|child| visit_nodes(child, visit)),
        Node::Frac { num, den, .. } => {
            visit_nodes(num, visit);
            visit_nodes(den, visit);
        }
        Node::Scripts { base, sub, sup } => {
            visit_nodes(base, visit);
            sub.iter_mut()
                .chain(sup.iter_mut())
                .for_each(|child| visit_nodes(child, visit));
        }
        Node::MultiScripts { base, post, pre } => {
            visit_nodes(base, visit);
            for (sub, sup) in post.iter_mut().chain(pre.iter_mut()) {
                sub.iter_mut()
                    .chain(sup.iter_mut())
                    .for_each(|child| visit_nodes(child, visit));
            }
        }
        Node::Root { base, index } => {
            visit_nodes(base, visit);
            visit_nodes(index, visit);
        }
        Node::UnderOver {
            base, under, over, ..
        } => {
            visit_nodes(base, visit);
            under
                .iter_mut()
                .chain(over.iter_mut())
                .for_each(|child| visit_nodes(child, visit));
        }
        Node::Table { rows, .. } => rows
            .iter_mut()
            .flatten()
            .for_each(|cell| visit_nodes(&mut cell.content, visit)),
        _ => {}
    }
}

#[derive(Clone, Copy, Default)]
struct MencloseNotation {
    top: bool,
    bottom: bool,
    left: bool,
    right: bool,
    horizontal_strike: bool,
}

impl MencloseNotation {
    fn has_frame(self) -> bool {
        self.top || self.bottom || self.left || self.right || self.horizontal_strike
    }

    fn rule_count(self) -> usize {
        [
            self.top,
            self.bottom,
            self.left,
            self.right,
            self.horizontal_strike,
        ]
        .into_iter()
        .filter(|enabled| *enabled)
        .count()
    }
}

/// Formulary intentionally implements MathML Core, which does not include the legacy MathML 3
/// `<menclose>` element. CRE's pinned stylesheet does render its common framing notations. Keep
/// the final-SVG overlay for a sole outer enclosure; nested box-like enclosures use a scoped
/// layout border so neighboring formula terms keep their own geometry.
fn outer_menclose_notation(root: roxmltree::Node<'_, '_>) -> MencloseNotation {
    let mut elements = root.children().filter(|node| node.is_element());
    let Some(enclosure) = elements.next() else {
        return MencloseNotation::default();
    };
    if elements.next().is_some() || !is_mathml_element(enclosure, "menclose") {
        return MencloseNotation::default();
    }
    menclose_notation(enclosure)
}

fn menclose_notation(node: roxmltree::Node<'_, '_>) -> MencloseNotation {
    let notation = node.attribute("notation").unwrap_or("longdiv");
    let tokens: Vec<_> = notation.split_ascii_whitespace().collect();
    let has = |name: &str| tokens.contains(&name);
    let box_like = has("box") || has("roundedbox") || has("circle");
    MencloseNotation {
        top: box_like || has("top") || has("actuarial"),
        bottom: box_like || has("bottom") || has("madruwb"),
        left: box_like || has("left"),
        right: box_like || has("right") || has("actuarial") || has("madruwb"),
        horizontal_strike: has("horizontalstrike"),
    }
}

fn collect_nested_menclose(
    node: roxmltree::Node<'_, '_>,
    outer_enclosure: Option<(usize, usize)>,
    output: &mut Vec<MencloseNotation>,
) {
    for child in node.children().filter(|child| child.is_element()) {
        collect_nested_menclose(child, outer_enclosure, output);
    }
    let range = node.range();
    if is_mathml_element(node, "menclose") && outer_enclosure != Some((range.start, range.end)) {
        let notation = menclose_notation(node);
        if notation.has_frame() {
            output.push(notation);
        }
    }
}

/// Apply CRE's simple table-border framing for a root formula enclosure. CRE's pinned stylesheet
/// maps `roundedbox` and `circle` to square borders on this path, and only paints horizontal
/// strikes among the strike notations; match that behavior instead of inventing extra glyphs.
fn add_outer_menclose_frame(
    layout: &mut formulary::Layout,
    font_size: f32,
    notation: MencloseNotation,
) {
    let padding_x = font_size * 0.4;
    let padding_y = font_size * 0.25;
    let thickness = (font_size / 16.0).clamp(0.75, 1.5);

    for item in &mut layout.items {
        match item {
            formulary::Item::Glyph { x, .. }
            | formulary::Item::Rule { x, .. }
            | formulary::Item::Background { x, .. } => *x += padding_x,
            _ => {}
        }
    }
    layout.width += padding_x * 2.0;
    layout.ascent += padding_y;
    layout.descent += padding_y;

    let color = layout.items.iter().find_map(|item| match item {
        formulary::Item::Glyph { color, .. } => *color,
        _ => None,
    });
    let width = layout.width;
    let ascent = layout.ascent;
    let descent = layout.descent;
    let mut add_rule = |x, y, w, h| {
        layout
            .items
            .push(formulary::Item::Rule { x, y, w, h, color });
    };
    if notation.top {
        add_rule(0.0, -ascent, width, thickness);
    }
    if notation.bottom {
        add_rule(0.0, descent - thickness, width, thickness);
    }
    if notation.left {
        add_rule(0.0, -ascent, thickness, ascent + descent);
    }
    if notation.right {
        add_rule(width - thickness, -ascent, thickness, ascent + descent);
    }
    if notation.horizontal_strike {
        let center = (descent - ascent) / 2.0;
        add_rule(0.0, center - thickness / 2.0, width, thickness);
    }
}

/// Replace the private marker used while normalizing nested supported `<menclose>` elements with
/// a real Formulary border. The marker is confined to generated MathML beneath an `merror`, and
/// the `merror` user-agent paint is removed only when that marker is present.
fn normalize_menclose_styles(root: &mut formulary::MathRoot) -> Vec<Option<formulary::Color>> {
    let mut colors = Vec::new();
    for child in &mut root.children {
        normalize_menclose_node(child, None, &mut colors);
    }
    colors
}

fn is_menclose_marker(styles: &formulary::ast::StyleOverrides) -> bool {
    styles.color == Some(MENCLOSE_MARKER)
        && styles.math_size == Some(formulary::ast::Length::Px(MENCLOSE_MARKER_SIZE))
}

fn normalize_menclose_node(
    node: &mut formulary::ast::Node,
    inherited_color: Option<formulary::Color>,
    enclosure_colors: &mut Vec<Option<formulary::Color>>,
) -> bool {
    use formulary::ast::Node;

    match node {
        Node::Styled { styles, children } => {
            let marker = is_menclose_marker(styles);
            let direct_marker = children.iter().any(
                |child| matches!(child, Node::Styled { styles, .. } if is_menclose_marker(styles)),
            );
            let is_merror_style = styles.border == Some(formulary::Color::rgb(255, 0, 0))
                && styles.background == Some(formulary::Color::rgb(255, 255, 224));
            let color = if marker {
                inherited_color
            } else {
                styles.color.or(inherited_color)
            };
            let mut found_marker = false;
            for child in children {
                found_marker |= normalize_menclose_node(child, color, enclosure_colors);
            }
            if marker {
                styles.color = None;
                styles.math_size = None;
                styles.background = None;
                styles.border = Some(MENCLOSE_BORDER_MARKER);
                enclosure_colors.push(color);
                true
            } else {
                if is_merror_style && direct_marker {
                    styles.border = None;
                    styles.background = None;
                }
                found_marker
            }
        }
        Node::Row(children) | Node::Sqrt(children) | Node::Phantom(children) => {
            let mut found_marker = false;
            for child in children {
                found_marker |= normalize_menclose_node(child, inherited_color, enclosure_colors);
            }
            found_marker
        }
        Node::Frac { num, den, .. } => {
            normalize_menclose_node(num, inherited_color, enclosure_colors)
                | normalize_menclose_node(den, inherited_color, enclosure_colors)
        }
        Node::Scripts { base, sub, sup } => {
            let mut found_marker = normalize_menclose_node(base, inherited_color, enclosure_colors);
            if let Some(sub) = sub {
                found_marker |= normalize_menclose_node(sub, inherited_color, enclosure_colors);
            }
            if let Some(sup) = sup {
                found_marker |= normalize_menclose_node(sup, inherited_color, enclosure_colors);
            }
            found_marker
        }
        Node::MultiScripts { base, post, pre } => {
            let mut found_marker = normalize_menclose_node(base, inherited_color, enclosure_colors);
            for (sub, sup) in post.iter_mut().chain(pre.iter_mut()) {
                if let Some(sub) = sub {
                    found_marker |= normalize_menclose_node(sub, inherited_color, enclosure_colors);
                }
                if let Some(sup) = sup {
                    found_marker |= normalize_menclose_node(sup, inherited_color, enclosure_colors);
                }
            }
            found_marker
        }
        Node::Root { base, index } => {
            normalize_menclose_node(base, inherited_color, enclosure_colors)
                | normalize_menclose_node(index, inherited_color, enclosure_colors)
        }
        Node::UnderOver {
            base, under, over, ..
        } => {
            let mut found_marker = normalize_menclose_node(base, inherited_color, enclosure_colors);
            if let Some(under) = under {
                found_marker |= normalize_menclose_node(under, inherited_color, enclosure_colors);
            }
            if let Some(over) = over {
                found_marker |= normalize_menclose_node(over, inherited_color, enclosure_colors);
            }
            found_marker
        }
        Node::Table { rows, .. } => {
            let mut found_marker = false;
            for cell in rows.iter_mut().flatten() {
                found_marker |=
                    normalize_menclose_node(&mut cell.content, inherited_color, enclosure_colors);
            }
            found_marker
        }
        Node::Padded { children, .. } => {
            let mut found_marker = false;
            for child in children {
                found_marker |= normalize_menclose_node(child, inherited_color, enclosure_colors);
            }
            found_marker
        }
        Node::Identifier(_)
        | Node::Number(_)
        | Node::Operator { .. }
        | Node::Text(_)
        | Node::Space { .. } => false,
    }
}

/// Replace the four private rules emitted for each generated nested enclosure with the
/// individual edges selected by its MathML 3 `notation` attribute. Formulary emits a styled
/// scope's border after its children, so nested enclosures arrive in the same postorder used by
/// the compatibility markup walker above.
fn apply_nested_menclose_frames(
    layout: &mut formulary::Layout,
    enclosures: &[MencloseNotation],
    colors: &[Option<formulary::Color>],
) -> crate::Result<()> {
    if enclosures.len() != colors.len() {
        return Err(invalid(
            "MathML enclosure colors do not match their layout boxes",
        ));
    }

    let replacement_count = enclosures
        .iter()
        .map(|notation| notation.rule_count())
        .sum::<usize>();
    let final_count = layout
        .items
        .len()
        .saturating_sub(enclosures.len().saturating_mul(4))
        .saturating_add(replacement_count);
    if final_count > MAX_LAYOUT_ITEMS {
        return Err(invalid("MathML formula has too many enclosure rules"));
    }

    let mut items = Vec::with_capacity(final_count);
    let mut enclosure_index = 0usize;
    let mut item_index = 0usize;
    while item_index < layout.items.len() {
        if let Some(top) = marker_rule(&layout.items[item_index]) {
            let Some(bottom) = layout.items.get(item_index + 1).and_then(marker_rule) else {
                return Err(invalid("MathML enclosure border is incomplete"));
            };
            let Some(left) = layout.items.get(item_index + 2).and_then(marker_rule) else {
                return Err(invalid("MathML enclosure border is incomplete"));
            };
            let Some(right) = layout.items.get(item_index + 3).and_then(marker_rule) else {
                return Err(invalid("MathML enclosure border is incomplete"));
            };
            let Some(notation) = enclosures.get(enclosure_index) else {
                return Err(invalid("MathML enclosure layout mapping is inconsistent"));
            };
            let Some(color) = colors.get(enclosure_index).copied() else {
                return Err(invalid("MathML enclosure color mapping is inconsistent"));
            };
            let x = left.0;
            let y = top.1;
            let right_edge = right.0 + right.2;
            let bottom_edge = bottom.1 + bottom.3;
            let width = right_edge - x;
            let height = bottom_edge - y;
            if ![x, y, width, height]
                .into_iter()
                .all(|value| value.is_finite() && value.abs() <= MAX_LAYOUT_EXTENT)
                || width <= 0.0
                || height <= 0.0
            {
                return Err(invalid("MathML enclosure has invalid display bounds"));
            }
            append_nested_menclose_rules(&mut items, *notation, color, x, y, width, height);
            enclosure_index += 1;
            item_index += 4;
        } else {
            items.push(layout.items[item_index].clone());
            item_index += 1;
        }
    }
    if enclosure_index != enclosures.len() {
        return Err(invalid("MathML enclosure layout mapping is inconsistent"));
    }
    layout.items = items;
    Ok(())
}

fn marker_rule(item: &formulary::Item) -> Option<(f32, f32, f32, f32)> {
    match item {
        formulary::Item::Rule {
            x,
            y,
            w,
            h,
            color: Some(color),
        } if *color == MENCLOSE_BORDER_MARKER => Some((*x, *y, *w, *h)),
        _ => None,
    }
}

fn append_nested_menclose_rules(
    output: &mut Vec<formulary::Item>,
    notation: MencloseNotation,
    color: Option<formulary::Color>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let thickness = 1.0f32.min(width).min(height);
    let mut add = |x, y, w, h| {
        output.push(formulary::Item::Rule { x, y, w, h, color });
    };
    if notation.top {
        add(x, y, width, thickness);
    }
    if notation.bottom {
        add(x, y + height - thickness, width, thickness);
    }
    if notation.left {
        add(x, y, thickness, height);
    }
    if notation.right {
        add(x + width - thickness, y, thickness, height);
    }
    if notation.horizontal_strike {
        add(x, y + (height - thickness) / 2.0, width, thickness);
    }
}

/// Expand legacy `mfenced` and adapt nested supported `menclose` notations before MathML Core layout.
fn normalize_mathml_compat_markup(
    markup: &str,
    root: roxmltree::Node<'_, '_>,
) -> crate::Result<(String, Vec<MencloseNotation>)> {
    let mut top_level_elements = root.children().filter(|node| node.is_element());
    let outer_enclosure = match (top_level_elements.next(), top_level_elements.next()) {
        (Some(node), None) if is_mathml_element(node, "menclose") => {
            let range = node.range();
            Some((range.start, range.end))
        }
        _ => None,
    };
    let has_fenced = root
        .descendants()
        .any(|node| is_mathml_element(node, "mfenced"));
    let has_action = root
        .descendants()
        .any(|node| is_mathml_element(node, "maction"));
    let mut nested_enclosures = Vec::new();
    collect_nested_menclose(root, outer_enclosure, &mut nested_enclosures);
    if !has_fenced && !has_action && nested_enclosures.is_empty() {
        return Ok((markup.to_owned(), nested_enclosures));
    }

    let root_range = root.range();
    let mut normalized = String::with_capacity(markup.len().saturating_add(64));
    append_normalized(&mut normalized, &markup[..root_range.start])?;
    write_normalized_node(markup, root, &mut normalized, 0, outer_enclosure)?;
    append_normalized(&mut normalized, &markup[root_range.end..])?;
    Ok((normalized, nested_enclosures))
}

fn has_supported_menclose_notation(node: roxmltree::Node<'_, '_>) -> bool {
    menclose_notation(node).has_frame()
}

fn is_mathml_element(node: roxmltree::Node<'_, '_>, name: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == name
        && node
            .tag_name()
            .namespace()
            .is_none_or(|namespace| namespace == MATHML_NAMESPACE)
}

fn write_normalized_node(
    markup: &str,
    node: roxmltree::Node<'_, '_>,
    output: &mut String,
    depth: usize,
    outer_enclosure: Option<(usize, usize)>,
) -> crate::Result<()> {
    if depth > MAX_MATHML_DEPTH {
        return Err(invalid("MathML formula is nested too deeply"));
    }
    let range = node.range();
    if !node.is_element() {
        return append_normalized(
            output,
            markup
                .get(range)
                .ok_or_else(|| invalid("MathML source position is invalid"))?,
        );
    }

    let opening_end = opening_tag_end(markup, range.start, range.end)
        .ok_or_else(|| invalid("MathML opening tag is invalid"))?;
    if is_mathml_element(node, "mfenced") {
        return write_mfenced(markup, node, opening_end, output, depth, outer_enclosure);
    }
    if is_mathml_element(node, "maction") {
        return write_maction(markup, node, output, depth, outer_enclosure);
    }
    if is_mathml_element(node, "menclose")
        && outer_enclosure != Some((range.start, range.end))
        && has_supported_menclose_notation(node)
    {
        return write_nested_menclose(markup, node, opening_end, output, depth, outer_enclosure);
    }

    append_normalized(
        output,
        markup
            .get(range.start..opening_end)
            .ok_or_else(|| invalid("MathML opening range is invalid"))?,
    )?;
    let mut content_end = opening_end;
    for child in node.children() {
        write_normalized_node(markup, child, output, depth + 1, outer_enclosure)?;
        content_end = child.range().end;
    }
    append_normalized(
        output,
        markup
            .get(content_end..range.end)
            .ok_or_else(|| invalid("MathML closing range is invalid"))?,
    )
}

/// MathML Core does not define the legacy interactive `maction` element. KOReader's
/// renderer displays its selected presentation child; Reader's accessible formula
/// label already follows the first child, so normalize to the same static display
/// while retaining inherited presentation attributes on a neutral `mrow` wrapper.
fn write_maction(
    markup: &str,
    node: roxmltree::Node<'_, '_>,
    output: &mut String,
    depth: usize,
    outer_enclosure: Option<(usize, usize)>,
) -> crate::Result<()> {
    let range = node.range();
    let opening_end = opening_tag_end(markup, range.start, range.end)
        .ok_or_else(|| invalid("MathML maction opening tag is invalid"))?;
    let opening = markup
        .get(range.start..opening_end)
        .ok_or_else(|| invalid("MathML maction opening range is invalid"))?;
    let qualified_name = opening
        .strip_prefix('<')
        .and_then(|rest| {
            rest.split(|character: char| {
                character.is_ascii_whitespace() || matches!(character, '/' | '>')
            })
            .next()
        })
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid("MathML maction name is invalid"))?;
    let prefix = qualified_name
        .rsplit_once(':')
        .map_or("", |(prefix, _)| prefix);
    let row_name = if prefix.is_empty() {
        "mrow".to_owned()
    } else {
        format!("{prefix}:mrow")
    };

    append_normalized(output, "<")?;
    append_normalized(output, &row_name)?;
    for namespace in node.namespaces() {
        let declaration = match namespace.name() {
            Some("xml") => continue,
            Some(prefix) => format!(" xmlns:{prefix}=\""),
            None => " xmlns=\"".to_owned(),
        };
        append_normalized(output, &declaration)?;
        append_xml_attribute(output, namespace.uri())?;
        append_normalized(output, "\"")?;
    }
    for attribute in node.attributes() {
        if attribute.namespace().is_none() && matches!(attribute.name(), "actiontype" | "selection")
        {
            continue;
        }
        append_normalized(output, " ")?;
        append_normalized(
            output,
            markup
                .get(attribute.range())
                .ok_or_else(|| invalid("MathML maction attribute range is invalid"))?,
        )?;
    }
    append_normalized(output, ">")?;
    if let Some(child) = node.children().find(|child| child.is_element()) {
        write_normalized_node(markup, child, output, depth + 1, outer_enclosure)?;
    }
    append_normalized(output, "</")?;
    append_normalized(output, &row_name)?;
    append_normalized(output, ">")
}

fn write_nested_menclose(
    markup: &str,
    node: roxmltree::Node<'_, '_>,
    opening_end: usize,
    output: &mut String,
    depth: usize,
    outer_enclosure: Option<(usize, usize)>,
) -> crate::Result<()> {
    let range = node.range();
    let opening = markup
        .get(range.start..opening_end)
        .ok_or_else(|| invalid("MathML enclosure opening is invalid"))?;
    let qualified_name = opening
        .strip_prefix('<')
        .and_then(|rest| {
            rest.split(|character: char| {
                character.is_ascii_whitespace() || matches!(character, '/' | '>')
            })
            .next()
        })
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid("MathML enclosure name is invalid"))?;
    let prefix = qualified_name
        .rsplit_once(':')
        .map_or("", |(prefix, _)| prefix);
    let error_name = if prefix.is_empty() {
        "merror".to_owned()
    } else {
        format!("{prefix}:merror")
    };
    let style_name = if prefix.is_empty() {
        "mstyle".to_owned()
    } else {
        format!("{prefix}:mstyle")
    };
    let row_name = if prefix.is_empty() {
        "mrow".to_owned()
    } else {
        format!("{prefix}:mrow")
    };
    let space_name = if prefix.is_empty() {
        "mspace".to_owned()
    } else {
        format!("{prefix}:mspace")
    };
    let tail = opening
        .get(1 + qualified_name.len()..opening.len().saturating_sub(1))
        .ok_or_else(|| invalid("MathML enclosure attributes are invalid"))?
        .trim_end();
    let tail = tail.strip_suffix('/').unwrap_or(tail).trim_end();

    append_normalized(output, "<")?;
    append_normalized(output, &error_name)?;
    append_normalized(output, tail)?;
    append_normalized(output, "><")?;
    append_normalized(output, &style_name)?;
    append_normalized(output, " mathcolor=\"#7d31e900\" mathsize=\"13.579px\"><")?;
    append_normalized(output, &row_name)?;
    append_normalized(output, "><")?;
    append_normalized(output, &space_name)?;
    append_normalized(
        output,
        " width=\"0.4em\" height=\"0.5ex\" depth=\"0.5ex\"/>",
    )?;

    let mut content_end = opening_end;
    for child in node.children() {
        write_normalized_node(markup, child, output, depth + 1, outer_enclosure)?;
        content_end = child.range().end;
    }
    let trailing = markup
        .get(content_end..range.end)
        .ok_or_else(|| invalid("MathML enclosure closing range is invalid"))?;
    if opening_end < range.end {
        let close_start = trailing
            .find("</")
            .ok_or_else(|| invalid("MathML enclosure closing tag is invalid"))?;
        append_normalized(output, &trailing[..close_start])?;
    }
    append_normalized(output, "<")?;
    append_normalized(output, &space_name)?;
    append_normalized(
        output,
        " width=\"0.4em\" height=\"0.5ex\" depth=\"0.5ex\"/></",
    )?;
    append_normalized(output, &row_name)?;
    append_normalized(output, "></")?;
    append_normalized(output, &style_name)?;
    append_normalized(output, "></")?;
    append_normalized(output, &error_name)?;
    append_normalized(output, ">")?;
    Ok(())
}

fn write_mfenced(
    markup: &str,
    node: roxmltree::Node<'_, '_>,
    opening_end: usize,
    output: &mut String,
    depth: usize,
    outer_enclosure: Option<(usize, usize)>,
) -> crate::Result<()> {
    let range = node.range();
    let opening = markup
        .get(range.start..opening_end)
        .ok_or_else(|| invalid("MathML fenced opening tag is invalid"))?;
    let qualified_name = opening
        .strip_prefix('<')
        .and_then(|rest| {
            rest.split(|character: char| {
                character.is_ascii_whitespace() || matches!(character, '/' | '>')
            })
            .next()
        })
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid("MathML fenced element name is invalid"))?;
    let prefix = qualified_name
        .rsplit_once(':')
        .map_or("", |(prefix, _)| prefix);
    let row_name = if prefix.is_empty() {
        "mrow".to_owned()
    } else {
        format!("{prefix}:mrow")
    };
    let operator_name = if prefix.is_empty() {
        "mo".to_owned()
    } else {
        format!("{prefix}:mo")
    };

    append_normalized(output, "<")?;
    append_normalized(output, &row_name)?;
    for namespace in node.namespaces() {
        let declaration = match namespace.name() {
            Some("xml") => continue,
            Some(prefix) => format!(" xmlns:{prefix}=\""),
            None => " xmlns=\"".to_owned(),
        };
        append_normalized(output, &declaration)?;
        append_xml_attribute(output, namespace.uri())?;
        append_normalized(output, "\"")?;
    }
    for attribute in node.attributes() {
        if attribute.namespace().is_none()
            && matches!(attribute.name(), "open" | "close" | "separators")
        {
            continue;
        }
        append_normalized(output, " ")?;
        append_normalized(
            output,
            markup
                .get(attribute.range())
                .ok_or_else(|| invalid("MathML attribute range is invalid"))?,
        )?;
    }
    append_normalized(output, ">")?;

    let open = node.attribute("open").unwrap_or("(");
    let close = node.attribute("close").unwrap_or(")");
    if !open.is_empty() {
        write_mathml_token(output, &operator_name, open)?;
    }
    append_normalized(output, "<")?;
    append_normalized(output, &row_name)?;
    append_normalized(output, ">")?;

    let separators = node
        .attribute("separators")
        .map(|value| {
            value
                .chars()
                .filter(|character| *character != ' ')
                .collect()
        })
        .unwrap_or_else(|| vec![',']);
    let mut element_count = 0usize;
    let mut content_end = opening_end;
    for child in node.children() {
        if child.is_element() {
            if element_count > 0 && !separators.is_empty() {
                let index = (element_count - 1).min(separators.len() - 1);
                write_mathml_token(output, &operator_name, &separators[index].to_string())?;
            }
            element_count += 1;
        }
        write_normalized_node(markup, child, output, depth + 1, outer_enclosure)?;
        content_end = child.range().end;
    }
    append_normalized(output, "</")?;
    append_normalized(output, &row_name)?;
    append_normalized(output, ">")?;
    if !close.is_empty() {
        write_mathml_token(output, &operator_name, close)?;
    }
    append_normalized(output, "</")?;
    append_normalized(output, &row_name)?;
    append_normalized(output, ">")?;

    // Preserve whitespace/comments between the final child and the original closing tag.
    let trailing = markup
        .get(content_end..range.end)
        .ok_or_else(|| invalid("MathML fenced closing range is invalid"))?;
    if opening_end < range.end {
        let close_start = trailing
            .find("</")
            .ok_or_else(|| invalid("MathML fenced closing tag is invalid"))?;
        append_normalized(output, &trailing[..close_start])?;
    }
    Ok(())
}

fn write_mathml_token(output: &mut String, name: &str, text: &str) -> crate::Result<()> {
    append_normalized(output, "<")?;
    append_normalized(output, name)?;
    append_normalized(output, ">")?;
    for character in text.chars() {
        match character {
            '&' => append_normalized(output, "&amp;")?,
            '<' => append_normalized(output, "&lt;")?,
            '>' => append_normalized(output, "&gt;")?,
            _ => {
                let mut buffer = [0; 4];
                append_normalized(output, character.encode_utf8(&mut buffer))?;
            }
        }
    }
    append_normalized(output, "</")?;
    append_normalized(output, name)?;
    append_normalized(output, ">")
}

fn append_xml_attribute(output: &mut String, value: &str) -> crate::Result<()> {
    for character in value.chars() {
        match character {
            '&' => append_normalized(output, "&amp;")?,
            '<' => append_normalized(output, "&lt;")?,
            '"' => append_normalized(output, "&quot;")?,
            '\t' => append_normalized(output, "&#x9;")?,
            '\n' => append_normalized(output, "&#xA;")?,
            '\r' => append_normalized(output, "&#xD;")?,
            _ => {
                let mut buffer = [0; 4];
                append_normalized(output, character.encode_utf8(&mut buffer))?;
            }
        }
    }
    Ok(())
}

fn append_normalized(output: &mut String, value: &str) -> crate::Result<()> {
    if output
        .len()
        .checked_add(value.len())
        .is_none_or(|length| length > MAX_NORMALIZED_MATHML_BYTES)
    {
        return Err(invalid("Expanded MathML formula exceeds its size limit"));
    }
    output.push_str(value);
    Ok(())
}

fn opening_tag_end(markup: &str, start: usize, end: usize) -> Option<usize> {
    let mut quote = None;
    for (offset, byte) in markup
        .as_bytes()
        .get(start..end)?
        .iter()
        .copied()
        .enumerate()
    {
        match (quote, byte) {
            (Some(current), value) if current == value => quote = None,
            (None, b'\'' | b'"') => quote = Some(byte),
            (None, b'>') => return Some(start + offset + 1),
            _ => {}
        }
    }
    None
}

/// A compact, bounded formula label for image actions and accessibility surfaces.
/// Explicit publisher labels and MathML annotations take precedence over the structural fallback.
pub(crate) fn text_alternative(node: roxmltree::Node<'_, '_>) -> String {
    let explicit = node
        .attribute("aria-label")
        .or_else(|| node.attribute("alttext"))
        .or_else(|| node.attribute("alt"));
    if let Some(label) = explicit.and_then(normalize_alt) {
        return label;
    }
    if let Some(annotation) = node.descendants().take(MAX_MATHML_NODES).find(|candidate| {
        candidate.is_element()
            && candidate.tag_name().name() == "annotation"
            && candidate.attribute("encoding").is_some_and(|encoding| {
                encoding.eq_ignore_ascii_case("text/plain")
                    || encoding.eq_ignore_ascii_case("application/x-tex")
            })
    }) && let Some(text) = annotation.text().and_then(normalize_alt)
    {
        return text;
    }

    let mut budget = MAX_MATHML_NODES;
    let notation = linearize(node, 0, &mut budget);
    normalize_alt(&notation).unwrap_or_else(|| "Mathematical expression".to_owned())
}

fn normalize_alt(text: &str) -> Option<String> {
    let mut result = String::new();
    for word in text.split_whitespace() {
        let separator = usize::from(!result.is_empty());
        let available = MAX_ALT_BYTES.saturating_sub(result.len().saturating_add(separator));
        if word.len() > available {
            if separator > 0 && available > 0 {
                result.push(' ');
            }
            let limit = result.len().saturating_add(available);
            for character in word.chars() {
                if result.len().saturating_add(character.len_utf8()) > limit {
                    break;
                }
                result.push(character);
            }
            break;
        }
        if separator > 0 {
            result.push(' ');
        }
        result.push_str(word);
    }
    (!result.is_empty()).then_some(result)
}

fn linearize(node: roxmltree::Node<'_, '_>, depth: usize, budget: &mut usize) -> String {
    if depth > MAX_MATHML_DEPTH || *budget == 0 {
        return String::new();
    }
    *budget -= 1;
    if node.is_text() {
        return node.text().unwrap_or_default().trim().to_owned();
    }
    if !node.is_element() {
        return String::new();
    }
    let tag = node.tag_name().name();
    if matches!(tag, "annotation" | "annotation-xml") {
        return String::new();
    }
    // `mphantom` reserves layout space but contributes no visible expression text.
    if tag == "mphantom" {
        return String::new();
    }
    if tag == "mmultiscripts"
        && let Some(label) = linearize_multiscripts(node, depth, budget)
    {
        return label;
    }
    if tag == "mfenced" {
        return linearize_fenced(node, depth, budget);
    }
    if matches!(tag, "mi" | "mn" | "mo" | "mtext" | "ms") {
        return node
            .children()
            .filter_map(|child| child.text())
            .collect::<String>()
            .trim()
            .to_owned();
    }
    let mut children = node
        .children()
        .filter(|child| child.is_element() || child.is_text())
        .take(MAX_MATHML_NODES)
        .map(|child| linearize(child, depth + 1, budget))
        .filter(|child| !child.is_empty());
    let first = children.next().unwrap_or_default();
    let second = children.next().unwrap_or_default();
    match tag {
        // The MathML layout engine renders the first child of `maction`.
        "semantics" | "maction" => first,
        "mfrac" => format!("{first} / {second}"),
        "msup" => format!("{first} ^ {second}"),
        "msub" => format!("{first} _ {second}"),
        "msubsup" => {
            let superscript = children.next().unwrap_or_default();
            format!("{first} _ {second} ^ {superscript}")
        }
        "msqrt" => format!(
            "sqrt({})",
            std::iter::once(first)
                .chain(std::iter::once(second))
                .chain(children)
                .collect::<Vec<_>>()
                .join(" ")
        ),
        "mroot" => format!("root({first}, {second})"),
        "mover" => format!("{first} over {second}"),
        "munder" => format!("{first} under {second}"),
        "munderover" => {
            let over = children.next().unwrap_or_default();
            format!("{first} under {second} over {over}")
        }
        "mtr" | "mlabeledtr" => std::iter::once(first)
            .chain(std::iter::once(second))
            .chain(children)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>()
            .join(" | "),
        "mtable" => std::iter::once(first)
            .chain(std::iter::once(second))
            .chain(children)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>()
            .join("; "),
        _ => std::iter::once(first)
            .chain(std::iter::once(second))
            .chain(children)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn linearize_fenced(node: roxmltree::Node<'_, '_>, depth: usize, budget: &mut usize) -> String {
    let open = node.attribute("open").unwrap_or("(");
    let close = node.attribute("close").unwrap_or(")");
    let separators = node
        .attribute("separators")
        .map(|value| {
            value
                .chars()
                .filter(|character| *character != ' ')
                .collect()
        })
        .unwrap_or_else(|| vec![',']);
    let children = node
        .children()
        .filter(|child| child.is_element())
        .take(MAX_MATHML_NODES)
        .map(|child| linearize(child, depth + 1, budget))
        .collect::<Vec<_>>();
    let mut content = String::new();
    for (index, child) in children.iter().enumerate() {
        if index > 0 && !separators.is_empty() {
            let separator = separators[(index - 1).min(separators.len() - 1)];
            if !matches!(separator, ',' | ';') {
                content.push(' ');
            }
            content.push(separator);
            content.push(' ');
        }
        content.push_str(child);
    }
    format!("{open}{content}{close}")
}

/// Preserve the base and paired pre/post indices in accessible MathML text.
/// Invalid structures return `None` and retain the generic bounded fallback.
fn linearize_multiscripts(
    node: roxmltree::Node<'_, '_>,
    depth: usize,
    budget: &mut usize,
) -> Option<String> {
    if node
        .children()
        .any(|child| child.is_text() && !child.text().unwrap_or_default().trim().is_empty())
    {
        return None;
    }
    let children: Vec<_> = node
        .children()
        .filter(|child| child.is_element())
        .take(MAX_MATHML_NODES)
        .collect();
    let base = *children.first()?;
    if base.tag_name().name() == "mprescripts" {
        return None;
    }
    let markers: Vec<usize> = children
        .iter()
        .enumerate()
        .filter_map(|(index, child)| (child.tag_name().name() == "mprescripts").then_some(index))
        .collect();
    if markers.len() > 1 {
        return None;
    }
    let marker = markers.first().copied();
    let post_end = marker.unwrap_or(children.len());
    let post_count = post_end.checked_sub(1)?;
    let pre_start = marker.map_or(children.len(), |index| index + 1);
    let pre_count = children.len().checked_sub(pre_start)?;
    if post_count % 2 != 0 || pre_count % 2 != 0 {
        return None;
    }

    let mut prefix = String::new();
    let mut suffix = String::new();
    append_script_pairs(&children[pre_start..], depth, budget, &mut prefix);
    let base = linearize(base, depth + 1, budget);
    append_script_pairs(&children[1..post_end], depth, budget, &mut suffix);
    Some(format!("{prefix}{base}{suffix}"))
}

fn append_script_pairs(
    pairs: &[roxmltree::Node<'_, '_>],
    depth: usize,
    budget: &mut usize,
    target: &mut String,
) {
    for pair in pairs.chunks_exact(2) {
        let sub = linearize(pair[0], depth + 1, budget);
        let sup = linearize(pair[1], depth + 1, budget);
        if !sub.is_empty() {
            target.push_str("_{");
            target.push_str(&sub);
            target.push('}');
        }
        if !sup.is_empty() {
            target.push_str("^{");
            target.push_str(&sup);
            target.push('}');
        }
    }
}

fn invalid(message: &'static str) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(io::Error::new(io::ErrorKind::InvalidData, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_mathml_uses_fraction_and_script_layout() {
        let svg = render_to_svg(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML">
                <mfrac><msup><mi>x</mi><mn>2</mn></msup><mn>3</mn></mfrac>
            </math>"#,
            24.0,
        )
        .unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("<path"));
        assert!(svg.contains("<rect"));
    }

    #[test]
    fn math_color_and_background_inherit_and_reach_the_grayscale_svg_path() {
        let svg = render_to_svg(
            r##"<math xmlns="http://www.w3.org/1998/Math/MathML"
                mathcolor="#c03010" mathbackground="#10c030">
                <mrow><mi>x</mi><mrow mathcolor="#2040e0"><mi>y</mi></mrow></mrow>
            </math>"##,
            24.0,
        )
        .unwrap();

        assert!(svg.contains("fill=\"#c03010\""), "inherited ink: {svg}");
        assert!(
            svg.contains("fill=\"#2040e0\""),
            "local ink override: {svg}"
        );
        assert!(svg.contains("fill=\"#10c030\""), "background fill: {svg}");
    }

    #[test]
    fn legacy_mfenced_renders_delimiters_and_repeating_custom_separators() {
        let markup = r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mfenced open="[" close="]" separators="; |"><mi>a</mi><mi>b</mi><mi>c</mi><mi>d</mi></mfenced></math>"#;
        let document = roxmltree::Document::parse(markup).unwrap();
        let (normalized, _) =
            normalize_mathml_compat_markup(markup, document.root_element()).unwrap();
        assert!(!normalized.contains("mfenced"), "{normalized}");
        let tokens = [
            "<mo>[</mo>",
            "<mo>;</mo>",
            "<mo>|</mo>",
            "<mo>|</mo>",
            "<mo>]</mo>",
        ];
        let mut offset = 0;
        for token in tokens {
            let index = normalized[offset..].find(token).unwrap() + offset;
            offset = index + token.len();
        }
        formulary::parse(&normalized).unwrap();
        render_to_svg(markup, 24.0).unwrap();
        assert_eq!(text_alternative(document.root_element()), "[a; b | c | d]");
    }

    #[test]
    fn legacy_mfenced_preserves_prefix_namespace_and_empty_controls() {
        let markup = r#"<m:math xmlns:m="http://www.w3.org/1998/Math/MathML"><m:mfenced open="&lt;" close="&gt;"><m:mi>x</m:mi><m:mi>y</m:mi></m:mfenced><m:mfenced open="" close="" separators=" "><m:mi>p</m:mi><m:mi>q</m:mi></m:mfenced></m:math>"#;
        let document = roxmltree::Document::parse(markup).unwrap();
        let (normalized, _) =
            normalize_mathml_compat_markup(markup, document.root_element()).unwrap();
        assert!(normalized.contains("<m:mrow xmlns:m=\"http://www.w3.org/1998/Math/MathML\">"));
        assert!(normalized.contains("<m:mo>&lt;</m:mo>"));
        assert!(normalized.contains("<m:mo>,</m:mo>"));
        assert!(normalized.contains("<m:mrow><m:mi>p</m:mi><m:mi>q</m:mi></m:mrow>"));
        formulary::parse(&normalized).unwrap();
        render_to_svg(markup, 24.0).unwrap();
        assert_eq!(text_alternative(document.root_element()), "<x, y> pq");
    }

    #[test]
    fn legacy_mfenced_preserves_delimiter_text_and_non_ascii_separator_space() {
        let markup = r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mfenced open=" [ " close=" ] " separators=" |"><mi>a</mi><mi>b</mi><mi>c</mi></mfenced></math>"#;
        let document = roxmltree::Document::parse(markup).unwrap();
        let (normalized, _) =
            normalize_mathml_compat_markup(markup, document.root_element()).unwrap();

        assert!(normalized.contains("<mo> [ </mo>"));
        assert!(normalized.contains("<mo> </mo>"));
        assert!(normalized.contains("<mo>|</mo>"));
        assert!(normalized.contains("<mo> ] </mo>"));
    }

    #[test]
    fn legacy_outer_menclose_renders_cre_supported_framing() {
        let markup = r#"
            <math xmlns="http://www.w3.org/1998/Math/MathML">
                <menclose notation="top bottom left right"><mi>x</mi></menclose>
            </math>
        "#;
        let svg = render_to_svg(markup, 24.0).unwrap();
        assert!(
            svg.contains("viewBox=\"0 0 "),
            "formula has a bounded viewBox: {svg}"
        );
        assert_eq!(svg.matches("<rect ").count(), 4, "four frame edges: {svg}");
    }

    #[test]
    fn nested_menclose_box_uses_its_own_bounded_layout() {
        let enclosed = r#"
            <math xmlns="http://www.w3.org/1998/Math/MathML">
                <mrow><mi>a</mi><menclose notation="box"><mi>x</mi></menclose><mi>b</mi></mrow>
            </math>
        "#;
        let plain = r#"
            <math xmlns="http://www.w3.org/1998/Math/MathML">
                <mrow><mi>a</mi><mi>x</mi><mi>b</mi></mrow>
            </math>
        "#;
        let enclosed_svg = render_to_svg(enclosed, 24.0).unwrap();
        let plain_svg = render_to_svg(plain, 24.0).unwrap();
        assert_eq!(enclosed_svg.matches("<rect ").count(), 4);
        let enclosed_view_box = enclosed_svg
            .split("viewBox=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next();
        let plain_view_box = plain_svg
            .split("viewBox=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next();
        assert_ne!(enclosed_view_box, plain_view_box);
    }

    #[test]
    fn nested_menclose_preserves_namespace_and_inherited_ink() {
        let markup = r##"
            <m:math xmlns:m="http://www.w3.org/1998/Math/MathML" mathcolor="#2040e0">
                <m:mrow><m:mi>a</m:mi><m:menclose notation="circle"><m:mi>x</m:mi></m:menclose><m:mi>b</m:mi></m:mrow>
            </m:math>
        "##;
        let document = roxmltree::Document::parse(markup).unwrap();
        let (normalized, nested_enclosures) =
            normalize_mathml_compat_markup(markup, document.root_element()).unwrap();
        assert_eq!(nested_enclosures.len(), 1);
        assert!(normalized.contains("<m:merror"));
        assert!(normalized.contains("<m:mspace width=\"0.4em\""));
        formulary::parse(&normalized).unwrap();

        let svg = render_to_svg(markup, 24.0).unwrap();
        assert_eq!(svg.matches("<rect ").count(), 4);
        assert!(
            svg.contains("fill=\"#2040e0\""),
            "inherited frame color: {svg}"
        );
    }

    #[test]
    fn nested_menclose_supports_partial_edges_strikes_and_combined_notations() {
        for (notation, expected_rules) in [
            ("top", 1),
            ("left right", 2),
            ("horizontalstrike", 1),
            ("top horizontalstrike", 2),
            ("box horizontalstrike", 5),
        ] {
            let markup = format!(
                r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow><mi>a</mi><menclose notation="{notation}"><mi>x</mi></menclose><mi>b</mi></mrow></math>"#
            );
            let svg = render_to_svg(&markup, 24.0).unwrap();
            assert_eq!(
                svg.matches("<rect ").count(),
                expected_rules,
                "notation {notation}: {svg}"
            );
            assert!(!svg.contains("#12d36a"), "marker ink leaked: {svg}");
        }
    }

    #[test]
    fn nested_menclose_retains_each_bounds_for_nested_and_sibling_frames() {
        let markup = r#"
            <math xmlns="http://www.w3.org/1998/Math/MathML">
                <mrow>
                    <menclose notation="right">
                        <mrow><mi>a</mi><menclose notation="top bottom"><mi>x</mi></menclose></mrow>
                    </menclose>
                    <menclose notation="left"><mi>b</mi></menclose>
                </mrow>
            </math>
        "#;
        let svg = render_to_svg(markup, 24.0).unwrap();
        assert_eq!(
            svg.matches("<rect ").count(),
            4,
            "each notation keeps its own edges: {svg}"
        );
        assert!(!svg.contains("#12d36a"), "marker ink leaked: {svg}");
    }

    #[test]
    fn nested_menclose_keeps_an_authored_merror_parent_style() {
        let markup = r#"
            <math xmlns="http://www.w3.org/1998/Math/MathML">
                <merror><menclose notation="box"><mi>x</mi></menclose></merror>
            </math>
        "#;
        let svg = render_to_svg(markup, 24.0).unwrap();
        assert!(
            svg.contains("fill=\"#ff0000\""),
            "merror border remains: {svg}"
        );
        assert!(
            svg.contains("fill=\"#ffffe0\""),
            "merror background remains: {svg}"
        );
        assert_eq!(svg.matches("<rect ").count(), 9);
    }

    #[test]
    fn custom_math_font_snapshot_preserves_its_selected_face() {
        let source = MathFontSource::Snapshot {
            bytes: Arc::from(MATH_FONT),
            face_index: 3,
        };
        let (bytes, face_index) = source.load().unwrap();
        assert_eq!(bytes.as_ref(), MATH_FONT);
        assert_eq!(face_index, 3);
    }

    #[test]
    fn malformed_or_non_math_roots_are_rejected() {
        assert!(render_to_svg("<p>x</p>", 16.0).is_err());
        assert!(render_to_svg("<math><mfrac>", 16.0).is_err());
    }

    #[test]
    fn oversized_or_deep_formulas_are_rejected_before_layout() {
        assert!(render_to_svg(&"x".repeat(MAX_MATHML_BYTES + 1), 16.0).is_err());
        let nested = format!(
            "<math>{}<mi>x</mi>{}</math>",
            "<mrow>".repeat(MAX_MATHML_DEPTH + 1),
            "</mrow>".repeat(MAX_MATHML_DEPTH + 1),
        );
        assert!(render_to_svg(&nested, 16.0).is_err());
    }

    #[test]
    fn structural_labels_keep_all_radical_children_and_skip_annotation_markup() {
        let document = roxmltree::Document::parse(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><semantics>
                <msqrt><mi>a</mi><mo>+</mo><mi>b</mi></msqrt>
                <annotation encoding="application/mathml+xml">\sqrt{wrong}</annotation>
            </semantics></math>"#,
        )
        .unwrap();
        assert_eq!(text_alternative(document.root_element()), "sqrt(a + b)");
    }

    #[test]
    fn structural_labels_separate_matrix_rows_and_columns() {
        let document = roxmltree::Document::parse(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mtable>
                <mtr><mtd><mn>1</mn></mtd><mtd><mn>2</mn></mtd></mtr>
                <mtr><mtd><mn>3</mn></mtd><mtd><mn>4</mn></mtd></mtr>
            </mtable></math>"#,
        )
        .unwrap();
        assert_eq!(text_alternative(document.root_element()), "1 | 2; 3 | 4");
    }

    #[test]
    fn long_single_token_labels_are_bounded_on_a_utf8_boundary() {
        let normalized = normalize_alt(&"漢".repeat(100)).unwrap();
        assert_eq!(normalized.chars().count(), 42);
        assert_eq!(normalized.len(), 126);
        assert!(normalized.chars().all(|character| character == '漢'));
    }

    #[test]
    fn structural_labels_preserve_multiscript_base_and_tensor_indices() {
        let document = roxmltree::Document::parse(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mmultiscripts>
                <mi>T</mi>
                <mi>i</mi><mi>j</mi>
                <none/><mi>k</mi>
                <mprescripts/>
                <mi>a</mi><none/>
                <mi>b</mi><mi>c</mi>
            </mmultiscripts></math>"#,
        )
        .unwrap();
        assert_eq!(
            text_alternative(document.root_element()),
            "_{a}_{b}^{c}T_{i}^{j}^{k}"
        );
    }

    #[test]
    fn malformed_multiscripts_keep_the_generic_accessible_fallback() {
        let document = roxmltree::Document::parse(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mmultiscripts>
                <mi>T</mi><mi>i</mi><mprescripts/><mi>a</mi>
            </mmultiscripts></math>"#,
        )
        .unwrap();
        assert_eq!(text_alternative(document.root_element()), "T i a");
    }

    #[test]
    fn structural_labels_follow_maction_and_mphantom_rendering() {
        let document = roxmltree::Document::parse(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mrow>
                <maction><mi>shown</mi><mi>alternate</mi></maction>
                <mphantom><mi>invisible</mi></mphantom>
                <mo>+</mo><mi>end</mi>
            </mrow></math>"#,
        )
        .unwrap();
        assert_eq!(text_alternative(document.root_element()), "shown + end");
    }

    #[test]
    fn an_operator_hyphen_draws_the_minus_sign() {
        let math = |op: &str| {
            format!(
                "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mi>a</mi><mo>{op}</mo><mi>b</mi></math>"
            )
        };
        let hyphen = render_to_svg(&math("-"), 40.0).unwrap();
        let minus = render_to_svg(&math("&#x2212;"), 40.0).unwrap();
        assert_eq!(hyphen, minus);
    }

    #[test]
    fn a_spacing_accent_draws_as_its_combining_form_above_the_base() {
        let accent = |mark: &str| {
            render_to_svg(
                &format!(
                    "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mover accent=\"true\"><mi>x</mi><mo>{mark}</mo></mover></math>"
                ),
                40.0,
            )
            .unwrap()
        };
        // `^`, `¯` and `→` take the combining forms the font places above x.
        assert_eq!(accent("^"), accent("&#x302;"));
        assert_eq!(accent("&#xAF;"), accent("&#x304;"));
        assert_eq!(accent("&#x2192;"), accent("&#x20D7;"));
        // Without accent="true" the overscript stays as written.
        let plain = |mark: &str| {
            render_to_svg(
                &format!(
                    "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mover><mi>x</mi><mo>{mark}</mo></mover></math>"
                ),
                40.0,
            )
            .unwrap()
        };
        assert_ne!(plain("^"), plain("&#x302;"));
    }

    #[test]
    fn a_fraction_reports_a_baseline_above_its_denominator() {
        let math = |body: &str| {
            format!("<math xmlns=\"http://www.w3.org/1998/Math/MathML\">{body}</math>")
        };
        let number = baseline_fraction(&math("<mn>1</mn>"), 40.0, None).unwrap();
        let fraction = baseline_fraction(
            &math("<mfrac><mi>D</mi><mrow><mi>R</mi><mo>-</mo><mi>g</mi></mrow></mfrac>"),
            40.0,
            None,
        )
        .unwrap();
        assert!(number > 0.6 && number < 1.0, "number={number}");
        assert!(fraction < number - 0.1, "fraction={fraction}, number={number}");
    }
}
