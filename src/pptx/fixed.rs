//! Convert bounded PresentationML slides into the reader's fixed-page model.
//!
//! PowerPoint is a canvas format.  This adapter preserves slide geometry and
//! feeds text, hyperlinks, and common raster/shape content to the same fixed
//! page session used by PDF and XPS instead of flowing slide contents as prose.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor as IoCursor, Read, Seek, Write};

use image::{DynamicImage, ImageFormat, ImageReader};
use roxmltree::{Node, ParsingOptions};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::*;

const EMU_PER_PIXEL: f64 = 9_525.0;
const EMU_PER_INCH: f64 = 914_400.0;
const MAX_SLIDE_EMU: f64 = 56.0 * EMU_PER_INCH;
const MAX_FIXED_OUTPUT_BYTES: usize = 32 * 1024 * 1024;
const MAX_FIXED_PAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_FIXED_TEXT_CHARS: usize = 100_000;
const MAX_LAYOUT_PLACEHOLDERS: usize = 1_024;
const MAX_TABLE_ROWS: usize = 512;
const MAX_TABLE_COLUMNS: usize = 128;
const MAX_TABLE_CELLS: usize = 4_096;
const MAX_TABLE_STYLES: usize = 1_024;
const MAX_THEME_LINE_STYLES: usize = 64;
const MAX_THEME_FILL_STYLES: usize = 999;
const MAX_THEME_EFFECT_STYLES: usize = 64;
const MAX_THEME_SCRIPT_FONTS: usize = 64;
const MAX_CUSTOM_DASH_STOPS: usize = 32;
const MAX_CUSTOM_DASH_RATIO: f64 = 256.0;
const MAX_CUSTOM_SHAPE_GUIDES: usize = 128;
const MAX_CUSTOM_SHAPE_PATHS: usize = 32;
const MAX_CUSTOM_PATH_COMMANDS: usize = 512;
const MAX_CUSTOM_PATH_BYTES: usize = 32 * 1024;
const MAX_CUSTOM_GUIDE_MAGNITUDE: f64 = 1_000_000_000.0;
const MAX_SHAPE_MITER_LIMIT: f64 = 128.0;
const MAX_TABLE_GRADIENT_STOPS: usize = 32;
const TABLE_PATH_GRADIENT_SEGMENTS: usize = 128;
const MAX_DRAWING_SHADOW_BLUR_PX: f64 = 24.0;
const MAX_DRAWING_SHADOW_OFFSET_PX: f64 = 256.0;
const MAX_SHAPE_GLOW_RADIUS_PX: f64 = 128.0;
const MAX_CHART_SERIES: usize = 16;
const MAX_CHART_GROUPS_IN_COMBO: usize = 8;
const MAX_CHART_POINTS: usize = 128;
const MAX_CHARTS_PER_SLIDE: usize = 32;
const MAX_SMARTART_DIAGRAMS_PER_SLIDE: usize = 32;
const MAX_SMARTART_POINTS_PER_DIAGRAM: usize = 128;
const MAX_SMARTART_TEXT_PER_POINT: usize = 512;
const MAX_PICTURE_DESCRIPTION_CHARS: usize = 1_024;
const MAX_TOTAL_SVG_PIXELS: usize = 8 * 1024 * 1024;
const MAX_PARAGRAPH_SPACING: f64 = 4_096.0;
const MAX_COLOR_TRANSFORMS: usize = 64;
const MAX_GROUP_DEPTH: usize = 16;
const MAX_GROUPS_PER_SLIDE: usize = 1_024;
const MAX_GROUP_SCALE: f64 = 256.0;
const COLOR_MAP_ALIASES: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];
const COLOR_MAP_SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];
const XPS_NS: &str = "http://schemas.microsoft.com/xps/2005/06";
const OFFICE_SVG_NS: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";
const XPS_RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const XPS_STRUCTURE_NS: &str = "http://schemas.microsoft.com/xps/2005/06/documentstructure";
const XPS_FIXED_REPRESENTATION_REL: &str =
    "http://schemas.microsoft.com/xps/2005/06/fixedrepresentation";
const XPS_DOCUMENT_STRUCTURE_REL: &str =
    "http://schemas.microsoft.com/xps/2005/06/documentstructure";
const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const STRICT_CHART_NS: &str = "http://purl.oclc.org/ooxml/drawingml/chart";
const DIAGRAM_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const STRICT_DIAGRAM_NS: &str = "http://purl.oclc.org/ooxml/drawingml/diagram";

struct Presentation {
    slide_paths: Vec<String>,
    slide_numbers: HashMap<String, usize>,
    width: f64,
    height: f64,
    title: String,
    author: Option<String>,
    metadata: crate::publication_metadata::Metadata,
    theme_colors: HashMap<String, String>,
    theme_fonts: ThemeFonts,
    theme_line_styles: Vec<Option<TableBorder>>,
    theme_fill_styles: ThemeFillStyles,
    theme_effect_styles: ThemeEffectStyles,
    table_styles: HashMap<String, DrawingTableStyle>,
}

#[derive(Clone, Default)]
struct DrawingTableStyle {
    regions: HashMap<String, TableCellStyle>,
    background: Option<TableBackground>,
}

#[derive(Clone, Default)]
struct ThemeFillStyles {
    fills: Vec<Option<Vec<u8>>>,
    background_fills: Vec<Option<Vec<u8>>>,
}

#[derive(Clone, Default)]
struct ThemeEffectStyles {
    styles: Vec<Option<Vec<u8>>>,
}

#[derive(Clone, Default)]
struct TableBackground {
    fill: Option<String>,
    gradient: Option<TableCellGradient>,
    pattern: Option<TableCellPattern>,
    shadow: Option<DrawingOuterShadow>,
}

#[derive(Clone)]
struct DrawingOuterShadow {
    color: String,
    offset_x: f64,
    offset_y: f64,
    blur_radius: f64,
}

#[derive(Clone)]
struct ShapeGlow {
    color: String,
    radius: f64,
}

#[derive(Clone, Default)]
struct TableCellStyle {
    fill: Option<String>,
    gradient: Option<TableCellGradient>,
    pattern: Option<TableCellPattern>,
    text_fill: Option<String>,
    font_family: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    borders: [Option<TableBorder>; 4],
    clear_borders: [bool; 4],
    inside_horizontal: Option<TableBorder>,
    clear_inside_horizontal: bool,
    inside_vertical: Option<TableBorder>,
    clear_inside_vertical: bool,
    diagonal_borders: [Option<TableBorder>; 2],
    clear_diagonal_borders: [bool; 2],
}

#[derive(Clone)]
struct TableCellGradient {
    kind: TableGradientKind,
    stops: Vec<(f64, String)>,
}

#[derive(Clone)]
enum TableGradientKind {
    Linear {
        angle_degrees: f64,
        scaled: bool,
    },
    RadialCircle {
        focus: Option<TableGradientFocusRect>,
    },
    RadialRect {
        focus: Option<TableGradientFocusRect>,
    },
}

#[derive(Clone, Copy)]
struct TableGradientFocusRect {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

#[derive(Clone)]
struct TableCellPattern {
    preset: String,
    foreground: String,
    background: Option<String>,
}

#[derive(Clone)]
struct TableBorder {
    color: String,
    thickness: f64,
    compound: CompoundLine,
    dash_array: Option<String>,
    dash_cap: Option<&'static str>,
    head_end: Option<LineEnd>,
    tail_end: Option<LineEnd>,
}

#[derive(Clone)]
struct TableCellEdgeRecord {
    row_start: usize,
    row_end: usize,
    column_start: usize,
    column_end: usize,
    geometry: BoxGeometry,
    borders: [Option<TableBorder>; 4],
}

#[derive(Clone, Copy, Default)]
struct ShapeLineJoin {
    kind: Option<&'static str>,
    miter_limit: Option<f64>,
}

#[derive(Clone, Copy)]
struct LineEnd {
    kind: LineEndKind,
    width_scale: f64,
    length_scale: f64,
}

#[derive(Clone, Copy)]
enum LineEndKind {
    Triangle,
    Stealth,
    Diamond,
    Oval,
    Arrow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CompoundLine {
    #[default]
    Single,
    Double,
    ThickThin,
    ThinThick,
    Triple,
}

impl TableCellStyle {
    fn overlay(&mut self, other: &Self) {
        if other.pattern.is_some() {
            self.fill = None;
            self.gradient = None;
            self.pattern.clone_from(&other.pattern);
        } else if other.gradient.is_some() {
            self.fill = None;
            self.pattern = None;
            self.gradient.clone_from(&other.gradient);
        } else if other.fill.is_some() {
            self.fill.clone_from(&other.fill);
            self.gradient = None;
            self.pattern = None;
        }
        if other.text_fill.is_some() {
            self.text_fill.clone_from(&other.text_fill);
        }
        if other.font_family.is_some() {
            self.font_family.clone_from(&other.font_family);
        }
        if other.bold.is_some() {
            self.bold = other.bold;
        }
        if other.italic.is_some() {
            self.italic = other.italic;
        }
        for index in 0..self.borders.len() {
            if other.clear_borders[index] {
                self.borders[index] = None;
                self.clear_borders[index] = true;
            } else if other.borders[index].is_some() {
                self.borders[index].clone_from(&other.borders[index]);
                self.clear_borders[index] = false;
            }
        }
        if other.clear_inside_horizontal {
            self.inside_horizontal = None;
            self.clear_inside_horizontal = true;
        } else if other.inside_horizontal.is_some() {
            self.inside_horizontal.clone_from(&other.inside_horizontal);
            self.clear_inside_horizontal = false;
        }
        if other.clear_inside_vertical {
            self.inside_vertical = None;
            self.clear_inside_vertical = true;
        } else if other.inside_vertical.is_some() {
            self.inside_vertical.clone_from(&other.inside_vertical);
            self.clear_inside_vertical = false;
        }
        for index in 0..self.diagonal_borders.len() {
            if other.clear_diagonal_borders[index] {
                self.diagonal_borders[index] = None;
                self.clear_diagonal_borders[index] = true;
            } else if other.diagonal_borders[index].is_some() {
                self.diagonal_borders[index].clone_from(&other.diagonal_borders[index]);
                self.clear_diagonal_borders[index] = false;
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ThemeFonts {
    major_latin: Option<String>,
    minor_latin: Option<String>,
    major_east_asian: Option<String>,
    minor_east_asian: Option<String>,
    major_complex: Option<String>,
    minor_complex: Option<String>,
    major_script: HashMap<String, String>,
    minor_script: HashMap<String, String>,
}

impl ThemeFonts {
    fn resolve<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        match name {
            "+mj-lt" => self.major_latin.as_deref(),
            "+mn-lt" => self.minor_latin.as_deref(),
            "+mj-ea" => self
                .major_east_asian
                .as_deref()
                .or(self.major_latin.as_deref()),
            "+mn-ea" => self
                .minor_east_asian
                .as_deref()
                .or(self.minor_latin.as_deref()),
            "+mj-cs" => self
                .major_complex
                .as_deref()
                .or(self.major_latin.as_deref()),
            "+mn-cs" => self
                .minor_complex
                .as_deref()
                .or(self.minor_latin.as_deref()),
            _ => return valid_typeface(name),
        }
    }

    fn default_latin(&self) -> Option<&str> {
        self.minor_latin.as_deref().or(self.major_latin.as_deref())
    }
}

fn valid_typeface(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || " .,_-".contains(character)))
    .then_some(name)
}

#[derive(Clone)]
struct Run {
    text: String,
    size: f64,
    baseline_shift: f64,
    fill: String,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    font_family: Option<String>,
    link: Option<String>,
}

#[derive(Clone, Copy)]
struct BoxGeometry {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    transform: Option<[f64; 6]>,
}

struct CustomGeometryPath {
    data: String,
    fill: CustomPathFillMode,
    stroke: bool,
    markers: CustomPathMarkers,
}

#[derive(Clone, Copy, Default)]
struct CustomPathMarkers {
    head: Option<ConnectorEndpoint>,
    tail: Option<ConnectorEndpoint>,
}

#[derive(Clone, Copy)]
struct ConnectorEndpoint {
    x: f64,
    y: f64,
    inward_x: f64,
    inward_y: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CustomPathFillMode {
    None,
    Normal,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

#[derive(Default)]
struct CustomGeometryBudget {
    commands: usize,
    points: usize,
    bytes: usize,
}

struct LayoutLine {
    fragments: Vec<(usize, String)>,
    alignment: String,
    indent: f64,
    right_margin: f64,
    marker: Option<(usize, f64)>,
    paragraph_before: f64,
    paragraph_after: f64,
    line_height: Option<f64>,
}

struct PictureResource {
    package_path: String,
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

#[derive(Clone)]
struct LayoutPlaceholder {
    geometry: BoxGeometry,
    style: RunStyle,
    font_size: Option<f64>,
    fill: Option<String>,
    font_family: Option<String>,
    list_styles: [Option<InheritedListStyle>; 9],
}

#[derive(Clone, Debug, PartialEq)]
enum ListMarkerValue {
    None,
    Character(String),
    AutoNumber { kind: String, start: u32 },
}

#[derive(Clone, Copy, Debug)]
enum DrawingSpacing {
    Points(f64),
    Percent(f64),
}

impl DrawingSpacing {
    fn resolve(self, font_size: f64) -> f64 {
        let value = match self {
            Self::Points(value) => value / 100.0 * 4.0 / 3.0,
            Self::Percent(value) => font_size * value / 100_000.0,
        };
        value.clamp(-MAX_PARAGRAPH_SPACING, MAX_PARAGRAPH_SPACING)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DrawingBulletSize {
    Text,
    Percent(u32),
    Points(u32),
}

impl DrawingBulletSize {
    fn resolve(self, text_size: f64) -> f64 {
        let size = match self {
            Self::Text => text_size,
            Self::Percent(value) => text_size * f64::from(value) / 100_000.0,
            Self::Points(value) => f64::from(value) / 100.0 * 4.0 / 3.0,
        };
        size.clamp(1.0, 128.0)
    }
}

#[derive(Clone, Default)]
struct InheritedListStyle {
    marker: Option<ListMarkerValue>,
    bullet_size: Option<DrawingBulletSize>,
    alignment: Option<String>,
    margin_left: Option<f64>,
    margin_right: Option<f64>,
    indent: Option<f64>,
    paragraph_before: Option<DrawingSpacing>,
    paragraph_after: Option<DrawingSpacing>,
    line_spacing: Option<DrawingSpacing>,
    text_style: RunStyle,
    text_size: Option<f64>,
    text_fill: Option<String>,
    text_font_family: Option<String>,
    fill: Option<String>,
    font_family: Option<String>,
}

pub(super) fn open(input: impl Read + Seek, len: u64, fallback: &str) -> Result<Vec<u8>> {
    let Package { mut zip, parts } = Package::open(input, len)?;
    let presentation = parse_presentation(&mut zip, &parts, fallback)?;
    let mut writer = BoundedXpsWriter::new();

    let content_types = String::from(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/FixedDocumentSequence.fdseq" ContentType="application/vnd.ms-package.xps-fixeddocumentsequence+xml"/><Override PartName="/Documents/1/Structure/DocStructure.struct" ContentType="application/vnd.ms-package.xps-documentstructure+xml"/><Default Extension="fdoc" ContentType="application/vnd.ms-package.xps-fixeddocument+xml"/><Default Extension="fpage" ContentType="application/vnd.ms-package.xps-fixedpage+xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/></Types>"#,
    );
    let root_rels = format!(
        r#"<Relationships xmlns="{XPS_RELS_NS}"><Relationship Id="r0" Type="{XPS_FIXED_REPRESENTATION_REL}" Target="/FixedDocumentSequence.fdseq"/></Relationships>"#
    );
    let sequence = format!(
        r#"<FixedDocumentSequence xmlns="{XPS_NS}"><DocumentReference Source="Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#
    );
    let mut fixed_document = format!("<FixedDocument xmlns=\"{XPS_NS}\">");
    let mut structure = format!(
        r#"<DocumentStructure xmlns="{XPS_STRUCTURE_NS}"><DocumentStructure.Outline><DocumentOutline>"#
    );
    let mut image_resources = HashMap::<String, PictureResource>::new();
    let mut master_color_maps = HashMap::<String, HashMap<String, String>>::new();
    let mut total_image_bytes = 0usize;
    let mut total_svg_pixels = 0usize;

    for (index, slide_path) in presentation.slide_paths.iter().enumerate() {
        let ordinal = index + 1;
        let page_path = format!("Documents/1/Pages/{ordinal}.fpage");
        fixed_document.push_str(&format!("<PageContent Source=\"Pages/{ordinal}.fpage\"/>"));

        let slide_bytes = read_part(&mut zip, &parts, slide_path, MAX_XML_BYTES)?;
        let slide_xml = parse_xml(&slide_bytes)?;
        if !is_presentation_node(slide_xml.root_element(), "sld") {
            return Err("A PowerPoint slide has an unsupported XML namespace".into());
        }
        let slide_rels_path = relationships_name(slide_path);
        let slide_rels = if parts.contains_key(&slide_rels_path) {
            let xml = read_part(&mut zip, &parts, &slide_rels_path, MAX_XML_BYTES)?;
            relationships(&xml, slide_path)?
        } else {
            BTreeMap::new()
        };
        let master_color_map = if let Some(layout_path) = slide_layout_path(&slide_rels)? {
            if let Some(mapping) = master_color_maps.get(layout_path) {
                mapping.clone()
            } else {
                let mapping = slide_master_color_map(&mut zip, &parts, layout_path)?;
                master_color_maps.insert(layout_path.to_owned(), mapping.clone());
                mapping
            }
        } else {
            HashMap::new()
        };
        let slide_colors = slide_theme_colors(
            slide_xml.root_element(),
            &presentation.theme_colors,
            &master_color_map,
        );
        let links = link_targets(&slide_rels, &presentation.slide_numbers);
        let layout_placeholders = slide_layout_placeholders(
            &mut zip,
            &parts,
            &slide_rels,
            &slide_colors,
            &presentation.theme_fonts,
            presentation.width,
            presentation.height,
        )?;
        let slide_title = slide_title(slide_xml.root_element(), ordinal);
        structure.push_str("<OutlineEntry Description=\"");
        escape_into(&mut structure, &slide_title);
        structure.push_str(&format!("\" OutlineTarget=\"../Pages/{ordinal}.fpage\"/>"));

        let mut page = format!(
            "<FixedPage xmlns=\"{XPS_NS}\" Width=\"{}\" Height=\"{}\">",
            number(presentation.width),
            number(presentation.height)
        );
        if let Some(background) = slide_background(slide_xml.root_element(), &slide_colors) {
            page.push_str(&format!(
                "<Path Data=\"F1 M 0,0 L {},0 {},{} 0,{} Z\" Fill=\"{}\"/>",
                number(presentation.width),
                number(presentation.width),
                number(presentation.height),
                number(presentation.height),
                background
            ));
        }
        let shape_tree = slide_xml
            .root_element()
            .descendants()
            .find(|node| is_presentation_node(*node, "spTree"));
        let Some(shape_tree) = shape_tree else {
            return Err("A PowerPoint slide has no shape tree".into());
        };
        let mut paragraph_count = 0usize;
        let mut glyph_count = 0usize;
        let mut group_count = 0usize;
        let mut chart_count = 0usize;
        let mut smartart_count = 0usize;
        render_slide_children(
            shape_tree,
            0,
            &mut group_count,
            &mut chart_count,
            &mut smartart_count,
            &links,
            &slide_rels,
            &slide_colors,
            &presentation.theme_fonts,
            &presentation.theme_line_styles,
            &presentation.theme_fill_styles,
            &presentation.theme_effect_styles,
            &presentation.table_styles,
            &layout_placeholders,
            &mut zip,
            &parts,
            &mut image_resources,
            &mut total_image_bytes,
            &mut total_svg_pixels,
            presentation.width,
            presentation.height,
            &mut page,
            &mut paragraph_count,
            &mut glyph_count,
        )?;
        page.push_str("</FixedPage>");
        if page.len() > MAX_FIXED_PAGE_BYTES {
            return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
        }
        writer.write_file(&page_path, page.as_bytes())?;
    }
    structure.push_str("</DocumentOutline></DocumentStructure.Outline></DocumentStructure>");
    fixed_document.push_str("</FixedDocument>");

    let document_rels = format!(
        r#"<Relationships xmlns="{XPS_RELS_NS}"><Relationship Id="structure" Type="{XPS_DOCUMENT_STRUCTURE_REL}" Target="Structure/DocStructure.struct"/></Relationships>"#
    );
    let core = core_properties(
        &presentation.title,
        presentation.author.as_deref(),
        &presentation.metadata,
    );
    for (path, bytes) in [
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("FixedDocumentSequence.fdseq", sequence.as_bytes()),
        ("Documents/1/FixedDocument.fdoc", fixed_document.as_bytes()),
        (
            "Documents/1/_rels/FixedDocument.fdoc.rels",
            document_rels.as_bytes(),
        ),
        (
            "Documents/1/Structure/DocStructure.struct",
            structure.as_bytes(),
        ),
        ("docProps/core.xml", core.as_bytes()),
    ] {
        writer.write_file(path, bytes)?;
    }
    for resource in image_resources.values() {
        writer.write_file(&resource.package_path, &resource.bytes)?;
    }
    writer.finish()
}

#[allow(clippy::too_many_arguments)]
fn render_slide_children<R: Read + Seek>(
    parent: Node<'_, '_>,
    depth: usize,
    group_count: &mut usize,
    chart_count: &mut usize,
    smartart_count: &mut usize,
    links: &HashMap<String, String>,
    slide_relationships: &BTreeMap<String, Relationship>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    theme_line_styles: &[Option<TableBorder>],
    theme_fill_styles: &ThemeFillStyles,
    theme_effect_styles: &ThemeEffectStyles,
    table_styles: &HashMap<String, DrawingTableStyle>,
    layout_placeholders: &HashMap<String, LayoutPlaceholder>,
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    image_resources: &mut HashMap<String, PictureResource>,
    total_image_bytes: &mut usize,
    total_svg_pixels: &mut usize,
    page_width: f64,
    page_height: f64,
    page: &mut String,
    paragraphs: &mut usize,
    glyphs: &mut usize,
) -> Result<()> {
    for shape in parent.children().filter(|node| node.is_element()) {
        let before = page.len();
        if is_presentation_node(shape, "sp") || is_presentation_node(shape, "cxnSp") {
            let shape_opacity = drawing_visual_alpha_modulation(shape).filter(|value| *value < 1.0);
            if let Some(opacity) = shape_opacity {
                page.push_str("<Canvas Opacity=\"");
                page.push_str(&number(opacity));
                page.push_str("\">");
            }
            render_shape(
                shape,
                links,
                theme_colors,
                theme_fonts,
                theme_line_styles,
                theme_fill_styles,
                theme_effect_styles,
                layout_placeholders,
                page_width,
                page_height,
                page,
                paragraphs,
                glyphs,
            )?;
            if shape_opacity.is_some() {
                page.push_str("</Canvas>");
            }
        } else if is_presentation_node(shape, "pic") {
            let picture_opacity =
                drawing_visual_alpha_modulation(shape).filter(|value| *value < 1.0);
            if let Some(opacity) = picture_opacity {
                page.push_str("<Canvas Opacity=\"");
                page.push_str(&number(opacity));
                page.push_str("\">");
            }
            render_picture(
                shape,
                slide_relationships,
                zip,
                parts,
                image_resources,
                total_image_bytes,
                total_svg_pixels,
                page_width,
                page_height,
                page,
                glyphs,
            )?;
            if picture_opacity.is_some() {
                page.push_str("</Canvas>");
            }
        } else if is_presentation_node(shape, "graphicFrame") {
            let is_chart = shape.descendants().any(|node| {
                is_drawing_node(node, "graphicData")
                    && node
                        .attribute("uri")
                        .is_some_and(|uri| uri.ends_with("/chart"))
            });
            if is_chart {
                *chart_count += 1;
                if *chart_count <= MAX_CHARTS_PER_SLIDE {
                    render_chart_frame(
                        shape,
                        slide_relationships,
                        zip,
                        parts,
                        theme_colors,
                        page_width,
                        page_height,
                        page,
                        glyphs,
                    )?;
                }
            }
            let is_diagram = shape.descendants().any(|node| {
                is_drawing_node(node, "graphicData")
                    && node
                        .attribute("uri")
                        .is_some_and(|uri| uri.ends_with("/diagram"))
            });
            if is_diagram {
                *smartart_count += 1;
                if *smartart_count <= MAX_SMARTART_DIAGRAMS_PER_SLIDE {
                    render_diagram_frame(
                        shape,
                        slide_relationships,
                        zip,
                        parts,
                        page_width,
                        page_height,
                        page,
                        glyphs,
                    )?;
                }
            }
            render_table(
                shape,
                links,
                theme_colors,
                theme_fonts,
                table_styles,
                page_width,
                page_height,
                page,
                paragraphs,
                glyphs,
            )?;
        } else if is_presentation_node(shape, "grpSp") {
            if depth >= MAX_GROUP_DEPTH {
                return Err("A PowerPoint slide exceeds the 16-level group nesting limit".into());
            }
            *group_count += 1;
            if *group_count > MAX_GROUPS_PER_SLIDE {
                return Err("A PowerPoint slide contains too many shape groups".into());
            }
            if let Some(transform) = group_transform(shape) {
                page.push_str("<Canvas");
                if let Some(opacity) = group_alpha_modulation(shape).filter(|value| *value < 1.0) {
                    page.push_str(" Opacity=\"");
                    page.push_str(&number(opacity));
                    page.push('"');
                }
                page.push_str(" RenderTransform=\"");
                page.push_str(&matrix_text(transform));
                page.push_str("\">");
                render_slide_children(
                    shape,
                    depth + 1,
                    group_count,
                    chart_count,
                    smartart_count,
                    links,
                    slide_relationships,
                    theme_colors,
                    theme_fonts,
                    theme_line_styles,
                    theme_fill_styles,
                    theme_effect_styles,
                    table_styles,
                    layout_placeholders,
                    zip,
                    parts,
                    image_resources,
                    total_image_bytes,
                    total_svg_pixels,
                    page_width,
                    page_height,
                    page,
                    paragraphs,
                    glyphs,
                )?;
                page.push_str("</Canvas>");
            }
        }
        if page.len().saturating_sub(before) > MAX_FIXED_PAGE_BYTES
            || page.len() > MAX_FIXED_PAGE_BYTES
        {
            return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
        }
    }
    Ok(())
}

struct BoundedXpsWriter {
    zip: Option<ZipWriter<std::io::Cursor<Vec<u8>>>>,
    expanded: usize,
    files: HashSet<String>,
}

impl BoundedXpsWriter {
    fn new() -> Self {
        Self {
            zip: Some(ZipWriter::new(std::io::Cursor::new(Vec::new()))),
            expanded: 0,
            files: HashSet::new(),
        }
    }

    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<()> {
        self.expanded = self
            .expanded
            .checked_add(bytes.len())
            .ok_or("The PowerPoint fixed-page output size overflows")?;
        if self.expanded > MAX_FIXED_OUTPUT_BYTES {
            return Err("The PowerPoint fixed-page package exceeds the 32 MiB output limit".into());
        }
        if !self.files.insert(path.to_owned()) {
            return Err("The PowerPoint fixed-page package repeats a part".into());
        }
        let zip = self
            .zip
            .as_mut()
            .ok_or("The PowerPoint fixed-page package is closed")?;
        zip.start_file(
            path,
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )?;
        zip.write_all(bytes)?;
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<u8>> {
        let zip = self
            .zip
            .take()
            .ok_or("The PowerPoint fixed-page package is closed")?;
        let bytes = zip.finish()?.into_inner();
        if bytes.len() > MAX_FIXED_OUTPUT_BYTES {
            return Err("The PowerPoint fixed-page package exceeds the 32 MiB output limit".into());
        }
        Ok(bytes)
    }
}

fn parse_presentation<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    fallback: &str,
) -> Result<Presentation> {
    let presentation_path = find_presentation_path(zip, parts)?;
    let presentation_bytes = read_part(zip, parts, &presentation_path, MAX_XML_BYTES)?;
    let xml = parse_xml(&presentation_bytes)?;
    if !is_presentation_node(xml.root_element(), "presentation") {
        return Err("The PowerPoint presentation has an unsupported XML namespace".into());
    }
    let slide_size = xml
        .root_element()
        .children()
        .find(|node| is_presentation_node(*node, "sldSz"))
        .ok_or("The PowerPoint presentation has no slide size")?;
    let emu_width = bounded_emu(slide_size.attribute("cx"))?;
    let emu_height = bounded_emu(slide_size.attribute("cy"))?;
    let width = emu_width / EMU_PER_PIXEL;
    let height = emu_height / EMU_PER_PIXEL;
    if width < 1.0 || height < 1.0 {
        return Err("The PowerPoint slide canvas is smaller than one display pixel".into());
    }

    let rels_path = relationships_name(&presentation_path);
    let rels_xml = read_part(zip, parts, &rels_path, MAX_XML_BYTES)?;
    let rels = relationships(&rels_xml, &presentation_path)?;
    let mut theme_targets = rels
        .values()
        .filter(|relation| relation.kind.ends_with("/theme") && !relation.external)
        .map(|relation| relation.target.as_str());
    let (theme_colors, theme_fonts, theme_line_styles, theme_fill_styles, theme_effect_styles) =
        if let Some(theme_path) = theme_targets.next() {
            if theme_targets.next().is_some() {
                return Err("The PowerPoint presentation has multiple theme relationships".into());
            }
            let bytes = read_part(zip, parts, theme_path, MAX_XML_BYTES)?;
            let colors = parse_theme_colors(&bytes)?;
            let fonts = parse_theme_fonts(&bytes)?;
            let line_styles = parse_theme_line_styles(&bytes, &colors)?;
            let fill_styles = parse_theme_fill_styles(&bytes)?;
            let effect_styles = parse_theme_effect_styles(&bytes)?;
            (colors, fonts, line_styles, fill_styles, effect_styles)
        } else {
            (
                HashMap::new(),
                ThemeFonts::default(),
                Vec::new(),
                ThemeFillStyles::default(),
                ThemeEffectStyles::default(),
            )
        };
    let mut table_style_targets = rels
        .values()
        .filter(|relation| relation.kind.ends_with("/tableStyles") && !relation.external)
        .map(|relation| relation.target.as_str());
    let table_styles = if let Some(table_styles_path) = table_style_targets.next() {
        if table_style_targets.next().is_some() {
            return Err(
                "The PowerPoint presentation has multiple table-style relationships".into(),
            );
        }
        let bytes = read_part(zip, parts, table_styles_path, MAX_XML_BYTES)?;
        parse_table_styles_with_theme_effects(
            &bytes,
            &theme_colors,
            &theme_fonts,
            &theme_line_styles,
            &theme_fill_styles,
            &theme_effect_styles,
        )?
    } else {
        HashMap::new()
    };
    let slide_list = xml
        .root_element()
        .children()
        .find(|node| is_presentation_node(*node, "sldIdLst"))
        .ok_or("The PowerPoint presentation has no slide list")?;
    let mut slide_paths = Vec::new();
    let mut slide_numbers = HashMap::new();
    let mut relation_ids = HashSet::new();
    for slide in slide_list
        .children()
        .filter(|node| is_presentation_node(*node, "sldId"))
    {
        let relation_id = slide
            .attribute((OFFICE_REL, "id"))
            .or_else(|| slide.attribute((STRICT_OFFICE_REL, "id")))
            .ok_or("A PowerPoint slide has no relationship ID")?;
        if !relation_ids.insert(relation_id.to_owned()) {
            return Err("The PowerPoint presentation repeats a slide relationship".into());
        }
        let relation = rels
            .get(relation_id)
            .filter(|relation| relation.kind.ends_with("/slide") && !relation.external)
            .ok_or("A PowerPoint slide relationship is missing or unsupported")?;
        if !parts.contains_key(&relation.target) || slide_numbers.contains_key(&relation.target) {
            return Err("A PowerPoint slide path is missing or duplicated".into());
        }
        let number = slide_paths.len() + 1;
        slide_numbers.insert(relation.target.clone(), number);
        slide_paths.push(relation.target.clone());
        if slide_paths.len() > MAX_SLIDES {
            return Err("The PowerPoint presentation contains too many slides".into());
        }
    }
    if slide_paths.is_empty() {
        return Err("The PowerPoint presentation contains no slides".into());
    }
    let (title, author, metadata) = read_metadata(zip, parts, fallback)?;
    Ok(Presentation {
        slide_paths,
        slide_numbers,
        width,
        height,
        title,
        author,
        metadata,
        theme_colors,
        theme_fonts,
        theme_line_styles,
        theme_fill_styles,
        theme_effect_styles,
        table_styles,
    })
}

fn find_presentation_path<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
) -> Result<String> {
    let root_rels = read_part(zip, parts, "_rels/.rels", MAX_XML_BYTES)?;
    let root_rels = relationships(&root_rels, "")?;
    let mut paths = root_rels
        .values()
        .filter(|relation| relation.kind.ends_with("/officeDocument") && !relation.external)
        .map(|relation| relation.target.clone());
    let path = paths
        .next()
        .ok_or("The PowerPoint package has no presentation relationship")?;
    if paths.next().is_some() {
        return Err("The PowerPoint package has multiple presentation relationships".into());
    }
    let types = read_part(zip, parts, "[Content_Types].xml", MAX_XML_BYTES)?;
    let types = parse_xml(&types)?;
    let declared = types
        .root_element()
        .children()
        .filter(|node| node.has_tag_name((TYPES_NS, "Override")))
        .any(|node| {
            node.attribute("PartName")
                .is_some_and(|name| name.trim_start_matches('/') == path)
                && node.attribute("ContentType") == Some(MAIN_TYPE)
        });
    if !declared {
        return Err("The package does not declare a macro-free PresentationML document".into());
    }
    Ok(path)
}

fn bounded_emu(value: Option<&str>) -> Result<f64> {
    let value = value
        .ok_or("A PowerPoint slide dimension is missing")?
        .parse::<f64>()
        .map_err(|_| "A PowerPoint slide dimension is invalid")?;
    if !value.is_finite() || value <= 0.0 || value > MAX_SLIDE_EMU {
        return Err("A PowerPoint slide dimension is outside the supported range".into());
    }
    Ok(value)
}

fn slide_title(slide: Node<'_, '_>, ordinal: usize) -> String {
    slide
        .descendants()
        .find(|node| {
            is_presentation_node(*node, "ph")
                && matches!(node.attribute("type"), Some("title" | "ctrTitle"))
        })
        .and_then(|placeholder| {
            placeholder
                .ancestors()
                .find(|node| is_presentation_node(*node, "sp"))
        })
        .map(visible_text)
        .map(|title| title.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|title| !title.is_empty() && title.len() <= 512)
        .unwrap_or_else(|| format!("Slide {ordinal}"))
}

fn slide_layout_placeholders<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    relationships: &BTreeMap<String, Relationship>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    page_width: f64,
    page_height: f64,
) -> Result<HashMap<String, LayoutPlaceholder>> {
    let Some(layout_path) = slide_layout_path(relationships)? else {
        return Ok(HashMap::new());
    };
    if !parts.contains_key(layout_path) {
        return Err("A PowerPoint slide layout is missing".into());
    }
    let mut placeholders = HashMap::new();
    let mut count = 0usize;
    let mut master_list_styles = HashMap::new();
    if let Some(master_path) = slide_master_path(zip, parts, layout_path)? {
        if !parts.contains_key(&master_path) {
            return Err("A PowerPoint slide master is missing".into());
        }
        let bytes = read_part(zip, parts, &master_path, MAX_XML_BYTES)?;
        let xml = parse_xml(&bytes)?;
        if !is_presentation_node(xml.root_element(), "sldMaster") {
            return Err("A PowerPoint slide master has an unsupported XML namespace".into());
        }
        master_list_styles = master_text_list_styles(xml.root_element(), theme_colors, theme_fonts);
        if let Some(shape_tree) = xml
            .root_element()
            .descendants()
            .find(|node| is_presentation_node(*node, "spTree"))
        {
            for shape in shape_tree
                .children()
                .filter(|node| is_presentation_node(*node, "sp"))
            {
                let keys = placeholder_keys(shape);
                if keys.is_empty() {
                    continue;
                }
                count += 1;
                if count > MAX_LAYOUT_PLACEHOLDERS {
                    return Err("A PowerPoint slide master has too many placeholders".into());
                }
                let inherited_list_styles = keys.iter().find_map(|key| master_list_styles.get(key));
                let Some(defaults) = placeholder_defaults(
                    shape,
                    None,
                    inherited_list_styles,
                    theme_colors,
                    theme_fonts,
                    page_width,
                    page_height,
                ) else {
                    continue;
                };
                for key in keys {
                    placeholders.entry(key).or_insert_with(|| defaults.clone());
                }
            }
        }
    }
    let bytes = read_part(zip, parts, layout_path, MAX_XML_BYTES)?;
    let xml = parse_xml(&bytes)?;
    if !is_presentation_node(xml.root_element(), "sldLayout") {
        return Err("A PowerPoint slide layout has an unsupported XML namespace".into());
    }
    let Some(shape_tree) = xml
        .root_element()
        .descendants()
        .find(|node| is_presentation_node(*node, "spTree"))
    else {
        return Ok(placeholders);
    };
    let mut seen_layout_keys = HashSet::new();
    for shape in shape_tree
        .children()
        .filter(|node| is_presentation_node(*node, "sp"))
    {
        let keys = placeholder_keys(shape);
        if keys.is_empty() {
            continue;
        }
        count += 1;
        if count > MAX_LAYOUT_PLACEHOLDERS {
            return Err("A PowerPoint slide layout has too many placeholders".into());
        }
        let inherited = keys.iter().find_map(|key| placeholders.get(key));
        let inherited_list_styles = keys.iter().find_map(|key| master_list_styles.get(key));
        let Some(defaults) = placeholder_defaults(
            shape,
            inherited,
            inherited_list_styles,
            theme_colors,
            theme_fonts,
            page_width,
            page_height,
        ) else {
            continue;
        };
        for key in keys {
            if seen_layout_keys.insert(key.clone()) {
                placeholders.insert(key, defaults.clone());
            }
        }
    }
    Ok(placeholders)
}

fn placeholder_defaults(
    shape: Node<'_, '_>,
    inherited: Option<&LayoutPlaceholder>,
    inherited_list_styles: Option<&[Option<InheritedListStyle>; 9]>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    page_width: f64,
    page_height: f64,
) -> Option<LayoutPlaceholder> {
    let geometry = shape_geometry(shape, page_width, page_height)
        .or_else(|| inherited.map(|value| value.geometry))?;
    let (style, font_size, fill, font_family) =
        layout_text_defaults(shape, theme_colors, theme_fonts);
    let text_body = shape
        .children()
        .find(|node| is_presentation_node(*node, "txBody"));
    let local_list_styles = text_body
        .map(|body| list_styles_from_text_body(body, theme_colors, theme_fonts))
        .unwrap_or_else(empty_list_styles);
    let list_styles = overlay_list_styles(
        inherited
            .map(|value| &value.list_styles)
            .or(inherited_list_styles),
        &local_list_styles,
    );
    Some(LayoutPlaceholder {
        geometry,
        style: inherited.map_or(style, |value| value.style.overlay(style)),
        font_size: font_size.or_else(|| inherited.and_then(|value| value.font_size)),
        fill: fill.or_else(|| inherited.and_then(|value| value.fill.clone())),
        font_family: font_family.or_else(|| inherited.and_then(|value| value.font_family.clone())),
        list_styles,
    })
}

fn empty_list_styles() -> [Option<InheritedListStyle>; 9] {
    std::array::from_fn(|_| None)
}

fn master_text_list_styles(
    master: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
) -> HashMap<String, [Option<InheritedListStyle>; 9]> {
    let Some(text_styles) = master
        .children()
        .find(|node| is_presentation_node(*node, "txStyles"))
    else {
        return HashMap::new();
    };
    let mut styles = HashMap::new();
    for (style_name, placeholder_types) in [
        ("titleStyle", &["title", "ctrTitle"][..]),
        ("bodyStyle", &["body"][..]),
        (
            "otherStyle",
            &[
                "obj", "subTitle", "dt", "ftr", "sldNum", "chart", "tbl", "clipArt", "dgm",
                "media", "sldImg", "pic",
            ][..],
        ),
    ] {
        let Some(style_node) = text_styles
            .children()
            .find(|node| is_presentation_node(*node, style_name))
        else {
            continue;
        };
        let list_styles = list_styles_from_style_node(style_node, theme_colors, theme_fonts);
        for placeholder_type in placeholder_types {
            styles.insert(format!("type:{placeholder_type}"), list_styles.clone());
        }
    }
    styles
}

fn list_styles_from_text_body(
    text_body: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
) -> [Option<InheritedListStyle>; 9] {
    let Some(list_style) = text_body
        .children()
        .find(|node| is_drawing_node(*node, "lstStyle"))
    else {
        return empty_list_styles();
    };
    list_styles_from_style_node(list_style, theme_colors, theme_fonts)
}

fn list_styles_from_style_node(
    style_node: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
) -> [Option<InheritedListStyle>; 9] {
    let default = style_node
        .children()
        .find(|node| is_drawing_node(*node, "defPPr"))
        .map(|properties| inherited_list_style(properties, theme_colors, theme_fonts));
    std::array::from_fn(|level| {
        let name = format!("lvl{}pPr", level + 1);
        let local = style_node
            .children()
            .find(|node| is_drawing_node(*node, &name))
            .map(|properties| inherited_list_style(properties, theme_colors, theme_fonts));
        match (&default, local) {
            (None, None) => None,
            (Some(style), None) => Some(style.clone()),
            (None, Some(style)) => Some(style),
            (Some(base), Some(local)) => Some(overlay_inherited_list_style(base, &local)),
        }
    })
}

fn inherited_list_style(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
) -> InheritedListStyle {
    let marker = list_marker_value(Some(properties));
    let text_defaults = properties
        .children()
        .find(|node| is_drawing_node(*node, "defRPr"));
    let fill = properties
        .children()
        .find(|node| is_drawing_node(*node, "buClr"))
        .and_then(|color| drawing_color(color, theme_colors));
    let font_family = properties
        .children()
        .find(|node| is_drawing_node(*node, "buFont"))
        .and_then(|font| font.attribute("typeface"))
        .and_then(|family| theme_fonts.resolve(family).map(str::to_owned));
    let margin_left =
        emu_attr(properties, "marL").map(|value| value.clamp(0.0, MAX_SLIDE_EMU) / EMU_PER_PIXEL);
    let margin_right =
        emu_attr(properties, "marR").map(|value| value.clamp(0.0, MAX_SLIDE_EMU) / EMU_PER_PIXEL);
    let indent = emu_attr(properties, "indent")
        .map(|value| value.clamp(-MAX_SLIDE_EMU, MAX_SLIDE_EMU) / EMU_PER_PIXEL);
    InheritedListStyle {
        marker,
        bullet_size: drawing_bullet_size(Some(properties)),
        alignment: drawing_alignment(Some(properties)),
        margin_left,
        margin_right,
        indent,
        paragraph_before: drawing_spacing_spec(Some(properties), "spcBef"),
        paragraph_after: drawing_spacing_spec(Some(properties), "spcAft"),
        line_spacing: drawing_spacing_spec(Some(properties), "lnSpc"),
        text_style: text_defaults.map_or(RunStyle::default(), properties_style),
        text_size: font_size(text_defaults),
        text_fill: text_defaults.and_then(|defaults| solid_fill_color(defaults, theme_colors)),
        text_font_family: typeface_from_properties(text_defaults, theme_fonts),
        fill,
        font_family,
    }
}

fn overlay_list_styles(
    inherited: Option<&[Option<InheritedListStyle>; 9]>,
    local: &[Option<InheritedListStyle>; 9],
) -> [Option<InheritedListStyle>; 9] {
    std::array::from_fn(|level| {
        let base = inherited.and_then(|styles| styles[level].as_ref());
        let local = local[level].as_ref();
        if base.is_none() && local.is_none() {
            return None;
        }
        match (base, local) {
            (Some(base), Some(local)) => Some(overlay_inherited_list_style(base, local)),
            (Some(style), None) | (None, Some(style)) => Some(style.clone()),
            (None, None) => None,
        }
    })
}

fn overlay_inherited_list_style(
    base: &InheritedListStyle,
    local: &InheritedListStyle,
) -> InheritedListStyle {
    InheritedListStyle {
        marker: local.marker.clone().or_else(|| base.marker.clone()),
        bullet_size: local.bullet_size.or(base.bullet_size),
        alignment: local.alignment.clone().or_else(|| base.alignment.clone()),
        margin_left: local.margin_left.or(base.margin_left),
        margin_right: local.margin_right.or(base.margin_right),
        indent: local.indent.or(base.indent),
        paragraph_before: local.paragraph_before.or(base.paragraph_before),
        paragraph_after: local.paragraph_after.or(base.paragraph_after),
        line_spacing: local.line_spacing.or(base.line_spacing),
        text_style: base.text_style.overlay(local.text_style),
        text_size: local.text_size.or(base.text_size),
        text_fill: local.text_fill.clone().or_else(|| base.text_fill.clone()),
        text_font_family: local
            .text_font_family
            .clone()
            .or_else(|| base.text_font_family.clone()),
        fill: local.fill.clone().or_else(|| base.fill.clone()),
        font_family: local
            .font_family
            .clone()
            .or_else(|| base.font_family.clone()),
    }
}

fn slide_layout_path(relationships: &BTreeMap<String, Relationship>) -> Result<Option<&str>> {
    let mut targets = relationships
        .values()
        .filter(|relation| relation.kind.ends_with("/slideLayout") && !relation.external)
        .map(|relation| relation.target.as_str());
    let Some(layout_path) = targets.next() else {
        return Ok(None);
    };
    if targets.next().is_some() {
        return Err("A PowerPoint slide has multiple layout relationships".into());
    }
    Ok(Some(layout_path))
}

fn slide_master_color_map<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    layout_path: &str,
) -> Result<HashMap<String, String>> {
    let Some(master_path) = slide_master_path(zip, parts, layout_path)? else {
        return Ok(HashMap::new());
    };
    let master_bytes = read_part(zip, parts, &master_path, MAX_XML_BYTES)?;
    let master_xml = parse_xml(&master_bytes)?;
    if !is_presentation_node(master_xml.root_element(), "sldMaster") {
        return Err("A PowerPoint slide master has an unsupported XML namespace".into());
    }
    let Some(mapping) = master_xml
        .root_element()
        .children()
        .find(|node| is_presentation_node(*node, "clrMap"))
    else {
        return Ok(HashMap::new());
    };
    Ok(color_mapping(mapping))
}

fn slide_master_path<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    layout_path: &str,
) -> Result<Option<String>> {
    let layout_rels_path = relationships_name(layout_path);
    if !parts.contains_key(&layout_rels_path) {
        return Ok(None);
    }
    let rels_bytes = read_part(zip, parts, &layout_rels_path, MAX_XML_BYTES)?;
    let rels = relationships(&rels_bytes, layout_path)?;
    let mut masters = rels
        .values()
        .filter(|relation| relation.kind.ends_with("/slideMaster") && !relation.external)
        .map(|relation| relation.target.as_str());
    let Some(master_path) = masters.next() else {
        return Ok(None);
    };
    if masters.next().is_some() {
        return Err("A PowerPoint slide layout has multiple master relationships".into());
    }
    Ok(Some(master_path.to_owned()))
}

fn color_mapping(node: Node<'_, '_>) -> HashMap<String, String> {
    COLOR_MAP_ALIASES
        .into_iter()
        .filter_map(|alias| {
            let slot = node.attribute(alias)?;
            COLOR_MAP_SLOTS
                .contains(&slot)
                .then(|| (alias.to_owned(), slot.to_owned()))
        })
        .collect()
}

fn apply_color_mapping(
    colors: &mut HashMap<String, String>,
    theme_colors: &HashMap<String, String>,
    mapping: &HashMap<String, String>,
) {
    for alias in COLOR_MAP_ALIASES {
        if let Some(color) = mapping.get(alias).and_then(|slot| theme_colors.get(slot)) {
            colors.insert(alias.to_owned(), color.clone());
        }
    }
}

impl ThemeFonts {
    fn resolve_for_language<'a>(
        &'a self,
        name: &'a str,
        language: Option<&str>,
    ) -> Option<&'a str> {
        let specific =
            language
                .and_then(drawing_script_for_language)
                .and_then(|script| match name {
                    "+mj-lt" | "+mj-ea" | "+mj-cs" => self.major_script.get(script),
                    "+mn-lt" | "+mn-ea" | "+mn-cs" => self.minor_script.get(script),
                    _ => None,
                });
        specific.map(String::as_str).or_else(|| self.resolve(name))
    }

    fn script_family_for_reference(&self, name: &str, language: Option<&str>) -> Option<&str> {
        let script = language.and_then(drawing_script_for_language)?;
        match name {
            "+mj-lt" | "+mj-ea" | "+mj-cs" => self.major_script.get(script),
            "+mn-lt" | "+mn-ea" | "+mn-cs" => self.minor_script.get(script),
            _ => None,
        }
        .map(String::as_str)
    }
}

/// Map DrawingML's language tags to the script identifiers used by theme font
/// entries. A script-specific theme face takes precedence over its generic EA/CS
/// face; unknown or ambiguous languages keep the declared generic family.
fn drawing_script_for_language(language: &str) -> Option<&'static str> {
    let mut parts = language.split(['-', '_']);
    let primary = parts.next()?.to_ascii_lowercase();
    let mut explicit_script = None;
    let mut region = None;
    for part in parts {
        if part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            explicit_script = Some(part.to_ascii_lowercase());
        } else if (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_alphabetic()))
            || (part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            region = Some(part.to_ascii_uppercase());
        }
    }
    if let Some(script) = explicit_script {
        return match script.as_str() {
            "jpan" => Some("Jpan"),
            "hans" => Some("Hans"),
            "hant" => Some("Hant"),
            "hang" => Some("Hang"),
            "bopo" => Some("Bopo"),
            "arab" => Some("Arab"),
            "hebr" => Some("Hebr"),
            "deva" => Some("Deva"),
            "thai" => Some("Thai"),
            "beng" => Some("Beng"),
            "guru" => Some("Guru"),
            "gujr" => Some("Gujr"),
            "orya" => Some("Orya"),
            "taml" => Some("Taml"),
            "telu" => Some("Telu"),
            "knda" => Some("Knda"),
            "mlym" => Some("Mlym"),
            "sinh" => Some("Sinh"),
            "khmr" => Some("Khmr"),
            "laoo" => Some("Laoo"),
            "mymr" => Some("Mymr"),
            "tibt" => Some("Tibt"),
            "geor" => Some("Geor"),
            "armn" => Some("Armn"),
            "grek" => Some("Grek"),
            "cyrl" => Some("Cyrl"),
            _ => None,
        };
    }
    match primary.as_str() {
        "ja" => Some("Jpan"),
        "zh" if matches!(region.as_deref(), Some("TW" | "HK" | "MO")) => Some("Hant"),
        "zh" => Some("Hans"),
        "ko" => Some("Hang"),
        "ar" | "fa" | "ur" | "ps" | "sd" | "ug" => Some("Arab"),
        "he" | "yi" => Some("Hebr"),
        "hi" | "mr" | "ne" | "sa" => Some("Deva"),
        "th" => Some("Thai"),
        "bn" | "as" => Some("Beng"),
        "pa" => Some("Guru"),
        "gu" => Some("Gujr"),
        "or" => Some("Orya"),
        "ta" => Some("Taml"),
        "te" => Some("Telu"),
        "kn" => Some("Knda"),
        "ml" => Some("Mlym"),
        "si" => Some("Sinh"),
        "km" => Some("Khmr"),
        "lo" => Some("Laoo"),
        "my" => Some("Mymr"),
        "bo" => Some("Tibt"),
        "ka" => Some("Geor"),
        "hy" => Some("Armn"),
        "el" => Some("Grek"),
        "ru" | "uk" | "bg" | "mk" | "be" | "ky" | "mn" | "tg" => Some("Cyrl"),
        _ => None,
    }
}

fn parse_theme_script_fonts(font_group: Option<Node<'_, '_>>) -> HashMap<String, String> {
    let mut fonts = HashMap::new();
    let Some(font_group) = font_group else {
        return fonts;
    };
    for font in font_group
        .children()
        .filter(|node| is_drawing_node(*node, "font"))
        .take(MAX_THEME_SCRIPT_FONTS)
    {
        let Some(script) = font.attribute("script").filter(|script| {
            script.len() == 4 && script.bytes().all(|byte| byte.is_ascii_alphabetic())
        }) else {
            continue;
        };
        let Some(family) = font
            .attribute("typeface")
            .and_then(valid_typeface)
            .map(str::to_owned)
        else {
            continue;
        };
        let mut canonical = script.to_ascii_lowercase();
        canonical[..1].make_ascii_uppercase();
        fonts.entry(canonical).or_insert(family);
    }
    fonts
}

fn layout_text_defaults(
    shape: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
) -> (RunStyle, Option<f64>, Option<String>, Option<String>) {
    let defaults = shape
        .children()
        .find(|node| is_presentation_node(*node, "txBody"))
        .and_then(|body| body.children().find(|node| is_drawing_node(*node, "p")));
    let Some(paragraph) = defaults else {
        return (RunStyle::default(), None, None, None);
    };
    let properties = paragraph
        .children()
        .find(|node| is_drawing_node(*node, "pPr"))
        .and_then(|properties| {
            properties
                .children()
                .find(|node| is_drawing_node(*node, "defRPr"))
        });
    (
        paragraph_default_style(paragraph),
        font_size(properties),
        properties.and_then(|value| solid_fill_color(value, theme_colors)),
        typeface_from_properties(properties, theme_fonts),
    )
}

fn placeholder_keys(shape: Node<'_, '_>) -> Vec<String> {
    let Some(placeholder) = shape
        .descendants()
        .find(|node| is_presentation_node(*node, "ph"))
    else {
        return Vec::new();
    };
    let mut keys = Vec::with_capacity(2);
    if let Some(index) = placeholder
        .attribute("idx")
        .filter(|value| value.len() <= 10 && value.bytes().all(|byte| byte.is_ascii_digit()))
    {
        keys.push(format!("idx:{index}"));
    }
    let kind = placeholder.attribute("type").unwrap_or("obj").trim();
    if !kind.is_empty() && kind.len() <= 32 && kind.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        keys.push(format!("type:{kind}"));
    }
    keys
}

fn slide_background(slide: Node<'_, '_>, theme_colors: &HashMap<String, String>) -> Option<String> {
    let background = slide
        .children()
        .find(|node| is_presentation_node(*node, "cSld"))?
        .children()
        .find(|node| is_presentation_node(*node, "bg"))?;
    background
        .children()
        .find(|node| is_drawing_node(*node, "bgPr"))
        .and_then(|properties| solid_fill_color(properties, theme_colors))
}

fn list_level(paragraph_properties: Option<Node<'_, '_>>) -> usize {
    paragraph_properties
        .and_then(|properties| properties.attribute("lvl"))
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|level| *level <= 8)
        .unwrap_or(0)
}

fn list_level_properties<'a, 'input>(
    text_body: Node<'a, 'input>,
    level: usize,
) -> Option<Node<'a, 'input>> {
    let name = format!("lvl{}pPr", level + 1);
    text_body
        .children()
        .find(|node| is_drawing_node(*node, "lstStyle"))?
        .children()
        .find(|node| is_drawing_node(*node, &name))
}

#[cfg(test)]
fn paragraph_list_marker(
    direct: Option<Node<'_, '_>>,
    inherited: Option<Node<'_, '_>>,
    level: usize,
    counters: &mut HashMap<(usize, String), u32>,
) -> Option<String> {
    let marker = list_marker_value(direct).or_else(|| list_marker_value(inherited))?;
    format_list_marker(&marker, level, counters)
}

fn list_marker_value(properties: Option<Node<'_, '_>>) -> Option<ListMarkerValue> {
    let properties = properties?;
    if properties
        .children()
        .any(|node| is_drawing_node(node, "buNone"))
    {
        return Some(ListMarkerValue::None);
    }
    if let Some(marker) = properties
        .children()
        .find(|node| is_drawing_node(*node, "buChar"))
    {
        let value = marker.attribute("char")?;
        let mut chars = value.chars();
        let character = chars.next()?;
        return (chars.next().is_none() && !character.is_control())
            .then(|| ListMarkerValue::Character(character.to_string()));
    }
    let marker = properties
        .children()
        .find(|node| is_drawing_node(*node, "buAutoNum"))?;
    let kind = marker.attribute("type").filter(|value| {
        value.len() <= 32 && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })?;
    let start = marker
        .attribute("startAt")
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| (1..=1_000_000).contains(value))
        .unwrap_or(1);
    Some(ListMarkerValue::AutoNumber {
        kind: kind.to_owned(),
        start,
    })
}

fn format_list_marker(
    marker: &ListMarkerValue,
    level: usize,
    counters: &mut HashMap<(usize, String), u32>,
) -> Option<String> {
    match marker {
        ListMarkerValue::None => None,
        ListMarkerValue::Character(character) => Some(character.clone()),
        ListMarkerValue::AutoNumber { kind, start } => {
            let counter = counters
                .entry((level, kind.clone()))
                .or_insert(start.saturating_sub(1));
            *counter = counter.saturating_add(1).min(1_000_000);
            format_auto_number(kind, *counter)
        }
    }
}

fn format_auto_number(kind: &str, value: u32) -> Option<String> {
    let (body, suffix) = match kind {
        "arabicPeriod" => (value.to_string(), "."),
        "arabicPlain" => (value.to_string(), ""),
        "arabicParenR" => (value.to_string(), ")"),
        "arabicParenBoth" => (value.to_string(), ")"),
        "alphaLcPeriod" => (alphabetic_number(value, false)?, "."),
        "alphaUcPeriod" => (alphabetic_number(value, true)?, "."),
        "alphaLcParenR" => (alphabetic_number(value, false)?, ")"),
        "alphaUcParenR" => (alphabetic_number(value, true)?, ")"),
        "alphaLcParenBoth" => (alphabetic_number(value, false)?, ")"),
        "alphaUcParenBoth" => (alphabetic_number(value, true)?, ")"),
        "romanLcPeriod" => (roman_number(value, false)?, "."),
        "romanUcPeriod" => (roman_number(value, true)?, "."),
        "romanLcParenR" => (roman_number(value, false)?, ")"),
        "romanUcParenR" => (roman_number(value, true)?, ")"),
        "romanLcParenBoth" => (roman_number(value, false)?, ")"),
        "romanUcParenBoth" => (roman_number(value, true)?, ")"),
        _ => return None,
    };
    if kind.ends_with("ParenBoth") {
        Some(format!("({body}{suffix}"))
    } else {
        Some(format!("{body}{suffix}"))
    }
}

fn alphabetic_number(mut value: u32, uppercase: bool) -> Option<String> {
    if !(1..=1_000_000).contains(&value) {
        return None;
    }
    let mut result = Vec::new();
    while value > 0 {
        value -= 1;
        let offset = (value % 26) as u8;
        result.push(if uppercase {
            char::from(b'A' + offset)
        } else {
            char::from(b'a' + offset)
        });
        value /= 26;
    }
    result.reverse();
    Some(result.into_iter().collect())
}

fn roman_number(value: u32, uppercase: bool) -> Option<String> {
    if !(1..=3_999).contains(&value) {
        return None;
    }
    let mut remaining = value;
    let mut result = String::new();
    for (number, glyph) in [
        (1_000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while remaining >= number {
            result.push_str(glyph);
            remaining -= number;
        }
    }
    Some(if uppercase {
        result
    } else {
        result.to_ascii_lowercase()
    })
}

fn render_shape(
    shape: Node<'_, '_>,
    links: &HashMap<String, String>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    theme_line_styles: &[Option<TableBorder>],
    theme_fill_styles: &ThemeFillStyles,
    theme_effect_styles: &ThemeEffectStyles,
    layout_placeholders: &HashMap<String, LayoutPlaceholder>,
    page_width: f64,
    page_height: f64,
    page: &mut String,
    paragraphs: &mut usize,
    glyphs: &mut usize,
) -> Result<()> {
    let placeholder = placeholder_keys(shape)
        .iter()
        .find_map(|key| layout_placeholders.get(key));
    let geometry = shape_geometry(shape, page_width, page_height)
        .or_else(|| placeholder.map(|value| value.geometry))
        .unwrap_or(BoxGeometry {
            x: 24.0,
            y: 24.0,
            width: page_width - 48.0,
            height: page_height - 48.0,
            transform: None,
        });
    let inherited_style = placeholder.map_or(RunStyle::default(), |value| value.style);
    let inherited_font_size = placeholder.and_then(|value| value.font_size);
    let inherited_fill = placeholder.and_then(|value| value.fill.as_deref());
    let inherited_font_family = placeholder.and_then(|value| value.font_family.as_deref());
    let shape_properties = shape
        .children()
        .find(|node| is_presentation_node(*node, "spPr"));
    let shape_style = shape
        .children()
        .find(|node| is_presentation_node(*node, "style"));
    let shape_fill_reference = shape_style.and_then(|style| {
        style
            .children()
            .find(|node| is_drawing_node(*node, "fillRef"))
    });
    let shape_line_reference = shape_style.and_then(|style| {
        style
            .children()
            .find(|node| is_drawing_node(*node, "lnRef"))
    });
    let shape_font_reference = shape_style.and_then(|style| {
        style
            .children()
            .find(|node| is_drawing_node(*node, "fontRef"))
    });
    let shape_effect_reference = shape_style.and_then(|style| {
        style
            .children()
            .find(|node| is_drawing_node(*node, "effectRef"))
    });
    let shape_style_fill =
        shape_font_reference.and_then(|reference| drawing_color(reference, theme_colors));
    let shape_style_font_family = shape_font_reference
        .and_then(|reference| reference.attribute("idx"))
        .and_then(|index| match index {
            "major" => theme_fonts.resolve("+mj-lt"),
            "minor" => theme_fonts.resolve("+mn-lt"),
            _ => None,
        })
        .map(str::to_owned);
    let is_connector = is_presentation_node(shape, "cxnSp");
    let connector_custom_geometry = shape_properties.is_some_and(|properties| {
        properties
            .children()
            .any(|node| is_drawing_node(node, "custGeom"))
    });
    let connector_preset = shape_properties
        .and_then(|properties| {
            properties
                .children()
                .find(|node| is_drawing_node(*node, "prstGeom"))
        })
        .and_then(|geometry| geometry.attribute("prst"));
    let connector_geometry_supported = connector_custom_geometry
        || connector_preset.is_some_and(|preset| {
            matches!(
                preset,
                "line"
                    | "lineInv"
                    | "straightConnector1"
                    | "bentConnector2"
                    | "bentConnector3"
                    | "bentConnector4"
                    | "bentConnector5"
                    | "curvedConnector2"
                    | "curvedConnector3"
                    | "curvedConnector4"
                    | "curvedConnector5"
            )
        });
    let custom_text_insets = shape_properties
        .and_then(|properties| {
            properties
                .children()
                .find(|node| is_drawing_node(*node, "custGeom"))
        })
        .and_then(|custom| custom_geometry_text_insets(custom, geometry))
        .unwrap_or([0.0; 4]);
    // Do not let an unsupported bent/curved connector fall through to the
    // ordinary shape renderer's rectangle fallback. Preserve its text body
    // below, while omitting only the unsupported connector path.
    if let Some(properties) = shape_properties
        && (!is_connector || connector_geometry_supported)
    {
        render_shape_fill_with_theme_effects(
            properties,
            geometry,
            theme_colors,
            theme_line_styles,
            theme_fill_styles,
            theme_effect_styles,
            shape_fill_reference,
            shape_line_reference,
            shape_effect_reference,
            is_connector,
            page,
        )?;
    }
    let Some(text_body) = shape
        .children()
        .find(|node| is_presentation_node(*node, "txBody"))
    else {
        return Ok(());
    };
    let Some(body_properties) = text_body
        .children()
        .find(|node| is_drawing_node(*node, "bodyPr"))
    else {
        return Ok(());
    };
    let left = inset(body_properties, "lIns", 9_144.0) + custom_text_insets[0];
    let right = inset(body_properties, "rIns", 9_144.0) + custom_text_insets[2];
    let top = inset(body_properties, "tIns", 4_572.0) + custom_text_insets[1];
    let bottom = inset(body_properties, "bIns", 4_572.0) + custom_text_insets[3];
    let max_width = (geometry.width - left - right).max(1.0);
    let mut runs = Vec::<Run>::new();
    let mut lines = Vec::<LayoutLine>::new();
    let mut list_counters = HashMap::<(usize, String), u32>::new();
    for paragraph in text_body
        .children()
        .filter(|node| is_drawing_node(*node, "p"))
    {
        *paragraphs += 1;
        if *paragraphs > MAX_PARAGRAPHS {
            return Err("The PowerPoint presentation has too many text paragraphs".into());
        }
        let paragraph_properties = paragraph
            .children()
            .find(|node| is_drawing_node(*node, "pPr"));
        let list_level = list_level(paragraph_properties);
        let list_properties = list_level_properties(text_body, list_level);
        let inherited_list_style =
            placeholder.and_then(|value| value.list_styles[list_level].as_ref());
        let list_default_properties = list_properties.and_then(|properties| {
            properties
                .children()
                .find(|child| is_drawing_node(*child, "defRPr"))
        });
        let list_default_style =
            list_default_properties.map_or(RunStyle::default(), properties_style);
        let inherited_list_text_style =
            inherited_list_style.map_or(RunStyle::default(), |style| style.text_style);
        let default_style = inherited_style
            .overlay(inherited_list_text_style)
            .overlay(list_default_style)
            .overlay(paragraph_default_style(paragraph));
        let default_properties = paragraph_properties.and_then(|properties| {
            properties
                .children()
                .find(|child| is_drawing_node(*child, "defRPr"))
        });
        let mut paragraph_runs = Vec::new();
        for child in paragraph.children() {
            if is_drawing_node(child, "r") || is_drawing_node(child, "fld") {
                let text = visible_text(child);
                if text.is_empty() {
                    continue;
                }
                let style = default_style.overlay(run_style(child)).enabled();
                let run_properties = child.children().find(|node| is_drawing_node(*node, "rPr"));
                let size = font_size(run_properties)
                    .or_else(|| font_size(default_properties))
                    .or_else(|| font_size(list_default_properties))
                    .or_else(|| inherited_list_style.and_then(|style| style.text_size))
                    .or(inherited_font_size)
                    .unwrap_or(18.0)
                    .clamp(1.0, 96.0)
                    * 4.0
                    / 3.0;
                let baseline_shift = drawing_baseline_shift(run_properties)
                    .or_else(|| drawing_baseline_shift(default_properties))
                    .unwrap_or(0.0);
                let fill = run_properties
                    .and_then(|properties| solid_fill_color(properties, theme_colors))
                    .or_else(|| {
                        default_properties
                            .and_then(|properties| solid_fill_color(properties, theme_colors))
                    })
                    .or_else(|| {
                        list_default_properties
                            .and_then(|properties| solid_fill_color(properties, theme_colors))
                    })
                    .or_else(|| inherited_list_style.and_then(|style| style.text_fill.clone()))
                    .or_else(|| shape_style_fill.clone())
                    .or_else(|| inherited_fill.map(str::to_owned))
                    .unwrap_or_else(|| "#FF000000".into());
                let link = child
                    .descendants()
                    .find(|node| is_drawing_node(*node, "hlinkClick"))
                    .and_then(|node| node.attribute((OFFICE_REL, "id")))
                    .or_else(|| {
                        child
                            .descendants()
                            .find(|node| is_drawing_node(*node, "hlinkClick"))
                            .and_then(|node| node.attribute((STRICT_OFFICE_REL, "id")))
                    })
                    .and_then(|id| links.get(id))
                    .map(|target| fixed_link_target(target));
                runs.push(Run {
                    text,
                    size,
                    baseline_shift,
                    fill,
                    bold: style[0],
                    italic: style[1],
                    underline: style[2],
                    strike: style[3],
                    font_family: typeface_from_properties(run_properties, theme_fonts)
                        .or_else(|| typeface_from_properties(default_properties, theme_fonts))
                        .or_else(|| typeface_from_properties(list_default_properties, theme_fonts))
                        .or_else(|| {
                            inherited_list_style.and_then(|style| style.text_font_family.clone())
                        })
                        .or_else(|| shape_style_font_family.clone())
                        .or_else(|| inherited_font_family.map(str::to_owned))
                        .or_else(|| theme_fonts.default_latin().map(str::to_owned)),
                    link,
                });
                paragraph_runs.push(runs.len() - 1);
            } else if is_drawing_node(child, "br") {
                let size = font_size(Some(child))
                    .or_else(|| font_size(default_properties))
                    .or_else(|| font_size(list_default_properties))
                    .or_else(|| inherited_list_style.and_then(|style| style.text_size))
                    .or(inherited_font_size)
                    .unwrap_or(18.0)
                    .clamp(1.0, 96.0)
                    * 4.0
                    / 3.0;
                runs.push(Run {
                    text: "\n".into(),
                    size,
                    baseline_shift: 0.0,
                    fill: "#FF000000".into(),
                    bold: false,
                    italic: false,
                    underline: false,
                    strike: false,
                    font_family: inherited_list_style
                        .and_then(|style| style.text_font_family.clone())
                        .or_else(|| shape_style_font_family.clone())
                        .or_else(|| inherited_font_family.map(str::to_owned))
                        .or_else(|| theme_fonts.default_latin().map(str::to_owned)),
                    link: None,
                });
                paragraph_runs.push(runs.len() - 1);
            }
        }
        let alignment = drawing_alignment(paragraph_properties)
            .or_else(|| drawing_alignment(list_properties))
            .or_else(|| inherited_list_style.and_then(|style| style.alignment.clone()))
            .unwrap_or_else(|| "l".to_owned());
        let marker_value = list_marker_value(paragraph_properties)
            .or_else(|| list_marker_value(list_properties))
            .or_else(|| inherited_list_style.and_then(|style| style.marker.clone()));
        let marker = marker_value
            .as_ref()
            .and_then(|value| format_list_marker(value, list_level, &mut list_counters));
        let margin_left = paragraph_properties
            .and_then(|node| emu_attr(node, "marL"))
            .or_else(|| list_properties.and_then(|node| emu_attr(node, "marL")))
            .map(|value| value.clamp(0.0, MAX_SLIDE_EMU) / EMU_PER_PIXEL)
            .or_else(|| inherited_list_style.and_then(|style| style.margin_left))
            .unwrap_or(0.0);
        let right_margin = paragraph_properties
            .and_then(|node| emu_attr(node, "marR"))
            .or_else(|| list_properties.and_then(|node| emu_attr(node, "marR")))
            .map(|value| value.clamp(0.0, MAX_SLIDE_EMU) / EMU_PER_PIXEL)
            .or_else(|| inherited_list_style.and_then(|style| style.margin_right))
            .unwrap_or(0.0);
        let first_line_delta = paragraph_properties
            .and_then(|node| emu_attr(node, "indent"))
            .or_else(|| list_properties.and_then(|node| emu_attr(node, "indent")))
            .map(|value| value.clamp(-MAX_SLIDE_EMU, MAX_SLIDE_EMU) / EMU_PER_PIXEL)
            .or_else(|| inherited_list_style.and_then(|style| style.indent))
            .unwrap_or(0.0);
        let paragraph_font_size = paragraph_runs.iter().map(|index| runs[*index].size).fold(
            inherited_font_size.unwrap_or(18.0).clamp(1.0, 96.0) * 4.0 / 3.0,
            f64::max,
        );
        let (indent, marker_x, marker_index) = if let Some(marker_text) = marker {
            let marker_size = drawing_bullet_size(paragraph_properties)
                .or_else(|| drawing_bullet_size(list_properties))
                .or_else(|| inherited_list_style.and_then(|style| style.bullet_size))
                .map_or(paragraph_font_size, |size| {
                    size.resolve(paragraph_font_size)
                });
            let marker_fill = paragraph_properties
                .and_then(|properties| {
                    properties
                        .children()
                        .find(|node| is_drawing_node(*node, "buClr"))
                })
                .and_then(|color| drawing_color(color, theme_colors))
                .or_else(|| {
                    list_properties
                        .and_then(|properties| {
                            properties
                                .children()
                                .find(|node| is_drawing_node(*node, "buClr"))
                        })
                        .and_then(|color| drawing_color(color, theme_colors))
                })
                .or_else(|| inherited_list_style.and_then(|style| style.fill.clone()))
                .or_else(|| {
                    paragraph_runs
                        .first()
                        .map(|index| runs[*index].fill.clone())
                })
                .unwrap_or_else(|| "#FF000000".into());
            let marker_family = paragraph_properties
                .and_then(|properties| {
                    properties
                        .children()
                        .find(|node| is_drawing_node(*node, "buFont"))
                })
                .and_then(|font| font.attribute("typeface"))
                .and_then(|family| theme_fonts.resolve(family).map(str::to_owned))
                .or_else(|| {
                    list_properties
                        .and_then(|properties| {
                            properties
                                .children()
                                .find(|node| is_drawing_node(*node, "buFont"))
                        })
                        .and_then(|font| font.attribute("typeface"))
                        .and_then(|family| theme_fonts.resolve(family).map(str::to_owned))
                })
                .or_else(|| inherited_list_style.and_then(|style| style.font_family.clone()))
                .or_else(|| theme_fonts.default_latin().map(str::to_owned));
            let run = Run {
                text: marker_text.clone(),
                size: marker_size,
                baseline_shift: 0.0,
                fill: marker_fill,
                bold: false,
                italic: false,
                underline: false,
                strike: false,
                font_family: marker_family,
                link: None,
            };
            let marker_index = runs.len();
            let marker_width = text_width(&marker_text, marker_size);
            runs.push(run);
            let marker_x = (margin_left + first_line_delta).max(0.0);
            let text_indent = margin_left
                .max(0.0)
                .max(marker_x + marker_width + paragraph_font_size * 0.2);
            (text_indent, Some(marker_x), Some(marker_index))
        } else {
            ((margin_left + first_line_delta).max(0.0), None, None)
        };
        let wrapped = if paragraph_runs.is_empty() {
            vec![Vec::new()]
        } else {
            wrap_runs(
                &paragraph_runs,
                &runs,
                (max_width - indent - right_margin).max(1.0),
            )
        };
        let paragraph_before = drawing_spacing(paragraph_properties, "spcBef", paragraph_font_size)
            .or_else(|| drawing_spacing(list_properties, "spcBef", paragraph_font_size))
            .or_else(|| {
                inherited_list_style
                    .and_then(|style| style.paragraph_before)
                    .map(|spacing| spacing.resolve(paragraph_font_size))
            })
            .unwrap_or(0.0);
        let paragraph_after = drawing_spacing(paragraph_properties, "spcAft", paragraph_font_size)
            .or_else(|| drawing_spacing(list_properties, "spcAft", paragraph_font_size))
            .or_else(|| {
                inherited_list_style
                    .and_then(|style| style.paragraph_after)
                    .map(|spacing| spacing.resolve(paragraph_font_size))
            })
            .unwrap_or(0.0);
        let explicit_line_height =
            drawing_spacing(paragraph_properties, "lnSpc", paragraph_font_size)
                .or_else(|| drawing_spacing(list_properties, "lnSpc", paragraph_font_size))
                .or_else(|| {
                    inherited_list_style
                        .and_then(|style| style.line_spacing)
                        .map(|spacing| spacing.resolve(paragraph_font_size))
                })
                .filter(|height| *height > 0.0);
        let line_count = wrapped.len();
        for (line_index, fragments) in wrapped.into_iter().enumerate() {
            lines.push(LayoutLine {
                fragments,
                alignment: alignment.clone(),
                indent,
                right_margin,
                marker: (line_index == 0)
                    .then(|| marker_index.zip(marker_x))
                    .flatten(),
                paragraph_before: if line_index == 0 {
                    paragraph_before
                } else {
                    0.0
                },
                paragraph_after: if line_index + 1 == line_count {
                    paragraph_after
                } else {
                    0.0
                },
                line_height: explicit_line_height,
            });
        }
    }
    if lines.is_empty() {
        return Ok(());
    }
    let line_height = lines
        .iter()
        .flat_map(|line| line.fragments.iter())
        .map(|(index, _)| runs[*index].size * 1.2)
        .fold(1.0, f64::max);
    let text_height = lines
        .iter()
        .map(|line| {
            line.paragraph_before + line.line_height.unwrap_or(line_height) + line.paragraph_after
        })
        .sum::<f64>();
    let anchor = body_properties.attribute("anchor").unwrap_or("t");
    let vertical_offset = match anchor {
        "ctr" => ((geometry.height - top - bottom - text_height) / 2.0).max(0.0),
        "b" => (geometry.height - bottom - text_height).max(0.0),
        _ => 0.0,
    };
    let mut transform_open = false;
    if let Some(matrix) = geometry.transform {
        page.push_str(&format!(
            "<Canvas RenderTransform=\"{}\">",
            matrix_text(matrix)
        ));
        transform_open = true;
    }
    let mut text_y = 0.0;
    for line in &lines {
        text_y += line.paragraph_before;
        let line_height = line.line_height.unwrap_or(line_height);
        let line_width: f64 = line
            .fragments
            .iter()
            .map(|(index, text)| text_width(text, runs[*index].size))
            .sum();
        let available = (max_width - line.indent - line.right_margin).max(1.0);
        let align_offset = match line.alignment.as_str() {
            "ctr" => ((available - line_width) / 2.0).max(0.0),
            "r" => (available - line_width).max(0.0),
            _ => 0.0,
        };
        let mut x = geometry.x + left + line.indent + align_offset;
        let baseline = geometry.y + top + vertical_offset + text_y + line_height * 0.8;
        if let Some((marker_index, marker_x)) = line.marker {
            let marker = &runs[marker_index];
            *glyphs += 1;
            if *glyphs > 10_000 {
                return Err("A PowerPoint slide contains too many positioned text runs".into());
            }
            page.push_str("<Glyphs OriginX=\"");
            page.push_str(&number(geometry.x + left + marker_x));
            page.push_str("\" OriginY=\"");
            page.push_str(&number(baseline));
            page.push_str("\" FontRenderingEmSize=\"");
            page.push_str(&number(marker.size));
            page.push_str("\" Fill=\"");
            escape_into(page, &marker.fill);
            page.push_str("\" UnicodeString=\"");
            escape_into(page, &marker.text);
            page.push_str("\" Indices=\"");
            escape_into(page, &indices(&marker.text, marker.size));
            page.push('"');
            if let Some(family) = &marker.font_family {
                page.push_str(" ReaderFontFamily=\"");
                escape_into(page, family);
                page.push('"');
            }
            page.push_str("/>");
        }
        for (run_index, text) in &line.fragments {
            let run = &runs[*run_index];
            let run_baseline = baseline - run.size * run.baseline_shift;
            let width = text_width(text, run.size);
            if !text.is_empty() {
                *glyphs += 1;
                if *glyphs > 10_000 {
                    return Err("A PowerPoint slide contains too many positioned text runs".into());
                }
                page.push_str("<Glyphs OriginX=\"");
                page.push_str(&number(x));
                page.push_str("\" OriginY=\"");
                page.push_str(&number(run_baseline));
                page.push_str("\" FontRenderingEmSize=\"");
                page.push_str(&number(run.size));
                page.push_str("\" Fill=\"");
                escape_into(page, &run.fill);
                page.push_str("\" UnicodeString=\"");
                escape_into(page, text);
                page.push_str("\" Indices=\"");
                escape_into(page, &indices(text, run.size));
                page.push('"');
                if let Some(family) = &run.font_family {
                    page.push_str(" ReaderFontFamily=\"");
                    escape_into(page, family);
                    page.push('"');
                }
                if run.bold && run.italic {
                    page.push_str(" StyleSimulations=\"BoldItalicSimulation\"");
                } else if run.bold {
                    page.push_str(" StyleSimulations=\"BoldSimulation\"");
                } else if run.italic {
                    page.push_str(" StyleSimulations=\"ItalicSimulation\"");
                }
                if let Some(target) = &run.link {
                    page.push_str(" NavigateUri=\"");
                    escape_into(page, target);
                    page.push('"');
                }
                page.push_str("/>");
                if run.underline || run.strike {
                    let y = if run.underline {
                        run_baseline + run.size * 0.08
                    } else {
                        run_baseline - run.size * 0.3
                    };
                    page.push_str(&format!(
                        "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"{}\"/>",
                        number(x),
                        number(y),
                        number(x + width),
                        number(y),
                        run.fill,
                        number((run.size / 16.0).max(0.7))
                    ));
                    if run.underline && run.strike {
                        let y = run_baseline - run.size * 0.3;
                        page.push_str(&format!(
                            "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"{}\"/>",
                            number(x),
                            number(y),
                            number(x + width),
                            number(y),
                            run.fill,
                            number((run.size / 16.0).max(0.7))
                        ));
                    }
                }
            }
            x += width;
        }
        text_y += line_height + line.paragraph_after;
    }
    if transform_open {
        page.push_str("</Canvas>");
    }
    Ok(())
}

fn render_table(
    frame: Node<'_, '_>,
    links: &HashMap<String, String>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    table_styles: &HashMap<String, DrawingTableStyle>,
    page_width: f64,
    page_height: f64,
    page: &mut String,
    paragraphs: &mut usize,
    glyphs: &mut usize,
) -> Result<()> {
    let Some(table) = frame
        .descendants()
        .find(|node| is_drawing_node(*node, "tbl"))
    else {
        return Ok(());
    };
    let table_properties = table
        .children()
        .find(|node| is_drawing_node(*node, "tblPr"));
    let table_style = table_properties
        .and_then(|properties| {
            properties
                .children()
                .find(|node| is_drawing_node(*node, "tableStyleId"))
        })
        .and_then(|node| node.text())
        .map(str::trim)
        .and_then(|id| table_styles.get(id));
    let Some(geometry) = graphic_frame_geometry(frame, page_width, page_height) else {
        return Ok(());
    };
    let direct_background =
        table_properties.and_then(|properties| table_background_fill(properties, theme_colors));
    let style_background = table_style.and_then(|style| style.background.as_ref());
    let direct_shadow = table_properties
        .and_then(|properties| drawing_outer_shadow_from_effects(properties, theme_colors));
    let mut background = direct_background
        .or_else(|| style_background.cloned())
        .or_else(|| direct_shadow.as_ref().map(|_| TableBackground::default()));
    if let Some(background) = background.as_mut() {
        background.shadow =
            direct_shadow.or_else(|| style_background.and_then(|style| style.shadow.clone()));
    }
    if let Some(background) = background.as_ref() {
        render_table_background(background, geometry, page)?;
    }
    let Some(grid) = table
        .children()
        .find(|node| is_drawing_node(*node, "tblGrid"))
    else {
        return Ok(());
    };
    let widths = grid
        .children()
        .filter(|node| is_drawing_node(*node, "gridCol"))
        .map(|column| {
            emu_attr(column, "w")
                .filter(|width| *width > 0.0 && *width <= MAX_SLIDE_EMU)
                .unwrap_or(1.0)
        })
        .collect::<Vec<_>>();
    if widths.is_empty() {
        return Ok(());
    }
    if widths.len() > MAX_TABLE_COLUMNS {
        return Err("A PowerPoint table has too many columns".into());
    }
    let rows = table
        .children()
        .filter(|node| is_drawing_node(*node, "tr"))
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return Ok(());
    }
    if rows.len() > MAX_TABLE_ROWS {
        return Err("A PowerPoint table has too many rows".into());
    }
    let total_grid_width = widths.iter().sum::<f64>().max(1.0);
    let column_widths = widths
        .iter()
        .map(|width| width / total_grid_width * geometry.width)
        .collect::<Vec<_>>();
    let row_heights = rows
        .iter()
        .map(|row| {
            emu_attr(*row, "h")
                .filter(|height| *height > 0.0 && *height <= MAX_SLIDE_EMU)
                .unwrap_or(1.0)
        })
        .collect::<Vec<_>>();
    let total_row_height = row_heights.iter().sum::<f64>().max(1.0);
    let row_heights = row_heights
        .iter()
        .map(|height| height / total_row_height * geometry.height)
        .collect::<Vec<_>>();
    let row_count = rows.len();
    let mut column_offsets = Vec::with_capacity(column_widths.len() + 1);
    column_offsets.push(geometry.x);
    for width in &column_widths {
        column_offsets.push(column_offsets.last().copied().unwrap_or(geometry.x) + *width);
    }
    let mut row_offsets = Vec::with_capacity(row_heights.len() + 1);
    row_offsets.push(geometry.y);
    for height in &row_heights {
        row_offsets.push(row_offsets.last().copied().unwrap_or(geometry.y) + *height);
    }
    let mut cell_count = 0usize;
    let mut edge_records = Vec::new();
    let mut content_records = Vec::new();
    let mut y = geometry.y;
    for (row_index, row) in rows.into_iter().enumerate() {
        let height = row_heights[row_index];
        let mut column = 0usize;
        for cell in row.children().filter(|node| is_drawing_node(*node, "tc")) {
            cell_count += 1;
            if cell_count > MAX_TABLE_CELLS {
                return Err("A PowerPoint table has too many cells".into());
            }
            if column >= column_widths.len() {
                break;
            }
            let horizontal_merge = merge_continuation(cell, "hMerge");
            let vertical_merge = merge_continuation(cell, "vMerge");
            let column_span = if horizontal_merge || vertical_merge {
                1
            } else {
                bounded_table_span(cell, "gridSpan", column_widths.len() - column)?
            };
            let row_span = if horizontal_merge || vertical_merge {
                1
            } else {
                bounded_table_span(cell, "rowSpan", row_heights.len() - row_index)?
            };
            let end_column = column + column_span;
            let end_row = row_index + row_span;
            let x = geometry.x + column_widths[..column].iter().sum::<f64>();
            let merged_width = column_widths[column..end_column].iter().sum::<f64>();
            let merged_height = row_heights[row_index..end_row].iter().sum::<f64>();
            if !horizontal_merge && !vertical_merge {
                let cell_style = table_style.map_or_else(TableCellStyle::default, |style| {
                    table_style_for_cell(
                        style,
                        table_properties,
                        row_index,
                        column,
                        row_count,
                        column_widths.len(),
                    )
                });
                let cell_properties = cell.children().find(|node| is_drawing_node(*node, "tcPr"));
                let mut effective_style = cell_style;
                if let Some(properties) = cell_properties {
                    effective_style.overlay(&direct_table_cell_style(properties, theme_colors));
                }
                edge_records.push(TableCellEdgeRecord {
                    row_start: row_index,
                    row_end: end_row,
                    column_start: column,
                    column_end: end_column,
                    geometry: BoxGeometry {
                        x,
                        y,
                        width: merged_width,
                        height: merged_height,
                        transform: None,
                    },
                    borders: effective_style.borders.clone(),
                });
                let cell_geometry = BoxGeometry {
                    x,
                    y,
                    width: merged_width,
                    height: merged_height,
                    transform: None,
                };
                content_records.push((
                    cell,
                    cell_geometry,
                    cell_properties,
                    effective_style.clone(),
                ));
                render_table_cell_with_style(
                    cell,
                    cell_geometry,
                    links,
                    theme_colors,
                    theme_fonts,
                    cell_properties,
                    &effective_style,
                    false,
                    true,
                    false,
                    page,
                    paragraphs,
                    glyphs,
                )?;
            }
            column = end_column;
        }
        y += height;
    }
    render_table_edge_records(&edge_records, &column_offsets, &row_offsets, page)?;
    for (cell, cell_geometry, cell_properties, effective_style) in content_records {
        render_table_cell_with_style(
            cell,
            cell_geometry,
            links,
            theme_colors,
            theme_fonts,
            cell_properties,
            &effective_style,
            false,
            false,
            true,
            page,
            paragraphs,
            glyphs,
        )?;
    }
    Ok(())
}

fn render_table_edge_records(
    cells: &[TableCellEdgeRecord],
    column_offsets: &[f64],
    row_offsets: &[f64],
    page: &mut String,
) -> Result<()> {
    let column_count = column_offsets.len().saturating_sub(1);
    let row_count = row_offsets.len().saturating_sub(1);
    for cell in cells {
        let geometry = cell.geometry;
        if cell.column_start == 0 {
            if let Some(border) = &cell.borders[0] {
                render_table_border_segment(
                    page,
                    border,
                    geometry.x,
                    geometry.y,
                    geometry.x,
                    geometry.y + geometry.height,
                )?;
            }
        }
        if cell.column_end == column_count {
            if let Some(border) = &cell.borders[1] {
                render_table_border_segment(
                    page,
                    border,
                    geometry.x + geometry.width,
                    geometry.y,
                    geometry.x + geometry.width,
                    geometry.y + geometry.height,
                )?;
            }
        }
        if cell.row_start == 0 {
            if let Some(border) = &cell.borders[2] {
                render_table_border_segment(
                    page,
                    border,
                    geometry.x,
                    geometry.y,
                    geometry.x + geometry.width,
                    geometry.y,
                )?;
            }
        }
        if cell.row_end == row_count {
            if let Some(border) = &cell.borders[3] {
                render_table_border_segment(
                    page,
                    border,
                    geometry.x,
                    geometry.y + geometry.height,
                    geometry.x + geometry.width,
                    geometry.y + geometry.height,
                )?;
            }
        }
    }

    for boundary in 1..column_count {
        let mut left = cells
            .iter()
            .filter(|cell| cell.column_end == boundary)
            .collect::<Vec<_>>();
        let mut right = cells
            .iter()
            .filter(|cell| cell.column_start == boundary)
            .collect::<Vec<_>>();
        left.sort_by_key(|cell| cell.row_start);
        right.sort_by_key(|cell| cell.row_start);
        let (mut left_index, mut right_index) = (0, 0);
        while let (Some(left_cell), Some(right_cell)) =
            (left.get(left_index), right.get(right_index))
        {
            let start = left_cell.row_start.max(right_cell.row_start);
            let end = left_cell.row_end.min(right_cell.row_end);
            if start < end {
                if let Some(border) = preferred_shared_table_border(
                    left_cell.borders[1].as_ref(),
                    right_cell.borders[0].as_ref(),
                ) {
                    let x = column_offsets[boundary];
                    render_table_border_segment(
                        page,
                        border,
                        x,
                        row_offsets[start],
                        x,
                        row_offsets[end],
                    )?;
                }
            }
            match left_cell.row_end.cmp(&right_cell.row_end) {
                std::cmp::Ordering::Less => left_index += 1,
                std::cmp::Ordering::Greater => right_index += 1,
                std::cmp::Ordering::Equal => {
                    left_index += 1;
                    right_index += 1;
                }
            }
        }
    }

    for boundary in 1..row_count {
        let mut upper = cells
            .iter()
            .filter(|cell| cell.row_end == boundary)
            .collect::<Vec<_>>();
        let mut lower = cells
            .iter()
            .filter(|cell| cell.row_start == boundary)
            .collect::<Vec<_>>();
        upper.sort_by_key(|cell| cell.column_start);
        lower.sort_by_key(|cell| cell.column_start);
        let (mut upper_index, mut lower_index) = (0, 0);
        while let (Some(upper_cell), Some(lower_cell)) =
            (upper.get(upper_index), lower.get(lower_index))
        {
            let start = upper_cell.column_start.max(lower_cell.column_start);
            let end = upper_cell.column_end.min(lower_cell.column_end);
            if start < end {
                if let Some(border) = preferred_shared_table_border(
                    upper_cell.borders[3].as_ref(),
                    lower_cell.borders[2].as_ref(),
                ) {
                    let y = row_offsets[boundary];
                    render_table_border_segment(
                        page,
                        border,
                        column_offsets[start],
                        y,
                        column_offsets[end],
                        y,
                    )?;
                }
            }
            match upper_cell.column_end.cmp(&lower_cell.column_end) {
                std::cmp::Ordering::Less => upper_index += 1,
                std::cmp::Ordering::Greater => lower_index += 1,
                std::cmp::Ordering::Equal => {
                    upper_index += 1;
                    lower_index += 1;
                }
            }
        }
    }
    Ok(())
}

fn preferred_shared_table_border<'a>(
    earlier: Option<&'a TableBorder>,
    later: Option<&'a TableBorder>,
) -> Option<&'a TableBorder> {
    match (earlier, later) {
        (Some(earlier), Some(later)) if earlier.thickness > later.thickness => Some(earlier),
        (Some(_), Some(later)) => Some(later),
        (Some(border), None) | (None, Some(border)) => Some(border),
        (None, None) => None,
    }
}

fn table_style_for_cell(
    style: &DrawingTableStyle,
    properties: Option<Node<'_, '_>>,
    row: usize,
    column: usize,
    row_count: usize,
    column_count: usize,
) -> TableCellStyle {
    let enabled = |name| {
        properties
            .and_then(|node| node.attribute(name))
            .is_some_and(parse_on_off)
    };
    let mut result = TableCellStyle::default();
    let mut apply = |name: &str, internal_rows: bool, internal_columns: bool| {
        if let Some(region) = style.regions.get(name) {
            result.overlay(region);
            if internal_rows && row > 0 {
                if region.clear_inside_horizontal {
                    result.borders[2] = None;
                    result.clear_borders[2] = true;
                } else if let Some(border) = &region.inside_horizontal {
                    result.borders[2] = Some(border.clone());
                    result.clear_borders[2] = false;
                }
            }
            if internal_columns && column > 0 {
                if region.clear_inside_vertical {
                    result.borders[0] = None;
                    result.clear_borders[0] = true;
                } else if let Some(border) = &region.inside_vertical {
                    result.borders[0] = Some(border.clone());
                    result.clear_borders[0] = false;
                }
            }
        }
    };
    apply("wholeTbl", true, true);
    if enabled("bandRow") {
        apply(if row % 2 == 0 { "band1H" } else { "band2H" }, false, true);
    }
    if enabled("bandCol") {
        apply(
            if column % 2 == 0 { "band1V" } else { "band2V" },
            true,
            false,
        );
    }
    if column + 1 == column_count && enabled("lastCol") {
        apply("lastCol", true, false);
    }
    if column == 0 && enabled("firstCol") {
        apply("firstCol", true, false);
    }
    if row + 1 == row_count && enabled("lastRow") {
        apply("lastRow", false, true);
    }
    if row + 1 == row_count
        && column + 1 == column_count
        && enabled("lastRow")
        && enabled("lastCol")
    {
        apply("seCell", false, false);
    }
    if row + 1 == row_count && column == 0 && enabled("lastRow") && enabled("firstCol") {
        apply("swCell", false, false);
    }
    if row == 0 && enabled("firstRow") {
        apply("firstRow", false, true);
    }
    if row == 0 && column + 1 == column_count && enabled("firstRow") && enabled("lastCol") {
        apply("neCell", false, false);
    }
    if row == 0 && column == 0 && enabled("firstRow") && enabled("firstCol") {
        apply("nwCell", false, false);
    }
    result
}

fn table_background_fill(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<TableBackground> {
    let fill_container = properties
        .children()
        .find(|child| is_drawing_node(*child, "fill"))
        .unwrap_or(properties);
    table_background_from_fill_container(fill_container, theme_colors)
}

fn table_background_style(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fill_styles: &ThemeFillStyles,
) -> Option<TableBackground> {
    table_background_style_with_theme_effects(
        properties,
        theme_colors,
        theme_fill_styles,
        &ThemeEffectStyles::default(),
    )
}

fn table_background_style_with_theme_effects(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fill_styles: &ThemeFillStyles,
    theme_effect_styles: &ThemeEffectStyles,
) -> Option<TableBackground> {
    let mut background = if let Some(fill) = properties
        .children()
        .find(|child| is_drawing_node(*child, "fill"))
    {
        table_background_from_fill_container(fill, theme_colors)
    } else if let Some(fill_reference) = properties
        .children()
        .find(|child| is_drawing_node(*child, "fillRef"))
    {
        let index = fill_reference.attribute("idx")?.parse::<usize>().ok()?;
        match index {
            0 | 1000 => Some(TableBackground::default()),
            1..=999 => theme_fill_styles
                .fills
                .get(index - 1)?
                .as_deref()
                .and_then(|style| {
                    theme_fill_reference_background(style, fill_reference, theme_colors)
                }),
            1001.. => theme_fill_styles
                .background_fills
                .get(index - 1001)?
                .as_deref()
                .and_then(|style| {
                    theme_fill_reference_background(style, fill_reference, theme_colors)
                }),
            _ => None,
        }
    } else {
        Some(TableBackground::default())
    }?;
    background.shadow = drawing_outer_shadow_from_effects(properties, theme_colors).or_else(|| {
        table_shadow_from_effect_reference(properties, theme_colors, theme_effect_styles)
    });
    (background.fill.is_some()
        || background.gradient.is_some()
        || background.pattern.is_some()
        || background.shadow.is_some()
        || properties
            .children()
            .any(|node| is_drawing_node(node, "fill") || is_drawing_node(node, "fillRef")))
    .then_some(background)
}

fn drawing_outer_shadow_from_effects(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<DrawingOuterShadow> {
    let effects = properties.children().find(|node| {
        is_drawing_node(*node, "effect")
            || is_drawing_node(*node, "effectLst")
            || is_drawing_node(*node, "effectDag")
    })?;
    let shadow = effects
        .descendants()
        .find(|node| is_drawing_node(*node, "outerShdw"))?;
    let color = drawing_color(shadow, theme_colors)?;
    let blur_emu = emu_attr(shadow, "blurRad").unwrap_or(0.0).max(0.0);
    let distance_emu = emu_attr(shadow, "dist").unwrap_or(0.0).max(0.0);
    let direction = shadow
        .attribute("dir")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .rem_euclid(21_600_000.0)
        / 60_000.0;
    let radians = direction.to_radians();
    let distance = (distance_emu / EMU_PER_PIXEL).min(MAX_DRAWING_SHADOW_OFFSET_PX);
    Some(DrawingOuterShadow {
        color,
        offset_x: radians.cos() * distance,
        offset_y: radians.sin() * distance,
        blur_radius: (blur_emu / EMU_PER_PIXEL).min(MAX_DRAWING_SHADOW_BLUR_PX),
    })
}

fn shape_glow_from_effects(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<ShapeGlow> {
    let effects = properties.children().find(|node| {
        is_drawing_node(*node, "effect")
            || is_drawing_node(*node, "effectLst")
            || is_drawing_node(*node, "effectDag")
    })?;
    let glow = effects
        .descendants()
        .find(|node| is_drawing_node(*node, "glow"))?;
    let color = drawing_color(glow, theme_colors)?;
    let radius = (emu_attr(glow, "rad").unwrap_or(0.0).max(0.0) / EMU_PER_PIXEL)
        .min(MAX_SHAPE_GLOW_RADIUS_PX);
    if radius <= 0.0 {
        return None;
    }
    Some(ShapeGlow { color, radius })
}

fn shape_glow_from_effect_reference_node(
    reference: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_effect_styles: &ThemeEffectStyles,
) -> Option<ShapeGlow> {
    let (wrapped, colors) =
        theme_effect_reference_xml(reference, theme_colors, theme_effect_styles)?;
    let xml = parse_xml(&wrapped).ok()?;
    let style = xml
        .root_element()
        .children()
        .find(|node| is_drawing_node(*node, "effectStyle"))?;
    shape_glow_from_effects(style, &colors)
}

fn table_shadow_from_effect_reference(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_effect_styles: &ThemeEffectStyles,
) -> Option<DrawingOuterShadow> {
    let reference = properties
        .children()
        .find(|node| is_drawing_node(*node, "effectRef"))?;
    table_shadow_from_effect_reference_node(reference, theme_colors, theme_effect_styles)
}

fn table_shadow_from_effect_reference_node(
    reference: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_effect_styles: &ThemeEffectStyles,
) -> Option<DrawingOuterShadow> {
    let (wrapped, colors) =
        theme_effect_reference_xml(reference, theme_colors, theme_effect_styles)?;
    let xml = parse_xml(&wrapped).ok()?;
    let style = xml
        .root_element()
        .children()
        .find(|node| is_drawing_node(*node, "effectStyle"))?;
    drawing_outer_shadow_from_effects(style, &colors)
}

fn theme_effect_reference_xml(
    reference: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_effect_styles: &ThemeEffectStyles,
) -> Option<(Vec<u8>, HashMap<String, String>)> {
    let index = reference.attribute("idx")?.parse::<usize>().ok()?;
    let style = theme_effect_styles
        .styles
        .get(index.checked_sub(1)?)?
        .as_deref()?;
    let mut wrapped = Vec::with_capacity(style.len() + 96);
    wrapped.extend_from_slice(
        br#"<a:themeEffect xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
    );
    wrapped.extend_from_slice(style);
    wrapped.extend_from_slice(b"</a:themeEffect>");
    let xml = parse_xml(&wrapped).ok()?;
    let style = xml
        .root_element()
        .children()
        .find(|node| is_drawing_node(*node, "effectStyle"))?;
    let mut colors = theme_colors.clone();
    let reference_color =
        drawing_color(reference, theme_colors).or_else(|| theme_colors.get("accent1").cloned());
    if let Some(color) = reference_color {
        colors.insert("phClr".to_owned(), color);
    }
    Some((wrapped, colors))
}

fn theme_fill_reference_background(
    style: &[u8],
    fill_reference: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<TableBackground> {
    let mut wrapped = Vec::with_capacity(style.len() + 80);
    wrapped.extend_from_slice(
        br#"<a:themeFill xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
    );
    wrapped.extend_from_slice(style);
    wrapped.extend_from_slice(b"</a:themeFill>");
    let xml = parse_xml(&wrapped).ok()?;
    let fill = xml
        .root_element()
        .children()
        .find(|node| node.is_element())?;
    let mut colors = theme_colors.clone();
    let reference_color = drawing_color(fill_reference, theme_colors)
        .or_else(|| theme_colors.get("accent1").cloned());
    if let Some(color) = &reference_color {
        colors.insert("phClr".to_owned(), color.clone());
    }
    let mut background = table_background_from_fill_node(fill, &colors)?;
    // A fill reference supplies the color for solid fills even when the theme
    // style's solid color is literal; gradient and pattern styles substitute
    // the reference only at their explicit phClr placeholders.
    if background.fill.is_some() && background.gradient.is_none() && background.pattern.is_none() {
        if let Some(color) = reference_color {
            background.fill = Some(color);
        }
    }
    Some(background)
}

fn table_background_from_fill_container(
    container: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<TableBackground> {
    let fill = container.children().find(|child| {
        [
            "noFill",
            "solidFill",
            "gradFill",
            "pattFill",
            "blipFill",
            "grpFill",
        ]
        .iter()
        .any(|name| is_drawing_node(*child, name))
    })?;
    table_background_from_fill_node(fill, theme_colors)
}

fn table_background_from_fill_node(
    fill: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<TableBackground> {
    if is_drawing_node(fill, "noFill") {
        return Some(TableBackground::default());
    }
    if is_drawing_node(fill, "solidFill") {
        return Some(TableBackground {
            fill: drawing_color(fill, theme_colors),
            ..TableBackground::default()
        });
    }
    if is_drawing_node(fill, "gradFill") {
        if let Some(gradient) = parse_table_gradient(fill, theme_colors) {
            return Some(TableBackground {
                gradient: Some(gradient),
                ..TableBackground::default()
            });
        }
        return Some(TableBackground {
            fill: drawing_color(fill, theme_colors),
            ..TableBackground::default()
        });
    }
    if is_drawing_node(fill, "pattFill") {
        if let Some(pattern) = parse_table_pattern(fill, theme_colors) {
            return Some(TableBackground {
                pattern: Some(pattern),
                ..TableBackground::default()
            });
        }
        return Some(TableBackground {
            fill: drawing_color(fill, theme_colors),
            ..TableBackground::default()
        });
    }
    None
}

fn render_table_background(
    background: &TableBackground,
    geometry: BoxGeometry,
    page: &mut String,
) -> Result<()> {
    if let Some(shadow) = &background.shadow {
        let mut shadow_geometry = geometry;
        shadow_geometry.x += shadow.offset_x;
        shadow_geometry.y += shadow.offset_y;
        page.push_str("<Path Data=\"");
        escape_into(page, &rect_path(shadow_geometry));
        page.push_str("\" Fill=\"");
        escape_into(page, &shadow.color);
        page.push_str("\"");
        if shadow.blur_radius > 0.0 {
            page.push_str(" Stroke=\"");
            escape_into(page, &shadow.color);
            page.push_str("\" StrokeThickness=\"");
            page.push_str(&number(shadow.blur_radius * 2.0));
            page.push('"');
        }
        page.push_str("/>");
    }
    render_table_cell_style(
        &TableCellStyle {
            fill: background.fill.clone(),
            gradient: background.gradient.clone(),
            pattern: background.pattern.clone(),
            ..TableCellStyle::default()
        },
        geometry,
        page,
    )
}

#[derive(Clone)]
struct ChartSeries {
    name: String,
    values: Vec<Option<f64>>,
    x_values: Vec<Option<f64>>,
    color: String,
    markers: bool,
    point_colors: Vec<String>,
}

#[derive(Clone, Debug)]
struct ChartValueAxis {
    id: String,
    minimum: Option<f64>,
    maximum: Option<f64>,
    right: bool,
}

#[derive(Clone, Copy)]
enum ChartMode {
    Column,
    Bar,
    StackedColumn {
        percent: bool,
    },
    StackedBar {
        percent: bool,
    },
    StackedArea {
        percent: bool,
    },
    Line {
        markers: bool,
    },
    StackedLine {
        percent: bool,
        markers: bool,
    },
    Area {
        markers: bool,
    },
    Pie {
        vary_colors: bool,
        hole_size: Option<u8>,
    },
    Scatter {
        lines: bool,
        markers: bool,
    },
}

fn is_diagram_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((DIAGRAM_NS, local)) || node.has_tag_name((STRICT_DIAGRAM_NS, local))
}

fn diagram_relationship_id<'a, 'input>(frame: Node<'a, 'input>) -> Option<&'a str> {
    let graphic_data = frame.descendants().find(|node| {
        is_drawing_node(*node, "graphicData")
            && node
                .attribute("uri")
                .is_some_and(|uri| uri.ends_with("/diagram"))
    })?;
    let relationship_ids = graphic_data
        .children()
        .find(|node| is_diagram_node(*node, "relIds"))?;
    relationship_ids
        .attribute((OFFICE_REL, "dm"))
        .or_else(|| relationship_ids.attribute((STRICT_OFFICE_REL, "dm")))
}

fn diagram_point_text(point: Node<'_, '_>) -> Option<String> {
    let text_body = point.children().find(|node| is_diagram_node(*node, "t"))?;
    let parts = text_body
        .descendants()
        .filter(|node| is_drawing_node(*node, "t"))
        .filter_map(|node| node.text().map(str::trim))
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return None;
    }
    let normalized = parts
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let value = normalized
        .chars()
        .take(MAX_SMARTART_TEXT_PER_POINT)
        .collect::<String>();
    (!value.is_empty()).then_some(value)
}

fn diagram_point_data(data_model: Node<'_, '_>) -> (Vec<(u8, String)>, Vec<(usize, usize)>) {
    let Some(points) = data_model
        .descendants()
        .find(|node| is_diagram_node(*node, "ptLst"))
    else {
        return (Vec::new(), Vec::new());
    };
    let point_nodes = points
        .children()
        .filter(|node| is_diagram_node(*node, "pt"))
        .take(MAX_SMARTART_POINTS_PER_DIAGRAM)
        .collect::<Vec<_>>();
    let point_ids = point_nodes
        .iter()
        .filter_map(|point| point.attribute("modelId"))
        .filter(|id| !id.is_empty() && id.len() <= 128)
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    let mut parents = HashMap::<String, String>::new();
    let mut ambiguous_parents = HashSet::<String>::new();
    if let Some(connections) = data_model
        .descendants()
        .find(|node| is_diagram_node(*node, "cxnLst"))
    {
        for connection in connections
            .children()
            .filter(|node| is_diagram_node(*node, "cxn"))
            .take(MAX_SMARTART_POINTS_PER_DIAGRAM * 2)
        {
            if connection
                .attribute("type")
                .is_some_and(|kind| kind != "parOf")
            {
                continue;
            }
            let (Some(parent), Some(child)) = (
                connection.attribute("srcId"),
                connection.attribute("destId"),
            ) else {
                continue;
            };
            if parent == child
                || parent.len() > 128
                || child.len() > 128
                || !point_ids.contains(parent)
                || !point_ids.contains(child)
                || ambiguous_parents.contains(child)
            {
                continue;
            }
            if let Some(previous) = parents.get(child) {
                if previous != parent {
                    parents.remove(child);
                    ambiguous_parents.insert(child.to_owned());
                }
            } else {
                parents.insert(child.to_owned(), parent.to_owned());
            }
        }
    }
    let mut label_index_by_point = HashMap::<String, usize>::new();
    let mut labels = Vec::new();
    for point in &point_nodes {
        let Some(text) = diagram_point_text(*point) else {
            continue;
        };
        if let Some(point_id) = point.attribute("modelId") {
            if !point_id.is_empty() && point_id.len() <= 128 {
                label_index_by_point.insert(point_id.to_owned(), labels.len());
            }
        }
        let Some(point_id) = point.attribute("modelId") else {
            labels.push((0, text));
            continue;
        };
        let mut depth = 0_usize;
        let mut current = point_id;
        let mut visited = HashSet::new();
        let mut cyclic = false;
        while visited.insert(current.to_owned()) {
            let Some(parent) = parents.get(current) else {
                break;
            };
            depth += 1;
            current = parent.as_str();
            if visited.contains(current) {
                cyclic = true;
                break;
            }
        }
        labels.push((if cyclic { 0 } else { depth.min(8) as u8 }, text));
    }
    let mut edges: Vec<(usize, usize)> = parents
        .iter()
        .filter_map(|(child, parent)| {
            Some((
                *label_index_by_point.get(parent)?,
                *label_index_by_point.get(child)?,
            ))
        })
        .collect();
    edges.sort_unstable_by_key(|(_, child)| *child);
    (labels, edges)
}

fn diagram_point_texts(data_model: Node<'_, '_>) -> Vec<(u8, String)> {
    diagram_point_data(data_model).0
}

fn diagram_hierarchy_layout(
    node_count: usize,
    edges: &[(usize, usize)],
) -> Option<(Vec<(usize, f64)>, usize)> {
    if node_count < 3 || edges.is_empty() || edges.len() > MAX_SMARTART_POINTS_PER_DIAGRAM * 2 {
        return None;
    }
    let mut children = vec![Vec::new(); node_count];
    let mut has_parent = vec![false; node_count];
    for &(parent, child) in edges {
        if parent >= node_count || child >= node_count || parent == child || has_parent[child] {
            return None;
        }
        children[parent].push(child);
        has_parent[child] = true;
    }
    if !children.iter().any(|children| children.len() > 1) {
        return None;
    }

    fn place(
        node: usize,
        depth: usize,
        children: &[Vec<usize>],
        visiting: &mut [bool],
        next_leaf: &mut usize,
        centers: &mut [Option<(usize, f64)>],
    ) -> Option<()> {
        if depth > 8 || visiting[node] {
            return None;
        }
        visiting[node] = true;
        let center_slot = if children[node].is_empty() {
            let row = *next_leaf;
            *next_leaf += 1;
            row as f64
        } else {
            let start = *next_leaf;
            for &child in &children[node] {
                place(child, depth + 1, children, visiting, next_leaf, centers)?;
            }
            let end = *next_leaf;
            (start as f64 + (end.saturating_sub(start + 1)) as f64 / 2.0)
        };
        visiting[node] = false;
        centers[node] = Some((depth, center_slot));
        Some(())
    }

    let roots = (0..node_count)
        .filter(|&index| !has_parent[index])
        .collect::<Vec<_>>();
    if roots.is_empty() {
        return None;
    }
    let mut visiting = vec![false; node_count];
    let mut centers = vec![None; node_count];
    let mut next_leaf = 0;
    for root in roots {
        place(
            root,
            0,
            &children,
            &mut visiting,
            &mut next_leaf,
            &mut centers,
        )?;
    }
    if centers.iter().any(Option::is_none) || next_leaf == 0 || next_leaf > 16 {
        return None;
    }

    Some((
        centers
            .into_iter()
            .map(|center| {
                let (depth, row) = center.expect("all SmartArt nodes were visited");
                (depth, row)
            })
            .collect(),
        next_leaf,
    ))
}

#[allow(clippy::too_many_arguments)]
fn render_diagram_frame<R: Read + Seek>(
    frame: Node<'_, '_>,
    slide_relationships: &BTreeMap<String, Relationship>,
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    page_width: f64,
    page_height: f64,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    let Some(relationship_id) = diagram_relationship_id(frame) else {
        return Ok(());
    };
    let Some(relation) = slide_relationships
        .get(relationship_id)
        .filter(|relation| relation.kind.ends_with("/diagramData") && !relation.external)
    else {
        return Ok(());
    };
    let Some(entry_index) = parts.get(&relation.target).copied() else {
        return Ok(());
    };
    let Ok(bytes) = read_index(zip, entry_index, MAX_XML_BYTES) else {
        return Ok(());
    };
    let Ok(document) = parse_xml(&bytes) else {
        return Ok(());
    };
    if !is_diagram_node(document.root_element(), "dataModel") {
        return Ok(());
    }
    let Some(geometry) = graphic_frame_geometry(frame, page_width, page_height) else {
        return Ok(());
    };
    let (labels, parent_edges) = diagram_point_data(document.root_element());
    if labels.is_empty() {
        return Ok(());
    }

    if let Some((positions, leaf_count)) = diagram_hierarchy_layout(labels.len(), &parent_edges)
        .filter(|_| geometry.width >= 120.0 && geometry.height >= 100.0)
    {
        let max_depth = positions.iter().map(|(depth, _)| *depth).max().unwrap_or(0);
        let column_width = geometry.width / (max_depth + 1) as f64;
        if column_width >= 36.0 {
            let pitch = geometry.height / leaf_count as f64;
            let centers_y = positions
                .iter()
                .map(|(_, slot)| geometry.y + (slot + 0.5) * pitch)
                .collect::<Vec<_>>();
            let node_width = (column_width * 0.68).clamp(28.0, 180.0);
            for &(parent, child) in &parent_edges {
                let parent_depth = positions[parent].0;
                let parent_x =
                    geometry.x + column_width * (parent_depth as f64 + 0.5) + node_width / 2.0;
                let child_depth = positions[child].0;
                let child_x =
                    geometry.x + column_width * (child_depth as f64 + 0.5) - node_width / 2.0;
                let mid_x = (parent_x + child_x) / 2.0;
                page.push_str("<Path Data=\"M ");
                page.push_str(&number(parent_x));
                page.push(',');
                page.push_str(&number(centers_y[parent]));
                page.push_str(" L ");
                page.push_str(&number(mid_x));
                page.push(',');
                page.push_str(&number(centers_y[parent]));
                page.push_str(" L ");
                page.push_str(&number(mid_x));
                page.push(',');
                page.push_str(&number(centers_y[child]));
                page.push_str(" L ");
                page.push_str(&number(child_x));
                page.push(',');
                page.push_str(&number(centers_y[child]));
                page.push_str("\" Stroke=\"#FF666666\" StrokeThickness=\"1.25\"/>");
            }
            let node_height = (pitch * 0.64).clamp(16.0, 52.0);
            let font_size = (node_height * 0.32).clamp(6.0, 14.0);
            for ((depth, slot), (_, label)) in positions.iter().zip(labels.iter()) {
                let center_x = geometry.x + column_width * (*depth as f64 + 0.5);
                let node = BoxGeometry {
                    x: center_x - node_width / 2.0,
                    y: geometry.y + (slot + 0.5) * pitch - node_height / 2.0,
                    width: node_width,
                    height: node_height,
                    transform: None,
                };
                page.push_str("<Path Data=\"");
                escape_into(page, &rect_path(node));
                let fill = if *depth == 0 {
                    "#FFE6E6E6"
                } else {
                    "#FFFFFFFF"
                };
                page.push_str("\" Fill=\"");
                page.push_str(fill);
                page.push_str("\" Stroke=\"#FF555555\" StrokeThickness=\"0.9\"/> ");
                let visible = chart_fit_text(label, (node_width - 8.0).max(1.0), font_size);
                let text_x = node.x + 4.0;
                let baseline = node.y + (node.height + font_size * 0.65) / 2.0;
                append_chart_text(page, glyphs, &visible, text_x, baseline, font_size)?;
                append_diagram_search_text(page, glyphs, text_x, baseline, label)?;
            }
            if page.len() > MAX_FIXED_PAGE_BYTES {
                return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
            }
            return Ok(());
        }
    }

    // Unsupported and crowded layouts stay readable through the bounded
    // searchable text-list fallback.
    let row_height = geometry.height / labels.len() as f64;
    let inset = 2.0_f64.min((geometry.width / 8.0).max(0.0));
    let row_width = (geometry.width - 2.0 * inset).max(1.0);
    let font_size = (row_height * 0.58).clamp(6.0, 14.0);
    for (index, (depth, label)) in labels.iter().enumerate() {
        let row_y = geometry.y + index as f64 * row_height;
        let row = BoxGeometry {
            x: geometry.x + inset,
            y: row_y + 1.0_f64.min(row_height * 0.1),
            width: row_width,
            height: (row_height - 2.0_f64.min(row_height * 0.2)).max(1.0),
            transform: None,
        };
        page.push_str("<Path Data=\"");
        escape_into(page, &rect_path(row));
        page.push_str("\" Fill=\"#FFFFFFFF\" Stroke=\"#FF555555\" StrokeThickness=\"0.75\"/>");
        let indent = (f64::from(*depth) * font_size).min((row.width * 0.45).max(0.0));
        let text_x = row.x + 6.0 + indent;
        let visible = chart_fit_text(label, (row.width - 12.0 - indent).max(1.0), font_size);
        let baseline = row.y + (row.height + font_size * 0.65) / 2.0;
        append_chart_text(page, glyphs, &visible, text_x, baseline, font_size)?;
        append_diagram_search_text(page, glyphs, text_x, baseline, label)?;
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn append_diagram_search_text(
    page: &mut String,
    glyphs: &mut usize,
    x: f64,
    y: f64,
    text: &str,
) -> Result<()> {
    *glyphs += 1;
    if *glyphs > 10_000 {
        return Err("A PowerPoint slide contains too many positioned text runs".into());
    }
    page.push_str("<Glyphs OriginX=\"");
    page.push_str(&number(x));
    page.push_str("\" OriginY=\"");
    page.push_str(&number(y));
    page.push_str("\" FontRenderingEmSize=\"6\" Fill=\"#FF000000\" Opacity=\"0\" UnicodeString=\"");
    escape_into(page, text);
    page.push_str("\"/>");
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn chart_mode(chart: Node<'_, '_>) -> Option<ChartMode> {
    if is_chart_node(chart, "barChart") {
        let direction = chart
            .children()
            .find(|child| is_chart_node(*child, "barDir"))?
            .attribute("val")?;
        if !matches!(direction, "col" | "bar") {
            return None;
        }
        let grouping = chart
            .children()
            .find(|child| is_chart_node(*child, "grouping"))
            .and_then(|child| child.attribute("val"))
            .unwrap_or("clustered");
        return match (direction, grouping) {
            ("col", "clustered") => Some(ChartMode::Column),
            ("bar", "clustered") => Some(ChartMode::Bar),
            ("col", "stacked") => Some(ChartMode::StackedColumn { percent: false }),
            ("bar", "stacked") => Some(ChartMode::StackedBar { percent: false }),
            ("col", "percentStacked") => Some(ChartMode::StackedColumn { percent: true }),
            ("bar", "percentStacked") => Some(ChartMode::StackedBar { percent: true }),
            _ => None,
        };
    }
    if is_chart_node(chart, "lineChart") {
        let grouping = chart
            .children()
            .find(|child| is_chart_node(*child, "grouping"))
            .and_then(|child| child.attribute("val"))
            .unwrap_or("standard");
        let markers = chart
            .children()
            .find(|child| is_chart_node(*child, "marker"))
            .and_then(|node| node.attribute("val"))
            .is_some_and(|value| matches!(value, "1" | "true"));
        return match grouping {
            "standard" => Some(ChartMode::Line { markers }),
            "stacked" => Some(ChartMode::StackedLine {
                percent: false,
                markers,
            }),
            "percentStacked" => Some(ChartMode::StackedLine {
                percent: true,
                markers,
            }),
            _ => None,
        };
    }
    if is_chart_node(chart, "areaChart") {
        let grouping = chart
            .children()
            .find(|child| is_chart_node(*child, "grouping"))
            .and_then(|child| child.attribute("val"))
            .unwrap_or("standard");
        if matches!(grouping, "stacked" | "percentStacked") {
            return Some(ChartMode::StackedArea {
                percent: grouping == "percentStacked",
            });
        }
        if grouping == "standard" {
            let markers = chart
                .children()
                .find(|child| is_chart_node(*child, "marker"))
                .and_then(|node| node.attribute("val"))
                .is_some_and(|value| matches!(value, "1" | "true"));
            return Some(ChartMode::Area { markers });
        }
    }
    if is_chart_node(chart, "pieChart") || is_chart_node(chart, "doughnutChart") {
        let doughnut = is_chart_node(chart, "doughnutChart");
        let vary_colors = chart
            .children()
            .find(|child| is_chart_node(*child, "varyColors"))
            .and_then(|node| node.attribute("val"))
            .is_none_or(|value| matches!(value, "1" | "true"));
        let hole_size = doughnut.then(|| {
            chart
                .children()
                .find(|child| is_chart_node(*child, "holeSize"))
                .and_then(|node| node.attribute("val"))
                .and_then(|value| value.parse::<u8>().ok())
                .filter(|value| (10..=90).contains(value))
                .unwrap_or(50)
        });
        return Some(ChartMode::Pie {
            vary_colors,
            hole_size,
        });
    }
    if is_chart_node(chart, "scatterChart") {
        let style = chart
            .children()
            .find(|child| is_chart_node(*child, "scatterStyle"))
            .and_then(|node| node.attribute("val"))
            .unwrap_or("marker");
        let (lines, markers) = match style {
            "line" => (true, false),
            "lineMarker" => (true, true),
            "marker" => (false, true),
            _ => return None,
        };
        return Some(ChartMode::Scatter { lines, markers });
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn render_chart_frame<R: Read + Seek>(
    frame: Node<'_, '_>,
    slide_relationships: &BTreeMap<String, Relationship>,
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    theme_colors: &HashMap<String, String>,
    page_width: f64,
    page_height: f64,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    let Some(graphic_data) = frame.descendants().find(|node| {
        is_drawing_node(*node, "graphicData")
            && node
                .attribute("uri")
                .is_some_and(|uri| uri.ends_with("/chart"))
    }) else {
        return Ok(());
    };
    let Some(chart_id) = graphic_data
        .descendants()
        .find(|node| is_chart_node(*node, "chart"))
        .and_then(|node| {
            node.attribute((OFFICE_REL, "id"))
                .or_else(|| node.attribute((STRICT_OFFICE_REL, "id")))
        })
    else {
        return Ok(());
    };
    let Some(relation) = slide_relationships
        .get(chart_id)
        .filter(|relation| relation.kind.ends_with("/chart") && !relation.external)
    else {
        return Ok(());
    };
    let Some(entry_index) = parts.get(&relation.target).copied() else {
        return Ok(());
    };
    let Ok(bytes) = read_index(zip, entry_index, MAX_XML_BYTES) else {
        return Ok(());
    };
    let Ok(document) = parse_xml(&bytes) else {
        return Ok(());
    };
    if !is_chart_node(document.root_element(), "chartSpace") {
        return Ok(());
    }
    let Some(geometry) = graphic_frame_geometry(frame, page_width, page_height) else {
        return Ok(());
    };
    let Some(plot_area) = document
        .root_element()
        .descendants()
        .find(|node| is_chart_node(*node, "plotArea"))
    else {
        return Ok(());
    };
    let chart_types = plot_area
        .children()
        .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
        .collect::<Vec<_>>();
    let Some((chart_type, mode)) = chart_types.first().copied() else {
        return Ok(());
    };
    if let Some((column_axis, line_axis)) = column_line_combo_axes(plot_area, &chart_types)
        && let Some(line_mode) = chart_types
            .iter()
            .find_map(|(_, mode)| is_line_chart_mode(*mode).then_some(*mode))
    {
        let categories = if chart_types.len() > 2 {
            multi_group_chart_categories(&chart_types)
        } else {
            combo_chart_categories(&chart_types)
        };
        if let Some(categories) = categories {
            let column_mode = chart_types
                .iter()
                .find_map(|(_, mode)| is_column_chart_mode(*mode).then_some(*mode))
                .unwrap_or(ChartMode::Column);
            let (columns, lines) = column_line_combo_series(&chart_types, theme_colors);
            let point_count = columns
                .iter()
                .chain(&lines)
                .map(|item| item.values.len())
                .max()
                .unwrap_or_default()
                .max(categories.len())
                .min(MAX_CHART_POINTS);
            if !columns.is_empty()
                && !lines.is_empty()
                && point_count > 0
                && geometry.width >= 120.0
                && geometry.height >= 96.0
            {
                let title = document
                    .root_element()
                    .descendants()
                    .find(|node| is_chart_node(*node, "title"))
                    .and_then(chart_cache_text)
                    .unwrap_or_default();
                return render_column_line_combo(
                    geometry,
                    &title,
                    &categories,
                    &columns,
                    column_mode,
                    &lines,
                    line_mode,
                    &column_axis,
                    &line_axis,
                    point_count,
                    page,
                    glyphs,
                );
            }
        }
    }
    if let Some((column_type, column_mode, area_type, area_mode)) =
        column_area_combo_types(&chart_types)
        && let Some((column_axis, area_axis)) = column_area_combo_axes(plot_area, &chart_types)
        && let Some(categories) = combo_chart_categories(&chart_types)
    {
        let columns = chart_series(column_type, column_mode, theme_colors, MAX_CHART_SERIES);
        let areas = chart_series(
            area_type,
            area_mode,
            theme_colors,
            MAX_CHART_SERIES.saturating_sub(columns.len()),
        );
        let point_count = columns
            .iter()
            .chain(&areas)
            .map(|item| item.values.len())
            .max()
            .unwrap_or_default()
            .max(categories.len())
            .min(MAX_CHART_POINTS);
        if !columns.is_empty()
            && !areas.is_empty()
            && point_count > 0
            && geometry.width >= 120.0
            && geometry.height >= 96.0
        {
            let title = document
                .root_element()
                .descendants()
                .find(|node| is_chart_node(*node, "title"))
                .and_then(chart_cache_text)
                .unwrap_or_default();
            return render_column_area_combo(
                geometry,
                &title,
                &categories,
                &columns,
                column_mode,
                area_mode,
                &areas,
                &column_axis,
                &area_axis,
                point_count,
                page,
                glyphs,
            );
        }
    }
    if let Some((area_type, area_mode, line_type, line_mode)) = area_line_combo_types(&chart_types)
        && let Some((area_axis, line_axis)) = area_line_combo_axes(plot_area, &chart_types)
        && let Some(categories) = combo_chart_categories(&chart_types)
    {
        let area_series = chart_series(area_type, area_mode, theme_colors, MAX_CHART_SERIES);
        let line_series = chart_series(
            line_type,
            line_mode,
            theme_colors,
            MAX_CHART_SERIES.saturating_sub(area_series.len()),
        );
        let point_count = area_series
            .iter()
            .chain(&line_series)
            .map(|item| item.values.len())
            .max()
            .unwrap_or_default()
            .max(categories.len())
            .min(MAX_CHART_POINTS);
        if !area_series.is_empty()
            && !line_series.is_empty()
            && point_count > 0
            && geometry.width >= 120.0
            && geometry.height >= 96.0
        {
            let title = document
                .root_element()
                .descendants()
                .find(|node| is_chart_node(*node, "title"))
                .and_then(chart_cache_text)
                .unwrap_or_default();
            return render_area_line_combo(
                geometry,
                &title,
                area_mode,
                &categories,
                &area_series,
                &line_series,
                line_mode,
                &area_axis,
                &line_axis,
                point_count,
                page,
                glyphs,
            );
        }
    }
    if let Some((first_type, first_mode, second_type, second_mode)) =
        area_area_combo_types(&chart_types)
        && let Some((first_axis, second_axis)) = area_area_combo_axes(plot_area, &chart_types)
        && let Some(categories) = combo_chart_categories(&chart_types)
    {
        let first_series = chart_series(first_type, first_mode, theme_colors, MAX_CHART_SERIES);
        let second_series = chart_series(
            second_type,
            second_mode,
            theme_colors,
            MAX_CHART_SERIES.saturating_sub(first_series.len()),
        );
        let point_count = first_series
            .iter()
            .chain(&second_series)
            .map(|item| item.values.len())
            .max()
            .unwrap_or_default()
            .max(categories.len())
            .min(MAX_CHART_POINTS);
        if !first_series.is_empty()
            && !second_series.is_empty()
            && point_count > 0
            && geometry.width >= 120.0
            && geometry.height >= 96.0
        {
            let title = document
                .root_element()
                .descendants()
                .find(|node| is_chart_node(*node, "title"))
                .and_then(chart_cache_text)
                .unwrap_or_default();
            return render_area_area_combo(
                geometry,
                &title,
                &categories,
                (first_mode, first_series.as_slice()),
                (second_mode, second_series.as_slice()),
                &first_axis,
                &second_axis,
                point_count,
                page,
                glyphs,
            );
        }
    }
    let series = chart_series(chart_type, mode, theme_colors, MAX_CHART_SERIES);
    if series.is_empty() {
        return Ok(());
    }
    let categories = chart_categories(chart_type);
    let point_count = series
        .iter()
        .map(|item| item.values.len().max(item.x_values.len()))
        .max()
        .unwrap_or_default()
        .min(MAX_CHART_POINTS);
    if point_count == 0
        || geometry.width < 48.0
        || geometry.height < 44.0
        || (matches!(mode, ChartMode::Pie { .. })
            && (geometry.width < 120.0 || geometry.height < 96.0))
        || (matches!(mode, ChartMode::Scatter { .. })
            && (geometry.width < 120.0 || geometry.height < 96.0))
    {
        return Ok(());
    }
    let title = document
        .root_element()
        .descendants()
        .find(|node| is_chart_node(*node, "title"))
        .and_then(chart_cache_text)
        .unwrap_or_default();
    render_chart(
        geometry,
        mode,
        &title,
        &categories,
        &series,
        point_count,
        page,
        glyphs,
    )
}

fn is_column_chart_mode(mode: ChartMode) -> bool {
    matches!(mode, ChartMode::Column | ChartMode::StackedColumn { .. })
}

fn is_line_chart_mode(mode: ChartMode) -> bool {
    matches!(mode, ChartMode::Line { .. } | ChartMode::StackedLine { .. })
}

fn standard_line_markers(mode: ChartMode) -> Option<bool> {
    match mode {
        ChartMode::Line { markers } => Some(markers),
        _ => None,
    }
}

fn stacked_line_percent(mode: ChartMode) -> Option<bool> {
    match mode {
        ChartMode::StackedLine { percent, .. } => Some(percent),
        _ => None,
    }
}

fn column_line_combo_axes(
    plot_area: Node<'_, '_>,
    chart_types: &[(Node<'_, '_>, ChartMode)],
) -> Option<(ChartValueAxis, ChartValueAxis)> {
    if chart_types.len() < 2
        || chart_types.len() > MAX_CHART_GROUPS_IN_COMBO
        || chart_types
            .iter()
            .any(|(_, mode)| !is_column_chart_mode(*mode) && !is_line_chart_mode(*mode))
    {
        return None;
    }
    let mut columns = chart_types
        .iter()
        .filter(|(_, mode)| is_column_chart_mode(*mode));
    let column = columns.next()?;
    if columns.next().is_some() {
        return None;
    }
    let mut lines = chart_types
        .iter()
        .filter(|(_, mode)| is_line_chart_mode(*mode));
    let line = lines.next()?;
    if chart_types.len() > 2 {
        let markers = standard_line_markers(line.1)?;
        let line_axes = chart_group_axis_ids(line.0);
        if lines.any(|(node, mode)| {
            standard_line_markers(*mode) != Some(markers)
                || chart_group_axis_ids(*node) != line_axes
        }) {
            return None;
        }
    }
    Some((
        chart_value_axis(plot_area, column.0)?,
        chart_value_axis(plot_area, line.0)?,
    ))
}

fn column_line_combo_series(
    chart_types: &[(Node<'_, '_>, ChartMode)],
    theme_colors: &HashMap<String, String>,
) -> (Vec<ChartSeries>, Vec<ChartSeries>) {
    let mut columns = Vec::new();
    let mut lines = Vec::new();
    let mut remaining = MAX_CHART_SERIES;
    for (node, group_mode) in chart_types {
        let group_series = chart_series(*node, *group_mode, theme_colors, remaining);
        remaining = remaining.saturating_sub(group_series.len());
        if is_column_chart_mode(*group_mode) {
            columns.extend(group_series);
        } else if is_line_chart_mode(*group_mode) {
            lines.extend(group_series);
        }
    }
    (columns, lines)
}

fn column_area_combo_types<'a, 'input>(
    chart_types: &[(Node<'a, 'input>, ChartMode)],
) -> Option<(Node<'a, 'input>, ChartMode, Node<'a, 'input>, ChartMode)> {
    if chart_types.len() != 2 {
        return None;
    }
    let column = chart_types
        .iter()
        .find(|(_, mode)| is_column_chart_mode(*mode))?;
    let area = chart_types
        .iter()
        .find(|(_, mode)| matches!(mode, ChartMode::Area { .. } | ChartMode::StackedArea { .. }))?;
    Some((column.0, column.1, area.0, area.1))
}

fn column_area_combo_axes(
    plot_area: Node<'_, '_>,
    chart_types: &[(Node<'_, '_>, ChartMode)],
) -> Option<(ChartValueAxis, ChartValueAxis)> {
    let (column_type, _, area_type, _) = column_area_combo_types(chart_types)?;
    let (column_category, column_axis) = chart_category_value_axes(plot_area, column_type)?;
    let (area_category, area_axis) = chart_category_value_axes(plot_area, area_type)?;
    (column_category == area_category).then_some((column_axis, area_axis))
}

fn area_line_combo_types<'a, 'input>(
    chart_types: &[(Node<'a, 'input>, ChartMode)],
) -> Option<(Node<'a, 'input>, ChartMode, Node<'a, 'input>, ChartMode)> {
    if chart_types.len() != 2 {
        return None;
    }
    let area = chart_types
        .iter()
        .find(|(_, mode)| matches!(mode, ChartMode::Area { .. } | ChartMode::StackedArea { .. }))?;
    let line = chart_types
        .iter()
        .find(|(_, mode)| is_line_chart_mode(*mode))?;
    Some((area.0, area.1, line.0, line.1))
}

fn area_line_combo_axes(
    plot_area: Node<'_, '_>,
    chart_types: &[(Node<'_, '_>, ChartMode)],
) -> Option<(ChartValueAxis, ChartValueAxis)> {
    if chart_types.len() != 2 {
        return None;
    }
    let area = chart_types
        .iter()
        .find(|(_, mode)| matches!(mode, ChartMode::Area { .. } | ChartMode::StackedArea { .. }))?;
    let line = chart_types
        .iter()
        .find(|(_, mode)| is_line_chart_mode(*mode))?;
    let (area_category, area_value) = chart_category_value_axes(plot_area, area.0)?;
    let (line_category, line_value) = chart_category_value_axes(plot_area, line.0)?;
    (area_category == line_category).then_some((area_value, line_value))
}

fn area_area_combo_axes(
    plot_area: Node<'_, '_>,
    chart_types: &[(Node<'_, '_>, ChartMode)],
) -> Option<(ChartValueAxis, ChartValueAxis)> {
    if chart_types.len() != 2
        || chart_types.iter().any(|(_, mode)| {
            !matches!(mode, ChartMode::Area { .. } | ChartMode::StackedArea { .. })
        })
    {
        return None;
    }
    let (first_category, first_value) = chart_category_value_axes(plot_area, chart_types[0].0)?;
    let (second_category, second_value) = chart_category_value_axes(plot_area, chart_types[1].0)?;
    (first_category == second_category).then_some((first_value, second_value))
}

fn chart_category_value_axes(
    plot_area: Node<'_, '_>,
    chart_type: Node<'_, '_>,
) -> Option<(String, ChartValueAxis)> {
    let chart_ids = chart_group_axis_ids(chart_type);
    let category_id = plot_area
        .children()
        .filter(|axis| is_chart_node(*axis, "catAx") || is_chart_node(*axis, "dateAx"))
        .find_map(|axis| {
            let id = axis
                .children()
                .find(|node| is_chart_node(*node, "axId"))
                .and_then(|node| node.attribute("val"))?;
            chart_ids
                .iter()
                .any(|chart_id| chart_id.as_str() == id)
                .then(|| id.to_owned())
        })?;
    Some((category_id, chart_value_axis(plot_area, chart_type)?))
}

fn area_area_combo_types<'a, 'input>(
    chart_types: &[(Node<'a, 'input>, ChartMode)],
) -> Option<(Node<'a, 'input>, ChartMode, Node<'a, 'input>, ChartMode)> {
    if chart_types.len() != 2
        || chart_types.iter().any(|(_, mode)| {
            !matches!(mode, ChartMode::Area { .. } | ChartMode::StackedArea { .. })
        })
    {
        return None;
    }
    let first = chart_types[0];
    let second = chart_types[1];
    chart_groups_share_axes(first.0, second.0).then_some((first.0, first.1, second.0, second.1))
}

fn chart_groups_share_axes(first: Node<'_, '_>, second: Node<'_, '_>) -> bool {
    let first_axes = chart_group_axis_ids(first);
    first_axes.len() == 2 && first_axes == chart_group_axis_ids(second)
}

fn chart_group_axis_ids(chart: Node<'_, '_>) -> Vec<String> {
    let mut ids = chart
        .children()
        .filter(|node| is_chart_node(*node, "axId"))
        .filter_map(|node| node.attribute("val"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

fn combo_chart_categories(
    chart_types: &[(Node<'_, '_>, ChartMode)],
) -> Option<Vec<Option<String>>> {
    let mut selected = None::<Vec<Option<String>>>;
    for (node, _) in chart_types {
        let candidate = chart_categories(*node);
        if candidate.is_empty() {
            continue;
        }
        if selected
            .as_ref()
            .is_some_and(|categories| categories != &candidate)
        {
            return None;
        }
        selected = Some(candidate);
    }
    Some(selected.unwrap_or_default())
}

fn multi_group_chart_categories(
    chart_types: &[(Node<'_, '_>, ChartMode)],
) -> Option<Vec<Option<String>>> {
    let categories = combo_chart_categories(chart_types)?;
    if categories.is_empty()
        || chart_types
            .iter()
            .any(|(node, _)| chart_categories(*node) != categories)
    {
        return None;
    }
    Some(categories)
}

fn chart_value_axis(plot_area: Node<'_, '_>, chart_type: Node<'_, '_>) -> Option<ChartValueAxis> {
    let chart_axis_ids = chart_type
        .children()
        .filter(|node| is_chart_node(*node, "axId"))
        .filter_map(|node| node.attribute("val"))
        .collect::<Vec<_>>();
    plot_area
        .children()
        .filter(|node| is_chart_node(*node, "valAx"))
        .find_map(|axis| {
            let id = axis
                .children()
                .find(|node| is_chart_node(*node, "axId"))
                .and_then(|node| node.attribute("val"))?;
            chart_axis_ids.contains(&id).then(|| {
                let scaling = axis.children().find(|node| is_chart_node(*node, "scaling"));
                let mut minimum = scaling
                    .and_then(|node| node.children().find(|child| is_chart_node(*child, "min")))
                    .and_then(|node| bounded_chart_axis_value(node.attribute("val")));
                let mut maximum = scaling
                    .and_then(|node| node.children().find(|child| is_chart_node(*child, "max")))
                    .and_then(|node| bounded_chart_axis_value(node.attribute("val")));
                if minimum.zip(maximum).is_some_and(|(min, max)| min >= max) {
                    minimum = None;
                    maximum = None;
                }
                ChartValueAxis {
                    id: id.to_owned(),
                    minimum,
                    maximum,
                    right: axis
                        .children()
                        .find(|node| is_chart_node(*node, "axPos"))
                        .and_then(|node| node.attribute("val"))
                        == Some("r"),
                }
            })
        })
}

fn bounded_chart_axis_value(value: Option<&str>) -> Option<f64> {
    value
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && value.abs() <= 1.0e12)
}

fn chart_categories(chart_type: Node<'_, '_>) -> Vec<Option<String>> {
    chart_type
        .children()
        .filter(|node| is_chart_node(*node, "ser"))
        .find_map(|item| {
            item.children()
                .find(|node| is_chart_node(*node, "cat"))
                .and_then(chart_cache_strings)
        })
        .unwrap_or_default()
}

fn chart_series(
    chart_type: Node<'_, '_>,
    mode: ChartMode,
    theme_colors: &HashMap<String, String>,
    limit: usize,
) -> Vec<ChartSeries> {
    let mut series = Vec::new();
    for (index, item) in chart_type
        .children()
        .filter(|node| is_chart_node(*node, "ser"))
        .take(limit)
        .enumerate()
    {
        let scatter = matches!(mode, ChartMode::Scatter { .. });
        let value_node = item
            .children()
            .find(|node| is_chart_node(*node, if scatter { "yVal" } else { "val" }));
        let Some(value_node) = value_node else {
            continue;
        };
        let values = chart_numeric_cache(value_node);
        if values.is_empty() {
            continue;
        }
        let x_values = if scatter {
            item.children()
                .find(|node| is_chart_node(*node, "xVal"))
                .map(chart_numeric_cache)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if scatter && x_values.is_empty() {
            continue;
        }
        let name = item
            .children()
            .find(|node| is_chart_node(*node, "tx"))
            .and_then(chart_cache_text)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("Series {}", index + 1));
        let color = item
            .children()
            .find(|node| is_chart_node(*node, "spPr"))
            .and_then(|properties| {
                solid_fill_color(properties, theme_colors).or_else(|| {
                    properties
                        .children()
                        .find(|node| is_drawing_node(*node, "ln"))
                        .and_then(|line| solid_fill_color(line, theme_colors))
                })
            })
            .or_else(|| {
                theme_colors
                    .get(&format!("accent{}", index % 6 + 1))
                    .cloned()
            })
            .unwrap_or_else(|| ["#FF555555", "#FF888888", "#FF222222"][index % 3].to_owned());
        let markers = match mode {
            ChartMode::Line { markers }
            | ChartMode::StackedLine { markers, .. }
            | ChartMode::Area { markers }
            | ChartMode::Scatter { markers, .. } => item
                .children()
                .find(|node| is_chart_node(*node, "marker"))
                .map(|node| {
                    node.children()
                        .find(|child| is_chart_node(*child, "symbol"))
                        .and_then(|symbol| symbol.attribute("val"))
                        .map(|value| value != "none")
                        .or_else(|| {
                            node.attribute("val")
                                .map(|value| matches!(value, "1" | "true"))
                        })
                        .unwrap_or(markers)
                })
                .unwrap_or(markers),
            _ => false,
        };
        let vary_pie_colors = matches!(
            mode,
            ChartMode::Pie {
                vary_colors: true,
                ..
            }
        );
        let point_colors = (0..values.len())
            .map(|point_index| {
                let explicit_color = item
                    .children()
                    .filter(|node| is_chart_node(*node, "dPt"))
                    .find(|node| {
                        node.children()
                            .find(|child| is_chart_node(*child, "idx"))
                            .and_then(|index| index.attribute("val"))
                            .and_then(|index| index.parse::<usize>().ok())
                            == Some(point_index)
                    })
                    .and_then(|point| point.children().find(|node| is_chart_node(*node, "spPr")))
                    .and_then(|properties| {
                        solid_fill_color(properties, theme_colors).or_else(|| {
                            properties
                                .children()
                                .find(|node| is_drawing_node(*node, "ln"))
                                .and_then(|line| solid_fill_color(line, theme_colors))
                        })
                    });
                explicit_color.unwrap_or_else(|| {
                    if !vary_pie_colors {
                        return color.clone();
                    }
                    theme_colors
                        .get(&format!("accent{}", point_index % 6 + 1))
                        .cloned()
                        .unwrap_or_else(|| {
                            [
                                "#FF4472C4",
                                "#FFED7D31",
                                "#FFA5A5A5",
                                "#FFFFC000",
                                "#FF5B9BD5",
                                "#FF70AD47",
                            ][point_index % 6]
                                .to_owned()
                        })
                })
            })
            .collect();
        series.push(ChartSeries {
            name,
            values,
            x_values,
            color,
            markers,
            point_colors,
        });
    }
    series
}

fn is_chart_node(node: Node<'_, '_>, name: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == name
        && matches!(
            node.tag_name().namespace(),
            Some(namespace) if namespace == CHART_NS || namespace == STRICT_CHART_NS
        )
}

fn chart_cache_text(node: Node<'_, '_>) -> Option<String> {
    let text_node = node.descendants().find(|child| {
        (is_chart_node(*child, "v") || is_drawing_node(*child, "t"))
            && !child.text().unwrap_or_default().trim().is_empty()
    })?;
    let text = text_node.text()?.trim();
    let bounded = text
        .chars()
        .filter(|character| !character.is_control())
        .take(96)
        .collect::<String>();
    (!bounded.is_empty()).then_some(bounded)
}

fn chart_cache_strings(node: Node<'_, '_>) -> Option<Vec<Option<String>>> {
    let cache = node
        .descendants()
        .find(|child| is_chart_node(*child, "strCache") || is_chart_node(*child, "numCache"))?;
    let mut values = vec![None; MAX_CHART_POINTS];
    for point in cache.children().filter(|child| is_chart_node(*child, "pt")) {
        let Some(index) = point
            .attribute("idx")
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|index| *index < MAX_CHART_POINTS)
        else {
            continue;
        };
        let Some(value) = chart_cache_text(point) else {
            continue;
        };
        values[index] = Some(value);
    }
    while values.last().is_some_and(Option::is_none) {
        values.pop();
    }
    Some(values)
}

fn chart_numeric_cache(node: Node<'_, '_>) -> Vec<Option<f64>> {
    let Some(values) = chart_cache_strings(node) else {
        return Vec::new();
    };
    values
        .into_iter()
        .map(|value| {
            value
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && value.abs() <= 1.0e12)
        })
        .collect()
}

fn render_chart(
    geometry: BoxGeometry,
    mode: ChartMode,
    title: &str,
    categories: &[Option<String>],
    series: &[ChartSeries],
    point_count: usize,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if let ChartMode::Pie { hole_size, .. } = mode {
        return render_pie_chart(
            geometry,
            title,
            categories,
            series,
            point_count,
            hole_size,
            page,
            glyphs,
        );
    }
    if matches!(mode, ChartMode::Scatter { .. }) {
        return render_scatter_chart(geometry, mode, title, series, point_count, page, glyphs);
    }
    if let ChartMode::StackedArea { percent } = mode {
        return render_stacked_area_chart(
            geometry,
            title,
            categories,
            series,
            point_count,
            percent,
            page,
            glyphs,
        );
    }
    if let ChartMode::StackedLine { percent, markers } = mode {
        return render_stacked_line_chart(
            geometry,
            title,
            categories,
            series,
            point_count,
            percent,
            markers,
            page,
            glyphs,
        );
    }
    if matches!(
        mode,
        ChartMode::StackedColumn { .. } | ChartMode::StackedBar { .. }
    ) {
        return render_stacked_chart(
            geometry,
            mode,
            title,
            categories,
            series,
            point_count,
            page,
            glyphs,
        );
    }
    let horizontal = matches!(mode, ChartMode::Bar);
    let line_chart = matches!(mode, ChartMode::Line { .. } | ChartMode::Area { .. });
    let area_chart = matches!(mode, ChartMode::Area { .. });
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    let legend_height = if series.is_empty() { 0.0 } else { 16.0 };
    let plot_top = geometry.y + title_height + legend_height;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let category_labels = (0..point_count)
        .map(|index| {
            categories
                .get(index)
                .and_then(Clone::clone)
                .unwrap_or_else(|| (index + 1).to_string())
        })
        .collect::<Vec<_>>();
    let all_values = series
        .iter()
        .flat_map(|item| item.values.iter().take(point_count).flatten().copied())
        .collect::<Vec<_>>();
    let min_value = all_values.iter().copied().fold(0.0, f64::min);
    let max_value = all_values.iter().copied().fold(0.0, f64::max);
    let value_range = (max_value - min_value).max(1.0);
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let mut legend_x = geometry.x + 4.0;
    let legend_y = geometry.y + title_height + 10.0;
    if !series.is_empty() {
        for item in series {
            if line_chart && !area_chart {
                page.push_str(&format!(
                    "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"1.5\"/>",
                    number(legend_x),
                    number(legend_y - 3.0),
                    number(legend_x + 8.0),
                    number(legend_y - 3.0),
                    item.color
                ));
                if item.markers {
                    append_chart_marker(
                        page,
                        geometry,
                        legend_x + 4.0,
                        legend_y - 3.0,
                        &item.color,
                    )?;
                }
            } else {
                page.push_str(&format!(
                    "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
                    number(legend_x),
                    number(legend_y - 7.0),
                    number(legend_x + 7.0),
                    number(legend_y - 7.0),
                    number(legend_x + 7.0),
                    number(legend_y),
                    number(legend_x),
                    number(legend_y),
                    if area_chart {
                        chart_area_fill_color(&item.color)
                    } else {
                        item.color.clone()
                    }
                ));
            }
            let max_label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
            let label = chart_fit_text(&item.name, max_label_width, 8.0);
            append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
            legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
            if legend_x >= geometry.x + geometry.width - 32.0 {
                break;
            }
        }
    }
    let (plot_left, plot_width) = if horizontal {
        let margin = (geometry.width * 0.28).clamp(20.0, 72.0);
        (
            geometry.x + margin,
            (geometry.width - margin - 8.0).max(1.0),
        )
    } else {
        (geometry.x + 24.0, (geometry.width - 32.0).max(1.0))
    };
    let zero = if horizontal {
        plot_left + (-min_value / value_range) * plot_width
    } else {
        plot_top + (max_value / value_range) * plot_height
    };
    if area_chart {
        append_chart_areas(
            geometry,
            plot_left,
            plot_top,
            plot_height,
            plot_width,
            min_value,
            max_value,
            series,
            point_count,
            page,
        )?;
    }
    for grid_index in 0..=4 {
        let fraction = grid_index as f64 / 4.0;
        if horizontal {
            let x = plot_left + plot_width * fraction;
            page.push_str(&format!(
                "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
                number(x),
                number(plot_top),
                number(x),
                number(plot_bottom)
            ));
        } else {
            let y = plot_top + plot_height * fraction;
            page.push_str(&format!(
                "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
                number(plot_left),
                number(y),
                number(plot_left + plot_width),
                number(y)
            ));
        }
    }
    if horizontal {
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(zero),
            number(plot_top),
            number(zero),
            number(plot_bottom)
        ));
    } else {
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(plot_left),
            number(zero),
            number(plot_left + plot_width),
            number(zero)
        ));
    }
    let series_count = series.len().max(1) as f64;
    let show_values = point_count <= 24
        && series.len() <= 4
        && if horizontal {
            plot_height / point_count as f64 >= 14.0
        } else {
            plot_width / point_count as f64 >= 24.0
        };
    if line_chart {
        let category_width = plot_width / point_count as f64;
        let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
        for (point_index, label) in category_labels.iter().enumerate() {
            if point_index % label_stride == 0 {
                let center_x = plot_left + category_width * (point_index as f64 + 0.5);
                let label = chart_fit_text(label, category_width * 0.9, 7.0);
                append_chart_text(
                    page,
                    glyphs,
                    &label,
                    center_x - text_width(&label, 7.0) / 2.0,
                    plot_bottom + 12.0,
                    7.0,
                )?;
            }
        }
        for item in series {
            let mut previous = None;
            for point_index in 0..point_count {
                let Some(value) = item.values.get(point_index).copied().flatten() else {
                    previous = None;
                    continue;
                };
                let x = plot_left + category_width * (point_index as f64 + 0.5);
                let y = plot_top + (max_value - value) / value_range * plot_height;
                if let Some((previous_x, previous_y)) = previous {
                    append_chart_segment(
                        page,
                        geometry,
                        previous_x,
                        previous_y,
                        x,
                        y,
                        &item.color,
                    )?;
                }
                if item.markers {
                    append_chart_marker(page, geometry, x, y, &item.color)?;
                }
                if show_values {
                    let value_label = chart_number_text(value);
                    let label_x = x - text_width(&value_label, 7.0) / 2.0;
                    let label_y = (y - 2.0).max(geometry.y + 8.0);
                    append_chart_text(page, glyphs, &value_label, label_x, label_y, 7.0)?;
                }
                previous = Some((x, y));
            }
        }
    } else if horizontal {
        let row_height = plot_height / point_count as f64;
        let slot = row_height / series_count;
        for (point_index, label) in category_labels.iter().enumerate() {
            let center_y = plot_top + row_height * (point_index as f64 + 0.5);
            let margin = (geometry.width * 0.28).clamp(20.0, 72.0);
            let label = chart_fit_text(label, margin - 4.0, 7.0);
            append_chart_text(page, glyphs, &label, geometry.x + 2.0, center_y + 3.0, 7.0)?;
            for (series_index, item) in series.iter().enumerate() {
                let Some(value) = item.values.get(point_index).copied().flatten() else {
                    continue;
                };
                let zero_x = zero;
                let value_x = plot_left + ((value - min_value) / value_range) * plot_width;
                let x = zero_x.min(value_x);
                let width = (zero_x - value_x).abs().max(0.6);
                let height = (slot * 0.72).max(0.6);
                let y = center_y + slot * (series_index as f64 - (series_count - 1.0) / 2.0)
                    - height / 2.0;
                append_chart_bar(page, geometry, x, y, width, height, &item.color)?;
                if show_values {
                    let value_label = chart_number_text(value);
                    let label_width = text_width(&value_label, 7.0);
                    let label_x = if value >= 0.0 {
                        x + width + 2.0
                    } else {
                        x - label_width - 2.0
                    }
                    .clamp(
                        geometry.x,
                        (geometry.x + geometry.width - label_width).max(geometry.x),
                    );
                    append_chart_text(page, glyphs, &value_label, label_x, center_y + 3.0, 7.0)?;
                }
            }
        }
    } else {
        let category_width = plot_width / point_count as f64;
        let slot = category_width / series_count;
        let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
        for (point_index, label) in category_labels.iter().enumerate() {
            let center_x = plot_left + category_width * (point_index as f64 + 0.5);
            if point_index % label_stride == 0 {
                let label = chart_fit_text(label, category_width * 0.9, 7.0);
                append_chart_text(
                    page,
                    glyphs,
                    &label,
                    center_x - text_width(&label, 7.0) / 2.0,
                    plot_bottom + 12.0,
                    7.0,
                )?;
            }
            for (series_index, item) in series.iter().enumerate() {
                let Some(value) = item.values.get(point_index).copied().flatten() else {
                    continue;
                };
                let value_y = plot_top + (max_value - value) / value_range * plot_height;
                let x = center_x + slot * (series_index as f64 - (series_count - 1.0) / 2.0);
                let width = (slot * 0.72).max(0.6);
                let y = zero.min(value_y);
                let height = (zero - value_y).abs().max(0.6);
                append_chart_bar(
                    page,
                    geometry,
                    x - width / 2.0,
                    y,
                    width,
                    height,
                    &item.color,
                )?;
                if show_values {
                    let value_label = chart_number_text(value);
                    let label_x = x - text_width(&value_label, 7.0) / 2.0;
                    let label_y = if value >= 0.0 {
                        (y - 2.0).max(geometry.y + 8.0)
                    } else {
                        y + height + 9.0
                    };
                    append_chart_text(page, glyphs, &value_label, label_x, label_y, 7.0)?;
                }
            }
        }
    }
    Ok(())
}

fn render_area_line_combo(
    geometry: BoxGeometry,
    title: &str,
    area_mode: ChartMode,
    categories: &[Option<String>],
    areas: &[ChartSeries],
    lines: &[ChartSeries],
    line_mode: ChartMode,
    area_axis: &ChartValueAxis,
    line_axis: &ChartValueAxis,
    point_count: usize,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if point_count == 0 || areas.is_empty() || lines.is_empty() {
        return Ok(());
    }
    if !matches!(
        area_mode,
        ChartMode::StackedArea { .. } | ChartMode::Area { .. }
    ) {
        return Ok(());
    }
    let stacked_percent = match area_mode {
        ChartMode::StackedArea { percent } => Some(percent),
        ChartMode::Area { .. } => None,
        _ => return Ok(()),
    };
    let line_percent = stacked_line_percent(line_mode);
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let legend_y = geometry.y + title_height + 10.0;
    let mut legend_x = geometry.x + 4.0;
    for (item, area) in areas
        .iter()
        .map(|item| (item, true))
        .chain(lines.iter().map(|item| (item, false)))
    {
        if area {
            page.push_str(&format!(
                "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
                number(legend_x),
                number(legend_y - 7.0),
                number(legend_x + 7.0),
                number(legend_y - 7.0),
                number(legend_x + 7.0),
                number(legend_y),
                number(legend_x),
                number(legend_y),
                chart_area_fill_color(&item.color)
            ));
        } else {
            page.push_str(&format!(
                "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"1.5\"/>",
                number(legend_x),
                number(legend_y - 3.0),
                number(legend_x + 8.0),
                number(legend_y - 3.0),
                item.color
            ));
            if item.markers {
                append_chart_marker(page, geometry, legend_x + 4.0, legend_y - 3.0, &item.color)?;
            }
        }
        let label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
        let label = chart_fit_text(&item.name, label_width, 8.0);
        append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
        legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
        if legend_x >= geometry.x + geometry.width - 32.0 {
            break;
        }
    }

    let plot_top = geometry.y + title_height + 16.0;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let plot_left = geometry.x + 24.0;
    let (area_data_minimum, area_data_maximum) = if let Some(percent) = stacked_percent {
        chart_stacked_range(areas, point_count, percent)
    } else {
        areas
            .iter()
            .flat_map(|item| item.values.iter().take(point_count).flatten().copied())
            .fold((0.0f64, 0.0f64), |(minimum, maximum), value| {
                (minimum.min(value), maximum.max(value))
            })
    };
    let (line_data_minimum, line_data_maximum) = line_percent.map_or_else(
        || {
            lines
                .iter()
                .flat_map(|item| item.values.iter().take(point_count).flatten().copied())
                .fold((0.0f64, 0.0f64), |(minimum, maximum), value| {
                    (minimum.min(value), maximum.max(value))
                })
        },
        |percent| chart_stacked_range(lines, point_count, percent),
    );
    let secondary_axis = area_axis.id != line_axis.id;
    let (area_minimum, area_maximum, line_minimum, line_maximum) = if secondary_axis {
        let (area_minimum, area_maximum) =
            chart_combo_range(area_data_minimum, area_data_maximum, Some(area_axis));
        let (line_minimum, line_maximum) =
            chart_combo_range(line_data_minimum, line_data_maximum, Some(line_axis));
        (area_minimum, area_maximum, line_minimum, line_maximum)
    } else {
        let minimum = area_data_minimum.min(line_data_minimum);
        let maximum = area_data_maximum.max(line_data_maximum);
        let (minimum, maximum) = chart_combo_range(minimum, maximum, Some(area_axis));
        (minimum, maximum, minimum, maximum)
    };
    let area_on_right = area_axis.right && !line_axis.right;
    let (right_minimum, right_maximum) = if area_on_right {
        (area_minimum, area_maximum)
    } else {
        (line_minimum, line_maximum)
    };
    let right_margin = if secondary_axis {
        let label_width = [right_minimum, right_maximum]
            .into_iter()
            .map(|value| text_width(&chart_number_text(value), 7.0))
            .fold(42.0, f64::max);
        (label_width + 8.0).min(100.0)
    } else {
        8.0
    };
    let plot_width = (geometry.width - 24.0 - right_margin).max(1.0);
    let zero = chart_value_y(0.0, area_minimum, area_maximum, plot_top, plot_bottom);
    if let Some(percent) = stacked_percent {
        append_stacked_chart_areas(
            geometry,
            plot_left,
            plot_top,
            plot_bottom,
            plot_width,
            area_minimum,
            area_maximum,
            areas,
            point_count,
            percent,
            page,
        )?;
    } else {
        append_chart_areas(
            geometry,
            plot_left,
            plot_top,
            plot_height,
            plot_width,
            area_minimum,
            area_maximum,
            areas,
            point_count,
            page,
        )?;
    }
    for grid_index in 0..=4 {
        let fraction = grid_index as f64 / 4.0;
        let y = plot_top + plot_height * fraction;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
            number(plot_left),
            number(y),
            number(plot_left + plot_width),
            number(y)
        ));
    }
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
        number(plot_left),
        number(zero),
        number(plot_left + plot_width),
        number(zero)
    ));

    if secondary_axis {
        let right = plot_left + plot_width;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(right),
            number(plot_top),
            number(right),
            number(plot_bottom)
        ));
        for tick in 0..=4 {
            let fraction = tick as f64 / 4.0;
            let y = plot_top + plot_height * fraction;
            let value = right_maximum - ((right_maximum - right_minimum) * fraction);
            append_chart_text(
                page,
                glyphs,
                &chart_number_text(value),
                right + 3.0,
                y + 3.0,
                7.0,
            )?;
        }
    }

    for item in areas.iter().filter(|_| stacked_percent.is_none()) {
        let category_width = plot_width / point_count as f64;
        let mut previous = None;
        for point_index in 0..point_count {
            let Some(value) = item.values.get(point_index).copied().flatten() else {
                previous = None;
                continue;
            };
            let x = plot_left + category_width * (point_index as f64 + 0.5);
            let y = chart_value_y(value, area_minimum, area_maximum, plot_top, plot_bottom);
            if let Some((previous_x, previous_y)) = previous {
                append_chart_segment(page, geometry, previous_x, previous_y, x, y, &item.color)?;
            }
            if item.markers {
                append_chart_marker(page, geometry, x, y, &item.color)?;
            }
            previous = Some((x, y));
        }
    }
    let stacked_line_boundaries =
        line_percent.map(|percent| chart_stacked_line_boundaries(lines, point_count, percent));
    for (series_index, item) in lines.iter().enumerate() {
        let category_width = plot_width / point_count as f64;
        let mut previous = None;
        for point_index in 0..point_count {
            let value = stacked_line_boundaries
                .as_ref()
                .and_then(|boundaries| boundaries.get(series_index))
                .and_then(|values| values.get(point_index))
                .copied()
                .flatten()
                .or_else(|| {
                    stacked_line_boundaries
                        .is_none()
                        .then(|| item.values.get(point_index).copied().flatten())
                        .flatten()
                });
            let Some(value) = value else {
                previous = None;
                continue;
            };
            let x = plot_left + category_width * (point_index as f64 + 0.5);
            let y = chart_value_y(value, line_minimum, line_maximum, plot_top, plot_bottom);
            if let Some((previous_x, previous_y)) = previous {
                append_chart_segment(page, geometry, previous_x, previous_y, x, y, &item.color)?;
            }
            if item.markers {
                append_chart_marker(page, geometry, x, y, &item.color)?;
            }
            previous = Some((x, y));
        }
    }

    let category_width = plot_width / point_count as f64;
    let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
    for point_index in (0..point_count).step_by(label_stride) {
        let center_x = plot_left + category_width * (point_index as f64 + 0.5);
        let label = categories
            .get(point_index)
            .and_then(Clone::clone)
            .unwrap_or_else(|| (point_index + 1).to_string());
        let label = chart_fit_text(&label, category_width * 0.9, 7.0);
        append_chart_text(
            page,
            glyphs,
            &label,
            center_x - text_width(&label, 7.0) / 2.0,
            plot_bottom + 12.0,
            7.0,
        )?;
    }
    Ok(())
}

fn append_stacked_chart_areas(
    geometry: BoxGeometry,
    plot_left: f64,
    plot_top: f64,
    plot_bottom: f64,
    plot_width: f64,
    minimum: f64,
    maximum: f64,
    series: &[ChartSeries],
    point_count: usize,
    percent: bool,
    page: &mut String,
) -> Result<()> {
    if point_count == 0 {
        return Ok(());
    }
    let category_width = plot_width / point_count as f64;
    for (item, series_bounds) in
        series
            .iter()
            .zip(chart_stacked_area_bounds(series, point_count, percent))
    {
        let mut run = Vec::new();
        for (point_index, boundaries) in series_bounds.into_iter().enumerate() {
            if let Some((lower, upper)) = boundaries {
                let x = plot_left + category_width * (point_index as f64 + 0.5);
                run.push((
                    x,
                    chart_value_y(upper, minimum, maximum, plot_top, plot_bottom),
                    chart_value_y(lower, minimum, maximum, plot_top, plot_bottom),
                ));
            } else if !run.is_empty() {
                append_stacked_area_segment(page, geometry, category_width, &run, &item.color)?;
                run.clear();
            }
        }
        if !run.is_empty() {
            append_stacked_area_segment(page, geometry, category_width, &run, &item.color)?;
        }
    }
    Ok(())
}

fn render_area_area_combo(
    geometry: BoxGeometry,
    title: &str,
    categories: &[Option<String>],
    first: (ChartMode, &[ChartSeries]),
    second: (ChartMode, &[ChartSeries]),
    first_axis: &ChartValueAxis,
    second_axis: &ChartValueAxis,
    point_count: usize,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if point_count == 0 || first.1.is_empty() || second.1.is_empty() {
        return Ok(());
    }
    let groups = [first, second];
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let legend_y = geometry.y + title_height + 10.0;
    let mut legend_x = geometry.x + 4.0;
    'legend_groups: for (mode, series) in groups {
        let markers = match mode {
            ChartMode::Area { markers } => markers,
            _ => false,
        };
        for item in series {
            page.push_str(&format!(
                "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
                number(legend_x),
                number(legend_y - 7.0),
                number(legend_x + 7.0),
                number(legend_y - 7.0),
                number(legend_x + 7.0),
                number(legend_y),
                number(legend_x),
                number(legend_y),
                chart_area_fill_color(&item.color)
            ));
            if markers {
                append_chart_marker(page, geometry, legend_x + 4.0, legend_y - 3.0, &item.color)?;
            }
            let label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
            let label = chart_fit_text(&item.name, label_width, 8.0);
            append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
            legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
            if legend_x >= geometry.x + geometry.width - 32.0 {
                break 'legend_groups;
            }
        }
    }

    let plot_top = geometry.y + title_height + 16.0;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let plot_left = geometry.x + 24.0;
    let Some(first_data_range) = chart_area_group_range(first.0, first.1, point_count) else {
        return Ok(());
    };
    let Some(second_data_range) = chart_area_group_range(second.0, second.1, point_count) else {
        return Ok(());
    };
    let secondary_axis = first_axis.id != second_axis.id;
    let (first_minimum, first_maximum, second_minimum, second_maximum) = if secondary_axis {
        let first_range =
            chart_combo_range(first_data_range.0, first_data_range.1, Some(first_axis));
        let second_range =
            chart_combo_range(second_data_range.0, second_data_range.1, Some(second_axis));
        (first_range.0, first_range.1, second_range.0, second_range.1)
    } else {
        let minimum = first_data_range.0.min(second_data_range.0);
        let maximum = first_data_range.1.max(second_data_range.1);
        let range = chart_combo_range(minimum, maximum, Some(first_axis));
        (range.0, range.1, range.0, range.1)
    };
    let first_on_right = first_axis.right && !second_axis.right;
    let (right_minimum, right_maximum) = if first_on_right {
        (first_minimum, first_maximum)
    } else {
        (second_minimum, second_maximum)
    };
    let right_margin = if secondary_axis {
        let label_width = [right_minimum, right_maximum]
            .into_iter()
            .map(|value| text_width(&chart_number_text(value), 7.0))
            .fold(42.0, f64::max);
        (label_width + 8.0).min(100.0)
    } else {
        8.0
    };
    let plot_width = (geometry.width - 24.0 - right_margin).max(1.0);
    let zero = chart_value_y(0.0, first_minimum, first_maximum, plot_top, plot_bottom);

    for (mode, series, minimum, maximum) in [
        (first.0, first.1, first_minimum, first_maximum),
        (second.0, second.1, second_minimum, second_maximum),
    ] {
        match mode {
            ChartMode::StackedArea { percent } => append_stacked_chart_areas(
                geometry,
                plot_left,
                plot_top,
                plot_bottom,
                plot_width,
                minimum,
                maximum,
                series,
                point_count,
                percent,
                page,
            )?,
            ChartMode::Area { .. } => append_chart_areas(
                geometry,
                plot_left,
                plot_top,
                plot_height,
                plot_width,
                minimum,
                maximum,
                series,
                point_count,
                page,
            )?,
            _ => return Ok(()),
        }
    }
    for grid_index in 0..=4 {
        let y = plot_top + plot_height * grid_index as f64 / 4.0;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
            number(plot_left),
            number(y),
            number(plot_left + plot_width),
            number(y)
        ));
    }
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
        number(plot_left),
        number(zero),
        number(plot_left + plot_width),
        number(zero)
    ));

    if secondary_axis {
        let right = plot_left + plot_width;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(right),
            number(plot_top),
            number(right),
            number(plot_bottom)
        ));
        for tick in 0..=4 {
            let fraction = tick as f64 / 4.0;
            let y = plot_top + plot_height * fraction;
            let value = right_maximum - ((right_maximum - right_minimum) * fraction);
            append_chart_text(
                page,
                glyphs,
                &chart_number_text(value),
                right + 3.0,
                y + 3.0,
                7.0,
            )?;
        }
    }

    for (mode, series, minimum, maximum) in [
        (first.0, first.1, first_minimum, first_maximum),
        (second.0, second.1, second_minimum, second_maximum),
    ] {
        let ChartMode::Area { markers } = mode else {
            continue;
        };
        let category_width = plot_width / point_count as f64;
        for item in series {
            let mut previous = None;
            for point_index in 0..point_count {
                let Some(value) = item.values.get(point_index).copied().flatten() else {
                    previous = None;
                    continue;
                };
                let x = plot_left + category_width * (point_index as f64 + 0.5);
                let y = chart_value_y(value, minimum, maximum, plot_top, plot_bottom);
                if let Some((previous_x, previous_y)) = previous {
                    append_chart_segment(
                        page,
                        geometry,
                        previous_x,
                        previous_y,
                        x,
                        y,
                        &item.color,
                    )?;
                }
                if markers {
                    append_chart_marker(page, geometry, x, y, &item.color)?;
                }
                previous = Some((x, y));
            }
        }
    }

    let category_width = plot_width / point_count as f64;
    let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
    for point_index in (0..point_count).step_by(label_stride) {
        let center_x = plot_left + category_width * (point_index as f64 + 0.5);
        let label = categories
            .get(point_index)
            .and_then(Clone::clone)
            .unwrap_or_else(|| (point_index + 1).to_string());
        let label = chart_fit_text(&label, category_width * 0.9, 7.0);
        append_chart_text(
            page,
            glyphs,
            &label,
            center_x - text_width(&label, 7.0) / 2.0,
            plot_bottom + 12.0,
            7.0,
        )?;
    }
    Ok(())
}

fn render_column_area_combo(
    geometry: BoxGeometry,
    title: &str,
    categories: &[Option<String>],
    columns: &[ChartSeries],
    column_mode: ChartMode,
    area_mode: ChartMode,
    areas: &[ChartSeries],
    column_axis: &ChartValueAxis,
    area_axis: &ChartValueAxis,
    point_count: usize,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if point_count == 0 || columns.is_empty() || areas.is_empty() {
        return Ok(());
    }
    let stacked_columns = match column_mode {
        ChartMode::Column => None,
        ChartMode::StackedColumn { percent } => Some(percent),
        _ => return Ok(()),
    };
    let area_markers = match area_mode {
        ChartMode::Area { markers } => markers,
        ChartMode::StackedArea { .. } => false,
        _ => return Ok(()),
    };
    let stacked_percent = match area_mode {
        ChartMode::StackedArea { percent } => Some(percent),
        ChartMode::Area { .. } => None,
        _ => return Ok(()),
    };
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    let plot_top = geometry.y + title_height + 16.0;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let plot_left = geometry.x + 24.0;

    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let mut legend_x = geometry.x + 4.0;
    let legend_y = geometry.y + title_height + 10.0;
    for (series, is_area) in areas
        .iter()
        .map(|series| (series, true))
        .chain(columns.iter().map(|series| (series, false)))
    {
        page.push_str(&format!(
            "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
            number(legend_x),
            number(legend_y - 7.0),
            number(legend_x + 7.0),
            number(legend_y - 7.0),
            number(legend_x + 7.0),
            number(legend_y),
            number(legend_x),
            number(legend_y),
            if is_area {
                chart_area_fill_color(&series.color)
            } else {
                series.color.clone()
            }
        ));
        if is_area && area_markers {
            append_chart_marker(
                page,
                geometry,
                legend_x + 4.0,
                legend_y - 3.0,
                &series.color,
            )?;
        }
        let max_label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
        let label = chart_fit_text(&series.name, max_label_width, 8.0);
        append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
        legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
        if legend_x >= geometry.x + geometry.width - 32.0 {
            break;
        }
    }

    let Some(area_data_range) = chart_area_group_range(area_mode, areas, point_count) else {
        return Ok(());
    };
    let (column_minimum, column_maximum) = stacked_columns.map_or_else(
        || chart_series_range(columns, point_count, column_axis),
        |percent| {
            let (minimum, maximum) = chart_stacked_range(columns, point_count, percent);
            chart_combo_range(minimum, maximum, Some(column_axis))
        },
    );
    let secondary_axis = column_axis.id != area_axis.id;
    let (column_minimum, column_maximum, area_minimum, area_maximum) = if secondary_axis {
        let column_range = chart_combo_range(column_minimum, column_maximum, Some(column_axis));
        let area_range = chart_combo_range(area_data_range.0, area_data_range.1, Some(area_axis));
        (column_range.0, column_range.1, area_range.0, area_range.1)
    } else {
        let range = chart_combo_range(
            column_minimum.min(area_data_range.0),
            column_maximum.max(area_data_range.1),
            Some(column_axis),
        );
        (range.0, range.1, range.0, range.1)
    };
    let area_on_right = area_axis.right && !column_axis.right;
    let (right_minimum, right_maximum) = if area_on_right {
        (area_minimum, area_maximum)
    } else {
        (column_minimum, column_maximum)
    };
    let right_margin = if secondary_axis {
        let label_width = [right_minimum, right_maximum]
            .into_iter()
            .map(|value| text_width(&chart_number_text(value), 7.0))
            .fold(42.0, f64::max);
        (label_width + 8.0).min(100.0)
    } else {
        8.0
    };
    let plot_width = (geometry.width - 24.0 - right_margin).max(1.0);
    let column_zero = chart_zero_y(column_minimum, column_maximum, plot_top, plot_bottom);

    match area_mode {
        ChartMode::StackedArea { percent } => append_stacked_chart_areas(
            geometry,
            plot_left,
            plot_top,
            plot_bottom,
            plot_width,
            area_minimum,
            area_maximum,
            areas,
            point_count,
            percent,
            page,
        )?,
        ChartMode::Area { .. } => append_chart_areas(
            geometry,
            plot_left,
            plot_top,
            plot_height,
            plot_width,
            area_minimum,
            area_maximum,
            areas,
            point_count,
            page,
        )?,
        _ => return Ok(()),
    }
    for grid_index in 0..=4 {
        let y = plot_top + plot_height * grid_index as f64 / 4.0;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
            number(plot_left),
            number(y),
            number(plot_left + plot_width),
            number(y)
        ));
    }
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
        number(plot_left),
        number(column_zero),
        number(plot_left + plot_width),
        number(column_zero)
    ));

    if secondary_axis {
        let right = plot_left + plot_width;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(right),
            number(plot_top),
            number(right),
            number(plot_bottom)
        ));
        for tick in 0..=4 {
            let fraction = tick as f64 / 4.0;
            let y = plot_top + plot_height * fraction;
            let value = right_maximum - ((right_maximum - right_minimum) * fraction);
            append_chart_text(
                page,
                glyphs,
                &chart_number_text(value),
                right + 3.0,
                y + 3.0,
                7.0,
            )?;
        }
    }

    let category_width = plot_width / point_count as f64;
    let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
    for point_index in 0..point_count {
        let center_x = plot_left + category_width * (point_index as f64 + 0.5);
        if point_index % label_stride == 0 {
            let label = categories
                .get(point_index)
                .and_then(Clone::clone)
                .unwrap_or_else(|| (point_index + 1).to_string());
            let label = chart_fit_text(&label, category_width * 0.9, 7.0);
            append_chart_text(
                page,
                glyphs,
                &label,
                center_x - text_width(&label, 7.0) / 2.0,
                plot_bottom + 12.0,
                7.0,
            )?;
        }
        if let Some(percent) = stacked_columns {
            let values = chart_stacked_values(columns, point_index, percent);
            let mut positive = 0.0;
            let mut negative = 0.0;
            let width = (category_width * 0.72).max(0.6);
            for (series, value) in columns.iter().zip(values) {
                let Some(value) = value.filter(|value| *value != 0.0) else {
                    continue;
                };
                let (start, end) = if value > 0.0 {
                    let start = positive;
                    positive += value;
                    (start, positive)
                } else {
                    let end = negative;
                    negative += value;
                    (negative, end)
                };
                let first_y =
                    chart_value_y(start, column_minimum, column_maximum, plot_top, plot_bottom);
                let second_y =
                    chart_value_y(end, column_minimum, column_maximum, plot_top, plot_bottom);
                append_chart_bar(
                    page,
                    geometry,
                    center_x - width / 2.0,
                    first_y.min(second_y),
                    width,
                    (first_y - second_y).abs().max(0.6),
                    &series.color,
                )?;
            }
        } else {
            let slot_width = category_width / columns.len() as f64;
            for (series_index, series) in columns.iter().enumerate() {
                let Some(value) = series.values.get(point_index).copied().flatten() else {
                    continue;
                };
                let value_y =
                    chart_value_y(value, column_minimum, column_maximum, plot_top, plot_bottom);
                let x = center_x
                    + slot_width * (series_index as f64 - (columns.len() as f64 - 1.0) / 2.0);
                let width = (slot_width * 0.72).max(0.6);
                let y = column_zero.min(value_y);
                let height = (column_zero - value_y).abs().max(0.6);
                append_chart_bar(
                    page,
                    geometry,
                    x - width / 2.0,
                    y,
                    width,
                    height,
                    &series.color,
                )?;
            }
        }
    }

    if matches!(area_mode, ChartMode::Area { .. }) {
        for series in areas {
            let mut previous = None;
            for point_index in 0..point_count {
                let Some(value) = series.values.get(point_index).copied().flatten() else {
                    previous = None;
                    continue;
                };
                let x = plot_left + category_width * (point_index as f64 + 0.5);
                let y = chart_value_y(value, area_minimum, area_maximum, plot_top, plot_bottom);
                if let Some((previous_x, previous_y)) = previous {
                    append_chart_segment(
                        page,
                        geometry,
                        previous_x,
                        previous_y,
                        x,
                        y,
                        &series.color,
                    )?;
                }
                if area_markers {
                    append_chart_marker(page, geometry, x, y, &series.color)?;
                }
                previous = Some((x, y));
            }
        }
    }
    Ok(())
}

fn render_column_line_combo(
    geometry: BoxGeometry,
    title: &str,
    categories: &[Option<String>],
    columns: &[ChartSeries],
    column_mode: ChartMode,
    lines: &[ChartSeries],
    line_mode: ChartMode,
    column_axis: &ChartValueAxis,
    line_axis: &ChartValueAxis,
    point_count: usize,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if point_count == 0 || columns.is_empty() || lines.is_empty() {
        return Ok(());
    }
    let stacked_percent = match column_mode {
        ChartMode::Column => None,
        ChartMode::StackedColumn { percent } => Some(percent),
        _ => return Ok(()),
    };
    let line_percent = stacked_line_percent(line_mode);
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    let legend_height = 16.0;
    let plot_top = geometry.y + title_height + legend_height;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let plot_left = geometry.x + 24.0;
    let secondary_axis = column_axis.id != line_axis.id;
    let (observed_column_min, observed_column_max) = stacked_percent.map_or_else(
        || chart_series_range(columns, point_count, column_axis),
        |percent| {
            let (minimum, maximum) = chart_stacked_range(columns, point_count, percent);
            chart_combo_range(minimum, maximum, Some(column_axis))
        },
    );
    let (column_min, column_max, line_min, line_max) = if secondary_axis {
        let (line_min, line_max) = line_percent.map_or_else(
            || chart_series_range(lines, point_count, line_axis),
            |percent| {
                let (minimum, maximum) = chart_stacked_range(lines, point_count, percent);
                chart_combo_range(minimum, maximum, Some(line_axis))
            },
        );
        (observed_column_min, observed_column_max, line_min, line_max)
    } else {
        let line_range = line_percent.map_or_else(
            || chart_series_range(lines, point_count, line_axis),
            |percent| {
                let (minimum, maximum) = chart_stacked_range(lines, point_count, percent);
                chart_combo_range(minimum, maximum, Some(line_axis))
            },
        );
        let shared = chart_combo_range(
            observed_column_min.min(line_range.0),
            observed_column_max.max(line_range.1),
            Some(column_axis),
        );
        (shared.0, shared.1, shared.0, shared.1)
    };
    let right_margin = if secondary_axis {
        let max_label_width = [line_min, line_max]
            .into_iter()
            .map(|value| text_width(&chart_number_text(value), 7.0))
            .fold(42.0, f64::max);
        (max_label_width + 8.0).min(100.0)
    } else {
        8.0
    };
    let plot_width = (geometry.width - 24.0 - right_margin).max(1.0);
    let line_range = (line_max - line_min).max(1.0);
    let column_zero = chart_zero_y(column_min, column_max, plot_top, plot_bottom);

    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let mut legend_x = geometry.x + 4.0;
    let legend_y = geometry.y + title_height + 10.0;
    for (series, is_line) in columns
        .iter()
        .map(|series| (series, false))
        .chain(lines.iter().map(|series| (series, true)))
    {
        if is_line {
            page.push_str(&format!(
                "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"1.5\"/>",
                number(legend_x),
                number(legend_y - 3.0),
                number(legend_x + 8.0),
                number(legend_y - 3.0),
                series.color
            ));
            if series.markers {
                append_chart_marker(
                    page,
                    geometry,
                    legend_x + 4.0,
                    legend_y - 3.0,
                    &series.color,
                )?;
            }
        } else {
            page.push_str(&format!(
                "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
                number(legend_x),
                number(legend_y - 7.0),
                number(legend_x + 7.0),
                number(legend_y - 7.0),
                number(legend_x + 7.0),
                number(legend_y),
                number(legend_x),
                number(legend_y),
                series.color
            ));
        }
        let max_label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
        let label = chart_fit_text(&series.name, max_label_width, 8.0);
        append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
        legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
        if legend_x >= geometry.x + geometry.width - 32.0 {
            break;
        }
    }

    for grid_index in 0..=4 {
        let y = plot_top + plot_height * (grid_index as f64 / 4.0);
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
            number(plot_left),
            number(y),
            number(plot_left + plot_width),
            number(y)
        ));
    }
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
        number(plot_left),
        number(column_zero),
        number(plot_left + plot_width),
        number(column_zero)
    ));
    if secondary_axis {
        let right = plot_left + plot_width;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(right),
            number(plot_top),
            number(right),
            number(plot_bottom)
        ));
        for tick in 0..=4 {
            let fraction = tick as f64 / 4.0;
            let y = plot_top + plot_height * fraction;
            let value = line_max - (line_range * fraction);
            let label = chart_number_text(value);
            append_chart_text(page, glyphs, &label, right + 3.0, y + 3.0, 7.0)?;
        }
    }

    let category_width = plot_width / point_count as f64;
    let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
    let stacked_line_boundaries =
        line_percent.map(|percent| chart_stacked_line_boundaries(lines, point_count, percent));
    let show_values = stacked_percent.is_none()
        && point_count <= 12
        && columns.len() + lines.len() <= 3
        && category_width >= 38.0;
    for point_index in 0..point_count {
        let center_x = plot_left + category_width * (point_index as f64 + 0.5);
        if point_index % label_stride == 0 {
            let label = categories
                .get(point_index)
                .and_then(Clone::clone)
                .unwrap_or_else(|| (point_index + 1).to_string());
            let label = chart_fit_text(&label, category_width * 0.9, 7.0);
            append_chart_text(
                page,
                glyphs,
                &label,
                center_x - text_width(&label, 7.0) / 2.0,
                plot_bottom + 12.0,
                7.0,
            )?;
        }
        let bar_width = (category_width * 0.72).max(0.6);
        if let Some(percent) = stacked_percent {
            let values = chart_stacked_values(columns, point_index, percent);
            let mut positive = 0.0;
            let mut negative = 0.0;
            for (series, value) in columns.iter().zip(values) {
                let Some(value) = value.filter(|value| *value != 0.0) else {
                    continue;
                };
                let (start, end) = if value > 0.0 {
                    let start = positive;
                    positive += value;
                    (start, positive)
                } else {
                    let end = negative;
                    negative += value;
                    (negative, end)
                };
                let first_y = chart_value_y(start, column_min, column_max, plot_top, plot_bottom);
                let second_y = chart_value_y(end, column_min, column_max, plot_top, plot_bottom);
                let y = first_y.min(second_y);
                let height = (first_y - second_y).abs().max(0.6);
                append_chart_bar(
                    page,
                    geometry,
                    center_x - bar_width / 2.0,
                    y,
                    bar_width,
                    height,
                    &series.color,
                )?;
            }
        } else {
            let slot_width = category_width / columns.len() as f64;
            for (series_index, series) in columns.iter().enumerate() {
                let Some(value) = series.values.get(point_index).copied().flatten() else {
                    continue;
                };
                let value_y = chart_value_y(value, column_min, column_max, plot_top, plot_bottom);
                let x = center_x
                    + slot_width * (series_index as f64 - (columns.len() as f64 - 1.0) / 2.0);
                let width = (slot_width * 0.72).max(0.6);
                let y = column_zero.min(value_y);
                let height = (column_zero - value_y).abs().max(0.6);
                append_chart_bar(
                    page,
                    geometry,
                    x - width / 2.0,
                    y,
                    width,
                    height,
                    &series.color,
                )?;
                if show_values {
                    let label = chart_number_text(value);
                    append_chart_text(
                        page,
                        glyphs,
                        &label,
                        x - text_width(&label, 7.0) / 2.0,
                        if value >= 0.0 {
                            (y - 2.0).max(geometry.y + 8.0)
                        } else {
                            y + height + 9.0
                        },
                        7.0,
                    )?;
                }
            }
        }
    }

    for (series_index, series) in lines.iter().enumerate() {
        let mut previous = None;
        for point_index in 0..point_count {
            let value = stacked_line_boundaries
                .as_ref()
                .and_then(|boundaries| boundaries.get(series_index))
                .and_then(|values| values.get(point_index))
                .copied()
                .flatten()
                .or_else(|| {
                    stacked_line_boundaries
                        .is_none()
                        .then(|| series.values.get(point_index).copied().flatten())
                        .flatten()
                });
            let Some(value) = value else {
                previous = None;
                continue;
            };
            let x = plot_left + category_width * (point_index as f64 + 0.5);
            let y = chart_value_y(value, line_min, line_max, plot_top, plot_bottom);
            if let Some((previous_x, previous_y)) = previous {
                append_chart_segment(page, geometry, previous_x, previous_y, x, y, &series.color)?;
            }
            if series.markers {
                append_chart_marker(page, geometry, x, y, &series.color)?;
            }
            if show_values {
                let label = chart_number_text(
                    series
                        .values
                        .get(point_index)
                        .copied()
                        .flatten()
                        .unwrap_or(value),
                );
                append_chart_text(
                    page,
                    glyphs,
                    &label,
                    x - text_width(&label, 7.0) / 2.0,
                    (y - 2.0).max(geometry.y + 8.0),
                    7.0,
                )?;
            }
            previous = Some((x, y));
        }
    }
    Ok(())
}

fn chart_series_range(
    series: &[ChartSeries],
    point_count: usize,
    axis: &ChartValueAxis,
) -> (f64, f64) {
    let values = series
        .iter()
        .flat_map(|series| series.values.iter().take(point_count).flatten().copied())
        .collect::<Vec<_>>();
    let observed_min = values.iter().copied().fold(0.0, f64::min);
    let observed_max = values.iter().copied().fold(0.0, f64::max);
    let minimum = axis.minimum.unwrap_or(observed_min);
    let maximum = axis.maximum.unwrap_or(observed_max);
    if minimum < maximum {
        (minimum, maximum)
    } else {
        (observed_min, observed_max.max(observed_min + 1.0))
    }
}

fn chart_value_y(value: f64, minimum: f64, maximum: f64, top: f64, bottom: f64) -> f64 {
    let span = (maximum - minimum).max(1.0);
    (top + ((maximum - value) / span) * (bottom - top)).clamp(top, bottom)
}

fn chart_zero_y(minimum: f64, maximum: f64, top: f64, bottom: f64) -> f64 {
    if minimum >= 0.0 {
        bottom
    } else if maximum <= 0.0 {
        top
    } else {
        chart_value_y(0.0, minimum, maximum, top, bottom)
    }
}

fn append_chart_areas(
    geometry: BoxGeometry,
    plot_left: f64,
    plot_top: f64,
    plot_height: f64,
    plot_width: f64,
    min_value: f64,
    max_value: f64,
    series: &[ChartSeries],
    point_count: usize,
    page: &mut String,
) -> Result<()> {
    if point_count == 0 {
        return Ok(());
    }
    let category_width = plot_width / point_count as f64;
    let value_range = (max_value - min_value).max(1.0);
    let baseline = plot_top + (max_value / value_range) * plot_height;
    for item in series {
        let mut run = Vec::new();
        for point_index in 0..point_count {
            if let Some(value) = item.values.get(point_index).copied().flatten() {
                let x = plot_left + category_width * (point_index as f64 + 0.5);
                let y = plot_top + (max_value - value) / value_range * plot_height;
                run.push((x, y));
            } else if !run.is_empty() {
                append_chart_area_segment(
                    page,
                    geometry,
                    baseline,
                    category_width,
                    &run,
                    &item.color,
                )?;
                run.clear();
            }
        }
        if !run.is_empty() {
            append_chart_area_segment(page, geometry, baseline, category_width, &run, &item.color)?;
        }
    }
    Ok(())
}

fn append_chart_area_segment(
    page: &mut String,
    geometry: BoxGeometry,
    baseline: f64,
    category_width: f64,
    points: &[(f64, f64)],
    color: &str,
) -> Result<()> {
    let Some((first_x, _)) = points.first().copied() else {
        return Ok(());
    };
    let Some((last_x, _)) = points.last().copied() else {
        return Ok(());
    };
    let left_edge = (first_x - category_width / 2.0).clamp(geometry.x, geometry.x + geometry.width);
    let right_edge = (last_x + category_width / 2.0).clamp(geometry.x, geometry.x + geometry.width);
    let mut path = format!("F1 M {},{}", number(left_edge), number(baseline));
    if points.len() == 1 {
        let y = points[0].1;
        path.push_str(&format!(
            " L {},{} L {},{}",
            number(left_edge),
            number(y),
            number(right_edge),
            number(y)
        ));
    } else {
        for (x, y) in points {
            path.push_str(&format!(" L {},{}", number(*x), number(*y)));
        }
    }
    path.push_str(&format!(" L {},{} Z", number(right_edge), number(baseline)));
    page.push_str(&format!(
        "<Path Data=\"{path}\" Fill=\"{}\"/>",
        chart_area_fill_color(color)
    ));
    Ok(())
}

fn chart_area_fill_color(color: &str) -> String {
    let color = color.strip_prefix('#').unwrap_or(color);
    if color.len() == 8 {
        format!("#66{}", &color[2..])
    } else if color.len() == 6 {
        format!("#66{color}")
    } else {
        "#66555555".to_owned()
    }
}

fn render_scatter_chart(
    geometry: BoxGeometry,
    mode: ChartMode,
    title: &str,
    series: &[ChartSeries],
    point_count: usize,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    let ChartMode::Scatter { lines, markers } = mode else {
        return Ok(());
    };
    let pairs = series
        .iter()
        .flat_map(|item| {
            (0..point_count).filter_map(|index| {
                Some((
                    item.x_values.get(index).copied().flatten()?,
                    item.values.get(index).copied().flatten()?,
                ))
            })
        })
        .collect::<Vec<_>>();
    if pairs.is_empty() {
        return Ok(());
    }
    let (mut min_x, mut max_x, mut min_y, mut max_y) =
        (pairs[0].0, pairs[0].0, pairs[0].1, pairs[0].1);
    for (x, y) in pairs.iter().copied() {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let (min_x, max_x) = chart_expand_range(min_x, max_x);
    let (min_y, max_y) = chart_expand_range(min_y, max_y);
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let mut legend_x = geometry.x + 4.0;
    let legend_y = geometry.y + title_height + 10.0;
    for item in series {
        if lines {
            page.push_str(&format!(
                "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"1.5\"/>",
                number(legend_x),
                number(legend_y - 3.0),
                number(legend_x + 8.0),
                number(legend_y - 3.0),
                item.color
            ));
        } else {
            append_chart_marker(page, geometry, legend_x + 4.0, legend_y - 3.0, &item.color)?;
        }
        if lines && markers {
            append_chart_marker(page, geometry, legend_x + 4.0, legend_y - 3.0, &item.color)?;
        }
        let max_label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
        let label = chart_fit_text(&item.name, max_label_width, 8.0);
        append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
        legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
        if legend_x >= geometry.x + geometry.width - 32.0 {
            break;
        }
    }

    let plot_left = geometry.x + 42.0;
    let plot_top = geometry.y + title_height + 20.0;
    let plot_width = (geometry.width - 52.0).max(1.0);
    let plot_height = (geometry.height - title_height - 48.0).max(1.0);
    let plot_bottom = plot_top + plot_height;
    for tick in 0..=4 {
        let fraction = tick as f64 / 4.0;
        let x = plot_left + fraction * plot_width;
        let y = plot_top + fraction * plot_height;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/><Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
            number(x), number(plot_top), number(x), number(plot_bottom),
            number(plot_left), number(y), number(plot_left + plot_width), number(y)
        ));
        let x_value = min_x + fraction * (max_x - min_x);
        let y_value = max_y - fraction * (max_y - min_y);
        let x_label = chart_number_text(x_value);
        let x_width = text_width(&x_label, 7.0);
        append_chart_text(
            page,
            glyphs,
            &x_label,
            x - x_width / 2.0,
            plot_bottom + 12.0,
            7.0,
        )?;
        let y_label = chart_number_text(y_value);
        append_chart_text(page, glyphs, &y_label, geometry.x + 2.0, y + 3.0, 7.0)?;
    }
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/><Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
        number(plot_left), number(plot_top), number(plot_left), number(plot_bottom),
        number(plot_left), number(plot_bottom), number(plot_left + plot_width), number(plot_bottom)
    ));

    for item in series {
        let mut previous = None;
        for point_index in 0..point_count {
            let (Some(x_value), Some(y_value)) = (
                item.x_values.get(point_index).copied().flatten(),
                item.values.get(point_index).copied().flatten(),
            ) else {
                previous = None;
                continue;
            };
            let x = plot_left + (x_value - min_x) / (max_x - min_x) * plot_width;
            let y = plot_top + (max_y - y_value) / (max_y - min_y) * plot_height;
            if lines {
                if let Some((previous_x, previous_y)) = previous {
                    append_chart_segment(
                        page,
                        geometry,
                        previous_x,
                        previous_y,
                        x,
                        y,
                        &item.color,
                    )?;
                }
            }
            if markers {
                append_chart_marker(page, geometry, x, y, &item.color)?;
            }
            previous = Some((x, y));
        }
    }
    Ok(())
}

fn render_stacked_chart(
    geometry: BoxGeometry,
    mode: ChartMode,
    title: &str,
    categories: &[Option<String>],
    series: &[ChartSeries],
    point_count: usize,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    let (horizontal, percent) = match mode {
        ChartMode::StackedColumn { percent } => (false, percent),
        ChartMode::StackedBar { percent } => (true, percent),
        _ => return Ok(()),
    };
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let legend_y = geometry.y + title_height + 10.0;
    let mut legend_x = geometry.x + 4.0;
    for item in series {
        page.push_str(&format!(
            "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
            number(legend_x),
            number(legend_y - 7.0),
            number(legend_x + 7.0),
            number(legend_y - 7.0),
            number(legend_x + 7.0),
            number(legend_y),
            number(legend_x),
            number(legend_y),
            item.color
        ));
        let label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
        let label = chart_fit_text(&item.name, label_width, 8.0);
        append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
        legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
        if legend_x >= geometry.x + geometry.width - 32.0 {
            break;
        }
    }

    let title_and_legend = title_height + 16.0;
    let plot_top = geometry.y + title_and_legend;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let (plot_left, plot_width) = if horizontal {
        let margin = (geometry.width * 0.28).clamp(20.0, 72.0);
        (
            geometry.x + margin,
            (geometry.width - margin - 8.0).max(1.0),
        )
    } else {
        (geometry.x + 24.0, (geometry.width - 32.0).max(1.0))
    };
    let (min_value, max_value) = chart_stacked_range(series, point_count, percent);
    let value_range = (max_value - min_value).max(1.0);
    let zero = if horizontal {
        plot_left + (-min_value / value_range) * plot_width
    } else {
        plot_top + (max_value / value_range) * plot_height
    };
    for grid_index in 0..=4 {
        let fraction = grid_index as f64 / 4.0;
        if horizontal {
            let x = plot_left + plot_width * fraction;
            page.push_str(&format!(
                "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
                number(x),
                number(plot_top),
                number(x),
                number(plot_bottom)
            ));
        } else {
            let y = plot_top + plot_height * fraction;
            page.push_str(&format!(
                "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
                number(plot_left),
                number(y),
                number(plot_left + plot_width),
                number(y)
            ));
        }
    }
    if horizontal {
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(zero),
            number(plot_top),
            number(zero),
            number(plot_bottom)
        ));
    } else {
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
            number(plot_left),
            number(zero),
            number(plot_left + plot_width),
            number(zero)
        ));
    }

    let labels = (0..point_count)
        .map(|index| {
            categories
                .get(index)
                .and_then(Clone::clone)
                .unwrap_or_else(|| (index + 1).to_string())
        })
        .collect::<Vec<_>>();
    let show_values = point_count <= 20 && series.len() <= 4;
    if horizontal {
        let row_height = plot_height / point_count.max(1) as f64;
        let bar_height = (row_height * 0.72).max(0.6);
        let label_margin = (geometry.width * 0.28).clamp(20.0, 72.0);
        for (point_index, label) in labels.iter().enumerate() {
            let center_y = plot_top + row_height * (point_index as f64 + 0.5);
            let label = chart_fit_text(label, label_margin - 4.0, 7.0);
            append_chart_text(page, glyphs, &label, geometry.x + 2.0, center_y + 3.0, 7.0)?;
            let values = chart_stacked_values(series, point_index, percent);
            let mut positive = 0.0;
            let mut negative = 0.0;
            for (item, value) in series.iter().zip(values) {
                let Some(value) = value.filter(|value| *value != 0.0) else {
                    continue;
                };
                let (start, end) = if value > 0.0 {
                    let start = positive;
                    positive += value;
                    (start, positive)
                } else {
                    let end = negative;
                    negative += value;
                    (negative, end)
                };
                let first_x = plot_left + (start - min_value) / value_range * plot_width;
                let second_x = plot_left + (end - min_value) / value_range * plot_width;
                let x = first_x.min(second_x);
                let width = (first_x - second_x).abs().max(0.6);
                append_chart_bar(
                    page,
                    geometry,
                    x,
                    center_y - bar_height / 2.0,
                    width,
                    bar_height,
                    &item.color,
                )?;
                if show_values && width >= 18.0 {
                    let label = chart_stacked_value_label(value, percent);
                    let label_x = (x + width / 2.0 - text_width(&label, 7.0) / 2.0)
                        .clamp(x, (x + width - text_width(&label, 7.0)).max(x));
                    append_chart_text(page, glyphs, &label, label_x, center_y + 3.0, 7.0)?;
                }
            }
        }
    } else {
        let category_width = plot_width / point_count.max(1) as f64;
        let bar_width = (category_width * 0.72).max(0.6);
        let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
        for (point_index, label) in labels.iter().enumerate() {
            let center_x = plot_left + category_width * (point_index as f64 + 0.5);
            if point_index % label_stride == 0 {
                let label = chart_fit_text(label, category_width * 0.9, 7.0);
                append_chart_text(
                    page,
                    glyphs,
                    &label,
                    center_x - text_width(&label, 7.0) / 2.0,
                    plot_bottom + 12.0,
                    7.0,
                )?;
            }
            let values = chart_stacked_values(series, point_index, percent);
            let mut positive = 0.0;
            let mut negative = 0.0;
            for (item, value) in series.iter().zip(values) {
                let Some(value) = value.filter(|value| *value != 0.0) else {
                    continue;
                };
                let (start, end) = if value > 0.0 {
                    let start = positive;
                    positive += value;
                    (start, positive)
                } else {
                    let end = negative;
                    negative += value;
                    (negative, end)
                };
                let first_y = plot_top + (max_value - start) / value_range * plot_height;
                let second_y = plot_top + (max_value - end) / value_range * plot_height;
                let y = first_y.min(second_y);
                let height = (first_y - second_y).abs().max(0.6);
                append_chart_bar(
                    page,
                    geometry,
                    center_x - bar_width / 2.0,
                    y,
                    bar_width,
                    height,
                    &item.color,
                )?;
                if show_values && height >= 11.0 {
                    let label = chart_stacked_value_label(value, percent);
                    let label_x = center_x - text_width(&label, 7.0) / 2.0;
                    let label_y = y + height / 2.0 + 3.0;
                    append_chart_text(page, glyphs, &label, label_x, label_y, 7.0)?;
                }
            }
        }
    }
    Ok(())
}

fn chart_stacked_values(
    series: &[ChartSeries],
    point_index: usize,
    percent: bool,
) -> Vec<Option<f64>> {
    let raw = series
        .iter()
        .map(|item| item.values.get(point_index).copied().flatten())
        .collect::<Vec<_>>();
    if !percent {
        return raw;
    }
    let positive_total = raw
        .iter()
        .flatten()
        .filter(|value| **value > 0.0)
        .sum::<f64>();
    let negative_total = raw
        .iter()
        .flatten()
        .filter(|value| **value < 0.0)
        .map(|value| value.abs())
        .sum::<f64>();
    raw.into_iter()
        .map(|value| {
            value.map(|value| {
                if value > 0.0 && positive_total > 0.0 {
                    value / positive_total * 100.0
                } else if value < 0.0 && negative_total > 0.0 {
                    value / negative_total * 100.0
                } else {
                    value
                }
            })
        })
        .collect()
}

fn chart_stacked_line_boundaries(
    series: &[ChartSeries],
    point_count: usize,
    percent: bool,
) -> Vec<Vec<Option<f64>>> {
    let mut boundaries = vec![vec![None; point_count]; series.len()];
    for point_index in 0..point_count {
        let mut positive = 0.0;
        let mut negative = 0.0;
        for (series_index, value) in chart_stacked_values(series, point_index, percent)
            .into_iter()
            .enumerate()
        {
            let Some(value) = value else {
                continue;
            };
            let boundary = if value < 0.0 {
                negative += value;
                negative
            } else {
                positive += value;
                positive
            };
            boundaries[series_index][point_index] = Some(boundary);
        }
    }
    boundaries
}

fn chart_stacked_area_bounds(
    series: &[ChartSeries],
    point_count: usize,
    percent: bool,
) -> Vec<Vec<Option<(f64, f64)>>> {
    let mut bounds = vec![vec![None; point_count]; series.len()];
    let mut positive = vec![0.0; point_count];
    let mut negative = vec![0.0; point_count];
    for point_index in 0..point_count {
        for (series_index, value) in chart_stacked_values(series, point_index, percent)
            .into_iter()
            .enumerate()
        {
            let Some(value) = value else {
                continue;
            };
            let boundary = if value < 0.0 {
                let upper = negative[point_index];
                let lower = upper + value;
                negative[point_index] = lower;
                (lower, upper)
            } else {
                let lower = positive[point_index];
                let upper = lower + value;
                positive[point_index] = upper;
                (lower, upper)
            };
            bounds[series_index][point_index] = Some(boundary);
        }
    }
    bounds
}

fn render_stacked_area_chart(
    geometry: BoxGeometry,
    title: &str,
    categories: &[Option<String>],
    series: &[ChartSeries],
    point_count: usize,
    percent: bool,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if point_count == 0 {
        return Ok(());
    }
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let legend_y = geometry.y + title_height + 10.0;
    let mut legend_x = geometry.x + 4.0;
    for item in series {
        page.push_str(&format!(
            "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
            number(legend_x),
            number(legend_y - 7.0),
            number(legend_x + 7.0),
            number(legend_y - 7.0),
            number(legend_x + 7.0),
            number(legend_y),
            number(legend_x),
            number(legend_y),
            chart_area_fill_color(&item.color)
        ));
        let label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
        let label = chart_fit_text(&item.name, label_width, 8.0);
        append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
        legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
        if legend_x >= geometry.x + geometry.width - 32.0 {
            break;
        }
    }

    let plot_top = geometry.y + title_height + 16.0;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let plot_left = geometry.x + 24.0;
    let plot_width = (geometry.width - 32.0).max(1.0);
    let (minimum, maximum) = chart_stacked_range(series, point_count, percent);
    let zero = chart_value_y(0.0, minimum, maximum, plot_top, plot_bottom);
    let category_width = plot_width / point_count as f64;
    let stacked = chart_stacked_area_bounds(series, point_count, percent);
    for (item, series_bounds) in series.iter().zip(stacked) {
        let mut run = Vec::new();
        for (point_index, boundaries) in series_bounds.into_iter().enumerate() {
            if let Some((lower, upper)) = boundaries {
                let x = plot_left + category_width * (point_index as f64 + 0.5);
                run.push((
                    x,
                    chart_value_y(upper, minimum, maximum, plot_top, plot_bottom),
                    chart_value_y(lower, minimum, maximum, plot_top, plot_bottom),
                ));
            } else if !run.is_empty() {
                append_stacked_area_segment(page, geometry, category_width, &run, &item.color)?;
                run.clear();
            }
        }
        if !run.is_empty() {
            append_stacked_area_segment(page, geometry, category_width, &run, &item.color)?;
        }
    }

    for grid_index in 0..=4 {
        let fraction = grid_index as f64 / 4.0;
        let y = plot_top + plot_height * fraction;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
            number(plot_left),
            number(y),
            number(plot_left + plot_width),
            number(y)
        ));
    }
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
        number(plot_left),
        number(zero),
        number(plot_left + plot_width),
        number(zero)
    ));

    let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
    for point_index in (0..point_count).step_by(label_stride) {
        let center_x = plot_left + category_width * (point_index as f64 + 0.5);
        let label = categories
            .get(point_index)
            .and_then(Clone::clone)
            .unwrap_or_else(|| (point_index + 1).to_string());
        let label = chart_fit_text(&label, category_width * 0.9, 7.0);
        append_chart_text(
            page,
            glyphs,
            &label,
            center_x - text_width(&label, 7.0) / 2.0,
            plot_bottom + 12.0,
            7.0,
        )?;
    }
    Ok(())
}

fn render_stacked_line_chart(
    geometry: BoxGeometry,
    title: &str,
    categories: &[Option<String>],
    series: &[ChartSeries],
    point_count: usize,
    percent: bool,
    markers: bool,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if point_count == 0 || series.is_empty() {
        return Ok(());
    }
    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let legend_y = geometry.y + title_height + 10.0;
    let mut legend_x = geometry.x + 4.0;
    for item in series {
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"1.5\"/>",
            number(legend_x),
            number(legend_y - 3.0),
            number(legend_x + 8.0),
            number(legend_y - 3.0),
            item.color
        ));
        if markers && item.markers {
            append_chart_marker(page, geometry, legend_x + 4.0, legend_y - 3.0, &item.color)?;
        }
        let label_width = (geometry.x + geometry.width - legend_x - 24.0).max(8.0);
        let label = chart_fit_text(&item.name, label_width, 8.0);
        append_chart_text(page, glyphs, &label, legend_x + 10.0, legend_y, 8.0)?;
        legend_x += text_width(&label, 8.0).min(180.0) + 24.0;
        if legend_x >= geometry.x + geometry.width - 32.0 {
            break;
        }
    }

    let plot_top = geometry.y + title_height + 16.0;
    let plot_bottom = geometry.y + geometry.height - 22.0;
    let plot_height = (plot_bottom - plot_top).max(1.0);
    let plot_left = geometry.x + 24.0;
    let plot_width = (geometry.width - 32.0).max(1.0);
    let (minimum, maximum) = chart_stacked_range(series, point_count, percent);
    let (minimum, maximum) = chart_combo_range(minimum, maximum, None);
    let zero = chart_value_y(0.0, minimum, maximum, plot_top, plot_bottom);
    let category_width = plot_width / point_count as f64;
    let stacked = chart_stacked_line_boundaries(series, point_count, percent);

    for grid_index in 0..=4 {
        let y = plot_top + plot_height * grid_index as f64 / 4.0;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#60404040\" StrokeThickness=\"0.6\"/>",
            number(plot_left),
            number(y),
            number(plot_left + plot_width),
            number(y)
        ));
    }
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF202020\" StrokeThickness=\"1\"/>",
        number(plot_left),
        number(zero),
        number(plot_left + plot_width),
        number(zero)
    ));

    let show_values = point_count <= 24 && series.len() <= 4 && category_width >= 26.0;
    for (item, boundaries) in series.iter().zip(stacked) {
        let mut previous = None;
        for (point_index, boundary) in boundaries.into_iter().enumerate() {
            let Some(boundary) = boundary else {
                previous = None;
                continue;
            };
            let x = plot_left + category_width * (point_index as f64 + 0.5);
            let y = chart_value_y(boundary, minimum, maximum, plot_top, plot_bottom);
            if let Some((previous_x, previous_y)) = previous {
                append_chart_segment(page, geometry, previous_x, previous_y, x, y, &item.color)?;
            }
            if markers && item.markers {
                append_chart_marker(page, geometry, x, y, &item.color)?;
            }
            if show_values {
                if let Some(value) = item.values.get(point_index).copied().flatten() {
                    let label = chart_number_text(value);
                    append_chart_text(
                        page,
                        glyphs,
                        &label,
                        x - text_width(&label, 7.0) / 2.0,
                        (y - 2.0).max(geometry.y + 8.0),
                        7.0,
                    )?;
                }
            }
            previous = Some((x, y));
        }
    }

    let label_stride = (24.0 / category_width).ceil().max(1.0) as usize;
    for point_index in (0..point_count).step_by(label_stride) {
        let center_x = plot_left + category_width * (point_index as f64 + 0.5);
        let label = categories
            .get(point_index)
            .and_then(Clone::clone)
            .unwrap_or_else(|| (point_index + 1).to_string());
        let label = chart_fit_text(&label, category_width * 0.9, 7.0);
        append_chart_text(
            page,
            glyphs,
            &label,
            center_x - text_width(&label, 7.0) / 2.0,
            plot_bottom + 12.0,
            7.0,
        )?;
    }
    Ok(())
}

fn append_stacked_area_segment(
    page: &mut String,
    geometry: BoxGeometry,
    category_width: f64,
    points: &[(f64, f64, f64)],
    color: &str,
) -> Result<()> {
    let Some((first_x, first_upper, first_lower)) = points.first().copied() else {
        return Ok(());
    };
    let Some((last_x, last_upper, last_lower)) = points.last().copied() else {
        return Ok(());
    };
    let left = (first_x - category_width / 2.0).clamp(geometry.x, geometry.x + geometry.width);
    let right = (last_x + category_width / 2.0).clamp(geometry.x, geometry.x + geometry.width);
    let mut path = format!("F1 M {},{}", number(left), number(first_upper));
    for (x, upper, _) in points {
        path.push_str(&format!(" L {},{}", number(*x), number(*upper)));
    }
    path.push_str(&format!(
        " L {},{} L {},{}",
        number(right),
        number(last_upper),
        number(right),
        number(last_lower)
    ));
    for (x, _, lower) in points.iter().rev() {
        path.push_str(&format!(" L {},{}", number(*x), number(*lower)));
    }
    path.push_str(&format!(" L {},{} Z", number(left), number(first_lower)));
    page.push_str(&format!(
        "<Path Data=\"{path}\" Fill=\"{}\" Stroke=\"{}\" StrokeThickness=\"0.5\"/>",
        chart_area_fill_color(color),
        color
    ));
    Ok(())
}

fn chart_stacked_range(series: &[ChartSeries], point_count: usize, percent: bool) -> (f64, f64) {
    let mut minimum = 0.0f64;
    let mut maximum = 0.0f64;
    let mut has_positive = false;
    let mut has_negative = false;
    for point_index in 0..point_count {
        let values = chart_stacked_values(series, point_index, percent);
        let positive = values
            .iter()
            .flatten()
            .filter(|value| **value > 0.0)
            .sum::<f64>();
        let negative = values
            .iter()
            .flatten()
            .filter(|value| **value < 0.0)
            .sum::<f64>();
        maximum = maximum.max(positive);
        minimum = minimum.min(negative);
        has_positive |= positive > 0.0;
        has_negative |= negative < 0.0;
    }
    if percent {
        (
            if has_negative { -100.0 } else { 0.0 },
            if has_positive { 100.0 } else { 0.0 },
        )
    } else {
        (minimum, maximum)
    }
}

fn chart_stacked_value_label(value: f64, percent: bool) -> String {
    if percent {
        format!("{}%", chart_number_text(value))
    } else {
        chart_number_text(value)
    }
}

fn chart_expand_range(minimum: f64, maximum: f64) -> (f64, f64) {
    if maximum - minimum >= f64::EPSILON {
        (minimum, maximum)
    } else {
        let padding = (minimum.abs() * 0.05).max(1.0);
        (minimum - padding, maximum + padding)
    }
}

fn chart_combo_range(minimum: f64, maximum: f64, axis: Option<&ChartValueAxis>) -> (f64, f64) {
    let observed = chart_expand_range(minimum, maximum);
    let minimum = axis.and_then(|axis| axis.minimum).unwrap_or(observed.0);
    let maximum = axis.and_then(|axis| axis.maximum).unwrap_or(observed.1);
    if minimum < maximum {
        (minimum, maximum)
    } else {
        observed
    }
}

fn chart_area_group_range(
    mode: ChartMode,
    series: &[ChartSeries],
    point_count: usize,
) -> Option<(f64, f64)> {
    match mode {
        ChartMode::StackedArea { percent } => {
            Some(chart_stacked_range(series, point_count, percent))
        }
        ChartMode::Area { .. } => Some(
            series
                .iter()
                .flat_map(|item| item.values.iter().take(point_count).flatten().copied())
                .fold((0.0f64, 0.0f64), |(minimum, maximum), value| {
                    (minimum.min(value), maximum.max(value))
                }),
        ),
        _ => None,
    }
}

fn render_pie_chart(
    geometry: BoxGeometry,
    title: &str,
    categories: &[Option<String>],
    series: &[ChartSeries],
    point_count: usize,
    hole_size: Option<u8>,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    if series.is_empty() {
        return Ok(());
    }

    let title_height = if title.is_empty() { 4.0 } else { 18.0 };
    if !title.is_empty() {
        let title = chart_fit_text(title, geometry.width - 8.0, 12.0);
        append_chart_text(
            page,
            glyphs,
            &title,
            geometry.x + 4.0,
            geometry.y + 13.0,
            12.0,
        )?;
    }
    let top = geometry.y + title_height + 2.0;
    let bottom = geometry.y + geometry.height - 4.0;
    let available_height = (bottom - top).max(1.0);
    let radius = (available_height * 0.46)
        .min(geometry.width * 0.29)
        .max(1.0);
    let center_x = geometry.x + radius + 6.0;
    let center_y = top + available_height / 2.0;
    let legend_x = center_x + radius + 10.0;
    let legend_width = (geometry.x + geometry.width - legend_x - 2.0).max(8.0);
    let legend_row_height = 11.0;
    let legend_rows = (available_height / legend_row_height).floor().max(1.0) as usize;
    let ring_series = if hole_size.is_some() {
        series
    } else {
        &series[..1]
    };
    let hole_radius = radius * f64::from(hole_size.unwrap_or(0)) / 100.0;
    let ring_width = (radius - hole_radius) / ring_series.len() as f64;

    for (ring_index, item) in ring_series.iter().enumerate() {
        let slices = item
            .values
            .iter()
            .take(point_count)
            .enumerate()
            .filter_map(|(index, value)| {
                value
                    .as_ref()
                    .copied()
                    .filter(|value| *value > 0.0)
                    .map(|value| {
                        let label = categories
                            .get(index)
                            .and_then(Clone::clone)
                            .unwrap_or_else(|| (index + 1).to_string());
                        let color = item
                            .point_colors
                            .get(index)
                            .cloned()
                            .unwrap_or_else(|| item.color.clone());
                        (label, value, color)
                    })
            })
            .collect::<Vec<_>>();
        let total = slices.iter().map(|(_, value, _)| *value).sum::<f64>();
        if slices.is_empty() || !total.is_finite() || total <= 0.0 {
            continue;
        }
        let outer_radius = radius - ring_index as f64 * ring_width;
        let inner_radius = if hole_size.is_some() {
            outer_radius - ring_width
        } else {
            0.0
        };
        let mut angle = -std::f64::consts::FRAC_PI_2;
        for (index, (label, value, color)) in slices.iter().enumerate() {
            let sweep = (value / total) * std::f64::consts::TAU;
            let end_angle = angle + sweep;
            if inner_radius > 0.0 {
                append_doughnut_slice(
                    page,
                    center_x,
                    center_y,
                    outer_radius,
                    inner_radius,
                    angle,
                    end_angle,
                    color,
                )?;
            } else {
                append_pie_slice(
                    page,
                    center_x,
                    center_y,
                    outer_radius,
                    angle,
                    end_angle,
                    color,
                )?;
            }

            if ring_index == 0 && index < legend_rows {
                let y = top + index as f64 * legend_row_height;
                page.push_str(&format!(
                    "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
                    number(legend_x),
                    number(y - 6.0),
                    number(legend_x + 6.0),
                    number(y - 6.0),
                    number(legend_x + 6.0),
                    number(y),
                    number(legend_x),
                    number(y),
                    color
                ));
                let label = format!("{}  {}%", label, (value / total * 100.0).round() as u32);
                let label = chart_fit_text(&label, legend_width - 9.0, 7.0);
                append_chart_text(page, glyphs, &label, legend_x + 9.0, y, 7.0)?;
            }
            angle = end_angle;
        }
    }
    Ok(())
}

fn append_doughnut_slice(
    page: &mut String,
    center_x: f64,
    center_y: f64,
    outer_radius: f64,
    inner_radius: f64,
    start_angle: f64,
    end_angle: f64,
    color: &str,
) -> Result<()> {
    if !start_angle.is_finite()
        || !end_angle.is_finite()
        || !outer_radius.is_finite()
        || !inner_radius.is_finite()
        || outer_radius <= inner_radius
        || inner_radius < 0.0
        || end_angle <= start_angle
    {
        return Ok(());
    }
    let segments =
        (((end_angle - start_angle) / (std::f64::consts::PI / 24.0)).ceil() as usize).clamp(1, 48);
    let mut path = String::from("F1 M ");
    for step in 0..=segments {
        let angle = start_angle + (end_angle - start_angle) * step as f64 / segments as f64;
        let x = center_x + outer_radius * angle.cos();
        let y = center_y + outer_radius * angle.sin();
        if step > 0 {
            path.push_str(" L ");
        }
        path.push_str(&format!("{},{}", number(x), number(y)));
    }
    for step in (0..=segments).rev() {
        let angle = start_angle + (end_angle - start_angle) * step as f64 / segments as f64;
        let x = center_x + inner_radius * angle.cos();
        let y = center_y + inner_radius * angle.sin();
        path.push_str(&format!(" L {},{}", number(x), number(y)));
    }
    path.push_str(" Z");
    page.push_str("<Path Data=\"");
    escape_into(page, &path);
    page.push_str("\" Fill=\"");
    escape_into(page, color);
    page.push_str("\"/>");
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn append_pie_slice(
    page: &mut String,
    center_x: f64,
    center_y: f64,
    radius: f64,
    start_angle: f64,
    end_angle: f64,
    color: &str,
) -> Result<()> {
    if !start_angle.is_finite() || !end_angle.is_finite() || end_angle <= start_angle {
        return Ok(());
    }
    let segments =
        (((end_angle - start_angle) / (std::f64::consts::PI / 24.0)).ceil() as usize).clamp(1, 48);
    let mut path = format!("F1 M {},{}", number(center_x), number(center_y));
    for step in 0..=segments {
        let angle = start_angle + (end_angle - start_angle) * step as f64 / segments as f64;
        let x = center_x + radius * angle.cos();
        let y = center_y + radius * angle.sin();
        path.push_str(&format!(" L {},{}", number(x), number(y)));
    }
    path.push_str(" Z");
    page.push_str(&format!(
        "<Path Data=\"{path}\" Fill=\"{color}\" Stroke=\"#FFFFFFFF\" StrokeThickness=\"0.5\"/>",
    ));
    Ok(())
}

fn chart_fit_text(value: &str, width: f64, size: f64) -> String {
    if text_width(value, size) <= width {
        return value.chars().take(96).collect();
    }
    let mut text = String::new();
    for character in value.chars() {
        if text_width(&format!("{text}{character}…"), size) > width {
            break;
        }
        text.push(character);
    }
    if text.is_empty() {
        String::new()
    } else {
        text.push('…');
        text
    }
}

fn append_chart_bar(
    page: &mut String,
    geometry: BoxGeometry,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    color: &str,
) -> Result<()> {
    let x1 = x.clamp(geometry.x, geometry.x + geometry.width);
    let y1 = y.clamp(geometry.y, geometry.y + geometry.height);
    let x2 = (x + width).clamp(x1, geometry.x + geometry.width);
    let y2 = (y + height).clamp(y1, geometry.y + geometry.height);
    if x2 <= x1 || y2 <= y1 {
        return Ok(());
    }
    page.push_str(&format!(
        "<Path Data=\"F1 M {},{} L {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
        number(x1),
        number(y1),
        number(x2),
        number(y1),
        number(x2),
        number(y2),
        number(x1),
        number(y2),
        color
    ));
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn append_chart_segment(
    page: &mut String,
    geometry: BoxGeometry,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    color: &str,
) -> Result<()> {
    if [x1, y1, x2, y2].iter().any(|value| !value.is_finite()) {
        return Ok(());
    }
    let x1 = x1.clamp(geometry.x, geometry.x + geometry.width);
    let y1 = y1.clamp(geometry.y, geometry.y + geometry.height);
    let x2 = x2.clamp(geometry.x, geometry.x + geometry.width);
    let y2 = y2.clamp(geometry.y, geometry.y + geometry.height);
    page.push_str(&format!(
        "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"1.5\"/>",
        number(x1),
        number(y1),
        number(x2),
        number(y2),
        color
    ));
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn append_chart_marker(
    page: &mut String,
    geometry: BoxGeometry,
    cx: f64,
    cy: f64,
    color: &str,
) -> Result<()> {
    if !cx.is_finite()
        || !cy.is_finite()
        || cx < geometry.x
        || cy < geometry.y
        || cx > geometry.x + geometry.width
        || cy > geometry.y + geometry.height
    {
        return Ok(());
    }
    let radius = 2.0;
    let control = radius * 0.552_284_749_8;
    page.push_str(&format!(
        "<Path Data=\"F1 M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z\" Fill=\"{}\"/>",
        number(cx + radius), number(cy),
        number(cx + radius), number(cy + control), number(cx + control), number(cy + radius), number(cx), number(cy + radius),
        number(cx - control), number(cy + radius), number(cx - radius), number(cy + control), number(cx - radius), number(cy),
        number(cx - radius), number(cy - control), number(cx - control), number(cy - radius), number(cx), number(cy - radius),
        number(cx + control), number(cy - radius), number(cx + radius), number(cy - control), number(cx + radius), number(cy),
        color
    ));
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn chart_number_text(value: f64) -> String {
    let mut text = format!("{value:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn append_chart_text(
    page: &mut String,
    glyphs: &mut usize,
    value: &str,
    x: f64,
    y: f64,
    size: f64,
) -> Result<()> {
    let text = value
        .chars()
        .filter(|character| !character.is_control())
        .take(96)
        .collect::<String>();
    if text.is_empty() {
        return Ok(());
    }
    *glyphs += 1;
    if *glyphs > 10_000 {
        return Err("A PowerPoint slide contains too many positioned text runs".into());
    }
    page.push_str(&format!(
        "<Glyphs OriginX=\"{}\" OriginY=\"{}\" FontRenderingEmSize=\"{}\" Fill=\"#FF000000\" UnicodeString=\"",
        number(x),
        number(y),
        number(size.clamp(6.0, 16.0))
    ));
    escape_into(page, &text);
    page.push_str("\" Indices=\"");
    escape_into(page, &indices(&text, size));
    page.push_str("\"/>");
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn merge_continuation(cell: Node<'_, '_>, name: &str) -> bool {
    cell.attribute(name)
        .is_some_and(|value| matches!(value, "1" | "true"))
}

fn bounded_table_span(cell: Node<'_, '_>, name: &str, remaining: usize) -> Result<usize> {
    let Some(value) = cell.attribute(name) else {
        return Ok(1);
    };
    let span = value
        .parse::<usize>()
        .ok()
        .filter(|span| *span > 0 && *span <= remaining)
        .ok_or_else(|| format!("A PowerPoint table has an invalid {name} value"))?;
    Ok(span)
}

fn graphic_frame_geometry(
    frame: Node<'_, '_>,
    page_width: f64,
    page_height: f64,
) -> Option<BoxGeometry> {
    let transform = frame
        .children()
        .find(|node| is_presentation_node(*node, "xfrm"))?;
    let off = transform
        .children()
        .find(|node| is_drawing_node(*node, "off"))?;
    let ext = transform
        .children()
        .find(|node| is_drawing_node(*node, "ext"))?;
    let (x, y, width, height) = (
        emu_attr(off, "x")?,
        emu_attr(off, "y")?,
        emu_attr(ext, "cx")?,
        emu_attr(ext, "cy")?,
    );
    if width <= 0.0
        || height <= 0.0
        || [x, y, width, height]
            .iter()
            .any(|value| value.abs() > MAX_SLIDE_EMU * 4.0)
    {
        return None;
    }
    Some(BoxGeometry {
        x: x / EMU_PER_PIXEL,
        y: y / EMU_PER_PIXEL,
        width: width / EMU_PER_PIXEL,
        height: height / EMU_PER_PIXEL,
        transform: None,
    })
    .filter(|geometry| {
        geometry.x + geometry.width <= page_width + MAX_SLIDE_EMU / EMU_PER_PIXEL
            && geometry.y + geometry.height <= page_height + MAX_SLIDE_EMU / EMU_PER_PIXEL
    })
}

fn render_table_cell(
    cell: Node<'_, '_>,
    geometry: BoxGeometry,
    links: &HashMap<String, String>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    table_style: &TableCellStyle,
    page: &mut String,
    paragraphs: &mut usize,
    glyphs: &mut usize,
) -> Result<()> {
    let cell_properties = cell.children().find(|node| is_drawing_node(*node, "tcPr"));
    let mut effective_style = table_style.clone();
    if let Some(properties) = cell_properties {
        effective_style.overlay(&direct_table_cell_style(properties, theme_colors));
    }
    render_table_cell_with_style(
        cell,
        geometry,
        links,
        theme_colors,
        theme_fonts,
        cell_properties,
        &effective_style,
        true,
        true,
        true,
        page,
        paragraphs,
        glyphs,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_table_cell_with_style(
    cell: Node<'_, '_>,
    geometry: BoxGeometry,
    links: &HashMap<String, String>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    cell_properties: Option<Node<'_, '_>>,
    effective_style: &TableCellStyle,
    render_edge_borders: bool,
    render_cell_fill: bool,
    render_text_content: bool,
    page: &mut String,
    paragraphs: &mut usize,
    glyphs: &mut usize,
) -> Result<()> {
    render_table_cell_style_with_options(
        effective_style,
        geometry,
        render_cell_fill,
        render_edge_borders,
        page,
    )?;
    if !render_text_content {
        return Ok(());
    }
    let Some(body) = cell
        .children()
        .find(|node| is_drawing_node(*node, "txBody"))
    else {
        return Ok(());
    };
    let left = cell_properties.map_or(4.8, |properties| inset(properties, "marL", 45_720.0));
    let right = cell_properties.map_or(4.8, |properties| inset(properties, "marR", 45_720.0));
    let top = cell_properties.map_or(2.4, |properties| inset(properties, "marT", 22_860.0));
    let bottom = cell_properties.map_or(2.4, |properties| inset(properties, "marB", 22_860.0));
    let available_width = (geometry.width - left - right).max(1.0);
    struct CellParagraph {
        runs: Vec<Run>,
        lines: Vec<Vec<(usize, String)>>,
        alignment: String,
        indent: f64,
        right_margin: f64,
        before: f64,
        after: f64,
        line_height: f64,
    }
    let mut paragraph_layouts = Vec::new();
    let mut total_text_height = 0.0;
    for paragraph in body.children().filter(|node| is_drawing_node(*node, "p")) {
        *paragraphs += 1;
        if *paragraphs > MAX_PARAGRAPHS {
            return Err("The PowerPoint presentation has too many text paragraphs".into());
        }
        let text = visible_text(paragraph);
        if text.is_empty() {
            continue;
        }
        let paragraph_properties = paragraph
            .children()
            .find(|node| is_drawing_node(*node, "pPr"));
        let default_properties = paragraph_properties.and_then(|properties| {
            properties
                .children()
                .find(|node| is_drawing_node(*node, "defRPr"))
        });
        let table_run_style = RunStyle {
            bold: effective_style.bold,
            italic: effective_style.italic,
            ..RunStyle::default()
        };
        let default_style = table_run_style.overlay(paragraph_default_style(paragraph));
        let default_size = font_size(default_properties)
            .unwrap_or(18.0)
            .clamp(1.0, 96.0)
            * 4.0
            / 3.0;
        let default_fill = default_properties
            .and_then(|properties| solid_fill_color(properties, theme_colors))
            .or_else(|| effective_style.text_fill.clone())
            .unwrap_or_else(|| "#FF000000".into());
        let mut runs = Vec::<Run>::new();
        for child in paragraph.children() {
            if is_drawing_node(child, "r") || is_drawing_node(child, "fld") {
                let text = visible_text(child);
                if text.is_empty() {
                    continue;
                }
                let properties = child.children().find(|node| is_drawing_node(*node, "rPr"));
                let size = font_size(properties)
                    .or_else(|| font_size(default_properties))
                    .unwrap_or(18.0)
                    .clamp(1.0, 96.0)
                    * 4.0
                    / 3.0;
                let style = default_style.overlay(run_style(child)).enabled();
                let link = child
                    .descendants()
                    .find(|node| is_drawing_node(*node, "hlinkClick"))
                    .and_then(|node| node.attribute((OFFICE_REL, "id")))
                    .or_else(|| {
                        child
                            .descendants()
                            .find(|node| is_drawing_node(*node, "hlinkClick"))
                            .and_then(|node| node.attribute((STRICT_OFFICE_REL, "id")))
                    })
                    .and_then(|id| links.get(id))
                    .map(|target| fixed_link_target(target));
                let fill = properties
                    .and_then(|properties| solid_fill_color(properties, theme_colors))
                    .or_else(|| {
                        default_properties
                            .and_then(|properties| solid_fill_color(properties, theme_colors))
                    })
                    .or_else(|| effective_style.text_fill.clone())
                    .unwrap_or_else(|| default_fill.clone());
                runs.push(Run {
                    text,
                    size,
                    baseline_shift: drawing_baseline_shift(properties)
                        .or_else(|| drawing_baseline_shift(default_properties))
                        .unwrap_or(0.0),
                    fill,
                    bold: style[0],
                    italic: style[1],
                    underline: style[2],
                    strike: style[3],
                    font_family: typeface_from_properties(properties, theme_fonts)
                        .or_else(|| typeface_from_properties(default_properties, theme_fonts))
                        .or_else(|| effective_style.font_family.clone())
                        .or_else(|| theme_fonts.default_latin().map(str::to_owned)),
                    link,
                });
            } else if is_drawing_node(child, "br") {
                let style = default_style.enabled();
                runs.push(Run {
                    text: "\n".into(),
                    size: default_size,
                    baseline_shift: 0.0,
                    fill: default_fill.clone(),
                    bold: style[0],
                    italic: style[1],
                    underline: style[2],
                    strike: style[3],
                    font_family: typeface_from_properties(default_properties, theme_fonts)
                        .or_else(|| effective_style.font_family.clone())
                        .or_else(|| theme_fonts.default_latin().map(str::to_owned)),
                    link: None,
                });
            }
        }
        if runs.is_empty() {
            continue;
        }
        let indexes = (0..runs.len()).collect::<Vec<_>>();
        let right_margin = paragraph_properties
            .and_then(|properties| emu_attr(properties, "marR"))
            .map(|value| value.clamp(0.0, MAX_SLIDE_EMU) / EMU_PER_PIXEL)
            .unwrap_or(0.0);
        let paragraph_font_size = runs.iter().map(|run| run.size).fold(default_size, f64::max);
        let paragraph_before =
            drawing_spacing(paragraph_properties, "spcBef", paragraph_font_size).unwrap_or(0.0);
        let paragraph_after =
            drawing_spacing(paragraph_properties, "spcAft", paragraph_font_size).unwrap_or(0.0);
        let line_height = drawing_spacing(paragraph_properties, "lnSpc", paragraph_font_size)
            .filter(|height| *height > 0.0)
            .unwrap_or(paragraph_font_size * 1.2);
        let alignment = drawing_alignment(paragraph_properties).unwrap_or_else(|| "l".to_owned());
        let indent = paragraph_properties
            .and_then(|properties| emu_attr(properties, "marL"))
            .unwrap_or(0.0)
            / EMU_PER_PIXEL
            + paragraph_properties
                .and_then(|properties| emu_attr(properties, "indent"))
                .unwrap_or(0.0)
                / EMU_PER_PIXEL;
        let lines = wrap_runs(
            &indexes,
            &runs,
            (available_width - indent - right_margin).max(1.0),
        );
        let paragraph_height =
            paragraph_before + lines.len() as f64 * line_height + paragraph_after;
        total_text_height += paragraph_height;
        paragraph_layouts.push(CellParagraph {
            runs,
            lines,
            alignment,
            indent,
            right_margin,
            before: paragraph_before,
            after: paragraph_after,
            line_height,
        });
    }
    let vertical_offset = match cell_properties
        .and_then(|properties| properties.attribute("anchor"))
        .or_else(|| {
            body.children()
                .find(|node| is_drawing_node(*node, "bodyPr"))
                .and_then(|properties| properties.attribute("anchor"))
        })
        .unwrap_or("t")
    {
        "ctr" => ((geometry.height - top - bottom - total_text_height) / 2.0).max(0.0),
        "b" => (geometry.height - bottom - total_text_height).max(0.0),
        _ => 0.0,
    };
    let mut line_y = geometry.y + top + vertical_offset;
    for layout in paragraph_layouts {
        line_y += layout.before;
        for (line_index, fragments) in layout.lines.iter().enumerate() {
            let width = fragments
                .iter()
                .map(|(index, text)| text_width(text, layout.runs[*index].size))
                .sum::<f64>();
            let available = (available_width - layout.indent - layout.right_margin).max(1.0);
            let align_offset = match layout.alignment.as_str() {
                "ctr" => ((available - width) / 2.0).max(0.0),
                "r" => (available - width).max(0.0),
                _ => 0.0,
            };
            let mut x = geometry.x + left + layout.indent + align_offset;
            let baseline = line_y + line_index as f64 * layout.line_height;
            for (index, text) in fragments {
                let run = &layout.runs[*index];
                let run_width = text_width(text, run.size);
                if text.is_empty() {
                    x += run_width;
                    continue;
                }
                *glyphs += 1;
                if *glyphs > 10_000 {
                    return Err("A PowerPoint slide contains too many positioned text runs".into());
                }
                let run_baseline = baseline + run.size * 0.8 - run.size * run.baseline_shift;
                page.push_str(&format!(
                    "<Glyphs OriginX=\"{}\" OriginY=\"{}\" FontRenderingEmSize=\"{}\" Fill=\"{}\" UnicodeString=\"",
                    number(x), number(run_baseline), number(run.size), run.fill
                ));
                escape_into(page, text);
                page.push_str("\" Indices=\"");
                escape_into(page, &indices(text, run.size));
                page.push('"');
                if let Some(family) = &run.font_family {
                    page.push_str(" ReaderFontFamily=\"");
                    escape_into(page, family);
                    page.push('"');
                }
                if run.bold && run.italic {
                    page.push_str(" StyleSimulations=\"BoldItalicSimulation\"");
                } else if run.bold {
                    page.push_str(" StyleSimulations=\"BoldSimulation\"");
                } else if run.italic {
                    page.push_str(" StyleSimulations=\"ItalicSimulation\"");
                }
                if let Some(link) = &run.link {
                    page.push_str(" NavigateUri=\"");
                    escape_into(page, link);
                    page.push('"');
                }
                page.push_str("/>");
                for decoration_y in [
                    run.underline.then_some(run_baseline + run.size * 0.08),
                    run.strike.then_some(run_baseline - run.size * 0.3),
                ]
                .into_iter()
                .flatten()
                {
                    page.push_str(&format!(
                        "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"{}\"/>",
                        number(x),
                        number(decoration_y),
                        number(x + run_width),
                        number(decoration_y),
                        run.fill,
                        number((run.size / 16.0).max(0.7))
                    ));
                }
                if page.len() > MAX_FIXED_PAGE_BYTES {
                    return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
                }
                x += run_width;
            }
        }
        line_y += layout.lines.len() as f64 * layout.line_height + layout.after;
        if line_y > geometry.y + geometry.height - bottom {
            break;
        }
    }
    Ok(())
}

fn direct_table_cell_style(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> TableCellStyle {
    let (fill, gradient, pattern) = table_cell_fill(properties, theme_colors);
    let mut style = TableCellStyle {
        fill,
        gradient,
        pattern,
        ..TableCellStyle::default()
    };
    for (index, side) in ["lnL", "lnR", "lnT", "lnB"].into_iter().enumerate() {
        if let Some(border_node) = properties
            .children()
            .find(|node| is_drawing_node(*node, side))
        {
            style.borders[index] = table_border_line(border_node, theme_colors);
            style.clear_borders[index] =
                style.borders[index].is_none() && table_border_has_no_fill(border_node);
        }
    }
    for (index, side) in ["lnTlToBr", "lnBlToTr"].into_iter().enumerate() {
        if let Some(border_node) = properties
            .children()
            .find(|node| is_drawing_node(*node, side))
        {
            style.diagonal_borders[index] = table_border_line(border_node, theme_colors);
            style.clear_diagonal_borders[index] =
                style.diagonal_borders[index].is_none() && table_border_has_no_fill(border_node);
        }
    }
    style
}

fn table_cell_fill(
    properties: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> (
    Option<String>,
    Option<TableCellGradient>,
    Option<TableCellPattern>,
) {
    let fill_properties = properties
        .children()
        .find(|node| is_drawing_node(*node, "fill"))
        .unwrap_or(properties);
    let solid = fill_properties
        .children()
        .find(|node| is_drawing_node(*node, "solidFill"));
    if let Some(solid) = solid {
        return (drawing_color(solid, theme_colors), None, None);
    }
    let gradient = fill_properties
        .children()
        .find(|node| is_drawing_node(*node, "gradFill"));
    let Some(gradient) = gradient else {
        let pattern = fill_properties
            .children()
            .find(|node| is_drawing_node(*node, "pattFill"));
        let Some(pattern) = pattern else {
            return (None, None, None);
        };
        return match parse_table_pattern(pattern, theme_colors) {
            Some(pattern) => (None, None, Some(pattern)),
            None => (drawing_color(pattern, theme_colors), None, None),
        };
    };
    match parse_table_gradient(gradient, theme_colors) {
        Some(gradient) => (None, Some(gradient), None),
        None => (drawing_color(gradient, theme_colors), None, None),
    }
}

fn drawing_fill_is_declared(properties: Node<'_, '_>) -> bool {
    let fill_properties = properties
        .children()
        .find(|node| is_drawing_node(*node, "fill"))
        .unwrap_or(properties);
    fill_properties.children().any(|node| {
        [
            "noFill",
            "solidFill",
            "gradFill",
            "pattFill",
            "blipFill",
            "grpFill",
        ]
        .iter()
        .any(|name| is_drawing_node(node, name))
    })
}

fn shape_fill_from_reference(
    reference: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fill_styles: &ThemeFillStyles,
) -> Option<TableBackground> {
    let index = reference.attribute("idx")?.parse::<usize>().ok()?;
    match index {
        0 | 1000 => Some(TableBackground::default()),
        1..=999 => theme_fill_styles
            .fills
            .get(index - 1)?
            .as_deref()
            .and_then(|style| theme_fill_reference_background(style, reference, theme_colors)),
        1001.. => theme_fill_styles
            .background_fills
            .get(index - 1001)?
            .as_deref()
            .and_then(|style| theme_fill_reference_background(style, reference, theme_colors)),
    }
}

fn shape_line_from_reference(
    reference: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_line_styles: &[Option<TableBorder>],
) -> Option<TableBorder> {
    let index = reference.attribute("idx")?.parse::<usize>().ok()?;
    let mut border = theme_line_styles
        .get(index.checked_sub(1)?)?
        .as_ref()?
        .clone();
    if let Some(color) = drawing_color(reference, theme_colors) {
        border.color = color;
    }
    Some(border)
}

fn parse_table_pattern(
    pattern: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<TableCellPattern> {
    let preset = table_pattern_preset(pattern.attribute("prst")?)?;
    let foreground = pattern
        .children()
        .find(|node| is_drawing_node(*node, "fgClr"))
        .and_then(|node| drawing_color(node, theme_colors))?;
    let background = pattern
        .children()
        .find(|node| is_drawing_node(*node, "bgClr"))
        .and_then(|node| drawing_color(node, theme_colors));
    Some(TableCellPattern {
        preset,
        foreground,
        background,
    })
}

fn table_pattern_preset(preset: &str) -> Option<String> {
    match preset {
        "pct5" | "pct10" | "pct20" | "pct25" | "pct30" | "pct40" | "pct50" | "pct60" | "pct70"
        | "pct75" | "pct80" | "pct90" | "horz" | "vert" | "ltHorz" | "ltVert" | "dkHorz"
        | "dkVert" | "narHorz" | "narVert" | "dashHorz" | "dashVert" | "cross" | "dnDiag"
        | "upDiag" | "ltDnDiag" | "ltUpDiag" | "dkDnDiag" | "dkUpDiag" | "wdDnDiag"
        | "wdUpDiag" | "dashDnDiag" | "dashUpDiag" | "diagCross" | "smCheck" | "lgCheck"
        | "smGrid" | "lgGrid" | "dotGrid" | "smConfetti" | "lgConfetti" | "horzBrick"
        | "diagBrick" | "solidDmnd" | "openDmnd" | "dotDmnd" | "plaid" | "sphere" | "weave"
        | "divot" | "shingle" | "wave" | "trellis" | "zigZag" => Some(preset.to_owned()),
        _ => None,
    }
}

fn table_pattern_tile(preset: &str) -> Option<(f64, String, String, f64)> {
    let mut size = 8.0;
    let mut filled = String::from("F1");
    let mut stroked = String::new();
    let mut thickness = 0.75;

    if let Some(percent) = preset
        .strip_prefix("pct")
        .and_then(|value| value.parse::<u8>().ok())
    {
        const BAYER: [[u8; 8]; 8] = [
            [0, 48, 12, 60, 3, 51, 15, 63],
            [32, 16, 44, 28, 35, 19, 47, 31],
            [8, 56, 4, 52, 11, 59, 7, 55],
            [40, 24, 36, 20, 43, 27, 39, 23],
            [2, 50, 14, 62, 1, 49, 13, 61],
            [34, 18, 46, 30, 33, 17, 45, 29],
            [10, 58, 6, 54, 9, 57, 5, 53],
            [42, 26, 38, 22, 41, 25, 37, 21],
        ];
        let count = (u16::from(percent) * 64 + 50) / 100;
        for (y, row) in BAYER.iter().enumerate() {
            for (x, rank) in row.iter().enumerate() {
                if u16::from(*rank) < count {
                    append_pattern_rect(&mut filled, x as f64, y as f64, 1.0, 1.0);
                }
            }
        }
        return Some((size, filled, stroked, thickness));
    }

    match preset {
        "horz" => append_horizontal_pattern(&mut stroked, size, 4.0, false),
        "vert" => append_vertical_pattern(&mut stroked, size, 4.0, false),
        "ltHorz" => append_horizontal_pattern(&mut stroked, size, 8.0, false),
        "ltVert" => append_vertical_pattern(&mut stroked, size, 8.0, false),
        "dkHorz" => {
            append_horizontal_pattern(&mut stroked, size, 2.0, false);
            thickness = 1.0;
        }
        "dkVert" => {
            append_vertical_pattern(&mut stroked, size, 2.0, false);
            thickness = 1.0;
        }
        "narHorz" => {
            append_horizontal_pattern(&mut stroked, size, 2.0, false);
            thickness = 0.45;
        }
        "narVert" => {
            append_vertical_pattern(&mut stroked, size, 2.0, false);
            thickness = 0.45;
        }
        "dashHorz" => append_horizontal_pattern(&mut stroked, size, 4.0, true),
        "dashVert" => append_vertical_pattern(&mut stroked, size, 4.0, true),
        "cross" => {
            append_horizontal_pattern(&mut stroked, size, 4.0, false);
            append_vertical_pattern(&mut stroked, size, 4.0, false);
        }
        "dnDiag" | "ltDnDiag" | "dkDnDiag" | "wdDnDiag" | "dashDnDiag" => {
            append_diagonal_pattern(&mut stroked, size, 4.0, false);
            thickness = pattern_line_thickness(preset);
        }
        "upDiag" | "ltUpDiag" | "dkUpDiag" | "wdUpDiag" | "dashUpDiag" => {
            append_diagonal_pattern(&mut stroked, size, 4.0, true);
            thickness = pattern_line_thickness(preset);
        }
        "diagCross" => {
            append_diagonal_pattern(&mut stroked, size, 4.0, false);
            append_diagonal_pattern(&mut stroked, size, 4.0, true);
        }
        "smCheck" | "lgCheck" => {
            let cell = if preset == "smCheck" { 2.0 } else { 8.0 };
            size = cell * 2.0;
            for y in 0..2 {
                for x in 0..2 {
                    if (x + y) % 2 == 0 {
                        append_pattern_rect(
                            &mut filled,
                            f64::from(x) * cell,
                            f64::from(y) * cell,
                            cell,
                            cell,
                        );
                    }
                }
            }
        }
        "smGrid" | "lgGrid" => {
            let spacing = if preset == "smGrid" { 4.0 } else { 8.0 };
            size = spacing * 2.0;
            append_horizontal_pattern(&mut stroked, size, spacing, false);
            append_vertical_pattern(&mut stroked, size, spacing, false);
        }
        "dotGrid" => {
            append_dot_grid(&mut filled, size, 2.0, 0.55);
        }
        "smConfetti" | "lgConfetti" => {
            size = if preset == "smConfetti" { 8.0 } else { 16.0 };
            for (x, y, side) in confetti_marks(size) {
                append_pattern_rect(&mut filled, x, y, side, side);
            }
        }
        "horzBrick" | "diagBrick" => {
            size = 16.0;
            append_horizontal_pattern(&mut stroked, size, 4.0, false);
            for row in 0..4 {
                let offset = if row % 2 == 0 { 0.0 } else { 8.0 };
                append_pattern_line(
                    &mut stroked,
                    offset,
                    row as f64 * 4.0,
                    offset,
                    (row + 1) as f64 * 4.0,
                );
                append_pattern_line(
                    &mut stroked,
                    offset + 8.0,
                    row as f64 * 4.0,
                    offset + 8.0,
                    (row + 1) as f64 * 4.0,
                );
            }
            if preset == "diagBrick" {
                append_diagonal_pattern(&mut stroked, size, 8.0, false);
            }
        }
        "solidDmnd" | "openDmnd" | "dotDmnd" => {
            append_pattern_diamond(&mut stroked, 0.0, 0.0, size);
            if preset == "solidDmnd" {
                append_pattern_diamond(&mut filled, 0.0, 0.0, size);
            } else if preset == "dotDmnd" {
                append_dot_grid(&mut filled, size, 2.0, 0.45);
            }
        }
        "plaid" => {
            size = 16.0;
            for offset in [1.0, 3.0, 11.0, 13.0] {
                append_pattern_line(&mut stroked, 0.0, offset, size, offset);
                append_pattern_line(&mut stroked, offset, 0.0, offset, size);
            }
            thickness = 1.1;
        }
        "sphere" => {
            append_pattern_circle(&mut stroked, 0.0, 0.0, 2.5);
            append_pattern_circle(&mut stroked, 4.0, 4.0, 2.5);
        }
        "weave" => {
            append_horizontal_pattern(&mut stroked, size, 4.0, false);
            for y in [2.0, 6.0] {
                append_pattern_line(&mut stroked, 0.0, y, 2.0, y);
                append_pattern_line(&mut stroked, 6.0, y, 8.0, y);
            }
            append_vertical_pattern(&mut stroked, size, 4.0, false);
        }
        "divot" => {
            append_pattern_circle(&mut stroked, 4.0, 4.0, 3.3);
            append_pattern_circle(&mut stroked, 4.0, 4.0, 1.3);
        }
        "shingle" => {
            size = 16.0;
            for y in [0.0, 8.0] {
                append_pattern_line(&mut stroked, 0.0, y, size, y);
                append_pattern_curve(&mut stroked, 0.0, y + 8.0, 4.0, y, 12.0, y, 16.0, y + 8.0);
            }
        }
        "wave" => {
            size = 16.0;
            for y in [0.0, 4.0, 8.0, 12.0] {
                append_pattern_curve(&mut stroked, 0.0, y, 4.0, y - 4.0, 12.0, y + 4.0, 16.0, y);
            }
        }
        "trellis" => {
            append_diagonal_pattern(&mut stroked, size, 8.0, false);
            append_diagonal_pattern(&mut stroked, size, 8.0, true);
        }
        "zigZag" => {
            for y in [0.0, 4.0] {
                append_zigzag_pattern(&mut stroked, size, y, 4.0);
            }
        }
        _ => return None,
    }
    Some((size, filled, stroked, thickness))
}

fn pattern_line_thickness(preset: &str) -> f64 {
    match preset {
        "ltDnDiag" | "ltUpDiag" => 0.45,
        "dkDnDiag" | "dkUpDiag" | "wdDnDiag" | "wdUpDiag" => 1.1,
        _ => 0.75,
    }
}

fn append_pattern_line(path: &mut String, x1: f64, y1: f64, x2: f64, y2: f64) {
    if !path.is_empty() {
        path.push(' ');
    }
    path.push_str(&format!(
        "M {},{} L {},{}",
        number(x1),
        number(y1),
        number(x2),
        number(y2)
    ));
}

fn append_pattern_rect(path: &mut String, x: f64, y: f64, width: f64, height: f64) {
    if !path.is_empty() {
        path.push(' ');
    }
    path.push_str(&format!(
        "M {},{} L {},{} {},{} {},{} Z",
        number(x),
        number(y),
        number(x + width),
        number(y),
        number(x + width),
        number(y + height),
        number(x),
        number(y + height)
    ));
}

fn append_pattern_diamond(path: &mut String, x: f64, y: f64, diameter: f64) {
    if !path.is_empty() {
        path.push(' ');
    }
    let half = diameter / 2.0;
    path.push_str(&format!(
        "M {},{} L {},{} {},{} {},{} Z",
        number(x + half),
        number(y),
        number(x + diameter),
        number(y + half),
        number(x + half),
        number(y + diameter),
        number(x),
        number(y + half)
    ));
}

fn append_horizontal_pattern(path: &mut String, size: f64, spacing: f64, dashed: bool) {
    let mut y = 0.0;
    while y < size {
        if dashed {
            let mut x = 0.0;
            while x < size {
                append_pattern_line(path, x, y, (x + 2.0).min(size), y);
                x += 4.0;
            }
        } else {
            append_pattern_line(path, 0.0, y, size, y);
        }
        y += spacing;
    }
}

fn append_vertical_pattern(path: &mut String, size: f64, spacing: f64, dashed: bool) {
    let mut x = 0.0;
    while x < size {
        if dashed {
            let mut y = 0.0;
            while y < size {
                append_pattern_line(path, x, y, x, (y + 2.0).min(size));
                y += 4.0;
            }
        } else {
            append_pattern_line(path, x, 0.0, x, size);
        }
        x += spacing;
    }
}

fn append_diagonal_pattern(path: &mut String, size: f64, spacing: f64, upward: bool) {
    let mut offset = -size;
    while offset <= size {
        if upward {
            append_pattern_line(path, offset, size, offset + size, 0.0);
        } else {
            append_pattern_line(path, offset, 0.0, offset + size, size);
        }
        offset += spacing;
    }
}

fn append_dot_grid(path: &mut String, size: f64, spacing: f64, dot: f64) {
    let mut y = 0.0;
    while y < size {
        let mut x = 0.0;
        while x < size {
            append_pattern_rect(path, x, y, dot, dot);
            x += spacing;
        }
        y += spacing;
    }
}

fn confetti_marks(size: f64) -> Vec<(f64, f64, f64)> {
    let mut marks = Vec::new();
    let step = size / 4.0;
    for (index, (x, y)) in [(0.5, 0.5), (2.5, 1.5), (1.5, 2.5), (3.5, 3.5)]
        .into_iter()
        .enumerate()
    {
        let side = if index % 2 == 0 {
            step / 2.0
        } else {
            step / 3.0
        };
        marks.push((x * step, y * step, side));
    }
    marks
}

fn append_pattern_circle(path: &mut String, cx: f64, cy: f64, radius: f64) {
    let k = 0.552_284_749_8;
    if !path.is_empty() {
        path.push(' ');
    }
    path.push_str(&format!(
        "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z",
        number(cx),
        number(cy - radius),
        number(cx + radius * k),
        number(cy - radius),
        number(cx + radius),
        number(cy - radius * k),
        number(cx + radius),
        number(cy),
        number(cx + radius),
        number(cy + radius * k),
        number(cx + radius * k),
        number(cy + radius),
        number(cx),
        number(cy + radius),
        number(cx - radius * k),
        number(cy + radius),
        number(cx - radius),
        number(cy + radius * k),
        number(cx - radius),
        number(cy),
        number(cx - radius),
        number(cy - radius * k),
        number(cx - radius * k),
        number(cy - radius),
        number(cx),
        number(cy - radius)
    ));
}

fn append_pattern_curve(
    path: &mut String,
    x1: f64,
    y1: f64,
    cx1: f64,
    cy1: f64,
    cx2: f64,
    cy2: f64,
    x2: f64,
    y2: f64,
) {
    if !path.is_empty() {
        path.push(' ');
    }
    path.push_str(&format!(
        "M {},{} C {},{} {},{} {},{}",
        number(x1),
        number(y1),
        number(cx1),
        number(cy1),
        number(cx2),
        number(cy2),
        number(x2),
        number(y2)
    ));
}

fn append_zigzag_pattern(path: &mut String, size: f64, y: f64, step: f64) {
    let mut x = 0.0;
    let mut down = true;
    while x < size {
        let next_x = (x + step / 2.0).min(size);
        append_pattern_line(
            path,
            x,
            y,
            next_x,
            if down { y + step / 2.0 } else { y - step / 2.0 },
        );
        x = next_x;
        down = !down;
    }
}

fn parse_table_gradient(
    gradient: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<TableCellGradient> {
    if gradient
        .attribute("flip")
        .is_some_and(|value| value != "none")
        || gradient
            .children()
            .any(|node| is_drawing_node(node, "tileRect") && node.attributes().next().is_some())
    {
        return None;
    }
    if let Some(path) = gradient
        .children()
        .find(|node| is_drawing_node(*node, "path"))
    {
        if gradient.children().any(|node| is_drawing_node(node, "lin")) {
            return None;
        }
        let focus = match path
            .children()
            .find(|node| is_drawing_node(*node, "fillToRect"))
        {
            Some(node) => Some(parse_table_gradient_focus_rect(node)?),
            None => None,
        };
        let kind = match path.attribute("path").unwrap_or("rect") {
            "circle" => TableGradientKind::RadialCircle { focus },
            // A table cell's shape path is its rectangular cell geometry. Signed
            // focus offsets are supported by clipping the center rectangle to
            // the cell before generating the bounded gradient bands.
            "rect" | "shape" => TableGradientKind::RadialRect { focus },
            _ => return None,
        };
        let stops = table_gradient_stops(gradient, theme_colors)?;
        return Some(TableCellGradient { kind, stops });
    }
    let linear = gradient
        .children()
        .find(|node| is_drawing_node(*node, "lin"))?;
    let angle = match linear.attribute("ang") {
        Some(value) => value.parse::<u32>().ok()?,
        None => 0,
    };
    if angle > 21_600_000 {
        return None;
    }
    let scaled = match linear.attribute("scaled") {
        None | Some("0" | "false" | "off") => false,
        Some("1" | "true" | "on") => true,
        Some(_) => return None,
    };
    let stops = table_gradient_stops(gradient, theme_colors)?;
    Some(TableCellGradient {
        kind: TableGradientKind::Linear {
            angle_degrees: f64::from(angle) / 60_000.0,
            scaled,
        },
        stops,
    })
}

fn table_gradient_stops(
    gradient: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<Vec<(f64, String)>> {
    let stops_node = gradient
        .children()
        .find(|node| is_drawing_node(*node, "gsLst"))?;
    let mut stops = Vec::with_capacity(MAX_TABLE_GRADIENT_STOPS);
    let mut previous = 0_u32;
    for stop in stops_node
        .children()
        .filter(|node| is_drawing_node(*node, "gs"))
    {
        if stops.len() == MAX_TABLE_GRADIENT_STOPS {
            return None;
        }
        let position = stop
            .attribute("pos")
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|value| *value <= 100_000)?;
        if !stops.is_empty() && position < previous {
            return None;
        }
        let color = drawing_color(stop, theme_colors)?;
        stops.push((f64::from(position) / 100_000.0, color));
        previous = position;
    }
    if stops.len() < 2 {
        return None;
    }
    Some(stops)
}

fn parse_table_gradient_focus_rect(node: Node<'_, '_>) -> Option<TableGradientFocusRect> {
    if node
        .attributes()
        .any(|attribute| !matches!(attribute.name(), "l" | "t" | "r" | "b"))
    {
        return None;
    }
    let inset = |name| match node.attribute(name) {
        Some(value) => value.parse::<i32>().ok(),
        None => Some(0),
    };
    let left = inset("l")?;
    let top = inset("t")?;
    let right = inset("r")?;
    let bottom = inset("b")?;
    if i64::from(left) + i64::from(right) > 100_000 || i64::from(top) + i64::from(bottom) > 100_000
    {
        return None;
    }
    Some(TableGradientFocusRect {
        left: f64::from(left) / 100_000.0,
        top: f64::from(top) / 100_000.0,
        right: f64::from(right) / 100_000.0,
        bottom: f64::from(bottom) / 100_000.0,
    })
}

fn render_table_cell_fill(
    page: &mut String,
    gradient: &TableCellGradient,
    geometry: BoxGeometry,
) -> Result<()> {
    let path = rect_path(geometry);
    render_table_gradient_on_path(page, gradient, geometry, &path)
}

fn render_table_gradient_on_path(
    page: &mut String,
    gradient: &TableCellGradient,
    geometry: BoxGeometry,
    path: &str,
) -> Result<()> {
    if geometry.width <= 0.0
        || geometry.height <= 0.0
        || !geometry.x.is_finite()
        || !geometry.y.is_finite()
        || !geometry.width.is_finite()
        || !geometry.height.is_finite()
        || gradient.stops.len() > MAX_TABLE_GRADIENT_STOPS
    {
        return Ok(());
    }
    if let TableGradientKind::RadialRect { focus } = &gradient.kind {
        render_table_rect_path_gradient(page, gradient, geometry, *focus, path)?;
        return Ok(());
    }
    page.push_str("<Path Data=\"");
    escape_into(page, path);
    page.push_str("\"><Path.Fill>");
    let mut focus_fill = None;
    match &gradient.kind {
        TableGradientKind::Linear {
            angle_degrees,
            scaled,
        } => {
            let angle_degrees = *angle_degrees;
            if !angle_degrees.is_finite() {
                return Ok(());
            }
            let angle = angle_degrees.to_radians();
            let mut direction = (angle.cos(), angle.sin());
            if *scaled {
                direction.0 *= geometry.width;
                direction.1 *= geometry.height;
            }
            let direction_length = direction.0.hypot(direction.1);
            if !direction_length.is_finite() || direction_length <= f64::EPSILON {
                return Ok(());
            }
            let direction = (
                direction.0 / direction_length,
                direction.1 / direction_length,
            );
            let extent =
                (direction.0.abs() * geometry.width + direction.1.abs() * geometry.height) / 2.0;
            let center = (
                geometry.x + geometry.width / 2.0,
                geometry.y + geometry.height / 2.0,
            );
            let start = (
                center.0 - direction.0 * extent,
                center.1 - direction.1 * extent,
            );
            let end = (
                center.0 + direction.0 * extent,
                center.1 + direction.1 * extent,
            );
            page.push_str("<LinearGradientBrush MappingMode=\"Absolute\" StartPoint=\"");
            page.push_str(&number(start.0));
            page.push(',');
            page.push_str(&number(start.1));
            page.push_str("\" EndPoint=\"");
            page.push_str(&number(end.0));
            page.push(',');
            page.push_str(&number(end.1));
            page.push_str("\" SpreadMethod=\"Pad\"><LinearGradientBrush.GradientStops>");
            append_table_gradient_stops(page, &gradient.stops);
            page.push_str("</LinearGradientBrush.GradientStops></LinearGradientBrush>");
        }
        TableGradientKind::RadialCircle { focus } => {
            let center = (
                geometry.x + geometry.width / 2.0,
                geometry.y + geometry.height / 2.0,
            );
            page.push_str("<RadialGradientBrush MappingMode=\"Absolute\" Center=\"");
            page.push_str(&number(center.0));
            page.push(',');
            page.push_str(&number(center.1));
            page.push_str("\" GradientOrigin=\"");
            page.push_str(&number(center.0));
            page.push(',');
            page.push_str(&number(center.1));
            page.push_str("\" RadiusX=\"");
            page.push_str(&number(geometry.width / 2.0));
            page.push_str("\" RadiusY=\"");
            page.push_str(&number(geometry.height / 2.0));
            page.push_str("\" SpreadMethod=\"Pad\"><RadialGradientBrush.GradientStops>");
            append_table_gradient_stops(page, &gradient.stops);
            page.push_str("</RadialGradientBrush.GradientStops></RadialGradientBrush>");
            if let Some(focus) = focus {
                let focus_geometry = BoxGeometry {
                    x: geometry.x + geometry.width * focus.left,
                    y: geometry.y + geometry.height * focus.top,
                    width: geometry.width * (1.0 - focus.left - focus.right),
                    height: geometry.height * (1.0 - focus.top - focus.bottom),
                    transform: geometry.transform,
                };
                let focus_geometry = clip_rect_to_geometry(focus_geometry, geometry);
                if focus_geometry.width > 0.0 && focus_geometry.height > 0.0 {
                    focus_fill = Some((focus_geometry, gradient.stops[0].1.clone()));
                }
            }
        }
        TableGradientKind::RadialRect { .. } => unreachable!("handled before brush rendering"),
    }
    page.push_str("</Path.Fill></Path>");
    if let Some((focus_geometry, color)) = focus_fill {
        page.push_str("<Canvas Clip=\"");
        escape_into(page, path);
        page.push_str("\"><Path Data=\"");
        escape_into(page, &rect_path(focus_geometry));
        page.push_str("\" Fill=\"");
        escape_into(page, &color);
        page.push_str("\"/></Canvas>");
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn render_table_rect_path_gradient(
    page: &mut String,
    gradient: &TableCellGradient,
    geometry: BoxGeometry,
    focus: Option<TableGradientFocusRect>,
    path: &str,
) -> Result<()> {
    // DrawingML path fills interpolate between a focus rectangle and the
    // containing shape. A bounded set of non-overlapping rectangular bands
    // keeps this independent of renderer-specific gradient extensions.
    let focus = focus.unwrap_or(TableGradientFocusRect {
        left: 0.5,
        top: 0.5,
        right: 0.5,
        bottom: 0.5,
    });
    let focus_geometry = BoxGeometry {
        x: geometry.x + geometry.width * focus.left,
        y: geometry.y + geometry.height * focus.top,
        width: geometry.width * (1.0 - focus.left - focus.right),
        height: geometry.height * (1.0 - focus.top - focus.bottom),
        transform: geometry.transform,
    };
    if !focus_geometry.x.is_finite()
        || !focus_geometry.y.is_finite()
        || !focus_geometry.width.is_finite()
        || !focus_geometry.height.is_finite()
        || focus_geometry.width < 0.0
        || focus_geometry.height < 0.0
    {
        return Ok(());
    }
    let inner = clip_rect_to_geometry(focus_geometry, geometry);
    page.push_str("<Canvas Clip=\"");
    escape_into(page, path);
    page.push_str("\">");
    if inner.width <= 0.0 || inner.height <= 0.0 {
        // Degenerate focus rectangles are supported as point or line centers;
        // a solid center path is omitted and the surrounding bands reach it.
    } else {
        append_table_solid_path(page, inner, &gradient.stops[0].1);
    }

    if inner.x == geometry.x
        && inner.y == geometry.y
        && inner.width == geometry.width
        && inner.height == geometry.height
    {
        page.push_str("</Canvas>");
        if page.len() > MAX_FIXED_PAGE_BYTES {
            return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
        }
        return Ok(());
    }

    for index in 0..TABLE_PATH_GRADIENT_SEGMENTS {
        let t0 = index as f64 / TABLE_PATH_GRADIENT_SEGMENTS as f64;
        let t1 = (index + 1) as f64 / TABLE_PATH_GRADIENT_SEGMENTS as f64;
        let inner_band = interpolate_rect(inner, geometry, t0);
        let outer_band = interpolate_rect(inner, geometry, t1);
        let color = table_gradient_color_at(&gradient.stops, (t0 + t1) / 2.0);
        append_table_rect_difference(page, inner_band, outer_band, &color);
        if page.len() > MAX_FIXED_PAGE_BYTES {
            return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
        }
    }
    page.push_str("</Canvas>");
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn clip_rect_to_geometry(rect: BoxGeometry, geometry: BoxGeometry) -> BoxGeometry {
    let geometry_right = geometry.x + geometry.width;
    let geometry_bottom = geometry.y + geometry.height;
    let rect_right = rect.x + rect.width;
    let rect_bottom = rect.y + rect.height;
    let left = rect.x.max(geometry.x).min(geometry_right);
    let top = rect.y.max(geometry.y).min(geometry_bottom);
    let right = rect_right.max(geometry.x).min(geometry_right).max(left);
    let bottom = rect_bottom.max(geometry.y).min(geometry_bottom).max(top);
    BoxGeometry {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
        transform: geometry.transform,
    }
}

/// Paint the non-overlapping area between two nested rectangles as four strips.
/// This avoids relying on winding-rule subtraction for XPS compound paths.
fn append_table_rect_difference(
    page: &mut String,
    inner: BoxGeometry,
    outer: BoxGeometry,
    color: &str,
) {
    let inner_right = inner.x + inner.width;
    let inner_bottom = inner.y + inner.height;
    let outer_right = outer.x + outer.width;
    let outer_bottom = outer.y + outer.height;
    let strips = [
        BoxGeometry {
            x: outer.x,
            y: outer.y,
            width: outer.width,
            height: inner.y - outer.y,
            transform: outer.transform,
        },
        BoxGeometry {
            x: outer.x,
            y: inner_bottom,
            width: outer.width,
            height: outer_bottom - inner_bottom,
            transform: outer.transform,
        },
        BoxGeometry {
            x: outer.x,
            y: inner.y,
            width: inner.x - outer.x,
            height: inner.height,
            transform: outer.transform,
        },
        BoxGeometry {
            x: inner_right,
            y: inner.y,
            width: outer_right - inner_right,
            height: inner.height,
            transform: outer.transform,
        },
    ];
    for strip in strips {
        if strip.width > 0.0 && strip.height > 0.0 {
            append_table_solid_path(page, strip, color);
        }
    }
}

fn interpolate_rect(inner: BoxGeometry, outer: BoxGeometry, amount: f64) -> BoxGeometry {
    BoxGeometry {
        x: inner.x + (outer.x - inner.x) * amount,
        y: inner.y + (outer.y - inner.y) * amount,
        width: inner.width + (outer.width - inner.width) * amount,
        height: inner.height + (outer.height - inner.height) * amount,
        transform: inner.transform,
    }
}

fn append_table_solid_path(page: &mut String, geometry: BoxGeometry, color: &str) {
    page.push_str("<Path Data=\"");
    escape_into(page, &rect_path(geometry));
    page.push_str("\" Fill=\"");
    escape_into(page, color);
    page.push_str("\"/>");
}

fn table_gradient_color_at(stops: &[(f64, String)], offset: f64) -> String {
    let Some((first_offset, first_color)) = stops.first() else {
        return "#FF000000".to_owned();
    };
    if offset <= *first_offset {
        return first_color.clone();
    }
    for pair in stops.windows(2) {
        let (start, start_color) = (&pair[0].0, &pair[0].1);
        let (end, end_color) = (&pair[1].0, &pair[1].1);
        if offset <= *end {
            let (Some(start_rgba), Some(end_rgba)) =
                (parse_argb_color(start_color), parse_argb_color(end_color))
            else {
                return start_color.clone();
            };
            let fraction = if end > start {
                ((offset - start) / (end - start)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let channels = std::array::from_fn::<_, 4, _>(|channel| {
                start_rgba[channel] + (end_rgba[channel] - start_rgba[channel]) * fraction
            });
            return format!(
                "#{:02X}{:02X}{:02X}{:02X}",
                channels[0].round() as u8,
                channels[1].round() as u8,
                channels[2].round() as u8,
                channels[3].round() as u8
            );
        }
    }
    stops
        .last()
        .map_or_else(|| first_color.clone(), |stop| stop.1.clone())
}

fn append_table_gradient_stops(page: &mut String, stops: &[(f64, String)]) {
    for (offset, color) in stops {
        page.push_str("<GradientStop Color=\"");
        escape_into(page, color);
        page.push_str("\" Offset=\"");
        page.push_str(&number(*offset));
        page.push_str("\"/>");
    }
}

fn render_table_cell_pattern(
    page: &mut String,
    pattern: &TableCellPattern,
    geometry: BoxGeometry,
) -> Result<()> {
    let path = rect_path(geometry);
    render_table_cell_pattern_on_path(page, pattern, geometry, &path)
}

fn render_table_cell_pattern_on_path(
    page: &mut String,
    pattern: &TableCellPattern,
    geometry: BoxGeometry,
    path: &str,
) -> Result<()> {
    if geometry.width <= 0.0
        || geometry.height <= 0.0
        || !geometry.x.is_finite()
        || !geometry.y.is_finite()
        || !geometry.width.is_finite()
        || !geometry.height.is_finite()
    {
        return Ok(());
    }
    let Some((size, filled, stroked, thickness)) = table_pattern_tile(&pattern.preset) else {
        return Ok(());
    };
    page.push_str("<Path Data=\"");
    escape_into(page, path);
    page.push_str("\"><Path.Fill><VisualBrush Viewbox=\"0,0,");
    page.push_str(&number(size));
    page.push(',');
    page.push_str(&number(size));
    page.push_str("\" ViewboxUnits=\"Absolute\" Viewport=\"0,0,");
    page.push_str(&number(size));
    page.push(',');
    page.push_str(&number(size));
    page.push_str("\" ViewportUnits=\"Absolute\" Stretch=\"Fill\" TileMode=\"Tile\"><VisualBrush.Visual><Canvas>");
    if let Some(background) = &pattern.background {
        page.push_str("<Path Data=\"F1 M 0,0 L ");
        page.push_str(&number(size));
        page.push_str(",0 ");
        page.push_str(&number(size));
        page.push(',');
        page.push_str(&number(size));
        page.push_str(" 0,");
        page.push_str(&number(size));
        page.push_str(" Z\" Fill=\"");
        escape_into(page, background);
        page.push_str("\"/>");
    }
    if filled.len() > 2 {
        page.push_str("<Path Data=\"");
        escape_into(page, &filled);
        page.push_str("\" Fill=\"");
        escape_into(page, &pattern.foreground);
        page.push_str("\"/>");
    }
    if !stroked.is_empty() {
        page.push_str("<Path Data=\"");
        escape_into(page, &stroked);
        page.push_str("\" Stroke=\"");
        escape_into(page, &pattern.foreground);
        page.push_str("\" StrokeThickness=\"");
        page.push_str(&number(thickness));
        page.push_str("\"/>");
    }
    page.push_str("</Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path>");
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn render_table_cell_style(
    style: &TableCellStyle,
    geometry: BoxGeometry,
    page: &mut String,
) -> Result<()> {
    render_table_cell_style_with_options(style, geometry, true, true, page)
}

fn render_table_cell_style_with_options(
    style: &TableCellStyle,
    geometry: BoxGeometry,
    render_cell_fill: bool,
    render_edge_borders: bool,
    page: &mut String,
) -> Result<()> {
    if render_cell_fill {
        if let Some(pattern) = &style.pattern {
            render_table_cell_pattern(page, pattern, geometry)?;
        } else if let Some(gradient) = &style.gradient {
            render_table_cell_fill(page, gradient, geometry)?;
        } else if let Some(fill) = &style.fill {
            page.push_str("<Path Data=\"");
            escape_into(page, &rect_path(geometry));
            page.push_str("\" Fill=\"");
            escape_into(page, fill);
            page.push_str("\"/>");
        }
    }
    if render_edge_borders {
        for (index, (x1, y1, x2, y2)) in [
            (
                geometry.x,
                geometry.y,
                geometry.x,
                geometry.y + geometry.height,
            ),
            (
                geometry.x + geometry.width,
                geometry.y,
                geometry.x + geometry.width,
                geometry.y + geometry.height,
            ),
            (
                geometry.x,
                geometry.y,
                geometry.x + geometry.width,
                geometry.y,
            ),
            (
                geometry.x,
                geometry.y + geometry.height,
                geometry.x + geometry.width,
                geometry.y + geometry.height,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(border) = &style.borders[index] else {
                continue;
            };
            render_table_border_segment(page, border, x1, y1, x2, y2)?;
        }
    }
    if render_cell_fill || render_edge_borders {
        for (index, border) in style.diagonal_borders.iter().enumerate() {
            let Some(border) = border else {
                continue;
            };
            let (x1, y1, x2, y2) = if index == 0 {
                (
                    geometry.x,
                    geometry.y,
                    geometry.x + geometry.width,
                    geometry.y + geometry.height,
                )
            } else {
                (
                    geometry.x + geometry.width,
                    geometry.y,
                    geometry.x,
                    geometry.y + geometry.height,
                )
            };
            render_table_border_segment(page, border, x1, y1, x2, y2)?;
        }
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn render_table_border_segment(
    page: &mut String,
    border: &TableBorder,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
) -> Result<()> {
    let dash_array = border
        .dash_array
        .as_ref()
        .map(|array| format!(" StrokeDashArray=\"{array}\""))
        .unwrap_or_default();
    let dash_cap = border
        .dash_cap
        .map(|cap| format!(" StrokeDashCap=\"{cap}\""))
        .unwrap_or_default();
    let dx = x2 - x1;
    let dy = y2 - y1;
    let length = dx.hypot(dy);
    let (normal_x, normal_y) = if length.is_finite() && length > f64::EPSILON {
        (-dy / length, dx / length)
    } else {
        (0.0, 1.0)
    };
    for (offset, weight) in compound_line_components(border.compound) {
        let offset = offset * border.thickness;
        let stroke = weight * border.thickness;
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"{}\"{dash_array}{dash_cap}/>",
            number(x1 + normal_x * offset),
            number(y1 + normal_y * offset),
            number(x2 + normal_x * offset),
            number(y2 + normal_y * offset),
            border.color,
            number(stroke)
        ));
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn render_shape_fill(
    properties: Node<'_, '_>,
    geometry: BoxGeometry,
    theme_colors: &HashMap<String, String>,
    page: &mut String,
) -> Result<()> {
    render_shape_fill_with_theme_effects(
        properties,
        geometry,
        theme_colors,
        &[],
        &ThemeFillStyles::default(),
        &ThemeEffectStyles::default(),
        None,
        None,
        None,
        false,
        page,
    )
}

fn render_shape_fill_with_theme_effects(
    properties: Node<'_, '_>,
    geometry: BoxGeometry,
    theme_colors: &HashMap<String, String>,
    theme_line_styles: &[Option<TableBorder>],
    theme_fill_styles: &ThemeFillStyles,
    theme_effect_styles: &ThemeEffectStyles,
    fill_reference: Option<Node<'_, '_>>,
    line_reference: Option<Node<'_, '_>>,
    effect_reference: Option<Node<'_, '_>>,
    is_connector: bool,
    page: &mut String,
) -> Result<()> {
    let geometry_node = properties
        .children()
        .find(|node| is_drawing_node(*node, "prstGeom"));
    let custom_geometry_node = properties
        .children()
        .find(|node| is_drawing_node(*node, "custGeom"));
    let preset = geometry_node
        .and_then(|node| node.attribute("prst"))
        .map(|preset| {
            if preset == "straightConnector1" {
                "line"
            } else {
                preset
            }
        })
        .unwrap_or(if custom_geometry_node.is_some() {
            "custom"
        } else {
            "rect"
        });
    let adjustments = geometry_node.map_or_else(HashMap::new, |node| {
        drawing_shape_adjustments(node, is_connector)
    });
    let custom_paths = match custom_geometry_node {
        Some(node) => match custom_geometry_paths(node, geometry) {
            Some(paths) => Some(paths),
            None => {
                // Do not replace unsupported custom geometry with a misleading rectangle.
                return Ok(());
            }
        },
        None => None,
    };
    let (mut fill, mut gradient, mut pattern) = table_cell_fill(properties, theme_colors);
    if !drawing_fill_is_declared(properties)
        && let Some(reference) = fill_reference
        && let Some(background) =
            shape_fill_from_reference(reference, theme_colors, theme_fill_styles)
    {
        fill = background.fill;
        gradient = background.gradient;
        pattern = background.pattern;
    }
    let shadow = (!matches!(preset, "line" | "lineInv")
        && (fill.is_some() || gradient.is_some() || pattern.is_some()))
    .then(|| {
        drawing_outer_shadow_from_effects(properties, theme_colors).or_else(|| {
            effect_reference.and_then(|reference| {
                table_shadow_from_effect_reference_node(
                    reference,
                    theme_colors,
                    theme_effect_styles,
                )
            })
        })
    })
    .flatten();
    let glow = shape_glow_from_effects(properties, theme_colors).or_else(|| {
        effect_reference.and_then(|reference| {
            shape_glow_from_effect_reference_node(reference, theme_colors, theme_effect_styles)
        })
    });
    let line = properties
        .children()
        .find(|node| is_drawing_node(*node, "ln"));
    let line_join = drawing_shape_line_join(line);
    let stroke = if let Some(line) = line {
        table_border_line(line, theme_colors).or_else(|| {
            let color = solid_fill_color(line, theme_colors)?;
            let thickness = line
                .attribute("w")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .map(|value| (value / EMU_PER_PIXEL).min(128.0))
                .unwrap_or(1.0);
            Some(TableBorder {
                color,
                thickness,
                compound: CompoundLine::Single,
                dash_array: None,
                dash_cap: None,
                head_end: None,
                tail_end: None,
            })
        })
    } else {
        line_reference.and_then(|reference| {
            shape_line_from_reference(reference, theme_colors, theme_line_styles)
        })
    };
    if fill.is_none() && gradient.is_none() && pattern.is_none() && stroke.is_none() {
        return Ok(());
    }
    if let Some(transform) = geometry.transform {
        page.push_str("<Canvas RenderTransform=\"");
        page.push_str(&matrix_text(transform));
        page.push_str("\">");
    }
    if let Some(glow) = &glow {
        render_shape_glow(
            page,
            preset,
            geometry,
            &adjustments,
            custom_paths.as_deref(),
            glow,
        )?;
    }
    if let Some(shadow) = &shadow {
        render_shape_shadow(
            page,
            preset,
            geometry,
            &adjustments,
            custom_paths.as_deref(),
            shadow,
        )?;
    }
    if let Some(paths) = &custom_paths {
        for path in paths
            .iter()
            .filter(|path| path.fill != CustomPathFillMode::None)
        {
            if let Some(pattern) = &pattern {
                render_table_cell_pattern_on_path(page, pattern, geometry, &path.data)?;
            } else if let Some(gradient) = &gradient {
                render_table_gradient_on_path(page, gradient, geometry, &path.data)?;
            } else if let Some(fill) = &fill {
                page.push_str("<Path Data=\"");
                escape_into(page, &path.data);
                page.push_str("\" Fill=\"");
                escape_into(page, fill);
                page.push_str("\"/>");
            }
            if let Some(overlay) = custom_path_fill_overlay(path.fill) {
                page.push_str("<Path Data=\"");
                escape_into(page, &path.data);
                page.push_str("\" Fill=\"");
                page.push_str(overlay);
                page.push_str("\"/>");
            }
        }
    } else {
        let data = shape_path_data_with_adjustments(preset, geometry, &adjustments);
        if let Some(pattern) = &pattern {
            render_table_cell_pattern_on_path(page, pattern, geometry, &data)?;
        } else if let Some(gradient) = &gradient {
            render_table_gradient_on_path(page, gradient, geometry, &data)?;
        } else if let Some(fill) = &fill {
            page.push_str("<Path Data=\"");
            escape_into(page, &data);
            page.push_str("\" Fill=\"");
            escape_into(page, fill);
            page.push_str("\"/>");
        }
    }
    if let Some(stroke) = stroke {
        if let Some(paths) = &custom_paths {
            let stroked_paths = paths.iter().filter(|path| path.stroke).collect::<Vec<_>>();
            for path in &stroked_paths {
                render_shape_outline(
                    page,
                    preset,
                    geometry,
                    &stroke,
                    &adjustments,
                    line_join,
                    Some(path.data.as_str()),
                )?;
            }
            if is_connector {
                if let Some(endpoint) = stroked_paths.first().and_then(|path| path.markers.head)
                    && let Some(head) = stroke.head_end
                {
                    render_shape_line_end(
                        page,
                        head,
                        &stroke,
                        endpoint.x,
                        endpoint.y,
                        endpoint.inward_x,
                        endpoint.inward_y,
                    )?;
                }
                if let Some(endpoint) = stroked_paths.last().and_then(|path| path.markers.tail)
                    && let Some(tail) = stroke.tail_end
                {
                    render_shape_line_end(
                        page,
                        tail,
                        &stroke,
                        endpoint.x,
                        endpoint.y,
                        endpoint.inward_x,
                        endpoint.inward_y,
                    )?;
                }
            }
        } else {
            render_shape_outline(
                page,
                preset,
                geometry,
                &stroke,
                &adjustments,
                line_join,
                None,
            )?;
            for path in flowchart_inner_strokes(preset, geometry) {
                render_shape_outline(
                    page,
                    preset,
                    geometry,
                    &stroke,
                    &adjustments,
                    line_join,
                    Some(path.as_str()),
                )?;
            }
        }
    }
    if geometry.transform.is_some() {
        page.push_str("</Canvas>");
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn render_shape_shadow(
    page: &mut String,
    preset: &str,
    geometry: BoxGeometry,
    adjustments: &HashMap<String, f64>,
    custom_paths: Option<&[CustomGeometryPath]>,
    shadow: &DrawingOuterShadow,
) -> Result<()> {
    page.push_str("<Canvas RenderTransform=\"1,0,0,1,");
    page.push_str(&number(shadow.offset_x));
    page.push(',');
    page.push_str(&number(shadow.offset_y));
    page.push_str("\">");
    if let Some(paths) = custom_paths {
        for path in paths
            .iter()
            .filter(|path| path.fill != CustomPathFillMode::None)
        {
            render_shape_shadow_path(page, &path.data, shadow);
        }
    } else {
        let data = shape_path_data_with_adjustments(preset, geometry, adjustments);
        render_shape_shadow_path(page, &data, shadow);
    }
    page.push_str("</Canvas>");
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn render_shape_shadow_path(page: &mut String, data: &str, shadow: &DrawingOuterShadow) {
    page.push_str("<Path Data=\"");
    escape_into(page, data);
    page.push_str("\" Fill=\"");
    escape_into(page, &shadow.color);
    page.push('"');
    if shadow.blur_radius > 0.0 {
        page.push_str(" Stroke=\"");
        escape_into(page, &shadow.color);
        page.push_str("\" StrokeThickness=\"");
        page.push_str(&number(shadow.blur_radius * 2.0));
        page.push('"');
    }
    page.push_str("/>");
}

fn render_shape_glow(
    page: &mut String,
    preset: &str,
    geometry: BoxGeometry,
    adjustments: &HashMap<String, f64>,
    custom_paths: Option<&[CustomGeometryPath]>,
    glow: &ShapeGlow,
) -> Result<()> {
    if let Some(paths) = custom_paths {
        for path in paths
            .iter()
            .filter(|path| path.fill != CustomPathFillMode::None || path.stroke)
        {
            render_shape_glow_path(page, &path.data, glow);
        }
    } else {
        let data = shape_path_data_with_adjustments(preset, geometry, adjustments);
        render_shape_glow_path(page, &data, glow);
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn render_shape_glow_path(page: &mut String, data: &str, glow: &ShapeGlow) {
    page.push_str("<Path Data=\"");
    escape_into(page, data);
    page.push_str("\" Stroke=\"");
    escape_into(page, &glow.color);
    page.push_str("\" StrokeThickness=\"");
    page.push_str(&number(glow.radius * 2.0));
    page.push_str("\" StrokeLineJoin=\"Round\"/>");
}

fn drawing_shape_adjustments(
    geometry: Node<'_, '_>,
    allow_extended_values: bool,
) -> HashMap<String, f64> {
    const MAX_SHAPE_ADJUSTMENTS: usize = 16;
    let Some(list) = geometry
        .children()
        .find(|node| is_drawing_node(*node, "avLst"))
    else {
        return HashMap::new();
    };
    let mut adjustments = HashMap::with_capacity(MAX_SHAPE_ADJUSTMENTS);
    for guide in list
        .children()
        .filter(|node| is_drawing_node(*node, "gd"))
        .take(MAX_SHAPE_ADJUSTMENTS)
    {
        let Some(name) = guide.attribute("name").filter(|name| {
            !name.is_empty() && name.len() <= 32 && name.bytes().all(|b| b.is_ascii_alphanumeric())
        }) else {
            continue;
        };
        let Some(value) = guide.attribute("fmla").and_then(|formula| {
            let mut parts = formula.split_ascii_whitespace();
            (parts.next() == Some("val"))
                .then(|| parts.next().and_then(|value| value.parse::<i32>().ok()))
                .flatten()
                .filter(|_| parts.next().is_none())
        }) else {
            continue;
        };
        if value != i32::MIN && (allow_extended_values || (-100_000..=100_000).contains(&value)) {
            adjustments.insert(name.to_owned(), f64::from(value) / 100_000.0);
        }
    }
    adjustments
}

fn drawing_shape_line_join(line: Option<Node<'_, '_>>) -> ShapeLineJoin {
    let Some(line) = line else {
        return ShapeLineJoin::default();
    };
    let Some(join) = line.children().find(|node| {
        is_drawing_node(*node, "bevel")
            || is_drawing_node(*node, "miter")
            || is_drawing_node(*node, "round")
    }) else {
        // XPS and DrawingML both use a miter join when no join child is present.
        return ShapeLineJoin::default();
    };
    match join.tag_name().name() {
        "bevel" => ShapeLineJoin {
            kind: Some("Bevel"),
            miter_limit: None,
        },
        "round" => ShapeLineJoin {
            kind: Some("Round"),
            miter_limit: None,
        },
        "miter" => {
            let miter_limit = join
                .attribute("lim")
                .and_then(|value| value.parse::<u32>().ok())
                .filter(|value| *value > 0 && *value < i32::MAX as u32)
                .map(|value| (f64::from(value) / 100_000.0).clamp(1.0, MAX_SHAPE_MITER_LIMIT));
            ShapeLineJoin {
                kind: Some("Miter"),
                miter_limit,
            }
        }
        _ => ShapeLineJoin::default(),
    }
}

fn append_shape_line_join(page: &mut String, line_join: ShapeLineJoin) {
    if let Some(kind) = line_join.kind {
        page.push_str(" StrokeLineJoin=\"");
        page.push_str(kind);
        page.push('"');
    }
    if let Some(limit) = line_join.miter_limit {
        page.push_str(" StrokeMiterLimit=\"");
        page.push_str(&number(limit));
        page.push('"');
    }
}

fn shape_path_data(preset: &str, geometry: BoxGeometry) -> String {
    shape_path_data_with_adjustments(preset, geometry, &HashMap::new())
}

fn shape_adjustment(adjustments: &HashMap<String, f64>, name: &str, default: f64) -> f64 {
    adjustments
        .get(name)
        .copied()
        .unwrap_or(default)
        .clamp(-1.0, 1.0)
}

fn connector_adjustment(adjustments: &HashMap<String, f64>, name: &str, default: f64) -> f64 {
    adjustments.get(name).copied().unwrap_or(default)
}

fn custom_geometry_path_dimension(path: Node<'_, '_>, name: &str, fallback: f64) -> Option<f64> {
    match path.attribute(name) {
        Some(value) => value.parse::<f64>().ok().filter(|value| {
            value.is_finite() && *value > 0.0 && *value <= MAX_CUSTOM_GUIDE_MAGNITUDE
        }),
        None => Some(fallback).filter(|value| value.is_finite() && *value > 0.0),
    }
}

fn custom_geometry_guide_values(
    geometry_node: Node<'_, '_>,
    width: f64,
    height: f64,
) -> Option<HashMap<String, f64>> {
    let mut guides = HashMap::new();
    custom_geometry_builtin_guides(width, height, &mut guides);
    for list_name in ["avLst", "gdLst"] {
        let Some(list) = geometry_node
            .children()
            .find(|node| is_drawing_node(*node, list_name))
        else {
            continue;
        };
        for guide in list
            .children()
            .filter(|node| is_drawing_node(*node, "gd"))
            .take(MAX_CUSTOM_SHAPE_GUIDES)
        {
            let name = guide.attribute("name")?;
            if !valid_custom_guide_name(name) || guides.len() >= MAX_CUSTOM_SHAPE_GUIDES + 32 {
                continue;
            }
            let formula = guide.attribute("fmla")?;
            let value = evaluate_custom_guide_formula(formula, &guides)?;
            guides.insert(name.to_owned(), value);
        }
    }
    Some(guides)
}

fn custom_geometry_text_insets(
    geometry_node: Node<'_, '_>,
    geometry: BoxGeometry,
) -> Option<[f64; 4]> {
    let path_list = geometry_node
        .children()
        .find(|node| is_drawing_node(*node, "pathLst"))?;
    let path = path_list
        .children()
        .filter(|node| is_drawing_node(*node, "path"))
        .next()?;
    let path_width = custom_geometry_path_dimension(path, "w", geometry.width)?;
    let path_height = custom_geometry_path_dimension(path, "h", geometry.height)?;
    let guides = custom_geometry_guide_values(geometry_node, path_width, path_height)?;
    let rect = geometry_node
        .children()
        .find(|node| is_drawing_node(*node, "rect"))?;
    let left = custom_guide_operand(rect.attribute("l")?, &guides)?;
    let top = custom_guide_operand(rect.attribute("t")?, &guides)?;
    let right = custom_guide_operand(rect.attribute("r")?, &guides)?;
    let bottom = custom_guide_operand(rect.attribute("b")?, &guides)?;
    if left < 0.0
        || top < 0.0
        || right > path_width
        || bottom > path_height
        || right < left
        || bottom < top
    {
        return None;
    }
    let scale_x = geometry.width / path_width;
    let scale_y = geometry.height / path_height;
    if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
        return None;
    }
    Some([
        left * scale_x,
        top * scale_y,
        geometry.width - right * scale_x,
        geometry.height - bottom * scale_y,
    ])
    .filter(|insets| {
        insets
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
            && insets[0] <= geometry.width
            && insets[2] <= geometry.width
            && insets[1] <= geometry.height
            && insets[3] <= geometry.height
    })
}

fn custom_geometry_paths(
    geometry_node: Node<'_, '_>,
    geometry: BoxGeometry,
) -> Option<Vec<CustomGeometryPath>> {
    let path_list = geometry_node
        .children()
        .find(|node| is_drawing_node(*node, "pathLst"))?;
    let paths = path_list
        .children()
        .filter(|node| is_drawing_node(*node, "path"))
        .take(MAX_CUSTOM_SHAPE_PATHS + 1)
        .collect::<Vec<_>>();
    if paths.is_empty() || paths.len() > MAX_CUSTOM_SHAPE_PATHS {
        return None;
    }
    let mut budget = CustomGeometryBudget::default();
    paths
        .into_iter()
        .map(|path| custom_geometry_path(geometry_node, path, geometry, &mut budget))
        .collect()
}

fn custom_path_endpoint(
    tip: (f64, f64),
    candidates: &[(f64, f64)],
    geometry: BoxGeometry,
    scale_x: f64,
    scale_y: f64,
) -> Option<ConnectorEndpoint> {
    for &(candidate_x, candidate_y) in candidates {
        let inward_x = (candidate_x - tip.0) * scale_x;
        let inward_y = (candidate_y - tip.1) * scale_y;
        let length = inward_x.hypot(inward_y);
        if length.is_finite() && length > f64::EPSILON {
            let endpoint = ConnectorEndpoint {
                x: geometry.x + tip.0 * scale_x,
                y: geometry.y + tip.1 * scale_y,
                inward_x: inward_x / length,
                inward_y: inward_y / length,
            };
            if endpoint.x.is_finite() && endpoint.y.is_finite() {
                return Some(endpoint);
            }
        }
    }
    None
}

fn record_custom_path_segment(
    markers: &mut CustomPathMarkers,
    start: (f64, f64),
    controls: &[(f64, f64)],
    end: (f64, f64),
    geometry: BoxGeometry,
    scale_x: f64,
    scale_y: f64,
) {
    if markers.head.is_none() {
        let mut head_candidates = controls.to_vec();
        head_candidates.push(end);
        markers.head = custom_path_endpoint(start, &head_candidates, geometry, scale_x, scale_y);
    }
    let mut tail_candidates = controls.iter().rev().copied().collect::<Vec<_>>();
    tail_candidates.push(start);
    if let Some(tail) = custom_path_endpoint(end, &tail_candidates, geometry, scale_x, scale_y) {
        markers.tail = Some(tail);
    }
}

fn custom_geometry_path(
    geometry_node: Node<'_, '_>,
    path_node: Node<'_, '_>,
    geometry: BoxGeometry,
    budget: &mut CustomGeometryBudget,
) -> Option<CustomGeometryPath> {
    let fill = match path_node.attribute("fill") {
        None | Some("norm") => CustomPathFillMode::Normal,
        Some("none") => CustomPathFillMode::None,
        Some("lighten") => CustomPathFillMode::Lighten,
        Some("lightenLess") => CustomPathFillMode::LightenLess,
        Some("darken") => CustomPathFillMode::Darken,
        Some("darkenLess") => CustomPathFillMode::DarkenLess,
        _ => return None,
    };
    let stroke = match path_node.attribute("stroke") {
        None | Some("1") | Some("true") => true,
        Some("0") | Some("false") => false,
        _ => return None,
    };
    let path_width = custom_geometry_path_dimension(path_node, "w", geometry.width)?;
    let path_height = custom_geometry_path_dimension(path_node, "h", geometry.height)?;
    if path_width <= 0.0 || path_height <= 0.0 {
        return None;
    }
    let guides = custom_geometry_guide_values(geometry_node, path_width, path_height)?;

    let scale_x = geometry.width / path_width;
    let scale_y = geometry.height / path_height;
    if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
        return None;
    }
    let mut output = String::from("F1");
    let mut moved = false;
    let mut current = None;
    let mut subpath_start = None;
    let mut markers = CustomPathMarkers::default();
    for command in path_node.children().filter(|node| node.is_element()) {
        budget.commands += 1;
        if budget.commands > MAX_CUSTOM_PATH_COMMANDS {
            return None;
        }
        match command.tag_name().name() {
            "moveTo" | "lnTo" => {
                let points = command
                    .children()
                    .filter(|node| is_drawing_node(*node, "pt"))
                    .collect::<Vec<_>>();
                if points.is_empty() || (command.tag_name().name() == "moveTo" && points.len() != 1)
                {
                    return None;
                }
                for point in points {
                    budget.points += 1;
                    if budget.points > MAX_CUSTOM_PATH_COMMANDS {
                        return None;
                    }
                    let (path_x, path_y) =
                        custom_path_point(point, &guides, path_width, path_height)?;
                    let previous = current;
                    let x = geometry.x + path_x * scale_x;
                    let y = geometry.y + path_y * scale_y;
                    if !x.is_finite() || !y.is_finite() {
                        return None;
                    }
                    output.push_str(if command.tag_name().name() == "moveTo" {
                        " M "
                    } else {
                        " L "
                    });
                    output.push_str(&number(x));
                    output.push(',');
                    output.push_str(&number(y));
                    current = Some((path_x, path_y));
                    if command.tag_name().name() == "moveTo" {
                        subpath_start = current;
                    } else if let Some(start) = previous {
                        record_custom_path_segment(
                            &mut markers,
                            start,
                            &[],
                            (path_x, path_y),
                            geometry,
                            scale_x,
                            scale_y,
                        );
                    }
                    moved = true;
                    if output.len() + budget.bytes > MAX_CUSTOM_PATH_BYTES {
                        return None;
                    }
                }
            }
            "cubicBezTo" | "quadBezTo" => {
                if !moved {
                    return None;
                }
                let points = command
                    .children()
                    .filter(|node| is_drawing_node(*node, "pt"))
                    .collect::<Vec<_>>();
                let stride = if command.tag_name().name() == "cubicBezTo" {
                    3
                } else {
                    2
                };
                if points.is_empty() || points.len() % stride != 0 {
                    return None;
                }
                budget.points += points.len();
                if budget.points > MAX_CUSTOM_PATH_COMMANDS {
                    return None;
                }
                let mut segment_start = current?;
                for points in points.chunks(stride) {
                    output.push_str(if stride == 3 { " C " } else { " Q " });
                    let mut coordinates = Vec::with_capacity(stride);
                    for (index, point) in points.iter().enumerate() {
                        if index > 0 {
                            output.push(' ');
                        }
                        let (path_x, path_y) =
                            custom_path_point(*point, &guides, path_width, path_height)?;
                        output.push_str(&number(geometry.x + path_x * scale_x));
                        output.push(',');
                        output.push_str(&number(geometry.y + path_y * scale_y));
                        if output.len() + budget.bytes > MAX_CUSTOM_PATH_BYTES {
                            return None;
                        }
                        coordinates.push((path_x, path_y));
                    }
                    let end_point = *coordinates.last()?;
                    record_custom_path_segment(
                        &mut markers,
                        segment_start,
                        &coordinates[..stride - 1],
                        end_point,
                        geometry,
                        scale_x,
                        scale_y,
                    );
                    segment_start = end_point;
                }
                current = Some(segment_start);
                if output.len() + budget.bytes > MAX_CUSTOM_PATH_BYTES {
                    return None;
                }
            }
            "arcTo" => {
                let (start_x, start_y) = current?;
                let radius_x = custom_guide_operand(command.attribute("wR")?, &guides)?;
                let radius_y = custom_guide_operand(command.attribute("hR")?, &guides)?;
                let start = custom_guide_operand(command.attribute("stAng")?, &guides)?
                    .rem_euclid(21_600_000.0)
                    * std::f64::consts::PI
                    / 10_800_000.0;
                let sweep = custom_guide_operand(command.attribute("swAng")?, &guides)?
                    * std::f64::consts::PI
                    / 10_800_000.0;
                if radius_x <= 0.0
                    || radius_y <= 0.0
                    || radius_x > path_width
                    || radius_y > path_height
                    || sweep.abs() <= f64::EPSILON
                    || sweep.abs() > 2.0 * std::f64::consts::PI
                {
                    return None;
                }
                let center_x = start_x - radius_x * start.cos();
                let center_y = start_y - radius_y * start.sin();
                if center_x - radius_x < 0.0
                    || center_x + radius_x > path_width
                    || center_y - radius_y < 0.0
                    || center_y + radius_y > path_height
                {
                    return None;
                }
                let segments = (sweep.abs() / (std::f64::consts::FRAC_PI_2))
                    .ceil()
                    .clamp(1.0, 4.0) as usize;
                for segment in 0..segments {
                    let segment_start = start + sweep * segment as f64 / segments as f64;
                    let segment_end = start + sweep * (segment + 1) as f64 / segments as f64;
                    let delta = segment_end - segment_start;
                    let factor = 4.0 / 3.0 * (delta / 4.0).tan();
                    let p0 = (
                        center_x + radius_x * segment_start.cos(),
                        center_y + radius_y * segment_start.sin(),
                    );
                    let p3 = (
                        center_x + radius_x * segment_end.cos(),
                        center_y + radius_y * segment_end.sin(),
                    );
                    let p1 = (
                        p0.0 - factor * radius_x * segment_start.sin(),
                        p0.1 + factor * radius_y * segment_start.cos(),
                    );
                    let p2 = (
                        p3.0 + factor * radius_x * segment_end.sin(),
                        p3.1 - factor * radius_y * segment_end.cos(),
                    );
                    for (x, y) in [p1, p2, p3] {
                        if !x.is_finite()
                            || !y.is_finite()
                            || x < 0.0
                            || x > path_width
                            || y < 0.0
                            || y > path_height
                        {
                            return None;
                        }
                    }
                    record_custom_path_segment(
                        &mut markers,
                        p0,
                        &[p1, p2],
                        p3,
                        geometry,
                        scale_x,
                        scale_y,
                    );
                    output.push_str(" C ");
                    for (index, (x, y)) in [p1, p2, p3].into_iter().enumerate() {
                        if index > 0 {
                            output.push(' ');
                        }
                        output.push_str(&number(geometry.x + x * scale_x));
                        output.push(',');
                        output.push_str(&number(geometry.y + y * scale_y));
                    }
                }
                current = Some((
                    center_x + radius_x * (start + sweep).cos(),
                    center_y + radius_y * (start + sweep).sin(),
                ));
                budget.points += segments * 3;
                if budget.points > MAX_CUSTOM_PATH_COMMANDS
                    || output.len() + budget.bytes > MAX_CUSTOM_PATH_BYTES
                {
                    return None;
                }
            }
            "close" => {
                if !moved {
                    return None;
                }
                output.push_str(" Z");
                if let (Some(start), Some(end)) = (current, subpath_start) {
                    record_custom_path_segment(
                        &mut markers,
                        start,
                        &[],
                        end,
                        geometry,
                        scale_x,
                        scale_y,
                    );
                }
                current = subpath_start;
            }
            // Unknown path-command semantics remain fail-closed.
            _ => return None,
        }
    }
    if !moved || output.len() + budget.bytes > MAX_CUSTOM_PATH_BYTES {
        return None;
    }
    // DrawingML's lighten/darken path modes are represented later as bounded
    // translucent overlays on top of the shape's resolved fill.
    budget.bytes += output.len();
    Some(CustomGeometryPath {
        data: output,
        fill,
        stroke,
        markers,
    })
}

fn custom_path_fill_overlay(mode: CustomPathFillMode) -> Option<&'static str> {
    match mode {
        CustomPathFillMode::Lighten => Some("#80FFFFFF"),
        CustomPathFillMode::LightenLess => Some("#40FFFFFF"),
        CustomPathFillMode::Darken => Some("#80000000"),
        CustomPathFillMode::DarkenLess => Some("#40000000"),
        CustomPathFillMode::None | CustomPathFillMode::Normal => None,
    }
}

fn valid_custom_guide_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn custom_geometry_builtin_guides(width: f64, height: f64, guides: &mut HashMap<String, f64>) {
    let shorter = width.min(height);
    let longer = width.max(height);
    for (name, value) in [
        ("l", 0.0),
        ("t", 0.0),
        ("r", width),
        ("b", height),
        ("w", width),
        ("h", height),
        ("ss", shorter),
        ("ls", longer),
        ("hc", width / 2.0),
        ("vc", height / 2.0),
        ("wd2", width / 2.0),
        ("wd3", width / 3.0),
        ("wd4", width / 4.0),
        ("wd5", width / 5.0),
        ("wd6", width / 6.0),
        ("hd2", height / 2.0),
        ("hd3", height / 3.0),
        ("hd4", height / 4.0),
        ("hd5", height / 5.0),
        ("hd6", height / 6.0),
        ("cd2", 10_800_000.0),
        ("cd4", 5_400_000.0),
        ("3cd4", 16_200_000.0),
    ] {
        guides.insert(name.to_owned(), value);
    }
    for value in 0..=9 {
        guides.insert(value.to_string(), f64::from(value));
    }
}

fn custom_guide_operand(operand: &str, guides: &HashMap<String, f64>) -> Option<f64> {
    let value = operand
        .parse::<f64>()
        .ok()
        .or_else(|| guides.get(operand).copied())?;
    (value.is_finite() && value.abs() <= MAX_CUSTOM_GUIDE_MAGNITUDE).then_some(value)
}

fn evaluate_custom_guide_formula(formula: &str, guides: &HashMap<String, f64>) -> Option<f64> {
    if formula.len() > 256 || !formula.is_ascii() {
        return None;
    }
    let mut parts = formula.split_ascii_whitespace();
    let operator = parts.next()?;
    let args = parts.collect::<Vec<_>>();
    if args.len() > 3 {
        return None;
    }
    let value = match (operator, args.as_slice()) {
        ("val", [value]) => custom_guide_operand(value, guides)?,
        ("+-", [a, b, c]) => {
            custom_guide_operand(a, guides)? + custom_guide_operand(b, guides)?
                - custom_guide_operand(c, guides)?
        }
        ("*/", [a, b, c]) => {
            custom_guide_operand(a, guides)? * custom_guide_operand(b, guides)?
                / custom_guide_operand(c, guides)?
        }
        ("+/", [a, b, c]) => {
            (custom_guide_operand(a, guides)? + custom_guide_operand(b, guides)?)
                / custom_guide_operand(c, guides)?
        }
        ("pin", [min, value, max]) => {
            let min = custom_guide_operand(min, guides)?;
            let max = custom_guide_operand(max, guides)?;
            if min > max {
                return None;
            }
            custom_guide_operand(value, guides)?.clamp(min, max)
        }
        ("?:", [condition, yes, no]) => {
            if custom_guide_operand(condition, guides)? > 0.0 {
                custom_guide_operand(yes, guides)?
            } else {
                custom_guide_operand(no, guides)?
            }
        }
        ("min", [a, b]) => custom_guide_operand(a, guides)?.min(custom_guide_operand(b, guides)?),
        ("max", [a, b]) => custom_guide_operand(a, guides)?.max(custom_guide_operand(b, guides)?),
        ("abs", [a]) => custom_guide_operand(a, guides)?.abs(),
        ("sqrt", [a]) => custom_guide_operand(a, guides)?.sqrt(),
        ("mod", [a, b, c]) => custom_guide_operand(a, guides)?
            .hypot(custom_guide_operand(b, guides)?)
            .hypot(custom_guide_operand(c, guides)?),
        ("sin", [angle, radius]) => {
            (custom_guide_operand(angle, guides)? * std::f64::consts::PI / 10_800_000.0).sin()
                * custom_guide_operand(radius, guides)?
        }
        ("cos", [angle, radius]) => {
            (custom_guide_operand(angle, guides)? * std::f64::consts::PI / 10_800_000.0).cos()
                * custom_guide_operand(radius, guides)?
        }
        ("tan", [angle, radius]) => {
            (custom_guide_operand(angle, guides)? * std::f64::consts::PI / 10_800_000.0).tan()
                * custom_guide_operand(radius, guides)?
        }
        ("at2", [x, y]) => {
            custom_guide_operand(y, guides)?.atan2(custom_guide_operand(x, guides)?) * 10_800_000.0
                / std::f64::consts::PI
        }
        ("cat2", [radius, x, y]) => {
            let angle = custom_guide_operand(y, guides)?.atan2(custom_guide_operand(x, guides)?);
            custom_guide_operand(radius, guides)? * angle.cos()
        }
        ("sat2", [radius, x, y]) => {
            let angle = custom_guide_operand(y, guides)?.atan2(custom_guide_operand(x, guides)?);
            custom_guide_operand(radius, guides)? * angle.sin()
        }
        _ => return None,
    };
    (value.is_finite() && value.abs() <= MAX_CUSTOM_GUIDE_MAGNITUDE).then_some(value)
}

fn custom_path_point(
    point: Node<'_, '_>,
    guides: &HashMap<String, f64>,
    width: f64,
    height: f64,
) -> Option<(f64, f64)> {
    let x = custom_guide_operand(point.attribute("x")?, guides)?;
    let y = custom_guide_operand(point.attribute("y")?, guides)?;
    (x >= 0.0 && x <= width && y >= 0.0 && y <= height).then_some((x, y))
}

fn adjustment_extent(value: f64, width: f64, height: f64, axis: f64) -> f64 {
    (width.min(height) * value.clamp(0.0, 1.0) / axis.max(f64::EPSILON)).clamp(0.0, 1.0)
}

fn shape_path_data_with_adjustments(
    preset: &str,
    geometry: BoxGeometry,
    adjustments: &HashMap<String, f64>,
) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let w = geometry.width;
    let h = geometry.height;
    match preset {
        "roundRect" | "flowChartAlternateProcess" => rounded_rectangle_path(
            geometry,
            shape_adjustment(adjustments, "adj", 0.16667).clamp(0.0, 0.5),
        ),
        "flowChartTerminator" => flowchart_terminator_path(geometry),
        "flowChartConnector" | "flowChartSummingJunction" | "flowChartOr" => {
            shape_path_data_with_adjustments("ellipse", geometry, adjustments)
        }
        "flowChartSort" => shape_path_data_with_adjustments("diamond", geometry, adjustments),
        "flowChartDocument" => flowchart_document_path(geometry),
        "flowChartMultidocument" => flowchart_multidocument_front_path(geometry),
        "flowChartDisplay" => flowchart_display_path(geometry),
        "flowChartMagneticDisk" => flowchart_horizontal_cylinder_path(geometry),
        "flowChartMagneticDrum" => flowchart_vertical_cylinder_path(geometry),
        "flowChartMagneticTape" => {
            shape_path_data_with_adjustments("ellipse", geometry, adjustments)
        }
        "flowChartOfflineStorage" => {
            shape_path_data_with_adjustments("trapezoid", geometry, adjustments)
        }
        "flowChartOnlineStorage" => flowchart_online_storage_path(geometry),
        "flowChartPunchedTape" => flowchart_punched_tape_path(geometry),
        "ellipse" => {
            let k = 0.552_284_749_8;
            format!(
                "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z",
                number(x + w / 2.0),
                number(y),
                number(x + w / 2.0 + w / 2.0 * k),
                number(y),
                number(x + w),
                number(y + h / 2.0 - h / 2.0 * k),
                number(x + w),
                number(y + h / 2.0),
                number(x + w),
                number(y + h / 2.0 + h / 2.0 * k),
                number(x + w / 2.0 + w / 2.0 * k),
                number(y + h),
                number(x + w / 2.0),
                number(y + h),
                number(x + w / 2.0 - w / 2.0 * k),
                number(y + h),
                number(x),
                number(y + h / 2.0 + h / 2.0 * k),
                number(x),
                number(y + h / 2.0),
                number(x),
                number(y + h / 2.0 - h / 2.0 * k),
                number(x + w / 2.0 - w / 2.0 * k),
                number(y),
                number(x + w / 2.0),
                number(y)
            )
        }
        // Connector paths and adjustment formulas follow DrawingML's bounded
        // presetShapeDefinitions for bentConnector2–5 and curvedConnector2–5.
        "bentConnector2" => format!(
            "M {},{} L {},{} L {},{}",
            number(x),
            number(y),
            number(x + w),
            number(y),
            number(x + w),
            number(y + h)
        ),
        "bentConnector3" => {
            let bend_x = x + w * connector_adjustment(adjustments, "adj1", 0.5);
            format!(
                "M {},{} L {},{} L {},{} L {},{}",
                number(x),
                number(y),
                number(bend_x),
                number(y),
                number(bend_x),
                number(y + h),
                number(x + w),
                number(y + h)
            )
        }
        "bentConnector4" => {
            let bend_x = x + w * connector_adjustment(adjustments, "adj1", 0.5);
            let bend_y = y + h * connector_adjustment(adjustments, "adj2", 0.5);
            format!(
                "M {},{} L {},{} L {},{} L {},{} L {},{}",
                number(x),
                number(y),
                number(bend_x),
                number(y),
                number(bend_x),
                number(bend_y),
                number(x + w),
                number(bend_y),
                number(x + w),
                number(y + h)
            )
        }
        "bentConnector5" => {
            let first_bend_x = x + w * connector_adjustment(adjustments, "adj1", 0.5);
            let bend_y = y + h * connector_adjustment(adjustments, "adj2", 0.5);
            let second_bend_x = x + w * connector_adjustment(adjustments, "adj3", 0.5);
            format!(
                "M {},{} L {},{} L {},{} L {},{} L {},{} L {},{}",
                number(x),
                number(y),
                number(first_bend_x),
                number(y),
                number(first_bend_x),
                number(bend_y),
                number(second_bend_x),
                number(bend_y),
                number(second_bend_x),
                number(y + h),
                number(x + w),
                number(y + h)
            )
        }
        "curvedConnector2" => format!(
            "M {},{} C {},{} {},{} {},{}",
            number(x),
            number(y),
            number(x + w / 2.0),
            number(y),
            number(x + w),
            number(y + h / 2.0),
            number(x + w),
            number(y + h)
        ),
        "curvedConnector3" => {
            let bend_x = w * connector_adjustment(adjustments, "adj1", 0.5);
            let first_control_x = bend_x / 2.0;
            let final_control_x = (w + bend_x) / 2.0;
            format!(
                "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{}",
                number(x),
                number(y),
                number(x + first_control_x),
                number(y),
                number(x + bend_x),
                number(y + h / 4.0),
                number(x + bend_x),
                number(y + h / 2.0),
                number(x + bend_x),
                number(y + h * 3.0 / 4.0),
                number(x + final_control_x),
                number(y + h),
                number(x + w),
                number(y + h)
            )
        }
        "curvedConnector4" => {
            let bend_x = w * connector_adjustment(adjustments, "adj1", 0.5);
            let bend_y = h * connector_adjustment(adjustments, "adj2", 0.5);
            let x1 = bend_x / 2.0;
            let x3 = (w + bend_x) / 2.0;
            let x4 = (bend_x + x3) / 2.0;
            let x5 = (x3 + w) / 2.0;
            let y1 = bend_y / 2.0;
            let y2 = y1 / 2.0;
            let y3 = (y1 + bend_y) / 2.0;
            let y5 = (h + bend_y) / 2.0;
            format!(
                "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{}",
                number(x),
                number(y),
                number(x + x1),
                number(y),
                number(x + bend_x),
                number(y + y2),
                number(x + bend_x),
                number(y + y1),
                number(x + bend_x),
                number(y + y3),
                number(x + x4),
                number(y + bend_y),
                number(x + x3),
                number(y + bend_y),
                number(x + x5),
                number(y + bend_y),
                number(x + w),
                number(y + y5),
                number(x + w),
                number(y + h)
            )
        }
        "curvedConnector5" => {
            let first_bend_x = w * connector_adjustment(adjustments, "adj1", 0.5);
            let bend_y = h * connector_adjustment(adjustments, "adj2", 0.5);
            let second_bend_x = w * connector_adjustment(adjustments, "adj3", 0.5);
            let middle_x = (first_bend_x + second_bend_x) / 2.0;
            let first_control_x = (first_bend_x + middle_x) / 2.0;
            let second_control_x = (second_bend_x + middle_x) / 2.0;
            let start_control_x = first_bend_x / 2.0;
            let end_control_x = (second_bend_x + w) / 2.0;
            let y1 = bend_y / 2.0;
            let y2 = y1 / 2.0;
            let y3 = (y1 + bend_y) / 2.0;
            let y5 = (h + bend_y) / 2.0;
            let y6 = (y5 + bend_y) / 2.0;
            let y7 = (y5 + h) / 2.0;
            format!(
                "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{}",
                number(x),
                number(y),
                number(x + start_control_x),
                number(y),
                number(x + first_bend_x),
                number(y + y2),
                number(x + first_bend_x),
                number(y + y1),
                number(x + first_bend_x),
                number(y + y3),
                number(x + first_control_x),
                number(y + bend_y),
                number(x + middle_x),
                number(y + bend_y),
                number(x + second_control_x),
                number(y + bend_y),
                number(x + second_bend_x),
                number(y + y6),
                number(x + second_bend_x),
                number(y + y5),
                number(x + second_bend_x),
                number(y + y7),
                number(x + end_control_x),
                number(y + h),
                number(x + w),
                number(y + h)
            )
        }
        "line" => format!(
            "M {},{} L {},{}",
            number(x),
            number(y),
            number(x + w),
            number(y + h)
        ),
        "lineInv" => format!(
            "M {},{} L {},{}",
            number(x),
            number(y + h),
            number(x + w),
            number(y)
        ),
        "triangle" | "flowChartExtract" => {
            shape_polygon_path(geometry, &[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)])
        }
        "rtTriangle" => shape_polygon_path(geometry, &[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "diamond" | "flowChartDecision" => {
            shape_polygon_path(geometry, &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)])
        }
        "parallelogram" | "flowChartInputOutput" => {
            let inset = adjustment_extent(shape_adjustment(adjustments, "adj", 0.25), w, h, w);
            shape_polygon_path(
                geometry,
                &[(inset, 0.0), (1.0, 0.0), (1.0 - inset, 1.0), (0.0, 1.0)],
            )
        }
        "trapezoid" => {
            let inset = adjustment_extent(shape_adjustment(adjustments, "adj", 0.25), w, h, w);
            shape_polygon_path(
                geometry,
                &[(inset, 0.0), (1.0 - inset, 0.0), (1.0, 1.0), (0.0, 1.0)],
            )
        }
        "pentagon" => regular_polygon_path(geometry, 5, -std::f64::consts::FRAC_PI_2),
        "hexagon" => shape_polygon_path(
            geometry,
            &[
                (0.25, 0.0),
                (0.75, 0.0),
                (1.0, 0.5),
                (0.75, 1.0),
                (0.25, 1.0),
                (0.0, 0.5),
            ],
        ),
        "flowChartPreparation" => shape_polygon_path(
            geometry,
            &[
                (0.0, 0.5),
                (0.2, 0.0),
                (0.8, 0.0),
                (1.0, 0.5),
                (0.8, 1.0),
                (0.2, 1.0),
            ],
        ),
        "octagon" => {
            let inset_x = adjustment_extent(shape_adjustment(adjustments, "adj", 0.29289), w, h, w);
            let inset_y = adjustment_extent(shape_adjustment(adjustments, "adj", 0.29289), w, h, h);
            shape_polygon_path(
                geometry,
                &[
                    (0.0, inset_y),
                    (inset_x, 0.0),
                    (1.0 - inset_x, 0.0),
                    (1.0, inset_y),
                    (1.0, 1.0 - inset_y),
                    (1.0 - inset_x, 1.0),
                    (inset_x, 1.0),
                    (0.0, 1.0 - inset_y),
                ],
            )
        }
        "star4" => star_path(
            geometry,
            4,
            shape_adjustment(adjustments, "adj", 0.19).clamp(0.0, 0.49),
        ),
        "star5" => star_path(
            geometry,
            5,
            shape_adjustment(adjustments, "adj", 0.19).clamp(0.0, 0.49),
        ),
        "star6" => star_path(
            geometry,
            6,
            shape_adjustment(adjustments, "adj", 0.19).clamp(0.0, 0.49),
        ),
        "star8" => star_path(
            geometry,
            8,
            shape_adjustment(adjustments, "adj", 0.19).clamp(0.0, 0.49),
        ),
        "heart" => heart_path(geometry),
        "lightningBolt" => shape_polygon_path(
            geometry,
            &[
                (0.62, 0.0),
                (0.18, 0.55),
                (0.46, 0.55),
                (0.32, 1.0),
                (0.84, 0.37),
                (0.55, 0.37),
            ],
        ),
        "chevron" => {
            let inset = adjustment_extent(shape_adjustment(adjustments, "adj", 0.5), w, h, w);
            let shoulder = 1.0 - inset;
            shape_polygon_path(
                geometry,
                &[
                    (0.0, 0.0),
                    (shoulder, 0.0),
                    (1.0, 0.5),
                    (shoulder, 1.0),
                    (0.0, 1.0),
                    (inset, 0.5),
                ],
            )
        }
        "plus" => shape_polygon_path(
            geometry,
            &[
                (1.0 / 3.0, 0.0),
                (2.0 / 3.0, 0.0),
                (2.0 / 3.0, 1.0 / 3.0),
                (1.0, 1.0 / 3.0),
                (1.0, 2.0 / 3.0),
                (2.0 / 3.0, 2.0 / 3.0),
                (2.0 / 3.0, 1.0),
                (1.0 / 3.0, 1.0),
                (1.0 / 3.0, 2.0 / 3.0),
                (0.0, 2.0 / 3.0),
                (0.0, 1.0 / 3.0),
                (1.0 / 3.0, 1.0 / 3.0),
            ],
        ),
        "rightArrow" => {
            let shaft_half_height =
                shape_adjustment(adjustments, "adj1", 0.5).clamp(0.0, 1.0) / 2.0;
            let head = adjustment_extent(shape_adjustment(adjustments, "adj2", 0.5), w, h, w);
            let shoulder = 1.0 - head;
            let top = 0.5 - shaft_half_height;
            let bottom = 0.5 + shaft_half_height;
            shape_polygon_path(
                geometry,
                &[
                    (0.0, top),
                    (shoulder, top),
                    (shoulder, 0.0),
                    (1.0, 0.5),
                    (shoulder, 1.0),
                    (shoulder, bottom),
                    (0.0, bottom),
                ],
            )
        }
        "leftArrow" => {
            let shaft_half_height =
                shape_adjustment(adjustments, "adj1", 0.5).clamp(0.0, 1.0) / 2.0;
            let head = adjustment_extent(shape_adjustment(adjustments, "adj2", 0.5), w, h, w);
            let shoulder = head;
            let top = 0.5 - shaft_half_height;
            let bottom = 0.5 + shaft_half_height;
            shape_polygon_path(
                geometry,
                &[
                    (1.0, top),
                    (shoulder, top),
                    (shoulder, 0.0),
                    (0.0, 0.5),
                    (shoulder, 1.0),
                    (shoulder, bottom),
                    (1.0, bottom),
                ],
            )
        }
        "upArrow" => {
            let shaft_half_width = shape_adjustment(adjustments, "adj1", 0.5).clamp(0.0, 1.0) / 2.0;
            let head_height =
                adjustment_extent(shape_adjustment(adjustments, "adj2", 0.5), w, h, h);
            let left = 0.5 - shaft_half_width;
            let right = 0.5 + shaft_half_width;
            shape_polygon_path(
                geometry,
                &[
                    (left, 1.0),
                    (left, head_height),
                    (0.0, head_height),
                    (0.5, 0.0),
                    (1.0, head_height),
                    (right, head_height),
                    (right, 1.0),
                ],
            )
        }
        "downArrow" => {
            let shaft_half_width = shape_adjustment(adjustments, "adj1", 0.5).clamp(0.0, 1.0) / 2.0;
            let head_height =
                adjustment_extent(shape_adjustment(adjustments, "adj2", 0.5), w, h, h);
            let shoulder = 1.0 - head_height;
            let left = 0.5 - shaft_half_width;
            let right = 0.5 + shaft_half_width;
            shape_polygon_path(
                geometry,
                &[
                    (left, 0.0),
                    (right, 0.0),
                    (right, shoulder),
                    (1.0, shoulder),
                    (0.5, 1.0),
                    (0.0, shoulder),
                    (left, shoulder),
                ],
            )
        }
        "leftRightArrow" => {
            let shaft_half_height =
                shape_adjustment(adjustments, "adj1", 0.5).clamp(0.0, 1.0) / 2.0;
            let head = adjustment_extent(shape_adjustment(adjustments, "adj2", 0.5), w, h, w);
            shape_polygon_path(
                geometry,
                &[
                    (0.0, 0.5),
                    (head, 0.0),
                    (head, 0.5 - shaft_half_height),
                    (1.0 - head, 0.5 - shaft_half_height),
                    (1.0 - head, 0.0),
                    (1.0, 0.5),
                    (1.0 - head, 1.0),
                    (1.0 - head, 0.5 + shaft_half_height),
                    (head, 0.5 + shaft_half_height),
                    (head, 1.0),
                ],
            )
        }
        "upDownArrow" => {
            let shaft_half_width = shape_adjustment(adjustments, "adj1", 0.5).clamp(0.0, 1.0) / 2.0;
            let head = adjustment_extent(shape_adjustment(adjustments, "adj2", 0.5), w, h, h);
            shape_polygon_path(
                geometry,
                &[
                    (0.0, head),
                    (0.5, 0.0),
                    (1.0, head),
                    (0.5 + shaft_half_width, head),
                    (0.5 + shaft_half_width, 1.0 - head),
                    (1.0, 1.0 - head),
                    (0.5, 1.0),
                    (0.0, 1.0 - head),
                    (0.5 - shaft_half_width, 1.0 - head),
                    (0.5 - shaft_half_width, head),
                ],
            )
        }
        "notchedRightArrow" => {
            let shaft_half_height =
                shape_adjustment(adjustments, "adj1", 0.5).clamp(0.0, 1.0) / 2.0;
            let head = adjustment_extent(shape_adjustment(adjustments, "adj2", 0.5), w, h, w);
            let notch = head * (shaft_half_height * 2.0);
            let shoulder = 1.0 - head;
            shape_polygon_path(
                geometry,
                &[
                    (0.0, 0.5 - shaft_half_height),
                    (shoulder, 0.5 - shaft_half_height),
                    (shoulder, 0.0),
                    (1.0, 0.5),
                    (shoulder, 1.0),
                    (shoulder, 0.5 + shaft_half_height),
                    (0.0, 0.5 + shaft_half_height),
                    (notch, 0.5),
                ],
            )
        }
        "homePlate" => shape_polygon_path(
            geometry,
            &[
                (0.0, 0.0),
                (
                    1.0 - adjustment_extent(shape_adjustment(adjustments, "adj", 0.5), w, h, w),
                    0.0,
                ),
                (1.0, 0.5),
                (
                    1.0 - adjustment_extent(shape_adjustment(adjustments, "adj", 0.5), w, h, w),
                    1.0,
                ),
                (0.0, 1.0),
            ],
        ),
        // DrawingML flowchart presets share the geometry of their corresponding
        // standard forms; keeping the preset names explicit avoids silently
        // rendering these common diagram nodes as plain rectangles.
        "flowChartMerge" => shape_polygon_path(geometry, &[(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]),
        "flowChartManualInput" => {
            shape_polygon_path(geometry, &[(0.0, 0.2), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        }
        "flowChartManualOperation" => {
            shape_polygon_path(geometry, &[(0.0, 0.0), (1.0, 0.0), (0.8, 1.0), (0.2, 1.0)])
        }
        "flowChartPunchedCard" => shape_polygon_path(
            geometry,
            &[(0.0, 0.2), (0.2, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        ),
        "flowChartCollate" => shape_polygon_path(
            geometry,
            &[
                (0.0, 0.0),
                (1.0, 0.0),
                (0.5, 0.5),
                (1.0, 1.0),
                (0.0, 1.0),
                (0.5, 0.5),
            ],
        ),
        "flowChartDelay" => flowchart_delay_path(geometry),
        "flowChartPredefinedProcess" | "flowChartInternalStorage" => {
            shape_polygon_path(geometry, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        }
        "flowChartOffpageConnector" => shape_polygon_path(
            geometry,
            &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.8), (0.5, 1.0), (0.0, 0.8)],
        ),
        _ => format!(
            "F1 M {},{} L {},{} {},{} {},{} Z",
            number(x),
            number(y),
            number(x + w),
            number(y),
            number(x + w),
            number(y + h),
            number(x),
            number(y + h)
        ),
    }
}

fn flowchart_inner_strokes(preset: &str, geometry: BoxGeometry) -> Vec<String> {
    let x = geometry.x;
    let y = geometry.y;
    let right = x + geometry.width;
    let bottom = y + geometry.height;
    let center_x = x + geometry.width / 2.0;
    let center_y = y + geometry.height / 2.0;
    let segment = |x1, y1, x2, y2| {
        format!(
            "M {},{} L {},{}",
            number(x1),
            number(y1),
            number(x2),
            number(y2)
        )
    };
    match preset {
        "flowChartPredefinedProcess" => vec![
            segment(
                x + geometry.width / 8.0,
                y,
                x + geometry.width / 8.0,
                bottom,
            ),
            segment(
                x + geometry.width * 7.0 / 8.0,
                y,
                x + geometry.width * 7.0 / 8.0,
                bottom,
            ),
        ],
        "flowChartInternalStorage" => vec![
            segment(
                x + geometry.width / 8.0,
                y,
                x + geometry.width / 8.0,
                bottom,
            ),
            segment(
                x,
                y + geometry.height / 8.0,
                right,
                y + geometry.height / 8.0,
            ),
        ],
        "flowChartSummingJunction" => {
            let diagonal_x = geometry.width * std::f64::consts::FRAC_1_SQRT_2 / 2.0;
            let diagonal_y = geometry.height * std::f64::consts::FRAC_1_SQRT_2 / 2.0;
            vec![
                segment(
                    center_x - diagonal_x,
                    center_y - diagonal_y,
                    center_x + diagonal_x,
                    center_y + diagonal_y,
                ),
                segment(
                    center_x + diagonal_x,
                    center_y - diagonal_y,
                    center_x - diagonal_x,
                    center_y + diagonal_y,
                ),
            ]
        }
        "flowChartOr" => vec![
            segment(center_x, y, center_x, bottom),
            segment(x, center_y, right, center_y),
        ],
        "flowChartSort" => vec![segment(x, center_y, right, center_y)],
        "flowChartMultidocument" => vec![
            segment(
                x + geometry.width * 0.04,
                y + geometry.height * 0.06,
                right,
                y + geometry.height * 0.06,
            ),
            segment(
                right,
                y + geometry.height * 0.06,
                right,
                y + geometry.height * 0.82,
            ),
            segment(
                x + geometry.width * 0.09,
                y + geometry.height * 0.12,
                x + geometry.width * 0.98,
                y + geometry.height * 0.12,
            ),
            segment(
                x + geometry.width * 0.98,
                y + geometry.height * 0.12,
                x + geometry.width * 0.98,
                y + geometry.height * 0.88,
            ),
        ],
        "flowChartMagneticTape" => {
            let hole = BoxGeometry {
                x: x + geometry.width / 3.0,
                y: y + geometry.height / 3.0,
                width: geometry.width / 3.0,
                height: geometry.height / 3.0,
                transform: None,
            };
            vec![shape_path_data("ellipse", hole)]
        }
        _ => Vec::new(),
    }
}

fn flowchart_document_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let right = x + geometry.width;
    let top_bottom = y + geometry.height * 17_322.0 / 21_600.0;
    let wave_end = y + geometry.height * 20_172.0 / 21_600.0;
    let wave_control = y + geometry.height * 23_922.0 / 21_600.0;
    format!(
        "F1 M {},{} L {},{} {},{} C {},{} {},{} {},{} Z",
        number(x),
        number(y),
        number(right),
        number(y),
        number(right),
        number(top_bottom),
        number(x + geometry.width / 2.0),
        number(top_bottom),
        number(x + geometry.width / 2.0),
        number(wave_control),
        number(x),
        number(wave_end)
    )
}

fn flowchart_multidocument_front_path(geometry: BoxGeometry) -> String {
    flowchart_document_path(BoxGeometry {
        x: geometry.x + geometry.width * 0.15,
        y: geometry.y + geometry.height * 0.20,
        width: geometry.width * 0.80,
        height: geometry.height * 0.70,
        transform: None,
    })
}

fn flowchart_display_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    let left = x + width / 6.0;
    let cap_center = x + width * 5.0 / 6.0;
    let center_y = y + height / 2.0;
    let bottom = y + height;
    let k = 0.552_284_749_8;
    let cap_rx = width / 6.0;
    let cap_ry = height / 2.0;
    format!(
        "F1 M {},{} L {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} L {},{} Z",
        number(x),
        number(center_y),
        number(left),
        number(y),
        number(cap_center),
        number(y),
        number(cap_center + cap_rx * k),
        number(y),
        number(x + width),
        number(center_y - cap_ry * k),
        number(x + width),
        number(center_y),
        number(x + width),
        number(center_y + cap_ry * k),
        number(cap_center + cap_rx * k),
        number(bottom),
        number(cap_center),
        number(bottom),
        number(left),
        number(bottom)
    )
}

fn flowchart_horizontal_cylinder_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    let right = x + width;
    let center_x = x + width / 2.0;
    let top_ellipse_y = y + height / 6.0;
    let bottom_ellipse_y = y + height * 5.0 / 6.0;
    let bottom = y + height;
    let k = 0.552_284_749_8;
    let ry = height / 6.0;
    format!(
        "F1 M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} L {},{} Z",
        number(x),
        number(top_ellipse_y),
        number(x),
        number(top_ellipse_y - ry * k),
        number(center_x - width / 2.0 * k),
        number(y),
        number(center_x),
        number(y),
        number(center_x + width / 2.0 * k),
        number(y),
        number(right),
        number(top_ellipse_y - ry * k),
        number(right),
        number(top_ellipse_y),
        number(right),
        number(bottom_ellipse_y),
        number(right),
        number(bottom_ellipse_y + ry * k),
        number(center_x + width / 2.0 * k),
        number(bottom),
        number(center_x),
        number(bottom),
        number(center_x - width / 2.0 * k),
        number(bottom),
        number(x),
        number(bottom_ellipse_y + ry * k),
        number(x),
        number(bottom_ellipse_y),
        number(x),
        number(top_ellipse_y)
    )
}

fn flowchart_vertical_cylinder_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    let right = x + width;
    let bottom = y + height;
    let center_y = y + height / 2.0;
    let left_cap_x = x + width / 6.0;
    let right_cap_x = x + width * 5.0 / 6.0;
    let k = 0.552_284_749_8;
    let rx = width / 6.0;
    let ry = height / 2.0;
    format!(
        "F1 M {},{} L {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z",
        number(left_cap_x),
        number(y),
        number(right_cap_x),
        number(y),
        number(right_cap_x + rx * k),
        number(y),
        number(right),
        number(center_y - ry * k),
        number(right),
        number(center_y),
        number(right),
        number(center_y + ry * k),
        number(right_cap_x + rx * k),
        number(bottom),
        number(right_cap_x),
        number(bottom),
        number(left_cap_x),
        number(bottom),
        number(left_cap_x - rx * k),
        number(bottom),
        number(x),
        number(center_y + ry * k),
        number(x),
        number(center_y),
        number(x),
        number(center_y - ry * k),
        number(left_cap_x - rx * k),
        number(y),
        number(left_cap_x),
        number(y)
    )
}

fn flowchart_online_storage_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    let right = x + width;
    let bottom = y + height;
    let left_cap_x = x + width / 6.0;
    let center_y = y + height / 2.0;
    let k = 0.552_284_749_8;
    let rx = width / 6.0;
    let ry = height / 2.0;
    format!(
        "F1 M {},{} L {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z",
        number(left_cap_x),
        number(y),
        number(right),
        number(y),
        number(right),
        number(bottom),
        number(left_cap_x),
        number(bottom),
        number(left_cap_x - rx * k),
        number(bottom),
        number(x),
        number(center_y + ry * k),
        number(x),
        number(center_y),
        number(x),
        number(center_y - ry * k),
        number(left_cap_x - rx * k),
        number(y),
        number(left_cap_x),
        number(y)
    )
}

fn flowchart_punched_tape_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    let right = x + width;
    let top = y + height / 10.0;
    let lower_top = y + height * 9.0 / 10.0;
    let lower_wave = y + height * 4.0 / 5.0;
    format!(
        "F1 M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z",
        number(x),
        number(top),
        number(x + width / 4.0),
        number(y),
        number(x + width / 4.0),
        number(y + height / 5.0),
        number(x + width / 2.0),
        number(top),
        number(x + width * 3.0 / 4.0),
        number(y),
        number(x + width * 3.0 / 4.0),
        number(y + height / 5.0),
        number(right),
        number(top),
        number(right),
        number(lower_top),
        number(x + width * 3.0 / 4.0),
        number(y + height),
        number(x + width * 3.0 / 4.0),
        number(lower_wave),
        number(x + width / 2.0),
        number(lower_top),
        number(x + width / 4.0),
        number(y + height),
        number(x + width / 4.0),
        number(lower_wave),
        number(x),
        number(lower_top)
    )
}

fn flowchart_terminator_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    // Default DrawingML geometry: rx = 3475/21600 of width, ry = half-height.
    let rx = width * 3475.0 / 21_600.0;
    let ry = height / 2.0;
    let k = 0.552_284_749_8;
    format!(
        "F1 M {},{} L {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} Z",
        number(x + rx),
        number(y),
        number(x + width - rx),
        number(y),
        number(x + width - rx + rx * k),
        number(y),
        number(x + width),
        number(y + ry - ry * k),
        number(x + width),
        number(y + ry),
        number(x + width),
        number(y + height - ry),
        number(x + width),
        number(y + height - ry + ry * k),
        number(x + width - rx + rx * k),
        number(y + height),
        number(x + width - rx),
        number(y + height),
        number(x + rx),
        number(y + height),
        number(x + rx - rx * k),
        number(y + height),
        number(x),
        number(y + height - ry + ry * k),
        number(x),
        number(y + height - ry),
        number(x),
        number(y + ry),
        number(x),
        number(y + ry - ry * k),
        number(x + rx - rx * k),
        number(y),
        number(x + rx),
        number(y)
    )
}

fn flowchart_delay_path(geometry: BoxGeometry) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    // The default preset uses an elliptical right cap with half-frame radii.
    let radius_x = width / 2.0;
    let radius_y = height / 2.0;
    let k = 0.552_284_749_8;
    format!(
        "F1 M {},{} L {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} L {},{} Z",
        number(x),
        number(y),
        number(x + radius_x),
        number(y),
        number(x + radius_x + radius_x * k),
        number(y),
        number(x + width),
        number(y + radius_y - radius_y * k),
        number(x + width),
        number(y + radius_y),
        number(x + width),
        number(y + radius_y + radius_y * k),
        number(x + radius_x + radius_x * k),
        number(y + height),
        number(x + radius_x),
        number(y + height),
        number(x),
        number(y + height)
    )
}

fn shape_polygon_path(geometry: BoxGeometry, points: &[(f64, f64)]) -> String {
    let Some((first_x, first_y)) = points.first() else {
        return String::new();
    };
    let mut path = format!(
        "F1 M {},{}",
        number(geometry.x + geometry.width * *first_x),
        number(geometry.y + geometry.height * *first_y)
    );
    for (x, y) in points.iter().skip(1) {
        path.push_str(&format!(
            " L {},{}",
            number(geometry.x + geometry.width * *x),
            number(geometry.y + geometry.height * *y)
        ));
    }
    path.push_str(" Z");
    path
}

fn regular_polygon_path(geometry: BoxGeometry, sides: usize, rotation: f64) -> String {
    let points: Vec<_> = (0..sides)
        .map(|index| {
            let angle = rotation + std::f64::consts::TAU * index as f64 / sides as f64;
            (0.5 + 0.5 * angle.cos(), 0.5 + 0.5 * angle.sin())
        })
        .collect();
    shape_polygon_path(geometry, &points)
}

fn star_path(geometry: BoxGeometry, points: usize, inner_radius: f64) -> String {
    let mut vertices = Vec::with_capacity(points * 2);
    for index in 0..points * 2 {
        let radius = if index % 2 == 0 { 0.5 } else { inner_radius };
        let angle =
            -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * index as f64 / points as f64;
        vertices.push((0.5 + radius * angle.cos(), 0.5 + radius * angle.sin()));
    }
    shape_polygon_path(geometry, &vertices)
}

fn heart_path(geometry: BoxGeometry) -> String {
    let point = |x: f64, y: f64| {
        (
            number(geometry.x + geometry.width * x),
            number(geometry.y + geometry.height * y),
        )
    };
    let (x0, y0) = point(0.5, 0.28);
    let (x1, y1) = point(0.28, 0.02);
    let (x2, y2) = point(0.02, 0.08);
    let (x3, y3) = point(0.02, 0.32);
    let (x4, y4) = point(0.02, 0.58);
    let (x5, y5) = point(0.28, 0.82);
    let (x6, y6) = point(0.5, 1.0);
    let (x7, y7) = point(0.72, 0.82);
    let (x8, y8) = point(0.98, 0.58);
    let (x9, y9) = point(0.98, 0.32);
    let (x10, y10) = point(0.98, 0.08);
    let (x11, y11) = point(0.72, 0.02);
    format!(
        "F1 M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z",
        x0,
        y0,
        x1,
        y1,
        x2,
        y2,
        x3,
        y3,
        x4,
        y4,
        x5,
        y5,
        x6,
        y6,
        x7,
        y7,
        x8,
        y8,
        x9,
        y9,
        x10,
        y10,
        x11,
        y11,
        x0,
        y0
    )
}

fn rounded_rectangle_path(geometry: BoxGeometry, radius_fraction: f64) -> String {
    let x = geometry.x;
    let y = geometry.y;
    let width = geometry.width;
    let height = geometry.height;
    let radius = (width.min(height) * radius_fraction.clamp(0.0, 0.5)).max(0.0);
    let control = radius * 0.552_284_749_8;
    format!(
        "F1 M {},{} L {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} L {},{} C {},{} {},{} {},{} Z",
        number(x + radius),
        number(y),
        number(x + width - radius),
        number(y),
        number(x + width - radius + control),
        number(y),
        number(x + width),
        number(y + radius - control),
        number(x + width),
        number(y + radius),
        number(x + width),
        number(y + height - radius),
        number(x + width),
        number(y + height - radius + control),
        number(x + width - radius + control),
        number(y + height),
        number(x + width - radius),
        number(y + height),
        number(x + radius),
        number(y + height),
        number(x + radius - control),
        number(y + height),
        number(x),
        number(y + height - radius + control),
        number(x),
        number(y + height - radius),
        number(x),
        number(y + radius),
        number(x),
        number(y + radius - control),
        number(x + radius - control),
        number(y),
        number(x + radius),
        number(y)
    )
}

fn render_shape_outline(
    page: &mut String,
    preset: &str,
    geometry: BoxGeometry,
    border: &TableBorder,
    adjustments: &HashMap<String, f64>,
    line_join: ShapeLineJoin,
    custom_path: Option<&str>,
) -> Result<()> {
    if let Some(data) = custom_path {
        let dash_array = border
            .dash_array
            .as_ref()
            .map(|array| format!(" StrokeDashArray=\"{array}\""))
            .unwrap_or_default();
        let dash_cap = border
            .dash_cap
            .map(|cap| format!(" StrokeDashCap=\"{cap}\""))
            .unwrap_or_default();
        page.push_str("<Path Data=\"");
        escape_into(page, data);
        page.push_str("\" Stroke=\"");
        escape_into(page, &border.color);
        page.push_str("\" StrokeThickness=\"");
        page.push_str(&number(border.thickness));
        page.push('"');
        append_shape_line_join(page, line_join);
        page.push_str(&dash_array);
        page.push_str(&dash_cap);
        page.push_str("/>");
        if page.len() > MAX_FIXED_PAGE_BYTES {
            return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
        }
        return Ok(());
    }
    for (offset, weight) in compound_line_components(border.compound) {
        let mut component = geometry;
        let offset = offset * border.thickness;
        let thickness = weight * border.thickness;
        if matches!(
            preset,
            "line"
                | "lineInv"
                | "bentConnector2"
                | "bentConnector3"
                | "bentConnector4"
                | "bentConnector5"
                | "curvedConnector2"
                | "curvedConnector3"
                | "curvedConnector4"
                | "curvedConnector5"
        ) {
            let direction_y = if preset == "lineInv" {
                -geometry.height
            } else if preset != "line" {
                0.0
            } else {
                geometry.height
            };
            let length = geometry.width.hypot(direction_y);
            if length > f64::EPSILON {
                component.x += -direction_y / length * offset;
                component.y += geometry.width / length * offset;
            }
        } else {
            component.x += offset;
            component.y += offset;
            component.width -= 2.0 * offset;
            component.height -= 2.0 * offset;
            if component.width <= 0.0 || component.height <= 0.0 {
                continue;
            }
        }
        let dash_array = border
            .dash_array
            .as_ref()
            .map(|array| format!(" StrokeDashArray=\"{array}\""))
            .unwrap_or_default();
        let dash_cap = border
            .dash_cap
            .map(|cap| format!(" StrokeDashCap=\"{cap}\""))
            .unwrap_or_default();
        page.push_str("<Path Data=\"");
        escape_into(
            page,
            &shape_path_data_with_adjustments(preset, component, adjustments),
        );
        page.push_str("\" Stroke=\"");
        escape_into(page, &border.color);
        page.push_str("\" StrokeThickness=\"");
        page.push_str(&number(thickness));
        page.push('"');
        append_shape_line_join(page, line_join);
        page.push_str(&dash_array);
        page.push_str(&dash_cap);
        page.push_str("/>");
        if page.len() > MAX_FIXED_PAGE_BYTES {
            return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
        }
    }
    let connector = matches!(
        preset,
        "line"
            | "lineInv"
            | "bentConnector2"
            | "bentConnector3"
            | "bentConnector4"
            | "bentConnector5"
            | "curvedConnector2"
            | "curvedConnector3"
            | "curvedConnector4"
            | "curvedConnector5"
    );
    if connector {
        let (start_x, start_y, end_x, end_y) = if preset == "lineInv" {
            (
                geometry.x,
                geometry.y + geometry.height,
                geometry.x + geometry.width,
                geometry.y,
            )
        } else {
            (
                geometry.x,
                geometry.y,
                geometry.x + geometry.width,
                geometry.y + geometry.height,
            )
        };
        let endpoint_length = (end_x - start_x).hypot(end_y - start_y);
        if endpoint_length <= f64::EPSILON {
            return Ok(());
        }
        let (head_inward_x, head_inward_y, tail_inward_x, tail_inward_y) = match preset {
            "bentConnector2" | "bentConnector4" | "curvedConnector2" | "curvedConnector4" => {
                (1.0, 0.0, 0.0, -1.0)
            }
            "bentConnector3" | "bentConnector5" | "curvedConnector3" | "curvedConnector5" => {
                (1.0, 0.0, -1.0, 0.0)
            }
            _ => (
                (end_x - start_x) / endpoint_length,
                (end_y - start_y) / endpoint_length,
                (start_x - end_x) / endpoint_length,
                (start_y - end_y) / endpoint_length,
            ),
        };
        if let Some(end) = border.head_end {
            render_shape_line_end(
                page,
                end,
                border,
                start_x,
                start_y,
                head_inward_x,
                head_inward_y,
            )?;
        }
        if let Some(end) = border.tail_end {
            render_shape_line_end(
                page,
                end,
                border,
                end_x,
                end_y,
                tail_inward_x,
                tail_inward_y,
            )?;
        }
    }
    Ok(())
}

fn render_shape_line_end(
    page: &mut String,
    end: LineEnd,
    border: &TableBorder,
    tip_x: f64,
    tip_y: f64,
    inward_x: f64,
    inward_y: f64,
) -> Result<()> {
    let basis = |along: f64, across: f64| {
        (
            tip_x + inward_x * along - inward_y * across,
            tip_y + inward_y * along + inward_x * across,
        )
    };
    let length = (border.thickness.max(1.0) * end.length_scale).clamp(1.0, 48.0);
    let width = (border.thickness.max(1.0) * end.width_scale).clamp(1.0, 48.0);
    let half = width / 2.0;
    if let LineEndKind::Arrow = end.kind {
        let (left_x, left_y) = basis(length, -half);
        let (right_x, right_y) = basis(length, half);
        page.push_str(&format!(
            "<Path Data=\"M {},{} L {},{} L {},{}\" Stroke=\"{}\" StrokeThickness=\"{}\" StrokeLineJoin=\"Round\" Fill=\"Transparent\"/>",
            number(left_x), number(left_y), number(tip_x), number(tip_y),
            number(right_x), number(right_y), border.color,
            number((border.thickness * 1.25).clamp(0.5, 16.0))
        ));
    } else {
        let data = match end.kind {
            LineEndKind::Triangle => {
                let (left_x, left_y) = basis(length, -half);
                let (right_x, right_y) = basis(length, half);
                format!(
                    "M {},{} L {},{} L {},{} Z",
                    number(tip_x),
                    number(tip_y),
                    number(left_x),
                    number(left_y),
                    number(right_x),
                    number(right_y)
                )
            }
            LineEndKind::Stealth => {
                let (left_x, left_y) = basis(length, -half);
                let (notch_x, notch_y) = basis(length * 0.48, 0.0);
                let (right_x, right_y) = basis(length, half);
                format!(
                    "M {},{} L {},{} L {},{} L {},{} Z",
                    number(tip_x),
                    number(tip_y),
                    number(left_x),
                    number(left_y),
                    number(notch_x),
                    number(notch_y),
                    number(right_x),
                    number(right_y)
                )
            }
            LineEndKind::Diamond => {
                let (middle_left_x, middle_left_y) = basis(length * 0.5, -half);
                let (base_x, base_y) = basis(length, 0.0);
                let (middle_right_x, middle_right_y) = basis(length * 0.5, half);
                format!(
                    "M {},{} L {},{} L {},{} L {},{} Z",
                    number(tip_x),
                    number(tip_y),
                    number(middle_left_x),
                    number(middle_left_y),
                    number(base_x),
                    number(base_y),
                    number(middle_right_x),
                    number(middle_right_y)
                )
            }
            LineEndKind::Oval => {
                let k = 0.552_284_749_8;
                let center = length * 0.5;
                let radius = length * 0.5;
                let (x0, y0) = basis(center + radius, 0.0);
                let (x1, y1) = basis(center + radius, k * half);
                let (x2, y2) = basis(center + k * radius, half);
                let (x3, y3) = basis(center, half);
                let (x4, y4) = basis(center - k * radius, half);
                let (x5, y5) = basis(center - radius, k * half);
                let (x6, y6) = basis(center - radius, 0.0);
                let (x7, y7) = basis(center - radius, -k * half);
                let (x8, y8) = basis(center - k * radius, -half);
                let (x9, y9) = basis(center, -half);
                let (x10, y10) = basis(center + k * radius, -half);
                let (x11, y11) = basis(center + radius, -k * half);
                format!(
                    "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z",
                    number(x0),
                    number(y0),
                    number(x1),
                    number(y1),
                    number(x2),
                    number(y2),
                    number(x3),
                    number(y3),
                    number(x4),
                    number(y4),
                    number(x5),
                    number(y5),
                    number(x6),
                    number(y6),
                    number(x7),
                    number(y7),
                    number(x8),
                    number(y8),
                    number(x9),
                    number(y9),
                    number(x10),
                    number(y10),
                    number(x11),
                    number(y11),
                    number(x0),
                    number(y0)
                )
            }
            LineEndKind::Arrow => unreachable!("open arrow rendered above"),
        };
        page.push_str("<Path Data=\"");
        escape_into(page, &data);
        page.push_str("\" Fill=\"");
        escape_into(page, &border.color);
        page.push_str("\"/>");
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn relationship_embed_id<'a, 'input>(node: Node<'a, 'input>) -> Option<&'a str> {
    node.attribute((OFFICE_REL, "embed"))
        .or_else(|| node.attribute((STRICT_OFFICE_REL, "embed")))
}

fn picture_relationship_ids<'a, 'input>(shape: Node<'a, 'input>) -> [Option<&'a str>; 2] {
    let svg = shape
        .descendants()
        .find(|node| {
            node.tag_name().name() == "svgBlip"
                && node.tag_name().namespace() == Some(OFFICE_SVG_NS)
        })
        .and_then(relationship_embed_id);
    let raster = shape
        .descendants()
        .find(|node| is_drawing_node(*node, "blip"))
        .and_then(relationship_embed_id);
    [svg, raster]
}

fn image_path_is_svg(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("svg"))
}

fn rasterize_picture_resource(
    bytes: &[u8],
    svg: bool,
    available_svg_pixels: usize,
) -> Result<(String, Vec<u8>, u32, u32, usize)> {
    if svg {
        let raster = crate::svg_image::rasterize(
            bytes,
            crate::svg_image::MAX_SVG_SIDE,
            crate::svg_image::MAX_SVG_SIDE,
            available_svg_pixels.min(crate::svg_image::MAX_SVG_PIXELS),
        )?;
        let (width, height) = raster.dimensions();
        let rendered_pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or("A PowerPoint SVG image dimensions overflow")?;
        let mut png = IoCursor::new(Vec::new());
        DynamicImage::ImageLuma8(raster).write_to(&mut png, ImageFormat::Png)?;
        let bytes = png.into_inner();
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err("A PowerPoint SVG raster exceeds the image byte limit".into());
        }
        return Ok(("png".into(), bytes, width, height, rendered_pixels));
    }

    let extension = raster_image_extension(bytes)
        .ok_or("A PowerPoint picture is not a supported raster or SVG image")?;
    let (width, height) = image_dimensions(bytes)?;
    Ok((extension.into(), bytes.to_vec(), width, height, 0))
}

fn render_picture<R: Read + Seek>(
    shape: Node<'_, '_>,
    rels: &BTreeMap<String, Relationship>,
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    resources: &mut HashMap<String, PictureResource>,
    total_image_bytes: &mut usize,
    total_svg_pixels: &mut usize,
    page_width: f64,
    page_height: f64,
    page: &mut String,
    glyphs: &mut usize,
) -> Result<()> {
    let mut resource_target = None;
    for (relation_id, svg_relation) in picture_relationship_ids(shape)
        .into_iter()
        .zip([true, false])
    {
        let Some(relation_id) = relation_id else {
            continue;
        };
        let Some(relation) = rels
            .get(relation_id)
            .filter(|rel| rel.kind.ends_with("/image") && !rel.external)
        else {
            continue;
        };
        if resources.contains_key(&relation.target) {
            resource_target = Some(relation.target.clone());
            break;
        }
        if resources.len() >= MAX_IMAGES {
            continue;
        }
        let Some(entry_index) = parts.get(&relation.target).copied() else {
            continue;
        };
        let svg = svg_relation || image_path_is_svg(&relation.target);
        let input_limit = if svg {
            crate::svg_image::MAX_SVG_BYTES
        } else {
            MAX_IMAGE_BYTES
        };
        let Ok(input) = read_index(zip, entry_index, input_limit) else {
            continue;
        };
        let svg_pixel_budget = MAX_TOTAL_SVG_PIXELS.saturating_sub(*total_svg_pixels);
        let Ok((extension, bytes, width, height, rendered_pixels)) =
            rasterize_picture_resource(&input, svg, svg_pixel_budget)
        else {
            continue;
        };
        let additional_bytes = if svg {
            input
                .len()
                .checked_add(bytes.len())
                .ok_or("The PowerPoint picture size overflows")?
        } else {
            bytes.len()
        };
        let next_total = total_image_bytes
            .checked_add(additional_bytes)
            .ok_or("The PowerPoint picture size overflows")?;
        let next_svg_pixels = total_svg_pixels
            .checked_add(rendered_pixels)
            .ok_or("The PowerPoint SVG pixel count overflows")?;
        if next_total > MAX_TOTAL_IMAGE_BYTES || next_svg_pixels > MAX_TOTAL_SVG_PIXELS {
            continue;
        }
        let package_path = format!(
            "Documents/1/Resources/image-{}.{}",
            resources.len() + 1,
            extension
        );
        resources.insert(
            relation.target.clone(),
            PictureResource {
                package_path,
                bytes,
                width,
                height,
            },
        );
        *total_image_bytes = next_total;
        *total_svg_pixels = next_svg_pixels;
        resource_target = Some(relation.target.clone());
        break;
    }
    let Some(resource_target) = resource_target else {
        return Ok(());
    };
    let Some(resource) = resources.get(&resource_target) else {
        return Ok(());
    };
    let Some(geometry) = shape_geometry(shape, page_width, page_height) else {
        return Ok(());
    };
    let src_rect = shape
        .descendants()
        .find(|node| is_drawing_node(*node, "srcRect"));
    let crop = src_rect.map(crop_rect).unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let view_x = f64::from(resource.width) * crop[0];
    let view_y = f64::from(resource.height) * crop[1];
    let view_w = f64::from(resource.width) * crop[2];
    let view_h = f64::from(resource.height) * crop[3];
    if view_w <= 0.0 || view_h <= 0.0 {
        return Ok(());
    }
    page.push_str("<Path Data=\"");
    page.push_str(&rect_path(geometry));
    page.push('"');
    if let Some(transform) = geometry.transform {
        page.push_str(" RenderTransform=\"");
        page.push_str(&matrix_text(transform));
        page.push('"');
    }
    page.push_str("><Path.Fill><ImageBrush ImageSource=\"");
    let relative_resource =
        relative_package_path("Documents/1/Pages/1.fpage", &resource.package_path);
    escape_into(page, &relative_resource);
    page.push_str("\" Viewbox=\"");
    page.push_str(&format!(
        "{},{},{},{}",
        number(view_x),
        number(view_y),
        number(view_w),
        number(view_h)
    ));
    page.push_str("\" ViewboxUnits=\"Absolute\" Viewport=\"");
    page.push_str(&format!(
        "{},{},{},{}",
        number(geometry.x),
        number(geometry.y),
        number(geometry.width),
        number(geometry.height)
    ));
    page.push_str("\" ViewportUnits=\"Absolute\" Stretch=\"Fill\"/></Path.Fill></Path>");
    if let Some(description) = picture_description(shape) {
        append_picture_description(page, glyphs, geometry, &description)?;
    }
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn picture_description(shape: Node<'_, '_>) -> Option<String> {
    let properties = shape
        .descendants()
        .find(|node| is_presentation_node(*node, "cNvPr"))?;
    let value = properties
        .attribute("descr")
        .filter(|value| !value.trim().is_empty())
        .or_else(|| properties.attribute("title"))?;
    let description = value
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_PICTURE_DESCRIPTION_CHARS)
        .collect::<String>();
    (!description.trim().is_empty()).then_some(description)
}

fn append_picture_description(
    page: &mut String,
    glyphs: &mut usize,
    geometry: BoxGeometry,
    description: &str,
) -> Result<()> {
    let description = description
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_PICTURE_DESCRIPTION_CHARS)
        .collect::<String>();
    if description.trim().is_empty() {
        return Ok(());
    }
    *glyphs += 1;
    if *glyphs > 10_000 {
        return Err("A PowerPoint slide contains too many positioned text runs".into());
    }
    page.push_str("<Glyphs OriginX=\"");
    page.push_str(&number(geometry.x));
    page.push_str("\" OriginY=\"");
    page.push_str(&number(geometry.y + 12.0_f64.min(geometry.height)));
    page.push_str("\" FontRenderingEmSize=\"12\" Fill=\"#FF000000\" Opacity=\"0\"");
    if let Some(transform) = geometry.transform {
        page.push_str(" RenderTransform=\"");
        page.push_str(&matrix_text(transform));
        page.push('"');
    }
    page.push_str(" UnicodeString=\"");
    escape_into(page, &description);
    page.push_str("\"/>");
    if page.len() > MAX_FIXED_PAGE_BYTES {
        return Err("A PowerPoint slide exceeds the 2 MiB fixed-page limit".into());
    }
    Ok(())
}

fn image_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    let reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let (width, height) = reader.into_dimensions()?;
    if !crate::comic::image_dimensions_valid(width, height) {
        return Err("A PowerPoint image exceeds Reader's decoded image limits".into());
    }
    Ok((width, height))
}

fn crop_rect(node: Node<'_, '_>) -> [f64; 4] {
    let part = |name| {
        node.attribute(name)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .unwrap_or(0.0)
            / 100_000.0
    };
    let left = part("l").clamp(0.0, 0.95);
    let top = part("t").clamp(0.0, 0.95);
    let right = part("r").clamp(0.0, 0.95);
    let bottom = part("b").clamp(0.0, 0.95);
    if left + right >= 1.0 || top + bottom >= 1.0 {
        [0.0, 0.0, 1.0, 1.0]
    } else {
        [left, top, 1.0 - left - right, 1.0 - top - bottom]
    }
}

fn group_transform(group: Node<'_, '_>) -> Option<[f64; 6]> {
    let transform = group
        .children()
        .find(|node| is_presentation_node(*node, "grpSpPr"))?
        .children()
        .find(|node| is_drawing_node(*node, "xfrm"))?;
    let off = transform
        .children()
        .find(|node| is_drawing_node(*node, "off"))?;
    let ext = transform
        .children()
        .find(|node| is_drawing_node(*node, "ext"))?;
    let child_off = transform
        .children()
        .find(|node| is_drawing_node(*node, "chOff"))?;
    let child_ext = transform
        .children()
        .find(|node| is_drawing_node(*node, "chExt"))?;
    let x = emu_attr(off, "x")? / EMU_PER_PIXEL;
    let y = emu_attr(off, "y")? / EMU_PER_PIXEL;
    let width = emu_attr(ext, "cx")? / EMU_PER_PIXEL;
    let height = emu_attr(ext, "cy")? / EMU_PER_PIXEL;
    let child_x = emu_attr(child_off, "x")? / EMU_PER_PIXEL;
    let child_y = emu_attr(child_off, "y")? / EMU_PER_PIXEL;
    let child_width = emu_attr(child_ext, "cx")? / EMU_PER_PIXEL;
    let child_height = emu_attr(child_ext, "cy")? / EMU_PER_PIXEL;
    if [
        x,
        y,
        width,
        height,
        child_x,
        child_y,
        child_width,
        child_height,
    ]
    .iter()
    .any(|value| value.abs() > MAX_SLIDE_EMU * 4.0 / EMU_PER_PIXEL)
        || width <= 0.0
        || height <= 0.0
        || child_width <= 0.0
        || child_height <= 0.0
    {
        return None;
    }
    let scale_x = width / child_width;
    let scale_y = height / child_height;
    if !(1.0 / MAX_GROUP_SCALE..=MAX_GROUP_SCALE).contains(&scale_x)
        || !(1.0 / MAX_GROUP_SCALE..=MAX_GROUP_SCALE).contains(&scale_y)
    {
        return None;
    }

    let mut matrix = [
        scale_x,
        0.0,
        0.0,
        scale_y,
        -child_x * scale_x,
        -child_y * scale_y,
    ];
    let flip_x = transform.attribute("flipH").is_some_and(parse_on_off);
    let flip_y = transform.attribute("flipV").is_some_and(parse_on_off);
    if flip_x || flip_y {
        matrix = compose_affine(
            [
                if flip_x { -1.0 } else { 1.0 },
                0.0,
                0.0,
                if flip_y { -1.0 } else { 1.0 },
                if flip_x { width } else { 0.0 },
                if flip_y { height } else { 0.0 },
            ],
            matrix,
        );
    }
    let rotation = if let Some(raw) = transform.attribute("rot") {
        let value = raw.parse::<f64>().ok()?;
        if !value.is_finite() || value.abs() > 21_600_000.0 {
            return None;
        }
        value / 60_000.0 * std::f64::consts::PI / 180.0
    } else {
        0.0
    };
    if rotation.abs() >= 0.000_001 {
        let cos = rotation.cos();
        let sin = rotation.sin();
        let cx = width / 2.0;
        let cy = height / 2.0;
        matrix = compose_affine(
            [
                cos,
                sin,
                -sin,
                cos,
                cx - cos * cx + sin * cy,
                cy - sin * cx - cos * cy,
            ],
            matrix,
        );
    }
    Some(compose_affine([1.0, 0.0, 0.0, 1.0, x, y], matrix))
}

/// Read bounded DrawingML alpha modulation. A Canvas applies one opacity to the
/// composited visual, including overlapping fill, outline, and text content.
fn alpha_modulation(effects: Node<'_, '_>) -> Option<f64> {
    let alpha = effects
        .children()
        .find(|node| is_drawing_node(*node, "alphaModFix"))?;
    let amount = alpha
        .attribute("amt")
        .map_or(Some(100_000.0), |value| value.parse::<f64>().ok())?;
    (amount.is_finite() && (0.0..=100_000.0).contains(&amount)).then_some(amount / 100_000.0)
}

fn group_alpha_modulation(group: Node<'_, '_>) -> Option<f64> {
    let group_properties = group
        .children()
        .find(|node| is_presentation_node(*node, "grpSpPr"))?;
    let effects = group_properties
        .children()
        .find(|node| is_drawing_node(*node, "effectLst"))?;
    alpha_modulation(effects)
}

fn drawing_visual_alpha_modulation(shape: Node<'_, '_>) -> Option<f64> {
    let shape_properties = shape
        .children()
        .find(|node| is_presentation_node(*node, "spPr"))?;
    let effects = shape_properties
        .children()
        .find(|node| is_drawing_node(*node, "effectLst"))?;
    alpha_modulation(effects)
}

fn compose_affine(outer: [f64; 6], inner: [f64; 6]) -> [f64; 6] {
    let [a1, b1, c1, d1, e1, f1] = outer;
    let [a2, b2, c2, d2, e2, f2] = inner;
    [
        a1 * a2 + c1 * b2,
        b1 * a2 + d1 * b2,
        a1 * c2 + c1 * d2,
        b1 * c2 + d1 * d2,
        a1 * e2 + c1 * f2 + e1,
        b1 * e2 + d1 * f2 + f1,
    ]
}

fn shape_geometry(shape: Node<'_, '_>, page_width: f64, page_height: f64) -> Option<BoxGeometry> {
    let transform = shape
        .children()
        .find(|node| is_presentation_node(*node, "spPr"))
        .or_else(|| {
            shape
                .children()
                .find(|node| is_presentation_node(*node, "grpSpPr"))
        })
        .or_else(|| {
            shape
                .children()
                .find(|node| is_presentation_node(*node, "xfrm"))
        })?
        .children()
        .find(|node| is_drawing_node(*node, "xfrm"))?;
    let off = transform
        .children()
        .find(|node| is_drawing_node(*node, "off"))?;
    let ext = transform
        .children()
        .find(|node| is_drawing_node(*node, "ext"))?;
    let x = emu_attr(off, "x")?;
    let y = emu_attr(off, "y")?;
    let width = emu_attr(ext, "cx")?;
    let height = emu_attr(ext, "cy")?;
    let line_geometry = shape
        .children()
        .find(|node| is_presentation_node(*node, "spPr"))
        .and_then(|properties| {
            properties
                .children()
                .find(|node| is_drawing_node(*node, "prstGeom"))
        })
        .and_then(|geometry| geometry.attribute("prst"))
        .is_some_and(|preset| matches!(preset, "line" | "lineInv" | "straightConnector1"));
    let valid_size = if line_geometry {
        width >= 0.0 && height >= 0.0 && (width > 0.0 || height > 0.0)
    } else {
        width > 0.0 && height > 0.0
    };
    if !valid_size
        || [x, y, width, height]
            .iter()
            .any(|value| value.abs() > MAX_SLIDE_EMU * 4.0)
    {
        return None;
    }
    let (x, y, width, height) = (
        x / EMU_PER_PIXEL,
        y / EMU_PER_PIXEL,
        width / EMU_PER_PIXEL,
        height / EMU_PER_PIXEL,
    );
    let angle = transform
        .attribute("rot")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        / 60_000.0
        * std::f64::consts::PI
        / 180.0;
    let flip_x = transform.attribute("flipH").is_some_and(parse_on_off);
    let flip_y = transform.attribute("flipV").is_some_and(parse_on_off);
    let transform = if angle.abs() < 0.000_001 && !flip_x && !flip_y {
        None
    } else {
        let sx = if flip_x { -1.0 } else { 1.0 };
        let sy = if flip_y { -1.0 } else { 1.0 };
        let cos = angle.cos();
        let sin = angle.sin();
        let a = cos * sx;
        let b = sin * sx;
        let c = -sin * sy;
        let d = cos * sy;
        let cx = x + width / 2.0;
        let cy = y + height / 2.0;
        Some([a, b, c, d, cx - a * cx - c * cy, cy - b * cx - d * cy])
    };
    let _ = (page_width, page_height);
    Some(BoxGeometry {
        x,
        y,
        width,
        height,
        transform,
    })
}

fn inset(body: Node<'_, '_>, name: &str, default_emu: f64) -> f64 {
    body.attribute(name)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0 && *value <= MAX_SLIDE_EMU)
        .unwrap_or(default_emu)
        / EMU_PER_PIXEL
}

fn drawing_alignment(properties: Option<Node<'_, '_>>) -> Option<String> {
    let value = properties?.attribute("algn")?;
    matches!(
        value,
        "l" | "ctr" | "r" | "just" | "justLow" | "dist" | "thaiDist"
    )
    .then(|| value.to_owned())
}

fn drawing_spacing_spec(
    paragraph_properties: Option<Node<'_, '_>>,
    name: &str,
) -> Option<DrawingSpacing> {
    let spacing = paragraph_properties?
        .children()
        .find(|node| is_drawing_node(*node, name))?;
    if let Some(value) = spacing
        .children()
        .find(|node| is_drawing_node(*node, "spcPts"))
        .and_then(|node| node.attribute("val"))
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
    {
        return Some(DrawingSpacing::Points(value));
    }
    let value = spacing
        .children()
        .find(|node| is_drawing_node(*node, "spcPct"))?
        .attribute("val")?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())?;
    Some(DrawingSpacing::Percent(value))
}

fn drawing_spacing(
    paragraph_properties: Option<Node<'_, '_>>,
    name: &str,
    font_size: f64,
) -> Option<f64> {
    drawing_spacing_spec(paragraph_properties, name).map(|spacing| spacing.resolve(font_size))
}

fn drawing_bullet_size(properties: Option<Node<'_, '_>>) -> Option<DrawingBulletSize> {
    let size = properties?.children().find(|node| {
        is_drawing_node(*node, "buSzTx")
            || is_drawing_node(*node, "buSzPct")
            || is_drawing_node(*node, "buSzPts")
    })?;
    if is_drawing_node(size, "buSzTx") {
        return Some(DrawingBulletSize::Text);
    }
    let value = size.attribute("val")?.parse::<u32>().ok()?;
    if is_drawing_node(size, "buSzPct") {
        return (25_000..=400_000)
            .contains(&value)
            .then_some(DrawingBulletSize::Percent(value));
    }
    (100..=40_000)
        .contains(&value)
        .then_some(DrawingBulletSize::Points(value))
}

fn emu_attr(node: Node<'_, '_>, name: &str) -> Option<f64> {
    node.attribute(name)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
}

fn font_size(properties: Option<Node<'_, '_>>) -> Option<f64> {
    properties?
        .attribute("sz")?
        .parse::<f64>()
        .ok()
        .filter(|size| size.is_finite() && *size > 0.0 && *size <= 9_600.0)
        .map(|size| size / 100.0)
}

/// DrawingML stores superscript/subscript offset as thousandths of a percent
/// of the run's font size. Clamp before converting so malformed metadata cannot
/// move text arbitrarily far from its paragraph.
fn drawing_baseline_shift(properties: Option<Node<'_, '_>>) -> Option<f64> {
    let value = properties?
        .attribute("baseline")?
        .parse::<i32>()
        .ok()?
        .clamp(-100_000, 100_000);
    Some(f64::from(value) / 100_000.0)
}

fn drawing_color(node: Node<'_, '_>, theme_colors: &HashMap<String, String>) -> Option<String> {
    let color_node = node.descendants().find(|child| {
        is_drawing_node(*child, "srgbClr")
            || is_drawing_node(*child, "sysClr")
            || is_drawing_node(*child, "schemeClr")
    })?;
    let raw = if is_drawing_node(color_node, "schemeClr") {
        theme_colors.get(color_node.attribute("val")?)?.as_str()
    } else if is_drawing_node(color_node, "sysClr") {
        color_node.attribute("lastClr")?
    } else {
        color_node.attribute("val")?
    };
    let mut color = parse_argb_color(raw)?;
    for transform in color_node
        .children()
        .filter(|child| child.is_element())
        .take(MAX_COLOR_TRANSFORMS)
    {
        let Some(value) = transform
            .attribute("val")
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
        else {
            continue;
        };
        apply_color_transform(&mut color, transform.tag_name().name(), value);
    }
    Some(format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        color[0].round() as u8,
        color[1].round() as u8,
        color[2].round() as u8,
        color[3].round() as u8
    ))
}

fn parse_argb_color(raw: &str) -> Option<[f64; 4]> {
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let (alpha, rgb) = match hex.len() {
        6 => (255.0, hex),
        8 => (
            f64::from(u8::from_str_radix(&hex[..2], 16).ok()?),
            &hex[2..],
        ),
        _ => return None,
    };
    if !rgb.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        alpha,
        f64::from(u8::from_str_radix(&rgb[..2], 16).ok()?),
        f64::from(u8::from_str_radix(&rgb[2..4], 16).ok()?),
        f64::from(u8::from_str_radix(&rgb[4..6], 16).ok()?),
    ])
}

fn apply_color_transform(color: &mut [f64; 4], kind: &str, value: f64) {
    if matches!(
        kind,
        "hue" | "hueMod" | "hueOff" | "sat" | "satMod" | "satOff" | "lum" | "lumMod" | "lumOff"
    ) {
        let mut hsl = rgb_to_hsl(color);
        match kind {
            "hue" => hsl[0] = value.clamp(0.0, 21_600_000.0) / 60_000.0,
            "hueMod" => hsl[0] *= value.clamp(0.0, 1_000_000.0) / 100_000.0,
            "hueOff" => hsl[0] += value.clamp(-21_600_000.0, 21_600_000.0) / 60_000.0,
            "sat" => hsl[1] = value.clamp(0.0, 100_000.0) / 100_000.0,
            "satMod" => hsl[1] *= value.clamp(0.0, 1_000_000.0) / 100_000.0,
            "satOff" => hsl[1] += value.clamp(-100_000.0, 100_000.0) / 100_000.0,
            "lum" => hsl[2] = value.clamp(0.0, 100_000.0) / 100_000.0,
            "lumMod" => hsl[2] *= value.clamp(0.0, 1_000_000.0) / 100_000.0,
            "lumOff" => hsl[2] += value.clamp(-100_000.0, 100_000.0) / 100_000.0,
            _ => unreachable!("all HSL transforms are matched above"),
        }
        let rgb = hsl_to_rgb(hsl);
        color[1..].copy_from_slice(&rgb);
        return;
    }
    let factor = value.clamp(0.0, 100_000.0) / 100_000.0;
    let offset = value.clamp(-100_000.0, 100_000.0) / 100_000.0 * 255.0;
    match kind {
        "tint" => {
            for channel in &mut color[1..] {
                *channel = (*channel * factor + 255.0 * (1.0 - factor)).clamp(0.0, 255.0);
            }
        }
        "shade" => {
            for channel in &mut color[1..] {
                *channel = (*channel * factor).clamp(0.0, 255.0);
            }
        }
        "alpha" => color[0] = 255.0 * factor,
        "alphaMod" => color[0] = (color[0] * factor).clamp(0.0, 255.0),
        "alphaOff" => color[0] = (color[0] + offset).clamp(0.0, 255.0),
        "red" => color[1] = 255.0 * factor,
        "green" => color[2] = 255.0 * factor,
        "blue" => color[3] = 255.0 * factor,
        "redMod" => color[1] = (color[1] * factor).clamp(0.0, 255.0),
        "greenMod" => color[2] = (color[2] * factor).clamp(0.0, 255.0),
        "blueMod" => color[3] = (color[3] * factor).clamp(0.0, 255.0),
        "redOff" => color[1] = (color[1] + offset).clamp(0.0, 255.0),
        "greenOff" => color[2] = (color[2] + offset).clamp(0.0, 255.0),
        "blueOff" => color[3] = (color[3] + offset).clamp(0.0, 255.0),
        "inv" => {
            for channel in &mut color[1..] {
                *channel = 255.0 - *channel;
            }
        }
        "gray" => {
            let gray = 0.3 * color[1] + 0.59 * color[2] + 0.11 * color[3];
            color[1..].fill(gray);
        }
        _ => {}
    }
}

fn rgb_to_hsl(color: &[f64; 4]) -> [f64; 3] {
    let red = color[1] / 255.0;
    let green = color[2] / 255.0;
    let blue = color[3] / 255.0;
    let maximum = red.max(green).max(blue);
    let minimum = red.min(green).min(blue);
    let delta = maximum - minimum;
    let luminance = (maximum + minimum) / 2.0;
    if delta <= f64::EPSILON {
        return [0.0, 0.0, luminance];
    }

    let saturation = if luminance > 0.5 {
        delta / (2.0 - maximum - minimum)
    } else {
        delta / (maximum + minimum)
    };
    let sector = if maximum == red {
        ((green - blue) / delta + if green < blue { 6.0 } else { 0.0 }) / 6.0
    } else if maximum == green {
        ((blue - red) / delta + 2.0) / 6.0
    } else {
        ((red - green) / delta + 4.0) / 6.0
    };
    [sector * 360.0, saturation, luminance]
}

fn hsl_to_rgb(hsl: [f64; 3]) -> [f64; 3] {
    let hue = hsl[0].rem_euclid(360.0) / 360.0;
    let saturation = hsl[1].clamp(0.0, 1.0);
    let luminance = hsl[2].clamp(0.0, 1.0);
    if saturation <= f64::EPSILON {
        let gray = luminance * 255.0;
        return [gray, gray, gray];
    }

    let upper = if luminance < 0.5 {
        luminance * (1.0 + saturation)
    } else {
        luminance + saturation - luminance * saturation
    };
    let lower = 2.0 * luminance - upper;
    let channel = |offset: f64| {
        let position = (hue + offset).rem_euclid(1.0);
        let value = if position < 1.0 / 6.0 {
            lower + (upper - lower) * 6.0 * position
        } else if position < 0.5 {
            upper
        } else if position < 2.0 / 3.0 {
            lower + (upper - lower) * (2.0 / 3.0 - position) * 6.0
        } else {
            lower
        };
        value * 255.0
    };
    [channel(1.0 / 3.0), channel(0.0), channel(-1.0 / 3.0)]
}

fn solid_fill_color(node: Node<'_, '_>, theme_colors: &HashMap<String, String>) -> Option<String> {
    node.children()
        .find(|child| is_drawing_node(*child, "solidFill"))
        .and_then(|fill| drawing_color(fill, theme_colors))
}

fn parse_theme_colors(bytes: &[u8]) -> Result<HashMap<String, String>> {
    let xml = parse_xml(bytes)?;
    let scheme = xml
        .root_element()
        .descendants()
        .find(|node| is_drawing_node(*node, "clrScheme"));
    let mut colors = HashMap::new();
    if let Some(scheme) = scheme {
        for slot in scheme.children().filter(|node| node.is_element()) {
            let key = slot.tag_name().name();
            if !matches!(
                key,
                "dk1"
                    | "lt1"
                    | "dk2"
                    | "lt2"
                    | "accent1"
                    | "accent2"
                    | "accent3"
                    | "accent4"
                    | "accent5"
                    | "accent6"
                    | "hlink"
                    | "folHlink"
            ) {
                continue;
            }
            let Some(color) = drawing_color(slot, &HashMap::new()) else {
                continue;
            };
            colors.insert(key.to_owned(), color);
        }
    }
    for (alias, slot) in [
        ("tx1", "dk1"),
        ("bg1", "lt1"),
        ("tx2", "dk2"),
        ("bg2", "lt2"),
    ] {
        if let Some(color) = colors.get(slot).cloned() {
            colors.insert(alias.to_owned(), color);
        }
    }
    Ok(colors)
}

fn parse_theme_line_styles(
    bytes: &[u8],
    theme_colors: &HashMap<String, String>,
) -> Result<Vec<Option<TableBorder>>> {
    let xml = parse_xml(bytes)?;
    let Some(format_scheme) = xml
        .root_element()
        .descendants()
        .find(|node| is_drawing_node(*node, "fmtScheme"))
    else {
        return Ok(Vec::new());
    };
    let Some(line_styles) = format_scheme
        .children()
        .find(|node| is_drawing_node(*node, "lnStyleLst"))
    else {
        return Ok(Vec::new());
    };

    Ok(line_styles
        .children()
        .filter(|node| is_drawing_node(*node, "ln"))
        .take(MAX_THEME_LINE_STYLES)
        .map(|line| table_border_line(line, theme_colors))
        .collect())
}

fn parse_theme_fill_styles(bytes: &[u8]) -> Result<ThemeFillStyles> {
    let xml = parse_xml(bytes)?;
    let Some(format_scheme) = xml
        .root_element()
        .descendants()
        .find(|node| is_drawing_node(*node, "fmtScheme"))
    else {
        return Ok(ThemeFillStyles::default());
    };
    let styles = |list_name, maximum| {
        format_scheme
            .children()
            .find(|node| is_drawing_node(*node, list_name))
            .map(|list| {
                list.children()
                    .filter(|node| node.is_element())
                    .take(maximum)
                    .map(|node| bytes.get(node.range()).map(|style| style.to_vec()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    Ok(ThemeFillStyles {
        fills: styles("fillStyleLst", MAX_THEME_FILL_STYLES),
        // This list has no fixed index ceiling in DrawingML. The enclosing
        // theme part remains capped at MAX_XML_BYTES and MAX_XML_NODES.
        background_fills: styles("bgFillStyleLst", MAX_XML_NODES as usize),
    })
}

fn parse_theme_effect_styles(bytes: &[u8]) -> Result<ThemeEffectStyles> {
    let xml = parse_xml(bytes)?;
    let Some(format_scheme) = xml
        .root_element()
        .descendants()
        .find(|node| is_drawing_node(*node, "fmtScheme"))
    else {
        return Ok(ThemeEffectStyles::default());
    };
    let styles = format_scheme
        .children()
        .find(|node| is_drawing_node(*node, "effectStyleLst"))
        .map(|list| {
            list.children()
                .filter(|node| node.is_element())
                .take(MAX_THEME_EFFECT_STYLES)
                .map(|node| bytes.get(node.range()).map(|style| style.to_vec()))
                .collect()
        })
        .unwrap_or_default();
    Ok(ThemeEffectStyles { styles })
}

fn parse_theme_fonts(bytes: &[u8]) -> Result<ThemeFonts> {
    let xml = parse_xml(bytes)?;
    let Some(scheme) = xml
        .root_element()
        .descendants()
        .find(|node| is_drawing_node(*node, "fontScheme"))
    else {
        return Ok(ThemeFonts::default());
    };
    let typeface = |parent: Node<'_, '_>, role: &str| {
        parent
            .children()
            .find(|node| is_drawing_node(*node, role))
            .and_then(|node| node.attribute("typeface"))
            .and_then(valid_typeface)
            .map(str::to_owned)
    };
    let major = scheme
        .children()
        .find(|node| is_drawing_node(*node, "majorFont"));
    let minor = scheme
        .children()
        .find(|node| is_drawing_node(*node, "minorFont"));
    Ok(ThemeFonts {
        major_latin: major.and_then(|node| typeface(node, "latin")),
        minor_latin: minor.and_then(|node| typeface(node, "latin")),
        major_east_asian: major.and_then(|node| typeface(node, "ea")),
        minor_east_asian: minor.and_then(|node| typeface(node, "ea")),
        major_complex: major.and_then(|node| typeface(node, "cs")),
        minor_complex: minor.and_then(|node| typeface(node, "cs")),
        major_script: parse_theme_script_fonts(major),
        minor_script: parse_theme_script_fonts(minor),
    })
}

fn parse_table_styles(
    bytes: &[u8],
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    theme_line_styles: &[Option<TableBorder>],
) -> Result<HashMap<String, DrawingTableStyle>> {
    parse_table_styles_with_theme_fills(
        bytes,
        theme_colors,
        theme_fonts,
        theme_line_styles,
        &ThemeFillStyles::default(),
    )
}

fn parse_table_styles_with_theme_fills(
    bytes: &[u8],
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    theme_line_styles: &[Option<TableBorder>],
    theme_fill_styles: &ThemeFillStyles,
) -> Result<HashMap<String, DrawingTableStyle>> {
    parse_table_styles_with_theme_effects(
        bytes,
        theme_colors,
        theme_fonts,
        theme_line_styles,
        theme_fill_styles,
        &ThemeEffectStyles::default(),
    )
}

fn parse_table_styles_with_theme_effects(
    bytes: &[u8],
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    theme_line_styles: &[Option<TableBorder>],
    theme_fill_styles: &ThemeFillStyles,
    theme_effect_styles: &ThemeEffectStyles,
) -> Result<HashMap<String, DrawingTableStyle>> {
    let xml = parse_xml(bytes)?;
    let Some(styles) = xml
        .root_element()
        .descendants()
        .find(|node| is_drawing_node(*node, "tblStyleLst"))
    else {
        return Ok(HashMap::new());
    };
    let mut result = HashMap::new();
    for style in styles
        .children()
        .filter(|node| is_drawing_node(*node, "tblStyle"))
    {
        if result.len() >= MAX_TABLE_STYLES {
            return Err("A PowerPoint presentation has too many table styles".into());
        }
        let Some(id) = style.attribute("styleId").filter(|id| id.len() <= 128) else {
            continue;
        };
        let mut regions = HashMap::new();
        let background = style
            .children()
            .find(|node| is_drawing_node(*node, "tblBg"))
            .and_then(|node| {
                table_background_style_with_theme_effects(
                    node,
                    theme_colors,
                    theme_fill_styles,
                    theme_effect_styles,
                )
            });
        for region in style.children().filter(|node| node.is_element()) {
            let name = region.tag_name().name();
            if !matches!(
                name,
                "wholeTbl"
                    | "band1H"
                    | "band2H"
                    | "band1V"
                    | "band2V"
                    | "firstCol"
                    | "lastCol"
                    | "firstRow"
                    | "lastRow"
                    | "nwCell"
                    | "neCell"
                    | "swCell"
                    | "seCell"
            ) {
                continue;
            }
            let parsed =
                parse_table_style_region(region, theme_colors, theme_fonts, theme_line_styles);
            regions.insert(name.to_owned(), parsed);
        }
        if result
            .insert(
                id.to_owned(),
                DrawingTableStyle {
                    regions,
                    background,
                },
            )
            .is_some()
        {
            return Err("A PowerPoint table-style list repeats a style ID".into());
        }
    }
    Ok(result)
}

fn parse_table_style_region(
    region: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_fonts: &ThemeFonts,
    theme_line_styles: &[Option<TableBorder>],
) -> TableCellStyle {
    let mut result = TableCellStyle::default();
    if let Some(cell_style) = region
        .children()
        .find(|node| is_drawing_node(*node, "tcStyle"))
    {
        let (fill, gradient, pattern) = table_cell_fill(cell_style, theme_colors);
        result.fill = fill;
        result.gradient = gradient;
        result.pattern = pattern;
        if let Some(borders) = cell_style
            .children()
            .find(|node| is_drawing_node(*node, "tcBdr"))
        {
            for (index, side) in ["left", "right", "top", "bottom"].into_iter().enumerate() {
                if let Some(border_node) =
                    borders.children().find(|node| is_drawing_node(*node, side))
                {
                    result.borders[index] =
                        table_border(border_node, theme_colors, theme_line_styles);
                    result.clear_borders[index] =
                        result.borders[index].is_none() && table_border_has_no_fill(border_node);
                }
            }
            for (index, side) in ["tl2br", "tr2bl"].into_iter().enumerate() {
                if let Some(border_node) =
                    borders.children().find(|node| is_drawing_node(*node, side))
                {
                    result.diagonal_borders[index] =
                        table_border(border_node, theme_colors, theme_line_styles);
                    result.clear_diagonal_borders[index] = result.diagonal_borders[index].is_none()
                        && table_border_has_no_fill(border_node);
                }
            }
            if let Some(border_node) = borders
                .children()
                .find(|node| is_drawing_node(*node, "insideH"))
            {
                result.inside_horizontal =
                    table_border(border_node, theme_colors, theme_line_styles);
                result.clear_inside_horizontal =
                    result.inside_horizontal.is_none() && table_border_has_no_fill(border_node);
            }
            if let Some(border_node) = borders
                .children()
                .find(|node| is_drawing_node(*node, "insideV"))
            {
                result.inside_vertical = table_border(border_node, theme_colors, theme_line_styles);
                result.clear_inside_vertical =
                    result.inside_vertical.is_none() && table_border_has_no_fill(border_node);
            }
        }
    }
    if let Some(text_style) = region
        .children()
        .find(|node| is_drawing_node(*node, "tcTxStyle"))
    {
        result.text_fill = drawing_color(text_style, theme_colors);
        result.bold = text_style.attribute("b").map(parse_on_off);
        result.italic = text_style.attribute("i").map(parse_on_off);
        result.font_family = text_style
            .children()
            .find(|node| is_drawing_node(*node, "fontRef"))
            .and_then(|node| node.attribute("idx"))
            .and_then(|reference| match reference {
                "major" => theme_fonts.major_latin.as_deref(),
                "minor" => theme_fonts.minor_latin.as_deref(),
                _ => None,
            })
            .map(str::to_owned);
    }
    result
}

fn table_border(
    node: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    theme_line_styles: &[Option<TableBorder>],
) -> Option<TableBorder> {
    if let Some(line) = node.children().find(|child| is_drawing_node(*child, "ln")) {
        return table_border_line(line, theme_colors);
    }

    let reference = node
        .children()
        .find(|child| is_drawing_node(*child, "lnRef"))?;
    let index = reference.attribute("idx")?.parse::<usize>().ok()?;
    let mut border = theme_line_styles
        .get(index.checked_sub(1)?)?
        .as_ref()?
        .clone();
    if let Some(color) = drawing_color(reference, theme_colors) {
        border.color = color;
    }
    Some(border)
}

fn table_border_has_no_fill(node: Node<'_, '_>) -> bool {
    node.descendants()
        .any(|child| is_drawing_node(child, "noFill"))
}

fn table_border_line(
    line: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
) -> Option<TableBorder> {
    let color = drawing_color(line, theme_colors)?;
    let thickness = line
        .attribute("w")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|value| (value / EMU_PER_PIXEL).min(128.0))
        .unwrap_or(1.0);
    Some(TableBorder {
        color,
        thickness,
        compound: table_border_compound(line),
        dash_array: table_border_dash(line)?,
        dash_cap: table_border_dash_cap(line),
        head_end: drawing_line_end(line, "headEnd"),
        tail_end: drawing_line_end(line, "tailEnd"),
    })
}

fn drawing_line_end(line: Node<'_, '_>, element: &str) -> Option<LineEnd> {
    let node = line
        .children()
        .find(|child| is_drawing_node(*child, element))?;
    let kind = match node.attribute("type")? {
        "triangle" => LineEndKind::Triangle,
        "stealth" => LineEndKind::Stealth,
        "diamond" => LineEndKind::Diamond,
        "oval" => LineEndKind::Oval,
        "arrow" => LineEndKind::Arrow,
        "none" => return None,
        _ => return None,
    };
    let scale = |attribute| match node.attribute(attribute) {
        Some("sm") => 2.0,
        Some("lg") => 4.0,
        // DrawingML's default is medium.
        Some("med") | None => 3.0,
        Some(_) => 3.0,
    };
    Some(LineEnd {
        kind,
        width_scale: scale("w"),
        length_scale: scale("len"),
    })
}

fn table_border_compound(line: Node<'_, '_>) -> CompoundLine {
    match line.attribute("cmpd") {
        Some("dbl") => CompoundLine::Double,
        Some("thickThin") => CompoundLine::ThickThin,
        Some("thinThick") => CompoundLine::ThinThick,
        Some("tri") => CompoundLine::Triple,
        // DrawingML defaults to a single line when the attribute is absent.
        // Unknown values also degrade to that safe, bounded representation.
        _ => CompoundLine::Single,
    }
}

/// Centered relative stroke layout for DrawingML compound table borders.
/// The total visual width remains within the declared line width.
fn compound_line_components(line: CompoundLine) -> &'static [(f64, f64)] {
    match line {
        CompoundLine::Single => &[(0.0, 1.0)],
        CompoundLine::Double => &[(-1.0 / 3.0, 1.0 / 3.0), (1.0 / 3.0, 1.0 / 3.0)],
        CompoundLine::ThickThin => &[(-0.25, 0.5), (0.375, 0.25)],
        CompoundLine::ThinThick => &[(-0.375, 0.25), (0.25, 0.5)],
        CompoundLine::Triple => &[(-0.4, 0.2), (0.0, 0.4), (0.4, 0.2)],
    }
}

fn table_border_dash(line: Node<'_, '_>) -> Option<Option<String>> {
    let Some(dash) = line
        .children()
        .find(|node| is_drawing_node(*node, "prstDash"))
    else {
        if let Some(custom) = line
            .children()
            .find(|node| is_drawing_node(*node, "custDash"))
        {
            return table_border_custom_dash(custom);
        }
        return Some(None);
    };
    let pattern = match dash.attribute("val")? {
        "solid" => return Some(None),
        "dot" | "sysDot" => "1,1",
        "dash" | "sysDash" => "4,2",
        "dashDot" => "4,2,1,2",
        "sysDashDot" => "3,1,1,1",
        "sysDashDotDot" => "3,1,1,1,1,1",
        "lgDash" => "8,2",
        "lgDashDot" => "8,2,1,2",
        "lgDashDotDot" => "8,2,1,2,1,2",
        _ => return None,
    };
    Some(Some(pattern.to_owned()))
}

fn table_border_custom_dash(custom: Node<'_, '_>) -> Option<Option<String>> {
    let stops: Vec<_> = custom
        .children()
        .filter(|node| is_drawing_node(*node, "ds"))
        .collect();
    if stops.is_empty() || stops.len() > MAX_CUSTOM_DASH_STOPS {
        return None;
    }
    let mut values = Vec::with_capacity(stops.len() * 2);
    for stop in stops {
        for attribute in ["d", "sp"] {
            let value = stop.attribute(attribute)?.parse::<u64>().ok()?;
            if value == 0 {
                return None;
            }
            let ratio = value as f64 / 100_000.0;
            if !ratio.is_finite() || ratio > MAX_CUSTOM_DASH_RATIO {
                return None;
            }
            let whole = value / 100_000;
            let fractional = value % 100_000;
            if fractional == 0 {
                values.push(whole.to_string());
            } else {
                let fractional = format!("{fractional:05}");
                values.push(format!("{whole}.{}", fractional.trim_end_matches('0')));
            }
        }
    }
    Some(Some(values.join(",")))
}

fn table_border_dash_cap(line: Node<'_, '_>) -> Option<&'static str> {
    let dash = line
        .children()
        .find(|node| is_drawing_node(*node, "prstDash"))?
        .attribute("val")?;
    match dash {
        "dot" | "sysDot" => Some("Round"),
        _ => None,
    }
}

fn typeface_from_properties(
    properties: Option<Node<'_, '_>>,
    theme: &ThemeFonts,
) -> Option<String> {
    let properties = properties?;
    let language = properties.attribute("lang");
    let role_order = match language.and_then(drawing_script_for_language) {
        Some("Jpan" | "Hans" | "Hant" | "Hang" | "Bopo") => ["ea", "latin", "cs"],
        Some(
            "Arab" | "Hebr" | "Deva" | "Thai" | "Beng" | "Guru" | "Gujr" | "Orya" | "Taml" | "Telu"
            | "Knda" | "Mlym" | "Sinh" | "Khmr" | "Laoo" | "Mymr" | "Tibt" | "Geor" | "Armn"
            | "Grek" | "Cyrl",
        ) => ["cs", "latin", "ea"],
        _ => ["latin", "ea", "cs"],
    };
    let mut theme_reference = None;
    for role in role_order {
        let Some(name) = properties
            .children()
            .find(|node| is_drawing_node(*node, role))
            .and_then(|node| node.attribute("typeface"))
        else {
            continue;
        };
        if name.starts_with("+mj-") || name.starts_with("+mn-") {
            theme_reference.get_or_insert(name);
        }
        if let Some(family) = theme.resolve_for_language(name, language) {
            return Some(family.to_owned());
        }
    }
    theme_reference
        .and_then(|name| theme.script_family_for_reference(name, language))
        .map(str::to_owned)
}

fn slide_theme_colors(
    slide: Node<'_, '_>,
    theme_colors: &HashMap<String, String>,
    master_color_map: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut colors = theme_colors.clone();
    apply_color_mapping(&mut colors, theme_colors, master_color_map);
    let Some(mapping) = slide
        .descendants()
        .find(|node| is_presentation_node(*node, "clrMapOvr"))
        .and_then(|node| {
            node.children()
                .find(|child| is_drawing_node(*child, "overrideClrMapping"))
        })
    else {
        return colors;
    };
    apply_color_mapping(&mut colors, theme_colors, &color_mapping(mapping));
    colors
}

fn wrap_runs(indexes: &[usize], runs: &[Run], max_width: f64) -> Vec<Vec<(usize, String)>> {
    let mut chars = Vec::<(char, usize)>::new();
    for &index in indexes {
        for character in runs[index].text.chars() {
            if chars.len() < MAX_FIXED_TEXT_CHARS {
                chars.push((character, index));
            }
        }
    }
    let mut result = Vec::new();
    let mut current = Vec::<(char, usize)>::new();
    let mut width = 0.0;
    for item in chars {
        if item.0 == '\n' {
            result.push(merge_char_runs(std::mem::take(&mut current)));
            width = 0.0;
            continue;
        }
        current.push(item);
        width += char_width(item.0, runs[item.1].size);
        if width <= max_width || current.len() <= 1 {
            continue;
        }
        let split = current
            .iter()
            .rposition(|(character, _)| character.is_whitespace())
            .filter(|index| *index + 1 < current.len())
            .map(|index| index + 1)
            .unwrap_or(current.len() - 1);
        let tail = current.split_off(split);
        result.push(merge_char_runs(std::mem::take(&mut current)));
        current = tail
            .into_iter()
            .skip_while(|(character, _)| character.is_whitespace())
            .collect();
        width = current
            .iter()
            .map(|(character, index)| char_width(*character, runs[*index].size))
            .sum();
    }
    if !current.is_empty() || result.is_empty() {
        result.push(merge_char_runs(current));
    }
    result
}

fn merge_char_runs(chars: Vec<(char, usize)>) -> Vec<(usize, String)> {
    let mut result: Vec<(usize, String)> = Vec::new();
    for (character, index) in chars {
        if let Some((last_index, text)) = result.last_mut()
            && *last_index == index
        {
            text.push(character);
        } else {
            result.push((index, character.to_string()));
        }
    }
    result
}

fn text_width(text: &str, size: f64) -> f64 {
    text.chars()
        .map(|character| char_width(character, size))
        .sum()
}

fn char_width(character: char, size: f64) -> f64 {
    let code = character as u32;
    if matches!(code, 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0xfe00..=0xfe0f) {
        0.0
    } else if matches!(code, 0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff01..=0xffee | 0x20000..=0x2fa1f)
    {
        size
    } else if character.is_whitespace() {
        size * 0.32
    } else if character.is_ascii_punctuation() {
        size * 0.42
    } else {
        size * 0.55
    }
}

fn indices(text: &str, size: f64) -> String {
    let mut result = String::new();
    for (index, character) in text.chars().enumerate() {
        if index > 0 {
            result.push(';');
        }
        let units = character.len_utf16();
        if units > 1 {
            result.push_str(&format!("({units})"));
        }
        result.push(',');
        result.push_str(&number(char_width(character, size) * 100.0 / size));
    }
    result
}

fn fixed_link_target(target: &str) -> String {
    if let Some(number) = target
        .strip_prefix("#slide-")
        .and_then(|number| number.parse::<usize>().ok())
    {
        format!("{number}.fpage")
    } else {
        target.to_owned()
    }
}

fn rect_path(geometry: BoxGeometry) -> String {
    format!(
        "F1 M {},{} L {},{} {},{} {},{} Z",
        number(geometry.x),
        number(geometry.y),
        number(geometry.x + geometry.width),
        number(geometry.y),
        number(geometry.x + geometry.width),
        number(geometry.y + geometry.height),
        number(geometry.x),
        number(geometry.y + geometry.height)
    )
}

fn relative_package_path(page: &str, target: &str) -> String {
    let page_directory = page.rsplit_once('/').map_or("", |(directory, _)| directory);
    let mut page_parts = page_directory.split('/').collect::<Vec<_>>();
    let mut target_parts = target.split('/').collect::<Vec<_>>();
    while page_parts.first() == target_parts.first() {
        page_parts.remove(0);
        target_parts.remove(0);
    }
    let mut parts = vec![".."; page_parts.len()];
    parts.extend(target_parts);
    parts.join("/")
}

fn core_properties(
    title: &str,
    author: Option<&str>,
    metadata: &crate::publication_metadata::Metadata,
) -> String {
    let mut xml = String::from(
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>"#,
    );
    escape_into(&mut xml, title);
    xml.push_str("</dc:title>");
    if let Some(author) = author {
        xml.push_str("<dc:creator>");
        escape_into(&mut xml, author);
        xml.push_str("</dc:creator>");
    }
    if let Some(description) = metadata.description.as_deref() {
        xml.push_str("<dc:description>");
        escape_into(&mut xml, description);
        xml.push_str("</dc:description>");
    }
    if !metadata.keywords.is_empty() {
        xml.push_str("<cp:keywords>");
        escape_into(&mut xml, &metadata.keywords.join(", "));
        xml.push_str("</cp:keywords>");
    }
    xml.push_str("</cp:coreProperties>");
    xml
}

fn matrix_text(matrix: [f64; 6]) -> String {
    matrix.into_iter().map(number).collect::<Vec<_>>().join(",")
}

fn number(value: f64) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    let mut value = format!("{value:.4}");
    while value.contains('.') && value.ends_with('0') {
        value.pop();
    }
    if value.ends_with('.') {
        value.pop();
    }
    if value == "-0" { "0".into() } else { value }
}

fn parse_on_off(value: &str) -> bool {
    !matches!(value, "0" | "false" | "off")
}

fn parse_xml(bytes: &[u8]) -> Result<roxmltree::Document<'_>> {
    let source = std::str::from_utf8(bytes)?;
    roxmltree::Document::parse_with_options(
        source,
        ParsingOptions {
            nodes_limit: MAX_XML_NODES,
            ..ParsingOptions::default()
        },
    )
    .map_err(|error| format!("The PowerPoint XML is malformed: {error}").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn picture_prefers_office_svg_and_rasterizes_with_a_cumulative_pixel_cap() {
        let picture = parse_xml(
            br#"<p:pic xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main"><p:blipFill><a:blip r:embed="raster"><a:extLst><a:ext uri="{96DAC541-7B7A-43D3-8B79-37D633B846F1}"><asvg:svgBlip r:embed="vector"/></a:ext></a:extLst></a:blip></p:blipFill></p:pic>"#,
        )
        .unwrap();
        assert_eq!(
            picture_relationship_ids(picture.root_element()),
            [Some("vector"), Some("raster")]
        );

        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12" viewBox="0 0 24 12"><rect x="1" y="1" width="22" height="10" fill="#000000"/></svg>"##;
        let (extension, png, width, height, pixels) =
            rasterize_picture_resource(svg, true, MAX_TOTAL_SVG_PIXELS).unwrap();
        assert_eq!(extension, "png");
        assert_eq!((width, height), (24, 12));
        assert_eq!(pixels, 24 * 12);
        assert_eq!(image_dimensions(&png).unwrap(), (24, 12));
        assert!(rasterize_picture_resource(svg, true, 0).is_err());
        assert_eq!(MAX_TOTAL_SVG_PIXELS, 8 * 1024 * 1024);
    }

    #[test]
    fn picture_descriptions_become_bounded_nonvisual_text_runs() {
        let picture = parse_xml(
            br#"<p:pic xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:nvPicPr><p:cNvPr descr="Map &amp; route"/></p:nvPicPr></p:pic>"#,
        )
        .unwrap();
        let description = picture_description(picture.root_element()).unwrap();
        let geometry = BoxGeometry {
            x: 24.0,
            y: 48.0,
            width: 96.0,
            height: 64.0,
            transform: Some([0.0, 1.0, -1.0, 0.0, 136.0, -8.0]),
        };
        let mut page = String::new();
        let mut glyphs = 0;
        append_picture_description(&mut page, &mut glyphs, geometry, &description).unwrap();

        let xml = format!(
            r#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06">{page}</FixedPage>"#
        );
        let page_xml = parse_xml(xml.as_bytes()).unwrap();
        let glyph = page_xml.root_element().first_element_child().unwrap();
        assert_eq!(glyph.attribute("UnicodeString"), Some("Map & route"));
        assert_eq!(glyph.attribute("Opacity"), Some("0"));
        assert_eq!(glyph.attribute("OriginX"), Some("24"));
        assert_eq!(glyph.attribute("OriginY"), Some("60"));
        assert_eq!(glyph.attribute("RenderTransform"), Some("0,1,-1,0,136,-8"));
        assert_eq!(glyphs, 1);

        let long = "🌍".repeat(MAX_PICTURE_DESCRIPTION_CHARS + 8);
        page.clear();
        append_picture_description(&mut page, &mut glyphs, geometry, &long).unwrap();
        let xml = format!(
            r#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06">{page}</FixedPage>"#
        );
        let page_xml = parse_xml(xml.as_bytes()).unwrap();
        let text = page_xml
            .root_element()
            .first_element_child()
            .unwrap()
            .attribute("UnicodeString")
            .unwrap();
        assert_eq!(text.chars().count(), MAX_PICTURE_DESCRIPTION_CHARS);
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn smartart_diagram_data_renders_ordered_visible_and_searchable_node_text() {
        let frame = parse_xml(
            br#"<p:graphicFrame xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"><p:xfrm><a:off x="914400" y="457200"/><a:ext cx="2743200" cy="1828800"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds r:dm="diagram-data"/></a:graphicData></a:graphic></p:graphicFrame>"#,
        )
        .unwrap();
        let diagram_data = br#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst><dgm:pt modelId="1"><dgm:t><a:p><a:r><a:t>Plan</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="2"><dgm:t><a:p><a:r><a:t>Read</a:t></a:r><a:r><a:t> real documents</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="3"><dgm:t><a:p><a:r><a:t>Review</a:t></a:r></a:p></dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn type="parOf" srcId="1" destId="2"/><dgm:cxn type="parOf" srcId="2" destId="3"/></dgm:cxnLst></dgm:dataModel>"#;
        let mut package = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        package
            .start_file("ppt/diagrams/data1.xml", SimpleFileOptions::default())
            .unwrap();
        package.write_all(diagram_data).unwrap();
        let package = package.finish().unwrap().into_inner();
        let mut zip = ZipArchive::new(Cursor::new(package)).unwrap();
        let parts = BTreeMap::from([("ppt/diagrams/data1.xml".to_owned(), 0)]);
        let relationships = BTreeMap::from([(
            "diagram-data".to_owned(),
            Relationship {
                kind: format!("{OFFICE_REL}diagramData"),
                target: "ppt/diagrams/data1.xml".to_owned(),
                external: false,
            },
        )]);
        let mut page = String::new();
        let mut glyphs = 0;

        render_diagram_frame(
            frame.root_element(),
            &relationships,
            &mut zip,
            &parts,
            960.0,
            540.0,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert_eq!(page.matches("Fill=\"#FFFFFFFF\"").count(), 3);
        let xml = format!(
            r#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06">{page}</FixedPage>"#
        );
        let rendered = parse_xml(xml.as_bytes()).unwrap();
        let searchable = rendered
            .descendants()
            .filter(|node| node.has_tag_name("Glyphs") && node.attribute("Opacity") == Some("0"))
            .filter_map(|node| node.attribute("UnicodeString"))
            .collect::<Vec<_>>();
        assert_eq!(searchable, ["Plan", "Read real documents", "Review"]);
        let searchable_x = rendered
            .descendants()
            .filter(|node| node.has_tag_name("Glyphs") && node.attribute("Opacity") == Some("0"))
            .filter_map(|node| {
                node.attribute("OriginX")
                    .and_then(|value| value.parse::<f64>().ok())
            })
            .collect::<Vec<_>>();
        assert_eq!(searchable_x.len(), 3);
        assert!(searchable_x[1] > searchable_x[0]);
        assert!(searchable_x[2] > searchable_x[1]);
        assert!(page.find("Plan").unwrap() < page.find("Read").unwrap());
        assert!(page.find("Read").unwrap() < page.find("Review").unwrap());
    }

    #[test]
    fn smartart_parent_cycles_longer_than_display_depth_are_not_indented() {
        let mut xml = String::from(
            r#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst>"#,
        );
        for id in 1..=10 {
            if id == 1 {
                xml.push_str(&format!(
                    r#"<dgm:pt modelId="{id}"><dgm:t><a:p><a:r><a:t>Cycle</a:t></a:r></a:p></dgm:t></dgm:pt>"#
                ));
            } else {
                xml.push_str(&format!(r#"<dgm:pt modelId="{id}"/>"#));
            }
        }
        xml.push_str("</dgm:ptLst><dgm:cxnLst>");
        for id in 1..=10 {
            let child = if id == 10 { 1 } else { id + 1 };
            xml.push_str(&format!(
                r#"<dgm:cxn type="parOf" srcId="{id}" destId="{child}"/>"#
            ));
        }
        xml.push_str("</dgm:cxnLst></dgm:dataModel>");

        let document = parse_xml(xml.as_bytes()).unwrap();
        assert_eq!(
            diagram_point_texts(document.root_element()),
            [(0, "Cycle".to_owned())]
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn smartart_branching_parent_graph_renders_bounded_boxes_and_connectors() {
        let frame = parse_xml(
            br#"<p:graphicFrame xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"><p:xfrm><a:off x="914400" y="457200"/><a:ext cx="2743200" cy="1828800"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds r:dm="diagram-data"/></a:graphicData></a:graphic></p:graphicFrame>"#,
        )
        .unwrap();
        let diagram_data = br#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst><dgm:pt modelId="root"><dgm:t><a:p><a:r><a:t>Plan</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="left"><dgm:t><a:p><a:r><a:t>Read</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="right"><dgm:t><a:p><a:r><a:t>Write</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="leaf"><dgm:t><a:p><a:r><a:t>Review</a:t></a:r></a:p></dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn type="parOf" srcId="root" destId="left"/><dgm:cxn type="parOf" srcId="root" destId="right"/><dgm:cxn type="parOf" srcId="left" destId="leaf"/></dgm:cxnLst></dgm:dataModel>"#;
        let mut package = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        package
            .start_file("ppt/diagrams/data1.xml", SimpleFileOptions::default())
            .unwrap();
        package.write_all(diagram_data).unwrap();
        let package = package.finish().unwrap().into_inner();
        let mut zip = ZipArchive::new(Cursor::new(package)).unwrap();
        let parts = BTreeMap::from([("ppt/diagrams/data1.xml".to_owned(), 0)]);
        let relationships = BTreeMap::from([(
            "diagram-data".to_owned(),
            Relationship {
                kind: format!("{OFFICE_REL}diagramData"),
                target: "ppt/diagrams/data1.xml".to_owned(),
                external: false,
            },
        )]);
        let mut page = String::new();
        let mut glyphs = 0;

        render_diagram_frame(
            frame.root_element(),
            &relationships,
            &mut zip,
            &parts,
            960.0,
            540.0,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert_eq!(page.matches("Stroke=\"#FF555555\"").count(), 4);
        assert_eq!(
            page.matches("Stroke=\"#FF666666\" StrokeThickness=\"1.25\"")
                .count(),
            3
        );
        let xml = format!(
            r#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06">{page}</FixedPage>"#
        );
        let rendered = parse_xml(xml.as_bytes()).unwrap();
        let searchable = rendered
            .descendants()
            .filter(|node| node.has_tag_name("Glyphs") && node.attribute("Opacity") == Some("0"))
            .filter_map(|node| node.attribute("UnicodeString"))
            .collect::<Vec<_>>();
        assert_eq!(searchable, ["Plan", "Read", "Write", "Review"]);
    }

    fn sample_presentation(
        inherit_text_style: bool,
        include_table: bool,
        merged_table: bool,
        include_spacing: bool,
        include_baseline_shift: bool,
    ) -> Vec<u8> {
        let (paragraph_properties, run_properties) = if include_baseline_shift {
            (
                r#"<a:pPr algn="l"><a:defRPr sz="2400"/></a:pPr>"#,
                r#"<a:rPr baseline="50000"/>"#,
            )
        } else if include_spacing {
            (
                r#"<a:pPr algn="l"><a:lnSpc><a:spcPct val="125000"/></a:lnSpc><a:spcBef><a:spcPct val="50000"/></a:spcBef><a:spcAft><a:spcPct val="25000"/></a:spcAft></a:pPr>"#,
                r#"<a:rPr><a:hlinkClick r:id="web"/></a:rPr>"#,
            )
        } else if inherit_text_style {
            (
                r#"<a:pPr algn="l"/>"#,
                r#"<a:rPr><a:hlinkClick r:id="web"/></a:rPr>"#,
            )
        } else {
            (
                r#"<a:pPr algn="l"><a:defRPr sz="2400"/></a:pPr>"#,
                r#"<a:rPr sz="2400"><a:latin typeface="+mj-lt"/><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:hlinkClick r:id="web"/></a:rPr>"#,
            )
        };
        let table_shape = if include_table {
            if merged_table {
                r#"<p:graphicFrame><p:nvGraphicFramePr/><p:xfrm><a:off x="457200" y="2286000"/><a:ext cx="4572000" cy="1828800"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="1524000"/><a:gridCol w="1524000"/><a:gridCol w="1524000"/></a:tblGrid><a:tr h="914400"><a:tc gridSpan="2" rowSpan="2"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:t>Merged cell</a:t></a:r></a:p></a:txBody><a:tcPr anchor="b"/></a:tc><a:tc hMerge="1"/></a:tr><a:tr h="914400"><a:tc vMerge="1"/><a:tc vMerge="1"/><a:tc/></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
            } else {
                r#"<p:graphicFrame><p:nvGraphicFramePr/><p:xfrm><a:off x="457200" y="2286000"/><a:ext cx="4572000" cy="1828800"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="2286000"/><a:gridCol w="2286000"/></a:tblGrid><a:tr h="914400"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>First cell</a:t></a:r></a:p></a:txBody><a:tcPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:lnL w="9144"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnL></a:tcPr></a:tc><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Second cell</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
            }
        } else {
            ""
        };
        let slide_xml = format!(
            r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="1" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></p:spPr><p:txBody><a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p>{paragraph_properties}<a:r>{run_properties}<a:t>Fixed slide text</a:t></a:r></a:p></p:txBody></p:sp>{table_shape}</p:spTree></p:cSld><p:clrMapOvr><a:overrideClrMapping tx1="accent1"/></p:clrMapOvr></p:sld>"#
        );
        let entries = [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="office" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#,
            ),
            (
                "ppt/presentation.xml",
                r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldSz cx="9144000" cy="5143500"/><p:sldIdLst><p:sldId id="1" r:id="slide1"/></p:sldIdLst></p:presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="slide1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/><Relationship Id="theme1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/></Relationships>"#,
            ),
            (
                "ppt/theme/theme1.xml",
                r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="Test"><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="336699"/></a:accent1></a:clrScheme><a:fontScheme name="Test"><a:majorFont><a:latin typeface="Aptos Display"/><a:ea typeface="Noto Sans CJK SC"/><a:cs typeface="Noto Sans"/></a:majorFont><a:minorFont><a:latin typeface="Aptos"/><a:ea typeface="Noto Serif CJK SC"/><a:cs typeface="Noto Sans"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#,
            ),
            ("ppt/slides/slide1.xml", slide_xml.as_str()),
            (
                "ppt/slideLayouts/slideLayout1.xml",
                r#"<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title Placeholder"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="1828800" y="914400"/><a:ext cx="4572000" cy="914400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="3600" b="1"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:defRPr></a:pPr></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#,
            ),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="web" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/reading" TargetMode="External"/><Relationship Id="layout" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#,
            ),
        ];
        let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (path, xml) in entries {
            zip.start_file(path, options).unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn direct_and_inherited_drawingml_list_markers_respect_overrides() {
        let direct = parse_xml(
            r#"<a:pPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:buChar char="•"/></a:pPr>"#.as_bytes(),
        )
        .unwrap();
        let inherited = parse_xml(
            r#"<a:txBody xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:lstStyle><a:lvl2pPr><a:buChar char="–"/></a:lvl2pPr></a:lstStyle></a:txBody>"#.as_bytes(),
        )
        .unwrap();
        let suppressed = parse_xml(
            br#"<a:pPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:buNone/></a:pPr>"#,
        )
        .unwrap();
        let mut counters = HashMap::new();

        assert_eq!(
            paragraph_list_marker(Some(direct.root_element()), None, 0, &mut counters).as_deref(),
            Some("•")
        );
        assert_eq!(
            paragraph_list_marker(
                None,
                list_level_properties(inherited.root_element(), 1),
                1,
                &mut counters,
            )
            .as_deref(),
            Some("–")
        );
        assert_eq!(
            paragraph_list_marker(
                Some(suppressed.root_element()),
                Some(direct.root_element()),
                0,
                &mut counters,
            ),
            None
        );
    }

    #[test]
    fn master_txstyles_bullets_flow_into_placeholder_text() {
        let master = parse_xml(
            r#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:txStyles><p:bodyStyle><a:lvl1pPr algn="ctr" marL="914400" indent="-457200"><a:spcBef><a:spcPts val="600"/></a:spcBef><a:spcAft><a:spcPct val="50000"/></a:spcAft><a:lnSpc><a:spcPct val="125000"/></a:lnSpc><a:buChar char="•"/><a:buClr><a:srgbClr val="667788"/></a:buClr><a:buFont typeface="Noto Sans"/><a:defRPr sz="2400" b="1"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:latin typeface="Aptos"/></a:defRPr></a:lvl1pPr></p:bodyStyle></p:txStyles></p:sldMaster>"#.as_bytes(),
        )
        .unwrap();
        let master_styles = master_text_list_styles(
            master.root_element(),
            &HashMap::new(),
            &ThemeFonts::default(),
        );
        let inherited = master_styles.get("type:body").unwrap().clone();
        assert_eq!(
            inherited[0].as_ref().and_then(|style| style.marker.clone()),
            Some(ListMarkerValue::Character("•".into()))
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.font_family.as_deref()),
            Some("Noto Sans")
        );
        assert_eq!(
            inherited[0].as_ref().and_then(|style| style.text_size),
            Some(24.0)
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.text_style.bold),
            Some(true)
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.text_fill.as_deref()),
            Some("#FF112233")
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.text_font_family.as_deref()),
            Some("Aptos")
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.alignment.as_deref()),
            Some("ctr")
        );
        assert_eq!(
            inherited[0].as_ref().and_then(|style| style.margin_left),
            Some(96.0)
        );
        assert_eq!(
            inherited[0].as_ref().and_then(|style| style.indent),
            Some(-48.0)
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.paragraph_before)
                .map(|spacing| spacing.resolve(32.0)),
            Some(8.0)
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.paragraph_after)
                .map(|spacing| spacing.resolve(32.0)),
            Some(16.0)
        );
        assert_eq!(
            inherited[0]
                .as_ref()
                .and_then(|style| style.line_spacing)
                .map(|spacing| spacing.resolve(32.0)),
            Some(40.0)
        );

        let shape = parse_xml(
            r#"<p:sp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:nvSpPr><p:nvPr><p:ph type="body"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="4572000" cy="914400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:r><a:t>Inherited list item</a:t></a:r></a:p></p:txBody></p:sp>"#.as_bytes(),
        )
        .unwrap();
        let placeholders = HashMap::from([(
            "type:body".to_owned(),
            LayoutPlaceholder {
                geometry: BoxGeometry {
                    x: 0.0,
                    y: 0.0,
                    width: 480.0,
                    height: 96.0,
                    transform: None,
                },
                style: RunStyle::default(),
                font_size: None,
                fill: None,
                font_family: None,
                list_styles: inherited,
            },
        )]);
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;
        render_shape(
            shape.root_element(),
            &HashMap::new(),
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
            &ThemeFillStyles::default(),
            &ThemeEffectStyles::default(),
            &placeholders,
            480.0,
            96.0,
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"•\""));
        assert!(page.contains("UnicodeString=\"Inherited list item\""));
        assert!(page.contains("OriginX=\"48\""));
        assert!(page.contains("OriginY=\"40\""));
        assert!(page.contains("ReaderFontFamily=\"Noto Sans\""));
        assert!(page.contains("ReaderFontFamily=\"Aptos\""));
        assert!(page.contains("FontRenderingEmSize=\"32\""));
        assert!(page.contains("BoldSimulation"));
        assert!(page.contains("Fill=\"#FF112233\""));
        assert!(page.contains("Fill=\"#FF667788\""));
    }

    #[test]
    fn master_txstyles_default_paragraph_properties_underlay_all_levels() {
        let style = parse_xml(
            br#"<p:bodyStyle xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:defPPr algn="r" marL="457200" marR="228600" indent="-228600"><a:buSzPct val="125000"/><a:spcBef><a:spcPts val="900"/></a:spcBef><a:defRPr sz="1800" i="1"><a:solidFill><a:srgbClr val="334455"/></a:solidFill><a:latin typeface="Noto Serif"/></a:defRPr></a:defPPr><a:lvl1pPr algn="l" marR="114300"><a:buSzPts val="1400"/><a:defRPr sz="2200" b="1"/></a:lvl1pPr><a:lvl3pPr marL="914400" marR="914400"><a:buSzTx/></a:lvl3pPr></p:bodyStyle>"#,
        )
        .unwrap();
        let styles = list_styles_from_style_node(
            style.root_element(),
            &HashMap::new(),
            &ThemeFonts::default(),
        );
        let level_one = styles[0].as_ref().unwrap();
        let level_two = styles[1].as_ref().unwrap();
        let level_three = styles[2].as_ref().unwrap();

        assert_eq!(level_one.alignment.as_deref(), Some("l"));
        assert_eq!(level_one.text_size, Some(22.0));
        assert_eq!(level_one.text_style.bold, Some(true));
        assert_eq!(level_one.text_style.italic, Some(true));
        assert_eq!(level_one.margin_left, Some(48.0));
        assert_eq!(level_one.margin_right, Some(12.0));
        assert_eq!(level_one.indent, Some(-24.0));
        assert_eq!(
            level_one.paragraph_before.map(|value| value.resolve(24.0)),
            Some(12.0)
        );
        assert_eq!(level_one.text_fill.as_deref(), Some("#FF334455"));
        assert_eq!(level_one.text_font_family.as_deref(), Some("Noto Serif"));
        assert_eq!(level_one.bullet_size, Some(DrawingBulletSize::Points(1400)));

        assert_eq!(level_two.alignment.as_deref(), Some("r"));
        assert_eq!(level_two.text_size, Some(18.0));
        assert_eq!(level_two.margin_left, Some(48.0));
        assert_eq!(level_two.margin_right, Some(24.0));
        assert_eq!(level_two.indent, Some(-24.0));
        assert_eq!(
            level_two.bullet_size,
            Some(DrawingBulletSize::Percent(125000))
        );
        assert_eq!(level_three.margin_left, Some(96.0));
        assert_eq!(level_three.margin_right, Some(96.0));
        assert_eq!(level_three.alignment.as_deref(), Some("r"));
        assert_eq!(level_three.text_size, Some(18.0));
        assert_eq!(level_three.bullet_size, Some(DrawingBulletSize::Text));
    }

    #[test]
    fn drawingml_bullet_size_resolves_percentage_points_and_text_with_bounds() {
        let xml = parse_xml(
            br#"<root xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pPr><a:buSzPct val="111000"/></a:pPr><a:pPr><a:buSzPts val="1400"/></a:pPr><a:pPr><a:buSzTx/></a:pPr><a:pPr><a:buSzPct val="24000"/></a:pPr><a:pPr><a:buSzPct val="400001"/></a:pPr><a:pPr><a:buSzPts val="0"/></a:pPr><a:pPr><a:buSzPct val="25000"/></a:pPr><a:pPr><a:buSzPct val="400000"/></a:pPr><a:pPr><a:buSzPts val="100"/></a:pPr><a:pPr><a:buSzPts val="40000"/></a:pPr></root>"#,
        )
        .unwrap();
        let properties = xml
            .root_element()
            .children()
            .filter(|node| is_drawing_node(*node, "pPr"))
            .collect::<Vec<_>>();

        assert_eq!(
            drawing_bullet_size(properties.first().copied()),
            Some(DrawingBulletSize::Percent(111000))
        );
        assert!((DrawingBulletSize::Percent(111000).resolve(24.0) - 26.64).abs() < 0.001);
        assert_eq!(
            drawing_bullet_size(properties.get(1).copied()),
            Some(DrawingBulletSize::Points(1400))
        );
        assert!((DrawingBulletSize::Points(1400).resolve(24.0) - (14.0 * 4.0 / 3.0)).abs() < 0.001);
        assert_eq!(
            drawing_bullet_size(properties.get(2).copied()),
            Some(DrawingBulletSize::Text)
        );
        assert_eq!(DrawingBulletSize::Text.resolve(24.0), 24.0);
        assert_eq!(drawing_bullet_size(properties.get(3).copied()), None);
        assert_eq!(drawing_bullet_size(properties.get(4).copied()), None);
        assert_eq!(drawing_bullet_size(properties.get(5).copied()), None);
        assert_eq!(
            drawing_bullet_size(properties.get(6).copied()),
            Some(DrawingBulletSize::Percent(25000))
        );
        assert_eq!(
            drawing_bullet_size(properties.get(7).copied()),
            Some(DrawingBulletSize::Percent(400000))
        );
        assert_eq!(
            drawing_bullet_size(properties.get(8).copied()),
            Some(DrawingBulletSize::Points(100))
        );
        assert_eq!(
            drawing_bullet_size(properties.get(9).copied()),
            Some(DrawingBulletSize::Points(40000))
        );
        assert!((DrawingBulletSize::Percent(25000).resolve(24.0) - 6.0).abs() < 0.001);
        assert!((DrawingBulletSize::Percent(400000).resolve(24.0) - 96.0).abs() < 0.001);
        assert!((DrawingBulletSize::Points(100).resolve(24.0) - (1.0 * 4.0 / 3.0)).abs() < 0.001);
        assert_eq!(DrawingBulletSize::Points(40000).resolve(24.0), 128.0);
    }

    #[test]
    fn drawingml_auto_numbering_formats_and_counts_per_level() {
        let xml = parse_xml(
            br#"<root xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pPr><a:buAutoNum type="arabicPeriod" startAt="3"/></a:pPr><a:pPr><a:buAutoNum type="arabicPeriod" startAt="3"/></a:pPr><a:pPr><a:buAutoNum type="romanUcParenBoth"/></a:pPr></root>"#,
        )
        .unwrap();
        let mut counters = HashMap::new();
        let mut properties = xml
            .root_element()
            .children()
            .filter(|node| is_drawing_node(*node, "pPr"));

        assert_eq!(
            paragraph_list_marker(properties.next(), None, 0, &mut counters).as_deref(),
            Some("3.")
        );
        assert_eq!(
            paragraph_list_marker(properties.next(), None, 0, &mut counters).as_deref(),
            Some("4.")
        );
        assert_eq!(
            paragraph_list_marker(properties.next(), None, 1, &mut counters).as_deref(),
            Some("(I)")
        );
        assert_eq!(
            format_auto_number("alphaLcParenR", 27).as_deref(),
            Some("aa)")
        );
    }

    #[test]
    fn fixed_shape_renders_bullet_marker_and_keeps_wrapped_text_indented() {
        let xml = parse_xml(
            r#"<p:sp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="4572000" cy="914400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:pPr marL="914400" indent="-457200"><a:buChar char="•"/></a:pPr><a:r><a:rPr sz="1800"/><a:t>List item content</a:t></a:r></a:p></p:txBody></p:sp>"#.as_bytes(),
        )
        .unwrap();
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;
        render_shape(
            xml.root_element(),
            &HashMap::new(),
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
            &ThemeFillStyles::default(),
            &ThemeEffectStyles::default(),
            &HashMap::new(),
            480.0,
            96.0,
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"•\""));
        assert!(page.contains("UnicodeString=\"List item content\""));
        assert!(page.contains("OriginX=\"48\""));
        assert!(page.contains("OriginX=\"96\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn drawingml_shape_fills_render_linear_gradients_and_pattern_tiles() {
        let gradient_xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="0" scaled="1"/></a:gradFill><a:ln w="19050" cmpd="dbl"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:prstDash val="dashDot"/></a:ln></p:spPr>"#,
        )
        .unwrap();
        let geometry = BoxGeometry {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 30.0,
            transform: Some([0.0, 1.0, -1.0, 0.0, 40.0, 0.0]),
        };
        let mut gradient_page = String::new();
        render_shape_fill(
            gradient_xml.root_element(),
            geometry,
            &HashMap::new(),
            &mut gradient_page,
        )
        .unwrap();
        assert!(gradient_page.contains("<Canvas RenderTransform=\"0,1,-1,0,40,0\">"));
        assert!(gradient_page.contains("<LinearGradientBrush MappingMode=\"Absolute\""));
        assert_eq!(gradient_page.matches("Stroke=\"#FF112233\"").count(), 2);
        assert!(gradient_page.contains("StrokeThickness=\"0.6667\""));
        assert_eq!(
            gradient_page.matches("StrokeDashArray=\"4,2,1,2\"").count(),
            2
        );
        assert!(gradient_page.contains("</Canvas>"));

        let pattern_xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:pattFill prst="cross"><a:fgClr><a:srgbClr val="112233"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill></p:spPr>"#,
        )
        .unwrap();
        let mut pattern_page = String::new();
        render_shape_fill(
            pattern_xml.root_element(),
            BoxGeometry {
                transform: None,
                ..geometry
            },
            &HashMap::new(),
            &mut pattern_page,
        )
        .unwrap();
        assert!(pattern_page.contains("<Path Data=\"M 50,20 C"));
        assert!(pattern_page.contains("<VisualBrush Viewbox=\"0,0,"));
        assert!(pattern_page.contains("Fill=\"#FFFFFFFF\""));
        assert!(pattern_page.contains("Fill=\"#FF112233\""));

        for preset in ["rect", "line"] {
            let xml = format!(
                r#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom><a:ln w="19050" cmpd="tri"><a:solidFill><a:srgbClr val="224466"/></a:solidFill><a:prstDash val="sysDot"/></a:ln></p:spPr>"#
            );
            let xml = parse_xml(xml.as_bytes()).unwrap();
            let mut outline_page = String::new();
            render_shape_fill(
                xml.root_element(),
                BoxGeometry {
                    transform: None,
                    ..geometry
                },
                &HashMap::new(),
                &mut outline_page,
            )
            .unwrap();
            assert_eq!(outline_page.matches("Stroke=\"#FF224466\"").count(), 3);
            assert_eq!(outline_page.matches("StrokeDashCap=\"Round\"").count(), 3);
        }
    }

    #[test]
    fn drawingml_shape_lines_render_bounded_start_and_end_markers() {
        for (marker, expected) in [
            ("triangle", "Fill=\"#FF224466\""),
            ("stealth", "Fill=\"#FF224466\""),
            ("diamond", "Fill=\"#FF224466\""),
            ("oval", "Fill=\"#FF224466\""),
            ("arrow", "StrokeLineJoin=\"Round\""),
        ] {
            let xml = format!(
                r#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="19050"><a:solidFill><a:srgbClr val="224466"/></a:solidFill><a:headEnd type="none"/><a:tailEnd type="{marker}" w="lg" len="sm"/></a:ln></p:spPr>"#
            );
            let xml = parse_xml(xml.as_bytes()).unwrap();
            let mut page = String::new();
            render_shape_fill(
                xml.root_element(),
                BoxGeometry {
                    x: 10.0,
                    y: 20.0,
                    width: 80.0,
                    height: 30.0,
                    transform: None,
                },
                &HashMap::new(),
                &mut page,
            )
            .unwrap();

            assert!(page.contains("Stroke=\"#FF224466\""), "{marker}");
            assert!(page.contains(expected), "{marker}");
            assert!(page.len() < 2_048, "{marker} marker output stays bounded");
            if marker == "oval" {
                assert!(page.contains(" C "), "oval uses a closed cubic path");
            }
        }

        let xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="line"/><a:ln><a:solidFill><a:srgbClr val="224466"/></a:solidFill><a:headEnd type="triangle"/><a:tailEnd type="none"/></a:ln></p:spPr>"#,
        )
        .unwrap();
        let mut page = String::new();
        render_shape_fill(
            xml.root_element(),
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &HashMap::new(),
            &mut page,
        )
        .unwrap();
        assert_eq!(page.matches("Fill=\"#FF224466\"").count(), 1);
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn common_drawingml_preset_shapes_do_not_collapse_to_rectangles() {
        let geometry = BoxGeometry {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
            transform: None,
        };
        let rectangle = shape_path_data("rect", geometry);
        let presets = [
            "roundRect",
            "triangle",
            "rtTriangle",
            "diamond",
            "parallelogram",
            "trapezoid",
            "pentagon",
            "hexagon",
            "octagon",
            "star4",
            "star5",
            "star6",
            "star8",
            "heart",
            "lightningBolt",
            "chevron",
            "plus",
            "rightArrow",
            "leftArrow",
            "upArrow",
            "downArrow",
            "leftRightArrow",
            "upDownArrow",
            "notchedRightArrow",
            "homePlate",
            "flowChartAlternateProcess",
            "flowChartDecision",
            "flowChartExtract",
            "flowChartInputOutput",
            "flowChartDocument",
            "flowChartDisplay",
            "flowChartMagneticDisk",
            "flowChartMagneticDrum",
            "flowChartMagneticTape",
            "flowChartManualOperation",
            "flowChartMultidocument",
            "flowChartOfflineStorage",
            "flowChartOnlineStorage",
            "flowChartPunchedCard",
            "flowChartPunchedTape",
            "flowChartSort",
            "flowChartMerge",
            "flowChartManualInput",
            "flowChartOffpageConnector",
            "flowChartCollate",
            "flowChartDelay",
            "flowChartPreparation",
            "flowChartTerminator",
        ];
        for preset in presets {
            let path = shape_path_data(preset, geometry);
            assert_ne!(path, rectangle, "{preset} keeps its own geometry");
            assert!(path.starts_with("F1 M "), "{preset} is a filled path");
            assert!(path.ends_with(" Z"), "{preset} is closed");
            assert!(path.len() < 2_048, "{preset} path remains bounded");
        }
        for (preset, base) in [
            ("flowChartAlternateProcess", "roundRect"),
            ("flowChartDecision", "diamond"),
            ("flowChartExtract", "triangle"),
            ("flowChartInputOutput", "parallelogram"),
            ("flowChartSort", "diamond"),
            ("flowChartMagneticTape", "ellipse"),
            ("flowChartOfflineStorage", "trapezoid"),
        ] {
            assert_eq!(
                shape_path_data(preset, geometry),
                shape_path_data(base, geometry)
            );
        }
        assert_eq!(
            shape_path_data("flowChartTerminator", geometry),
            flowchart_terminator_path(geometry)
        );
        assert_eq!(
            shape_path_data("flowChartConnector", geometry),
            shape_path_data("ellipse", geometry)
        );
        assert_eq!(
            shape_path_data("flowChartPreparation", geometry),
            shape_polygon_path(
                geometry,
                &[
                    (0.0, 0.5),
                    (0.2, 0.0),
                    (0.8, 0.0),
                    (1.0, 0.5),
                    (0.8, 1.0),
                    (0.2, 1.0),
                ]
            )
        );
        assert!(shape_path_data("roundRect", geometry).contains(" C "));
        assert!(shape_path_data("flowChartDocument", geometry).contains(" C "));
        assert!(shape_path_data("flowChartMultidocument", geometry).contains(" C "));
        for preset in [
            "flowChartDisplay",
            "flowChartMagneticDisk",
            "flowChartMagneticDrum",
            "flowChartOnlineStorage",
            "flowChartPunchedTape",
        ] {
            assert!(
                shape_path_data(preset, geometry).contains(" C "),
                "{preset} keeps its curved boundary"
            );
        }
        assert!(shape_path_data("flowChartDelay", geometry).contains(" C "));
        assert_eq!(
            shape_path_data("pentagon", geometry).matches(" L ").count(),
            4
        );
        assert_eq!(shape_path_data("star5", geometry).matches(" L ").count(), 9);
        assert_eq!(
            shape_path_data("star8", geometry).matches(" L ").count(),
            15
        );
        assert!(shape_path_data("heart", geometry).contains(" C "));
        assert_eq!(
            shape_path_data("flowChartMerge", geometry)
                .matches(" L ")
                .count(),
            2
        );
        assert_eq!(
            shape_path_data("flowChartOffpageConnector", geometry)
                .matches(" L ")
                .count(),
            4
        );
        assert_eq!(
            shape_path_data("flowChartCollate", geometry)
                .matches(" L ")
                .count(),
            5
        );
        assert_eq!(
            shape_path_data("flowChartPunchedCard", geometry),
            shape_polygon_path(
                geometry,
                &[(0.0, 0.2), (0.2, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            )
        );
        assert_eq!(shape_path_data("unsupportedPreset", geometry), rectangle);
    }

    #[test]
    fn common_flowchart_nodes_render_their_bounded_internal_strokes() {
        let geometry = BoxGeometry {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 40.0,
            transform: None,
        };
        let cases = [
            ("flowChartPredefinedProcess", 2),
            ("flowChartInternalStorage", 2),
            ("flowChartSummingJunction", 2),
            ("flowChartOr", 2),
            ("flowChartSort", 1),
            ("flowChartMagneticTape", 1),
            ("flowChartMultidocument", 4),
        ];
        for (preset, expected_inner_strokes) in cases {
            let properties = format!(
                r#"<a:spPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom><a:ln w="9525"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></a:spPr>"#
            );
            let xml = parse_xml(properties.as_bytes()).unwrap();
            let mut page = String::new();
            render_shape_fill(xml.root_element(), geometry, &HashMap::new(), &mut page).unwrap();
            assert_eq!(
                page.matches("Stroke=\"#FF000000\"").count(),
                expected_inner_strokes + 1,
                "{preset} includes its outline and bounded internal lines"
            );
            assert!(page.len() < 8_192, "{preset} output remains bounded");
        }
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn common_drawingml_shape_adjustments_change_bounded_geometry() {
        fn assert_path_inside(path: &str, geometry: BoxGeometry) {
            let right = geometry.x + geometry.width;
            let bottom = geometry.y + geometry.height;
            let mut points = 0;
            for token in path.split_ascii_whitespace() {
                let Some((x, y)) = token.split_once(',') else {
                    continue;
                };
                let (Ok(x), Ok(y)) = (x.parse::<f64>(), y.parse::<f64>()) else {
                    continue;
                };
                assert!((geometry.x..=right).contains(&x), "x={x} outside {path}");
                assert!((geometry.y..=bottom).contains(&y), "y={y} outside {path}");
                points += 1;
            }
            assert!(points >= 4, "expected a bounded closed preset path: {path}");
        }

        let xml = parse_xml(
            br#"<a:prstGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" prst="rightArrow"><a:avLst><a:gd name="adj1" fmla="val 75000"/><a:gd name="adj2" fmla="val 25000"/><a:gd name="unused" fmla="*/ 2 3"/><a:gd name="oversized" fmla="val 100001"/></a:avLst></a:prstGeom>"#,
        )
        .unwrap();
        let adjustments = drawing_shape_adjustments(xml.root_element(), false);
        assert_eq!(adjustments.get("adj1"), Some(&0.75));
        assert_eq!(adjustments.get("adj2"), Some(&0.25));
        assert!(!adjustments.contains_key("unused"));
        assert!(!adjustments.contains_key("oversized"));

        let geometry = BoxGeometry {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 40.0,
            transform: None,
        };
        let adjusted = shape_path_data_with_adjustments("rightArrow", geometry, &adjustments);
        let defaults = shape_path_data("rightArrow", geometry);
        assert_ne!(adjusted, defaults);
        assert!(adjusted.starts_with("F1 M 10,25 L 90,25 L 90,20"));
        assert!(adjusted.len() < 2_048);

        let default_arrow = shape_path_data("rightArrow", geometry);
        assert!(default_arrow.starts_with("F1 M 10,30 L 80,30 L 80,20"));
        assert_ne!(
            shape_path_data_with_adjustments("leftRightArrow", geometry, &adjustments),
            shape_path_data("leftRightArrow", geometry),
        );
        assert_ne!(
            shape_path_data_with_adjustments("notchedRightArrow", geometry, &adjustments),
            shape_path_data("notchedRightArrow", geometry),
        );

        for (preset, changes) in [
            ("roundRect", HashMap::from([("adj".to_owned(), 1.0)])),
            ("parallelogram", HashMap::from([("adj".to_owned(), 1.0)])),
            ("trapezoid", HashMap::from([("adj".to_owned(), 1.0)])),
            ("octagon", HashMap::from([("adj".to_owned(), 1.0)])),
            ("star5", HashMap::from([("adj".to_owned(), 0.49)])),
            (
                "rightArrow",
                HashMap::from([("adj1".to_owned(), 1.0), ("adj2".to_owned(), 1.0)]),
            ),
            (
                "leftRightArrow",
                HashMap::from([("adj1".to_owned(), 1.0), ("adj2".to_owned(), 1.0)]),
            ),
            (
                "upDownArrow",
                HashMap::from([("adj1".to_owned(), 1.0), ("adj2".to_owned(), 1.0)]),
            ),
            (
                "notchedRightArrow",
                HashMap::from([("adj1".to_owned(), 1.0), ("adj2".to_owned(), 1.0)]),
            ),
        ] {
            assert_path_inside(
                &shape_path_data_with_adjustments(preset, geometry, &changes),
                geometry,
            );
        }

        let round_rect = shape_path_data_with_adjustments(
            "roundRect",
            geometry,
            &HashMap::from([("adj".to_owned(), 0.4)]),
        );
        assert_ne!(round_rect, shape_path_data("roundRect", geometry));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn bounded_custom_drawingml_geometry_resolves_guides_and_bezier_paths() {
        let xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:custGeom><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst><a:gdLst><a:gd name="cut" fmla="*/ w adj 100000"/></a:gdLst><a:rect l="cut" t="t" r="r" b="b"/><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="cut" y="h"/></a:lnTo><a:cubicBezTo><a:pt x="cut" y="h"/><a:pt x="r" y="vc"/><a:pt x="r" y="b"/></a:cubicBezTo><a:close/></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="224466"/></a:solidFill></p:spPr>"#,
        )
        .unwrap();
        let geometry = BoxGeometry {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 40.0,
            transform: None,
        };
        let properties = xml.root_element();
        let custom_geometry = properties
            .children()
            .find(|node| is_drawing_node(*node, "custGeom"))
            .unwrap();
        let paths = custom_geometry_paths(custom_geometry, geometry).unwrap();
        assert_eq!(paths.len(), 1);
        let path = &paths[0];
        assert!(
            path.data
                .starts_with("F1 M 10,20 L 35,60 C 35,60 110,40 110,60 Z")
        );
        assert_eq!(path.fill, CustomPathFillMode::Normal);
        assert!(path.stroke);
        assert_eq!(
            custom_geometry_text_insets(custom_geometry, geometry),
            Some([25.0, 0.0, 0.0, 0.0])
        );

        let mut page = String::new();
        render_shape_fill(properties, geometry, &HashMap::new(), &mut page).unwrap();
        assert!(page.contains("Data=\"F1 M 10,20 L 35,60 C 35,60 110,40 110,60 Z\""));
        assert!(page.contains("Fill=\"#224466\""));

        let no_fill = parse_xml(
            br#"<a:custGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pathLst><a:path w="10" h="10" fill="none" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        )
        .unwrap();
        let paths = custom_geometry_paths(no_fill.root_element(), geometry).unwrap();
        assert_eq!(paths.len(), 1);
        let path = &paths[0];
        assert_eq!(path.fill, CustomPathFillMode::None);
        assert!(!path.stroke);
    }

    #[test]
    fn bounded_custom_drawingml_geometry_renders_multiple_independent_paths() {
        let xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:custGeom><a:pathLst><a:path w="100" h="100" fill="norm" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="0"/><a:pt x="100" y="100"/></a:lnTo><a:close/></a:path><a:path w="50" h="50" fill="none" stroke="1"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="50" y="50"/></a:lnTo></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="224466"/></a:solidFill><a:ln w="9525"><a:solidFill><a:srgbClr val="AA5500"/></a:solidFill></a:ln></p:spPr>"#,
        )
        .unwrap();
        let geometry = BoxGeometry {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 40.0,
            transform: None,
        };
        let properties = xml.root_element();
        let custom = properties
            .children()
            .find(|node| is_drawing_node(*node, "custGeom"))
            .unwrap();
        let paths = custom_geometry_paths(custom, geometry).unwrap();
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0].fill, CustomPathFillMode::Normal);
        assert!(!paths[0].stroke);
        assert_eq!(paths[1].fill, CustomPathFillMode::None);
        assert!(paths[1].stroke);

        let mut page = String::new();
        render_shape_fill(properties, geometry, &HashMap::new(), &mut page).unwrap();
        assert!(page.contains("Data=\"F1 M 10,20 L 110,20 L 110,60 Z\" Fill=\"#FF224466\""));
        assert!(page.contains("Data=\"F1 M 10,20 L 110,60\" Stroke=\"#FFAA5500\""));
        assert!(!page.contains("Data=\"F1 M 10,20 L 110,20 L 110,60 Z\" Stroke="));
        assert!(!page.contains("Data=\"F1 M 10,20 L 110,60\" Fill="));
    }

    #[test]
    fn custom_drawingml_path_fill_modes_render_bounded_light_and_dark_shading() {
        let xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:custGeom><a:pathLst><a:path w="10" h="10" fill="lighten" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="lightenLess" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="darken" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="darkenLess" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="none" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="224466"/></a:solidFill></p:spPr>"#,
        )
        .unwrap();
        let geometry = BoxGeometry {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 80.0,
            transform: None,
        };
        let mut page = String::new();
        render_shape_fill(xml.root_element(), geometry, &HashMap::new(), &mut page).unwrap();

        assert_eq!(page.matches("Fill=\"#FF224466\"").count(), 4);
        assert_eq!(page.matches("Fill=\"#80FFFFFF\"").count(), 1);
        assert_eq!(page.matches("Fill=\"#40FFFFFF\"").count(), 1);
        assert_eq!(page.matches("Fill=\"#80000000\"").count(), 1);
        assert_eq!(page.matches("Fill=\"#40000000\"").count(), 1);
        assert!(page.len() < 16_384, "custom path shading remains bounded");
    }

    #[test]
    fn drawingml_shape_line_joins_map_to_bounded_xps_attributes() {
        for (source, expected_kind, expected_limit) in [
            (
                br#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:round/></a:ln>"#.as_slice(),
                Some("Round"),
                None,
            ),
            (
                br#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:bevel/></a:ln>"#.as_slice(),
                Some("Bevel"),
                None,
            ),
            (
                br#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:miter lim="400000"/></a:ln>"#.as_slice(),
                Some("Miter"),
                Some(4.0),
            ),
            (
                br#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:miter lim="2147483648"/></a:ln>"#.as_slice(),
                Some("Miter"),
                None,
            ),
            (
                br#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:miter lim="999999999"/></a:ln>"#.as_slice(),
                Some("Miter"),
                Some(MAX_SHAPE_MITER_LIMIT),
            ),
        ] {
            let xml = parse_xml(source).unwrap();
            let join = drawing_shape_line_join(Some(xml.root_element()));
            assert_eq!(join.kind, expected_kind);
            assert_eq!(join.miter_limit, expected_limit);
            let mut attributes = String::new();
            append_shape_line_join(&mut attributes, join);
            if let Some(kind) = expected_kind {
                assert!(attributes.contains(&format!("StrokeLineJoin=\"{kind}\"")));
            }
            if let Some(limit) = expected_limit {
                assert!(attributes.contains(&format!("StrokeMiterLimit=\"{}\"", number(limit))));
            }
        }

        let xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="triangle"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="224466"/></a:solidFill><a:ln><a:solidFill><a:srgbClr val="AA5500"/></a:solidFill><a:bevel/></a:ln></p:spPr>"#,
        )
        .unwrap();
        let mut page = String::new();
        render_shape_fill(
            xml.root_element(),
            BoxGeometry {
                x: 0.0,
                y: 0.0,
                width: 40.0,
                height: 40.0,
                transform: None,
            },
            &HashMap::new(),
            &mut page,
        )
        .unwrap();
        assert!(page.contains("StrokeLineJoin=\"Bevel\""));
    }

    #[test]
    fn custom_drawingml_geometry_path_count_is_bounded() {
        let paths = (0..=MAX_CUSTOM_SHAPE_PATHS)
            .map(|_| {
                "<a:path w=\"10\" h=\"10\"><a:moveTo><a:pt x=\"0\" y=\"0\"/></a:moveTo></a:path>"
            })
            .collect::<String>();
        let source = format!(
            "<a:custGeom xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:pathLst>{paths}</a:pathLst></a:custGeom>"
        );
        let xml = parse_xml(source.as_bytes()).unwrap();
        let geometry = BoxGeometry {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
            transform: None,
        };
        assert!(custom_geometry_paths(xml.root_element(), geometry).is_none());
    }

    #[test]
    fn custom_drawingml_geometry_rejects_unsupported_or_unbounded_commands() {
        let geometry = BoxGeometry {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
            transform: None,
        };
        for source in [
            br#"<a:custGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:arcTo wR="50" hR="50" stAng="0" swAng="10800000"/></a:path></a:pathLst></a:custGeom>"#.as_slice(),
            br#"<a:custGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="1000000001" y="0"/></a:moveTo></a:path></a:pathLst></a:custGeom>"#.as_slice(),
        ] {
            let xml = parse_xml(source).unwrap();
            assert!(custom_geometry_paths(xml.root_element(), geometry).is_none());
        }
    }

    #[test]
    fn custom_drawingml_elliptical_arcs_become_bounded_cubic_segments() {
        let xml = parse_xml(
            br#"<a:custGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="r" y="vc"/></a:moveTo><a:arcTo wR="50" hR="50" stAng="0" swAng="5400000"/><a:close/></a:path></a:pathLst></a:custGeom>"#,
        )
        .unwrap();
        let geometry = BoxGeometry {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 40.0,
            transform: None,
        };
        let paths = custom_geometry_paths(xml.root_element(), geometry).unwrap();
        assert_eq!(paths.len(), 1);
        let path = &paths[0];
        assert!(path.data.contains(" C "));
        assert!(path.data.ends_with(" Z"));
        assert!(path.data.len() < MAX_CUSTOM_PATH_BYTES);
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_shape_right_paragraph_margin_reduces_wrapping_and_alignment_width() {
        let xml = parse_xml(
            r#"<p:sp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="4572000" cy="914400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:pPr algn="r" marR="2857500"/><a:r><a:rPr sz="1800"/><a:t>one two three four five six</a:t></a:r></a:p></p:txBody></p:sp>"#.as_bytes(),
        )
        .unwrap();
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;
        render_shape(
            xml.root_element(),
            &HashMap::new(),
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
            &ThemeFillStyles::default(),
            &ThemeEffectStyles::default(),
            &HashMap::new(),
            480.0,
            96.0,
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(glyphs >= 2, "the right margin should wrap the paragraph");
        assert!(
            page.contains("OriginY=\"48\""),
            "wrapped line should use the next baseline: {page}"
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_import_keeps_slide_canvas_positioned_text_links_and_contents_title() {
        let input = sample_presentation(false, false, false, false, false);
        let fixed_bytes =
            open(Cursor::new(input.as_slice()), input.len() as u64, "sample").unwrap();
        let fixed = crate::xps::FixedSequence::open(fixed_bytes, "sample").unwrap();

        assert_eq!(fixed.page_count(), 1);
        assert_eq!(fixed.page_size(0).unwrap(), (960.0, 540.0));
        assert_eq!(fixed.outline()[0].title, "Fixed slide text");
        assert_eq!(fixed.page_text(0).unwrap().text, "Fixed slide text");
        assert_eq!(fixed.page_links(0).unwrap().len(), 1);

        let page = String::from_utf8(fixed.page_xml(0).unwrap()).unwrap();
        assert!(page.contains("OriginX=\"192\""));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("Fill=\"#FF112233\""));
        assert!(page.contains("NavigateUri=\"https://example.com/reading\""));
        assert!(page.contains("ReaderFontFamily=\"Aptos Display\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_import_inherits_layout_placeholder_position_and_basic_text_defaults() {
        let input = sample_presentation(true, false, false, false, false);
        let fixed_bytes =
            open(Cursor::new(input.as_slice()), input.len() as u64, "sample").unwrap();
        let fixed = crate::xps::FixedSequence::open(fixed_bytes, "sample").unwrap();
        let page = String::from_utf8(fixed.page_xml(0).unwrap()).unwrap();

        assert!(page.contains("OriginX=\"192\""));
        assert!(page.contains("FontRenderingEmSize=\"48\""));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("StyleSimulations=\"BoldSimulation\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_import_applies_inherited_drawingml_superscript_baseline() {
        let input = sample_presentation(false, false, false, false, true);
        let fixed_bytes =
            open(Cursor::new(input.as_slice()), input.len() as u64, "sample").unwrap();
        let fixed = crate::xps::FixedSequence::open(fixed_bytes, "sample").unwrap();
        let page = String::from_utf8(fixed.page_xml(0).unwrap()).unwrap();

        assert!(page.contains("OriginY=\"110.72\""));
        assert!(page.contains("UnicodeString=\"Fixed slide text\""));
    }

    #[test]
    fn layout_placeholder_inherits_geometry_and_text_defaults_from_master() {
        let entries = [
            (
                "ppt/slideLayouts/layout1.xml",
                r#"<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/></p:spTree></p:cSld></p:sldLayout>"#,
            ),
            (
                "ppt/slideLayouts/_rels/layout1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="master" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/master1.xml"/></Relationships>"#,
            ),
            (
                "ppt/slideMasters/master1.xml",
                r#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="1" name="Master title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="457200"/><a:ext cx="3657600" cy="914400"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="3000" b="1"><a:latin typeface="Noto Serif"/><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:defRPr></a:pPr></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldMaster>"#,
            ),
        ];
        let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (path, xml) in entries {
            writer.start_file(path, options).unwrap();
            writer.write_all(xml.as_bytes()).unwrap();
        }
        let package = writer.finish().unwrap().into_inner();
        let mut zip = ZipArchive::new(Cursor::new(package)).unwrap();
        let mut parts = BTreeMap::new();
        for index in 0..zip.len() {
            let name = zip.by_index(index).unwrap().name().to_owned();
            parts.insert(name, index);
        }
        let slide_relationships = relationships(
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="layout" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/layout1.xml"/></Relationships>"#,
            "ppt/slides/slide1.xml",
        )
        .unwrap();
        let placeholders = slide_layout_placeholders(
            &mut zip,
            &parts,
            &slide_relationships,
            &HashMap::from([("accent1".to_owned(), "#FF336699".to_owned())]),
            &ThemeFonts::default(),
            960.0,
            540.0,
        )
        .unwrap();
        let title = &placeholders["type:title"];
        assert_eq!(title.geometry.x, 96.0);
        assert_eq!(title.geometry.y, 48.0);
        assert_eq!(title.font_size, Some(30.0));
        assert_eq!(title.fill.as_deref(), Some("#FF336699"));
        assert_eq!(title.font_family.as_deref(), Some("Noto Serif"));
        assert_eq!(title.style.bold, Some(true));
    }

    #[test]
    fn grouped_slide_shapes_apply_bounded_child_coordinate_transforms() {
        let xml = parse_xml(
            br#"<p:spTree xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:grpSp><p:nvGrpSpPr/><p:grpSpPr><a:xfrm><a:off x="914400" y="457200"/><a:ext cx="4572000" cy="2743200"/><a:chOff x="0" y="0"/><a:chExt cx="2286000" cy="914400"/></a:xfrm><a:effectLst><a:alphaModFix amt="25000"/></a:effectLst></p:grpSpPr><p:sp><p:nvSpPr/><p:spPr><a:xfrm><a:off x="457200" y="304800"/><a:ext cx="914400" cy="304800"/></a:xfrm><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:spPr><p:txBody><a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:r><a:rPr sz="1800"/><a:t>Grouped</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp></p:spTree>"#,
        )
        .unwrap();
        let empty_package = ZipWriter::new(std::io::Cursor::new(Vec::new()))
            .finish()
            .unwrap()
            .into_inner();
        let mut zip = ZipArchive::new(Cursor::new(empty_package)).unwrap();
        let mut page = String::new();
        let mut paragraph_count = 0;
        let mut glyph_count = 0;
        let mut group_count = 0;
        let mut chart_count = 0;
        let mut smartart_count = 0;
        let mut image_resources = HashMap::new();
        let mut image_bytes = 0;
        let mut svg_pixels = 0;

        render_slide_children(
            xml.root_element(),
            0,
            &mut group_count,
            &mut chart_count,
            &mut smartart_count,
            &HashMap::new(),
            &BTreeMap::new(),
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
            &ThemeFillStyles::default(),
            &ThemeEffectStyles::default(),
            &HashMap::new(),
            &HashMap::new(),
            &mut zip,
            &BTreeMap::new(),
            &mut image_resources,
            &mut image_bytes,
            &mut svg_pixels,
            960.0,
            540.0,
            &mut page,
            &mut paragraph_count,
            &mut glyph_count,
        )
        .unwrap();

        assert_eq!(group_count, 1);
        assert!(page.contains("<Canvas Opacity=\"0.25\" RenderTransform=\"2,0,0,3,96,48\">"));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("OriginX=\"48\""));
    }

    #[test]
    fn slide_tree_renders_connector_shapes_with_theme_line_references() {
        let xml = parse_xml(
            br#"<p:spTree xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cxnSp><p:nvCxnSpPr/><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style></p:cxnSp><p:cxnSp><p:nvCxnSpPr/><p:spPr><a:xfrm><a:off x="0" y="914400"/><a:ext cx="914400" cy="0"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style></p:cxnSp><p:cxnSp><p:nvCxnSpPr/><p:spPr><a:xfrm><a:off x="1828800" y="0"/><a:ext cx="0" cy="457200"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style></p:cxnSp><p:cxnSp><p:nvCxnSpPr/><p:spPr><a:xfrm><a:off x="2743200" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="lineInv"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style></p:cxnSp><p:cxnSp><p:nvCxnSpPr/><p:spPr><a:xfrm><a:off x="3657600" y="914400"/><a:ext cx="914400" cy="0"/></a:xfrm><a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style></p:cxnSp><p:cxnSp><p:nvCxnSpPr/><p:spPr><a:xfrm><a:off x="4572000" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="bentConnector3"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style></p:cxnSp></p:spTree>"#,
        )
        .unwrap();
        let empty_package = ZipWriter::new(std::io::Cursor::new(Vec::new()))
            .finish()
            .unwrap()
            .into_inner();
        let mut zip = ZipArchive::new(Cursor::new(empty_package)).unwrap();
        let line_styles = vec![Some(TableBorder {
            color: "#FF445566".into(),
            thickness: 2.0,
            compound: CompoundLine::Single,
            dash_array: None,
            dash_cap: None,
            head_end: None,
            tail_end: None,
        })];
        let colors = HashMap::from([("accent1".to_owned(), "#FF112233".to_owned())]);
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;
        let mut groups = 0;
        let mut charts = 0;
        let mut diagrams = 0;
        let mut images = HashMap::new();
        let mut image_bytes = 0;
        let mut svg_pixels = 0;

        render_slide_children(
            xml.root_element(),
            0,
            &mut groups,
            &mut charts,
            &mut diagrams,
            &HashMap::new(),
            &BTreeMap::new(),
            &colors,
            &ThemeFonts::default(),
            &line_styles,
            &ThemeFillStyles::default(),
            &ThemeEffectStyles::default(),
            &HashMap::new(),
            &HashMap::new(),
            &mut zip,
            &BTreeMap::new(),
            &mut images,
            &mut image_bytes,
            &mut svg_pixels,
            960.0,
            540.0,
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("Data=\"M 0,0 L 96,48\""));
        assert!(page.contains("Data=\"M 0,96 L 96,96\""));
        assert!(page.contains("Data=\"M 192,0 L 192,48\""));
        assert!(page.contains("Data=\"M 288,48 L 384,0\""));
        assert!(page.contains("Data=\"M 384,96 L 480,96\""));
        assert!(page.contains("Data=\"M 480,0 L 528,0 L 528,48 L 576,48\""));
        assert!(!page.contains("Data=\"F1 M 480,0 L 576,0"));
        assert_eq!(page.matches("Stroke=\"#FF112233\"").count(), 6);
        assert!(!page.contains("Stroke=\"#FF445566\""));

        let adjusted = HashMap::from([("adj1".to_owned(), 0.75)]);
        assert_eq!(
            shape_path_data_with_adjustments(
                "bentConnector3",
                BoxGeometry {
                    x: 480.0,
                    y: 0.0,
                    width: 96.0,
                    height: 48.0,
                    transform: None,
                },
                &adjusted,
            ),
            "M 480,0 L 552,0 L 552,48 L 576,48"
        );
    }

    #[test]
    fn pptx_connector_family_matches_drawingml_paths_and_adjustments() {
        let geometry = BoxGeometry {
            x: 5.0,
            y: 7.0,
            width: 100.0,
            height: 80.0,
            transform: None,
        };
        let defaults = HashMap::new();
        for (preset, expected) in [
            ("bentConnector2", "M 5,7 L 105,7 L 105,87"),
            ("bentConnector3", "M 5,7 L 55,7 L 55,87 L 105,87"),
            ("bentConnector4", "M 5,7 L 55,7 L 55,47 L 105,47 L 105,87"),
            (
                "bentConnector5",
                "M 5,7 L 55,7 L 55,47 L 55,47 L 55,87 L 105,87",
            ),
            ("curvedConnector2", "M 5,7 C 55,7 105,47 105,87"),
            (
                "curvedConnector3",
                "M 5,7 C 30,7 55,27 55,47 C 55,67 80,87 105,87",
            ),
            (
                "curvedConnector4",
                "M 5,7 C 30,7 55,17 55,27 C 55,37 67.5,47 80,47 C 92.5,47 105,67 105,87",
            ),
            (
                "curvedConnector5",
                "M 5,7 C 30,7 55,17 55,27 C 55,37 55,47 55,47 C 55,47 55,57 55,67 C 55,77 80,87 105,87",
            ),
        ] {
            assert_eq!(
                shape_path_data_with_adjustments(preset, geometry, &defaults),
                expected,
                "default {preset} geometry"
            );
        }

        let adjusted = HashMap::from([
            ("adj1".to_owned(), 0.25),
            ("adj2".to_owned(), 0.75),
            ("adj3".to_owned(), 0.75),
        ]);
        for (preset, expected) in [
            ("bentConnector3", "M 5,7 L 30,7 L 30,87 L 105,87"),
            ("bentConnector4", "M 5,7 L 30,7 L 30,67 L 105,67 L 105,87"),
            (
                "bentConnector5",
                "M 5,7 L 30,7 L 30,67 L 80,67 L 80,87 L 105,87",
            ),
            (
                "curvedConnector3",
                "M 5,7 C 17.5,7 30,27 30,47 C 30,67 67.5,87 105,87",
            ),
            (
                "curvedConnector4",
                "M 5,7 C 17.5,7 30,22 30,37 C 30,52 48.75,67 67.5,67 C 86.25,67 105,77 105,87",
            ),
            (
                "curvedConnector5",
                "M 5,7 C 17.5,7 30,22 30,37 C 30,52 42.5,67 55,67 C 67.5,67 80,72 80,77 C 80,82 92.5,87 105,87",
            ),
        ] {
            assert_eq!(
                shape_path_data_with_adjustments(preset, geometry, &adjusted),
                expected,
                "adjusted {preset} geometry"
            );
        }

        let parsed = parse_xml(
            br#"<a:prstGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" prst="bentConnector4"><a:avLst><a:gd name="adj1" fmla="val -25000"/><a:gd name="adj2" fmla="val 125000"/></a:avLst></a:prstGeom>"#,
        )
        .unwrap();
        let parsed_adjustments = drawing_shape_adjustments(parsed.root_element(), true);
        assert_eq!(
            shape_path_data_with_adjustments("bentConnector4", geometry, &parsed_adjustments),
            "M 5,7 L -20,7 L -20,107 L 105,107 L 105,87",
            "DrawingML connector guides allow signed and out-of-frame bend positions"
        );
    }

    #[test]
    fn pptx_connector_arrowheads_follow_the_terminal_segment() {
        for (preset, expected_tail) in [
            ("bentConnector4", "M 90,80 L 87,74 L 93,74 Z"),
            ("curvedConnector5", "M 90,80 L 84,83 L 84,77 Z"),
        ] {
            let xml = format!(
                r#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom><a:ln w="19050"><a:solidFill><a:srgbClr val="224466"/></a:solidFill><a:headEnd type="triangle"/><a:tailEnd type="triangle"/></a:ln></p:spPr>"#
            );
            let xml = parse_xml(xml.as_bytes()).unwrap();
            let mut page = String::new();
            render_shape_fill(
                xml.root_element(),
                BoxGeometry {
                    x: 10.0,
                    y: 20.0,
                    width: 80.0,
                    height: 60.0,
                    transform: None,
                },
                &HashMap::new(),
                &mut page,
            )
            .unwrap();

            assert!(page.contains("M 10,20 L 16,17 L 16,23 Z"), "{preset} head");
            assert!(page.contains(expected_tail), "{preset} tail");
            assert!(page.contains("Stroke=\"#FF224466\""), "{preset} line");
        }
    }

    #[test]
    fn custom_pptx_connector_markers_follow_bezier_endpoint_tangents() {
        let xml = parse_xml(
            br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:custGeom><a:avLst/><a:gdLst/><a:pathLst><a:path w="100" h="100" fill="none"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:cubicBezTo><a:pt x="25" y="0"/><a:pt x="75" y="100"/><a:pt x="100" y="100"/></a:cubicBezTo></a:path></a:pathLst></a:custGeom><a:ln w="19050"><a:solidFill><a:srgbClr val="224466"/></a:solidFill><a:headEnd type="triangle"/><a:tailEnd type="triangle"/></a:ln></p:spPr>"#,
        )
        .unwrap();
        let mut page = String::new();
        render_shape_fill_with_theme_effects(
            xml.root_element(),
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 60.0,
                transform: None,
            },
            &HashMap::new(),
            &[],
            &ThemeFillStyles::default(),
            &ThemeEffectStyles::default(),
            None,
            None,
            None,
            true,
            &mut page,
        )
        .unwrap();

        assert!(
            page.contains("M 10,20 L 16,17 L 16,23 Z"),
            "head marker: {page}"
        );
        assert!(
            page.contains("M 90,80 L 84,83 L 84,77 Z"),
            "tail marker: {page}"
        );
    }

    #[test]
    fn slide_shape_alpha_modulation_wraps_fill_outline_and_text_as_one_visual() {
        let xml = parse_xml(
            br#"<p:spTree xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:sp><p:nvSpPr/><p:spPr><a:xfrm><a:off x="914400" y="457200"/><a:ext cx="1828800" cy="914400"/></a:xfrm><a:solidFill><a:srgbClr val="336699"/></a:solidFill><a:effectLst><a:alphaModFix amt="40000"/></a:effectLst></p:spPr><p:txBody><a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:r><a:rPr sz="1800"/><a:t>Translucent</a:t></a:r></a:p></p:txBody></p:sp></p:spTree>"#,
        )
        .unwrap();
        let empty_package = ZipWriter::new(std::io::Cursor::new(Vec::new()))
            .finish()
            .unwrap()
            .into_inner();
        let mut zip = ZipArchive::new(Cursor::new(empty_package)).unwrap();
        let mut page = String::new();
        let mut paragraph_count = 0;
        let mut glyph_count = 0;
        let mut group_count = 0;
        let mut chart_count = 0;
        let mut smartart_count = 0;
        let mut image_resources = HashMap::new();
        let mut image_bytes = 0;
        let mut svg_pixels = 0;

        render_slide_children(
            xml.root_element(),
            0,
            &mut group_count,
            &mut chart_count,
            &mut smartart_count,
            &HashMap::new(),
            &BTreeMap::new(),
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
            &ThemeFillStyles::default(),
            &ThemeEffectStyles::default(),
            &HashMap::new(),
            &HashMap::new(),
            &mut zip,
            &BTreeMap::new(),
            &mut image_resources,
            &mut image_bytes,
            &mut svg_pixels,
            960.0,
            540.0,
            &mut page,
            &mut paragraph_count,
            &mut glyph_count,
        )
        .unwrap();

        assert!(page.starts_with("<Canvas Opacity=\"0.4\">"));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("Translucent"));
        assert!(page.ends_with("</Canvas>"));
        assert_eq!(paragraph_count, 1);
    }

    #[test]
    fn picture_alpha_modulation_reads_bounded_picture_shape_properties() {
        let valid = parse_xml(
            br#"<p:pic xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:spPr><a:effectLst><a:alphaModFix amt="30000"/></a:effectLst></p:spPr></p:pic>"#,
        )
        .unwrap();
        let invalid = parse_xml(
            br#"<p:pic xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:spPr><a:effectLst><a:alphaModFix amt="-1"/></a:effectLst></p:spPr></p:pic>"#,
        )
        .unwrap();

        assert_eq!(
            drawing_visual_alpha_modulation(valid.root_element()),
            Some(0.3)
        );
        assert_eq!(
            drawing_visual_alpha_modulation(invalid.root_element()),
            None
        );
    }

    #[test]
    fn group_alpha_modulation_uses_only_finite_drawingml_percentages() {
        let valid = parse_xml(
            br#"<p:grpSp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:grpSpPr><a:effectLst><a:alphaModFix amt="75000"/></a:effectLst></p:grpSpPr></p:grpSp>"#,
        )
        .unwrap();
        let invalid = parse_xml(
            br#"<p:grpSp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:grpSpPr><a:effectLst><a:alphaModFix amt="100001"/></a:effectLst></p:grpSpPr></p:grpSp>"#,
        )
        .unwrap();
        let malformed = parse_xml(
            br#"<p:grpSp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:grpSpPr><a:effectLst><a:alphaModFix amt="NaN"/></a:effectLst></p:grpSpPr></p:grpSp>"#,
        )
        .unwrap();

        assert_eq!(group_alpha_modulation(valid.root_element()), Some(0.75));
        assert_eq!(group_alpha_modulation(invalid.root_element()), None);
        assert_eq!(group_alpha_modulation(malformed.root_element()), None);
    }

    #[test]
    fn slide_master_color_map_is_loaded_and_slide_override_takes_precedence() {
        let entries = [
            (
                "ppt/slideLayouts/_rels/layout1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="master" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/master1.xml"/></Relationships>"#,
            ),
            (
                "ppt/slideMasters/master1.xml",
                r#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:clrMap bg1="lt1" tx1="accent1" bg2="lt2" tx2="accent2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:sldMaster>"#,
            ),
        ];
        let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (path, xml) in entries {
            writer.start_file(path, options).unwrap();
            writer.write_all(xml.as_bytes()).unwrap();
        }
        let package = writer.finish().unwrap().into_inner();
        let mut zip = ZipArchive::new(Cursor::new(package)).unwrap();
        let mut parts = BTreeMap::new();
        for index in 0..zip.len() {
            let path = zip.by_index(index).unwrap().name().to_owned();
            parts.insert(path, index);
        }
        let mapping =
            slide_master_color_map(&mut zip, &parts, "ppt/slideLayouts/layout1.xml").unwrap();
        assert_eq!(mapping.get("tx1").map(String::as_str), Some("accent1"));

        let theme_colors = HashMap::from([
            ("dk1".to_owned(), "#FF000000".to_owned()),
            ("lt1".to_owned(), "#FFFFFFFF".to_owned()),
            ("accent1".to_owned(), "#FF336699".to_owned()),
            ("accent2".to_owned(), "#FFAA4400".to_owned()),
            ("tx1".to_owned(), "#FF000000".to_owned()),
            ("bg1".to_owned(), "#FFFFFFFF".to_owned()),
        ]);
        let inherited_slide = parse_xml(
            br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
        )
        .unwrap();
        let inherited = slide_theme_colors(inherited_slide.root_element(), &theme_colors, &mapping);
        assert_eq!(inherited.get("tx1").map(String::as_str), Some("#FF336699"));

        let overridden_slide = parse_xml(
            br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:clrMapOvr><a:overrideClrMapping tx1="accent2"/></p:clrMapOvr></p:sld>"#,
        )
        .unwrap();
        let overridden =
            slide_theme_colors(overridden_slide.root_element(), &theme_colors, &mapping);
        assert_eq!(overridden.get("tx1").map(String::as_str), Some("#FFAA4400"));
    }

    #[test]
    fn theme_font_scheme_and_run_references_resolve_to_bounded_families() {
        let theme = parse_theme_fonts(
            br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme><a:majorFont><a:latin typeface="Aptos Display"/><a:ea typeface="Noto Sans CJK SC"/><a:cs typeface="Noto Sans"/></a:majorFont><a:minorFont><a:latin typeface="Aptos"/><a:ea typeface="Noto Serif CJK SC"/><a:cs typeface="Noto Sans"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#,
        )
        .unwrap();
        let run = parse_xml(
            br#"<a:rPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:latin typeface="+mj-lt"/></a:rPr>"#,
        )
        .unwrap();
        let family = typeface_from_properties(Some(run.root_element()), &theme);

        assert_eq!(family.as_deref(), Some("Aptos Display"));
        assert_eq!(theme.resolve("+mn-ea"), Some("Noto Serif CJK SC"));
        assert_eq!(theme.default_latin(), Some("Aptos"));
        assert_eq!(theme.resolve("Unsafe\";color:red"), None);
    }

    #[test]
    fn shape_style_theme_references_render_fill_line_effect_and_font() {
        let theme = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme><a:majorFont><a:latin typeface="Major Display"/></a:majorFont><a:minorFont><a:latin typeface="Minor Text"/></a:minorFont></a:fontScheme><a:fmtScheme><a:fillStyleLst><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="25400"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst><a:outerShdw blurRad="0" dist="0" dir="0"><a:schemeClr val="phClr"/></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
        let colors = HashMap::from([
            ("accent1".to_owned(), "#FF112233".to_owned()),
            ("accent2".to_owned(), "#FF445566".to_owned()),
            ("accent3".to_owned(), "#FF778899".to_owned()),
        ]);
        let fill_styles = parse_theme_fill_styles(theme).unwrap();
        let line_styles = parse_theme_line_styles(theme, &colors).unwrap();
        let effect_styles = parse_theme_effect_styles(theme).unwrap();
        let fonts = parse_theme_fonts(
            br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme><a:majorFont><a:latin typeface="Major Display"/></a:majorFont><a:minorFont><a:latin typeface="Minor Text"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#,
        )
        .unwrap();
        let shape = parse_xml(
            br#"<p:sp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="1"><a:schemeClr val="accent2"/></a:effectRef><a:fontRef idx="major"><a:schemeClr val="accent3"/></a:fontRef></p:style><p:txBody><a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:r><a:t>Theme style</a:t></a:r></a:p></p:txBody></p:sp>"#,
        )
        .unwrap();
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;

        render_shape(
            shape.root_element(),
            &HashMap::new(),
            &colors,
            &fonts,
            &line_styles,
            &fill_styles,
            &effect_styles,
            &HashMap::new(),
            960.0,
            540.0,
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("Fill=\"#FF112233\""));
        assert!(page.contains("Stroke=\"#FF112233\""));
        assert!(page.contains("Fill=\"#FF445566\""));
        assert!(page.contains("Fill=\"#FF778899\""));
        assert!(page.contains("ReaderFontFamily=\"Major Display\""));

        let direct_shape = parse_xml(
            br#"<p:sp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="AABBCC"/></a:solidFill><a:ln w="25400"><a:solidFill><a:srgbClr val="ABCDEF"/></a:solidFill></a:ln></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:fontRef idx="major"><a:schemeClr val="accent3"/></a:fontRef></p:style><p:txBody><a:bodyPr lIns="0" rIns="0" tIns="0" bIns="0"/><a:lstStyle/><a:p><a:r><a:rPr><a:solidFill><a:srgbClr val="010203"/></a:solidFill><a:latin typeface="Direct Face"/></a:rPr><a:t>Direct style</a:t></a:r></a:p></p:txBody></p:sp>"#,
        )
        .unwrap();
        let mut direct_page = String::new();
        render_shape(
            direct_shape.root_element(),
            &HashMap::new(),
            &colors,
            &fonts,
            &line_styles,
            &fill_styles,
            &effect_styles,
            &HashMap::new(),
            960.0,
            540.0,
            &mut direct_page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();
        assert!(direct_page.contains("Fill=\"#FFAABBCC\""));
        assert!(direct_page.contains("Stroke=\"#FFABCDEF\""));
        assert!(direct_page.contains("Fill=\"#FF010203\""));
        assert!(direct_page.contains("ReaderFontFamily=\"Direct Face\""));
        assert!(!direct_page.contains("Fill=\"#FF112233\""));
        assert!(!direct_page.contains("Fill=\"#FF778899\""));

        let cleared_shape = parse_xml(
            br#"<p:sp xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style></p:sp>"#,
        )
        .unwrap();
        let mut cleared_page = String::new();
        render_shape(
            cleared_shape.root_element(),
            &HashMap::new(),
            &colors,
            &fonts,
            &line_styles,
            &fill_styles,
            &effect_styles,
            &HashMap::new(),
            960.0,
            540.0,
            &mut cleared_page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();
        assert!(cleared_page.is_empty());
    }

    #[test]
    fn theme_font_scheme_selects_language_specific_script_faces() {
        let theme = parse_theme_fonts(
            br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme><a:majorFont><a:latin typeface="Aptos Display"/><a:ea typeface="Noto Sans CJK"/><a:cs typeface="Noto Sans"/><a:font script="Jpan" typeface="Noto Sans JP"/><a:font script="Hans" typeface="Noto Sans SC"/><a:font script="Hant" typeface="Noto Sans TC"/><a:font script="Hang" typeface="Noto Sans KR"/><a:font script="Arab" typeface="Noto Naskh Arabic"/></a:majorFont><a:minorFont><a:latin typeface="Aptos"/><a:ea typeface="Noto Serif CJK"/><a:cs typeface="Noto Serif"/><a:font script="Hant" typeface="Noto Serif TC"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#,
        )
        .unwrap();
        let family = |attributes: &str, child: &str| {
            let xml = format!(
                r#"<a:rPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" {attributes}>{child}</a:rPr>"#
            );
            let parsed = parse_xml(xml.as_bytes()).unwrap();
            typeface_from_properties(Some(parsed.root_element()), &theme)
        };

        assert_eq!(
            family("lang=\"ja-JP\"", r#"<a:ea typeface="+mj-ea"/>"#).as_deref(),
            Some("Noto Sans JP")
        );
        assert_eq!(
            family("lang=\"zh-CN\"", r#"<a:ea typeface="+mj-ea"/>"#).as_deref(),
            Some("Noto Sans SC")
        );
        assert_eq!(
            family("lang=\"zh-Hant-TW\"", r#"<a:ea typeface="+mn-ea"/>"#).as_deref(),
            Some("Noto Serif TC")
        );
        assert_eq!(
            family("lang=\"ko-KR\"", r#"<a:ea typeface="+mj-ea"/>"#).as_deref(),
            Some("Noto Sans KR")
        );
        assert_eq!(
            family("lang=\"ar-SA\"", r#"<a:cs typeface="+mj-cs"/>"#).as_deref(),
            Some("Noto Naskh Arabic")
        );
        assert_eq!(
            family(
                "lang=\"zh-Hant-TW\"",
                r#"<a:latin typeface="+mn-lt"/><a:ea typeface=""/>"#
            )
            .as_deref(),
            Some("Noto Serif TC")
        );
        assert_eq!(
            family("lang=\"en-US\"", r#"<a:latin typeface="+mn-lt"/>"#).as_deref(),
            Some("Aptos")
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_import_reads_basic_table_cell_text_in_layout_order() {
        let input = sample_presentation(false, true, false, false, false);
        let fixed_bytes =
            open(Cursor::new(input.as_slice()), input.len() as u64, "sample").unwrap();
        let fixed = crate::xps::FixedSequence::open(fixed_bytes, "sample").unwrap();
        let text = fixed.page_text(0).unwrap().text;
        let page = String::from_utf8(fixed.page_xml(0).unwrap()).unwrap();

        assert!(text.contains("First cell"));
        assert!(text.contains("Second cell"));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("Stroke=\"#FFFF0000\""));
        assert!(page.contains("ReaderFontFamily=\"Aptos\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn table_cell_keeps_each_run_style_decoration_and_link() {
        let xml = parse_xml(
            br#"<a:tc xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1200"/></a:pPr><a:r><a:rPr/><a:t>Read </a:t></a:r><a:r><a:rPr sz="2000" b="1" i="1" u="sng" strike="sng" baseline="25000"><a:solidFill><a:srgbClr val="336699"/></a:solidFill></a:rPr><a:hlinkClick r:id="link1"/><a:t>this</a:t></a:r></a:p></a:txBody></a:tc>"#,
        )
        .unwrap();
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;
        let links = HashMap::from([("link1".to_owned(), "#slide-4".to_owned())]);
        let fonts = ThemeFonts::default();
        render_table_cell(
            xml.root_element(),
            BoxGeometry {
                x: 0.0,
                y: 0.0,
                width: 240.0,
                height: 60.0,
                transform: None,
            },
            &links,
            &HashMap::new(),
            &fonts,
            &TableCellStyle::default(),
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Read \""));
        assert!(page.contains("UnicodeString=\"this\""));
        assert!(page.contains("FontRenderingEmSize=\"26.6667\""));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("StyleSimulations=\"BoldItalicSimulation\""));
        assert!(page.contains("NavigateUri=\"4.fpage\""));
        assert!(page.contains("Stroke=\"#FF336699\""));
        assert_eq!(glyphs, 2);
    }

    #[test]
    fn table_cell_right_paragraph_margin_reduces_wrap_width() {
        let xml = parse_xml(
            br#"<a:tc xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr marR="1016000"/><a:r><a:rPr sz="1800"/><a:t>one two three four five</a:t></a:r></a:p></a:txBody></a:tc>"#,
        )
        .unwrap();
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;
        render_table_cell(
            xml.root_element(),
            BoxGeometry {
                x: 0.0,
                y: 0.0,
                width: 180.0,
                height: 240.0,
                transform: None,
            },
            &HashMap::new(),
            &HashMap::new(),
            &ThemeFonts::default(),
            &TableCellStyle::default(),
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(
            page.matches("OriginY=").count() >= 3,
            "a right paragraph margin should create wrapped cell lines: {page}"
        );
    }

    fn test_table_border(color: &str, thickness: f64) -> TableBorder {
        TableBorder {
            color: color.to_owned(),
            thickness,
            compound: CompoundLine::Single,
            dash_array: None,
            dash_cap: None,
            head_end: None,
            tail_end: None,
        }
    }

    #[test]
    fn shared_table_border_prefers_width_then_later_cell_on_ties() {
        let narrow = test_table_border("#FF112233", 1.0);
        let wide = test_table_border("#FF445566", 2.0);
        assert_eq!(
            preferred_shared_table_border(Some(&narrow), Some(&wide))
                .map(|border| border.color.as_str()),
            Some("#FF445566")
        );
        assert_eq!(
            preferred_shared_table_border(Some(&wide), Some(&narrow))
                .map(|border| border.color.as_str()),
            Some("#FF445566")
        );

        let tied = test_table_border("#FF778899", 2.0);
        assert_eq!(
            preferred_shared_table_border(Some(&wide), Some(&tied))
                .map(|border| border.color.as_str()),
            Some("#FF778899")
        );
    }

    #[test]
    fn shared_table_edge_is_emitted_once_after_border_resolution() {
        let mut left_borders: [Option<TableBorder>; 4] = std::array::from_fn(|_| None);
        left_borders[1] = Some(test_table_border("#FF112233", 1.0));
        let mut right_borders: [Option<TableBorder>; 4] = std::array::from_fn(|_| None);
        right_borders[0] = Some(test_table_border("#FF445566", 2.0));
        let cells = [
            TableCellEdgeRecord {
                row_start: 0,
                row_end: 1,
                column_start: 0,
                column_end: 1,
                geometry: BoxGeometry {
                    x: 0.0,
                    y: 0.0,
                    width: 40.0,
                    height: 20.0,
                    transform: None,
                },
                borders: left_borders,
            },
            TableCellEdgeRecord {
                row_start: 0,
                row_end: 1,
                column_start: 1,
                column_end: 2,
                geometry: BoxGeometry {
                    x: 40.0,
                    y: 0.0,
                    width: 40.0,
                    height: 20.0,
                    transform: None,
                },
                borders: right_borders,
            },
        ];
        let mut page = String::new();
        render_table_edge_records(&cells, &[0.0, 40.0, 80.0], &[0.0, 20.0], &mut page).unwrap();

        assert_eq!(page.matches("Stroke=").count(), 1);
        assert!(page.contains("Stroke=\"#FF445566\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn table_cell_applies_paragraph_spacing_and_explicit_line_height() {
        let xml = parse_xml(
            br#"<a:tc xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:spcBef><a:spcPts val="1200"/></a:spcBef><a:lnSpc><a:spcPct val="150000"/></a:lnSpc><a:spcAft><a:spcPts val="600"/></a:spcAft><a:defRPr sz="1200"/></a:pPr><a:r><a:rPr sz="2000" baseline="25000"/><a:t>Wide</a:t></a:r></a:p><a:p><a:pPr><a:defRPr sz="1200"/></a:pPr><a:r><a:rPr/><a:t>Next</a:t></a:r></a:p></a:txBody></a:tc>"#,
        )
        .unwrap();
        let mut page = String::new();
        let mut paragraphs = 0;
        let mut glyphs = 0;
        render_table_cell(
            xml.root_element(),
            BoxGeometry {
                x: 0.0,
                y: 0.0,
                width: 240.0,
                height: 120.0,
                transform: None,
            },
            &HashMap::new(),
            &HashMap::new(),
            &ThemeFonts::default(),
            &TableCellStyle::default(),
            &mut page,
            &mut paragraphs,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Wide\""));
        assert!(page.contains("OriginY=\"43.7333\""));
        assert!(page.contains("UnicodeString=\"Next\""));
        assert!(page.contains("OriginY=\"81.76\""));
        assert_eq!(paragraphs, 2);
        assert_eq!(glyphs, 2);
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn table_style_regions_follow_table_toggles_and_theme_defaults() {
        let colors = HashMap::from([
            ("bg1".to_owned(), "#FFFFFFFF".to_owned()),
            ("tx1".to_owned(), "#FF111111".to_owned()),
        ]);
        let fonts = ThemeFonts {
            minor_latin: Some("Aptos".to_owned()),
            ..ThemeFonts::default()
        };
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="sample"><a:wholeTbl><a:tcStyle><a:fill><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></a:fill></a:tcStyle><a:tcTxStyle b="0"><a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef></a:tcTxStyle></a:wholeTbl><a:band1H><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:fill></a:tcStyle></a:band1H><a:firstRow><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:fill></a:tcStyle></a:firstRow><a:nwCell><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:fill></a:tcStyle></a:nwCell></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &fonts,
            &[],
        )
        .unwrap();
        let properties = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" firstRow="1" firstCol="1" bandRow="1"/>"#,
        )
        .unwrap();
        let style = &styles["sample"];
        let top_left = table_style_for_cell(style, Some(properties.root_element()), 0, 0, 2, 2);
        let top_right = table_style_for_cell(style, Some(properties.root_element()), 0, 1, 2, 2);
        let lower_left = table_style_for_cell(style, Some(properties.root_element()), 1, 0, 2, 2);
        let direct_cell = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:tcPr>"#,
        )
        .unwrap();
        let mut direct_override = top_right.clone();
        direct_override.overlay(&direct_table_cell_style(
            direct_cell.root_element(),
            &colors,
        ));

        assert_eq!(top_left.fill.as_deref(), Some("#FF00FF00"));
        assert_eq!(top_right.fill.as_deref(), Some("#FF0000FF"));
        assert_eq!(lower_left.fill.as_deref(), Some("#FFFF0000"));
        assert_eq!(lower_left.text_fill.as_deref(), Some("#FF111111"));
        assert_eq!(lower_left.font_family.as_deref(), Some("Aptos"));
        assert_eq!(lower_left.bold, Some(false));
        assert_eq!(direct_override.fill.as_deref(), Some("#FFFFFFFF"));
    }

    #[test]
    fn table_style_cell_borders_follow_drawingml_region_precedence_and_corner_toggles() {
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="precedence"><a:wholeTbl><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="111111"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:wholeTbl><a:firstCol><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="222222"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:firstCol><a:firstRow><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="333333"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:firstRow><a:lastCol><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="444444"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:lastCol><a:lastRow><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="555555"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:lastRow><a:neCell><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="666666"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:neCell><a:nwCell><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="777777"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:nwCell><a:seCell><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="888888"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:seCell><a:swCell><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="999999"/></a:solidFill></a:ln></a:left></a:tcBdr></a:tcStyle></a:swCell></a:tblStyle></a:tblStyleLst>"#,
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let style = &styles["precedence"];
        let all_regions = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" firstRow="1" firstCol="1" lastRow="1" lastCol="1"/>"#,
        )
        .unwrap();
        let top_left = table_style_for_cell(style, Some(all_regions.root_element()), 0, 0, 2, 2);
        let top_right = table_style_for_cell(style, Some(all_regions.root_element()), 0, 1, 2, 2);
        let bottom_left = table_style_for_cell(style, Some(all_regions.root_element()), 1, 0, 2, 2);
        let bottom_right =
            table_style_for_cell(style, Some(all_regions.root_element()), 1, 1, 2, 2);
        assert_eq!(top_left.borders[0].as_ref().unwrap().color, "#FF777777");
        assert_eq!(top_right.borders[0].as_ref().unwrap().color, "#FF666666");
        assert_eq!(bottom_left.borders[0].as_ref().unwrap().color, "#FF999999");
        assert_eq!(bottom_right.borders[0].as_ref().unwrap().color, "#FF888888");

        let first_row_only = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" firstRow="1"/>"#,
        )
        .unwrap();
        let top_left = table_style_for_cell(style, Some(first_row_only.root_element()), 0, 0, 2, 2);
        assert_eq!(top_left.borders[0].as_ref().unwrap().color, "#FF333333");

        let last_row_only = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" lastRow="1"/>"#,
        )
        .unwrap();
        let bottom_left =
            table_style_for_cell(style, Some(last_row_only.root_element()), 1, 0, 2, 2);
        assert_eq!(bottom_left.borders[0].as_ref().unwrap().color, "#FF555555");

        let toggles_off = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#,
        )
        .unwrap();
        let top_left = table_style_for_cell(style, Some(toggles_off.root_element()), 0, 0, 2, 2);
        let bottom_right =
            table_style_for_cell(style, Some(toggles_off.root_element()), 1, 1, 2, 2);
        assert_eq!(top_left.borders[0].as_ref().unwrap().color, "#FF111111");
        assert_eq!(bottom_right.borders[0].as_ref().unwrap().color, "#FF111111");
    }

    #[test]
    fn table_background_fills_render_under_cells_and_direct_fill_overrides_style() {
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="background"><a:tblBg><a:fill><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:fill></a:tblBg></a:tblStyle></a:tblStyleLst>"#,
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let background = styles["background"].background.as_ref().unwrap();
        assert_eq!(background.fill.as_deref(), Some("#FF112233"));

        let geometry = BoxGeometry {
            x: 12.0,
            y: 24.0,
            width: 80.0,
            height: 40.0,
            transform: None,
        };
        let mut style_page = String::new();
        render_table_background(background, geometry, &mut style_page).unwrap();
        assert!(
            style_page.contains("Data=\"F1 M 12,24 L 92,24 92,64 12,64 Z\" Fill=\"#FF112233\"")
        );

        let direct = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:solidFill><a:srgbClr val="AABBCC"/></a:solidFill></a:tblPr>"#,
        )
        .unwrap();
        let direct_background =
            table_background_fill(direct.root_element(), &HashMap::new()).unwrap();
        let mut direct_page = String::new();
        render_table_background(&direct_background, geometry, &mut direct_page).unwrap();
        assert!(direct_page.contains("Fill=\"#FFAABBCC\""));
        assert!(!direct_page.contains("#FF112233"));

        let clear = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:noFill/></a:tblPr>"#,
        )
        .unwrap();
        let clear_background =
            table_background_fill(clear.root_element(), &HashMap::new()).unwrap();
        let mut clear_page = String::new();
        render_table_background(&clear_background, geometry, &mut clear_page).unwrap();
        assert!(clear_page.is_empty());
    }

    #[test]
    fn table_background_gradient_and_pattern_use_bounded_cell_fill_renderers() {
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="gradient"><a:tblBg><a:fill><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:fill></a:tblBg></a:tblStyle><a:tblStyle styleId="pattern"><a:tblBg><a:fill><a:pattFill prst="pct25"><a:fgClr><a:srgbClr val="112233"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill></a:fill></a:tblBg></a:tblStyle></a:tblStyleLst>"#,
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let geometry = BoxGeometry {
            x: 0.0,
            y: 0.0,
            width: 96.0,
            height: 48.0,
            transform: None,
        };

        let mut gradient_page = String::new();
        render_table_background(
            styles["gradient"].background.as_ref().unwrap(),
            geometry,
            &mut gradient_page,
        )
        .unwrap();
        assert!(gradient_page.contains("GradientStop Color=\"#FF000000\""));
        assert!(gradient_page.contains("GradientStop Color=\"#FFFFFFFF\""));

        let mut pattern_page = String::new();
        render_table_background(
            styles["pattern"].background.as_ref().unwrap(),
            geometry,
            &mut pattern_page,
        )
        .unwrap();
        assert!(pattern_page.contains("TileMode=\"Tile\""));
        assert!(pattern_page.contains("#FF112233"));
        assert!(pattern_page.contains("#FFFFFFFF"));
    }

    #[test]
    fn table_background_fill_references_resolve_bounded_theme_fill_lists() {
        let theme = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="112233"/></a:accent1><a:accent2><a:srgbClr val="ABCDEF"/></a:accent2></a:clrScheme><a:fmtScheme><a:fillStyleLst><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:grpFill/><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:schemeClr val="lt1"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:fillStyleLst><a:bgFillStyleLst><a:pattFill prst="pct25"><a:fgClr><a:schemeClr val="phClr"/></a:fgClr><a:bgClr><a:schemeClr val="lt1"/></a:bgClr></a:pattFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
        let colors = parse_theme_colors(theme).unwrap();
        let fill_styles = parse_theme_fill_styles(theme).unwrap();
        assert_eq!(fill_styles.fills.len(), 3);
        assert_eq!(fill_styles.background_fills.len(), 1);

        let table_styles = parse_table_styles_with_theme_fills(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="solid"><a:tblBg><a:fillRef idx="1"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle><a:tblStyle styleId="unsupported"><a:tblBg><a:fillRef idx="2"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle><a:tblStyle styleId="gradient"><a:tblBg><a:fillRef idx="3"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle><a:tblStyle styleId="background"><a:tblBg><a:fillRef idx="1001"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle><a:tblStyle styleId="none"><a:tblBg><a:fillRef idx="0"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle><a:tblStyle styleId="none2"><a:tblBg><a:fillRef idx="1000"/></a:tblBg></a:tblStyle><a:tblStyle styleId="missing_background_slot"><a:tblBg><a:fillRef idx="1065"/></a:tblBg></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &[],
            &fill_styles,
        )
        .unwrap();

        assert_eq!(
            table_styles["solid"]
                .background
                .as_ref()
                .and_then(|background| background.fill.as_deref()),
            Some("#FFABCDEF")
        );
        assert!(table_styles["unsupported"].background.is_none());
        let gradient = table_styles["gradient"].background.as_ref().unwrap();
        assert_eq!(gradient.gradient.as_ref().unwrap().stops[0].1, "#FFABCDEF");
        let pattern = table_styles["background"].background.as_ref().unwrap();
        assert_eq!(pattern.pattern.as_ref().unwrap().foreground, "#FFABCDEF");
        assert_eq!(
            pattern.pattern.as_ref().unwrap().background.as_deref(),
            Some("#FFFFFFFF")
        );
        for id in ["none", "none2"] {
            let background = table_styles[id].background.as_ref().unwrap();
            assert!(background.fill.is_none());
            assert!(background.gradient.is_none());
            assert!(background.pattern.is_none());
        }
        assert!(table_styles["missing_background_slot"].background.is_none());
    }

    #[test]
    fn table_background_fill_references_resolve_theme_slots_past_64_and_999() {
        let mut theme = String::from(
            r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="112233"/></a:accent1><a:accent2><a:srgbClr val="ABCDEF"/></a:accent2></a:clrScheme><a:fmtScheme><a:fillStyleLst>"#,
        );
        for _ in 0..64 {
            theme.push_str("<a:grpFill/>");
        }
        theme.push_str(
            "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:fillStyleLst><a:bgFillStyleLst>",
        );
        for _ in 0..64 {
            theme.push_str("<a:grpFill/>");
        }
        let pattern = "<a:pattFill prst=\"pct25\"><a:fgClr><a:schemeClr val=\"phClr\"/></a:fgClr><a:bgClr><a:schemeClr val=\"lt1\"/></a:bgClr></a:pattFill>";
        theme.push_str(pattern);
        for _ in 65..999 {
            theme.push_str("<a:grpFill/>");
        }
        theme.push_str(pattern);
        theme.push_str("</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>");
        let colors = parse_theme_colors(theme.as_bytes()).unwrap();
        let fill_styles = parse_theme_fill_styles(theme.as_bytes()).unwrap();
        assert_eq!(fill_styles.fills.len(), 65);
        assert_eq!(fill_styles.background_fills.len(), 1_000);

        let table_styles = parse_table_styles_with_theme_fills(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="fill65"><a:tblBg><a:fillRef idx="65"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle><a:tblStyle styleId="background65"><a:tblBg><a:fillRef idx="1065"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle><a:tblStyle styleId="background1000"><a:tblBg><a:fillRef idx="2000"><a:schemeClr val="accent2"/></a:fillRef></a:tblBg></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &[],
            &fill_styles,
        )
        .unwrap();

        assert_eq!(
            table_styles["fill65"]
                .background
                .as_ref()
                .and_then(|background| background.fill.as_deref()),
            Some("#FFABCDEF")
        );
        assert_eq!(
            table_styles["background65"]
                .background
                .as_ref()
                .and_then(|background| background.pattern.as_ref())
                .map(|pattern| pattern.foreground.as_str()),
            Some("#FFABCDEF")
        );
        assert_eq!(
            table_styles["background1000"]
                .background
                .as_ref()
                .and_then(|background| background.pattern.as_ref())
                .map(|pattern| pattern.foreground.as_str()),
            Some("#FFABCDEF")
        );
    }

    #[test]
    fn table_style_outer_shadow_uses_bounded_theme_color_and_draws_behind_fill() {
        let colors = HashMap::from([("accent1".to_owned(), "#FF112233".to_owned())]);
        let xml = parse_xml(
            br#"<a:tblBg xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:fill><a:solidFill><a:srgbClr val="ABCDEF"/></a:solidFill></a:fill><a:effect><a:effectLst><a:outerShdw blurRad="19050" dist="95250" dir="5400000"><a:schemeClr val="accent1"><a:alpha val="50000"/></a:schemeClr></a:outerShdw></a:effectLst></a:effect></a:tblBg>"#,
        )
        .unwrap();
        let background =
            table_background_style(xml.root_element(), &colors, &ThemeFillStyles::default())
                .unwrap();
        assert_eq!(background.fill.as_deref(), Some("#FFABCDEF"));
        let shadow = background.shadow.as_ref().unwrap();
        assert_eq!(shadow.color, "#80112233");
        assert!(shadow.offset_x.abs() < 0.001);
        assert!((shadow.offset_y - 10.0).abs() < 0.001);
        assert_eq!(shadow.blur_radius, 2.0);

        let mut page = String::new();
        render_table_background(
            &background,
            BoxGeometry {
                x: 12.0,
                y: 8.0,
                width: 100.0,
                height: 40.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("StrokeThickness=\"4\""));
        assert!(
            page.find("Fill=\"#80112233\"").unwrap() < page.find("Fill=\"#FFABCDEF\"").unwrap()
        );
    }

    #[test]
    fn direct_table_shadow_is_bounded_and_can_appear_without_a_table_fill() {
        let xml = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:effectLst><a:outerShdw blurRad="99999999" dist="99999999" dir="27000000"><a:srgbClr val="000000"><a:alpha val="25000"/></a:srgbClr></a:outerShdw></a:effectLst></a:tblPr>"#,
        )
        .unwrap();
        let properties = xml.root_element();
        assert!(table_background_fill(properties, &HashMap::new()).is_none());
        let shadow = drawing_outer_shadow_from_effects(properties, &HashMap::new()).unwrap();
        assert_eq!(shadow.color, "#40000000");
        assert!(shadow.blur_radius <= MAX_DRAWING_SHADOW_BLUR_PX);
        assert!(shadow.offset_x.abs() <= MAX_DRAWING_SHADOW_OFFSET_PX);
        assert!(shadow.offset_y.abs() <= MAX_DRAWING_SHADOW_OFFSET_PX);
        let mut page = String::new();
        render_table_background(
            &TableBackground {
                shadow: Some(shadow),
                ..TableBackground::default()
            },
            BoxGeometry {
                x: 0.0,
                y: 0.0,
                width: 80.0,
                height: 40.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("Fill=\"#40000000\""));
    }

    #[test]
    fn table_background_effect_ref_resolves_theme_outer_shadow_and_reference_color() {
        let theme = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="112233"/></a:accent1><a:accent2><a:srgbClr val="ABCDEF"/></a:accent2></a:clrScheme><a:fmtScheme><a:effectStyleLst><a:effectStyle><a:effectLst><a:outerShdw blurRad="9525" dist="19050" dir="0"><a:schemeClr val="phClr"/></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
        let colors = parse_theme_colors(theme).unwrap();
        let effects = parse_theme_effect_styles(theme).unwrap();
        assert_eq!(effects.styles.len(), 1);
        let styles = parse_table_styles_with_theme_effects(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="shadow"><a:tblBg><a:fillRef idx="0"/><a:effectRef idx="1"><a:schemeClr val="accent2"><a:alpha val="50000"/></a:schemeClr></a:effectRef></a:tblBg></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &[],
            &ThemeFillStyles::default(),
            &effects,
        )
        .unwrap();

        let background = styles["shadow"].background.as_ref().unwrap();
        let shadow = background.shadow.as_ref().unwrap();
        assert_eq!(shadow.color, "#80ABCDEF");
        assert!((shadow.offset_x - 2.0).abs() < 0.001);
        assert!(shadow.offset_y.abs() < 0.001);
        assert_eq!(shadow.blur_radius, 1.0);
    }

    #[test]
    fn table_cell_linear_gradient_uses_bounded_stops_and_direct_fill_precedence() {
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="gradient"><a:wholeTbl><a:tcStyle><a:fill><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="112233"/></a:gs><a:gs pos="50000"><a:srgbClr val="445566"><a:alpha val="50000"/></a:srgbClr></a:gs><a:gs pos="100000"><a:srgbClr val="778899"/></a:gs></a:gsLst><a:lin ang="5400000" scaled="1"/></a:gradFill></a:fill></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#,
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let mut styled = table_style_for_cell(&styles["gradient"], None, 0, 0, 1, 1);
        assert!(styled.fill.is_none());
        assert_eq!(
            styled
                .gradient
                .as_ref()
                .map(|gradient| gradient.stops.len()),
            Some(3)
        );
        assert_eq!(
            styled
                .gradient
                .as_ref()
                .map(|gradient| gradient.stops[1].1.as_str()),
            Some("#80445566")
        );

        let mut page = String::new();
        render_table_cell_style(
            &styled,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains(
            "<LinearGradientBrush MappingMode=\"Absolute\" StartPoint=\"50,20\" EndPoint=\"50,50\""
        ));
        assert!(page.contains("<GradientStop Color=\"#80445566\" Offset=\"0.5\"/>"));

        let direct = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:solidFill><a:srgbClr val="AABBCC"/></a:solidFill></a:tcPr>"#,
        )
        .unwrap();
        styled.overlay(&direct_table_cell_style(
            direct.root_element(),
            &HashMap::new(),
        ));
        assert!(styled.gradient.is_none());
        assert_eq!(styled.fill.as_deref(), Some("#FFAABBCC"));

        let unscaled = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:tcPr>"#,
        )
        .unwrap();
        let unscaled = direct_table_cell_style(unscaled.root_element(), &HashMap::new());
        assert!(unscaled.gradient.as_ref().is_some_and(|gradient| matches!(
            &gradient.kind,
            &TableGradientKind::Linear { scaled: false, .. }
        )));
        let mut unscaled_page = String::new();
        render_table_cell_style(
            &unscaled,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut unscaled_page,
        )
        .unwrap();
        assert!(unscaled_page.contains("StartPoint=\"10,35\" EndPoint=\"90,35\""));

        let stops = r#"<a:gs pos="0"><a:srgbClr val="112233"/></a:gs>"#
            .repeat(MAX_TABLE_GRADIENT_STOPS + 1);
        let excess_stops = format!(
            r#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin/></a:gradFill></a:tcPr>"#
        );
        let excess_stops = parse_xml(excess_stops.as_bytes()).unwrap();
        let capped = direct_table_cell_style(excess_stops.root_element(), &HashMap::new());
        assert!(capped.gradient.is_none());
        assert_eq!(capped.fill.as_deref(), Some("#FF112233"));
    }

    #[test]
    fn table_cell_circular_path_gradient_preserves_alpha_stops() {
        let xml = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="100000"><a:srgbClr val="123456"><a:alpha val="50000"/></a:srgbClr></a:gs></a:gsLst><a:path path="circle"/></a:gradFill></a:tcPr>"#,
        )
        .unwrap();
        let style = direct_table_cell_style(xml.root_element(), &HashMap::new());
        assert!(matches!(
            style.gradient.as_ref().map(|gradient| &gradient.kind),
            Some(&TableGradientKind::RadialCircle { focus: None })
        ));
        assert_eq!(
            style
                .gradient
                .as_ref()
                .map(|gradient| gradient.stops[1].1.as_str()),
            Some("#80123456")
        );

        let mut page = String::new();
        render_table_cell_style(
            &style,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("<RadialGradientBrush MappingMode=\"Absolute\" Center=\"50,35\""));
        assert!(page.contains("GradientOrigin=\"50,35\" RadiusX=\"40\" RadiusY=\"15\""));
        assert!(page.contains("Color=\"#80123456\" Offset=\"1\""));

        let focused = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="100000"><a:srgbClr val="123456"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="25000" t="25000" r="25000" b="25000"/></a:path></a:gradFill></a:tcPr>"#,
        )
        .unwrap();
        let focused = direct_table_cell_style(focused.root_element(), &HashMap::new());
        assert!(matches!(
            focused.gradient.as_ref().map(|gradient| &gradient.kind),
            Some(&TableGradientKind::RadialCircle { focus: Some(_) })
        ));
        let mut focused_page = String::new();
        render_table_cell_style(
            &focused,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut focused_page,
        )
        .unwrap();
        assert!(
            focused_page.contains("F1 M 30,27.5 L 70,27.5 70,42.5 30,42.5 Z\" Fill=\"#FFFFFFFF\"")
        );

        let outset = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="ABCDEF"/></a:gs><a:gs pos="100000"><a:srgbClr val="123456"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="-25000" t="-25000" r="-25000" b="-25000"/></a:path></a:gradFill></a:tcPr>"#,
        )
        .unwrap();
        let outset = direct_table_cell_style(outset.root_element(), &HashMap::new());
        let mut outset_page = String::new();
        render_table_cell_style(
            &outset,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut outset_page,
        )
        .unwrap();
        assert!(outset_page.contains(
            "<Canvas Clip=\"F1 M 10,20 L 90,20 90,50 10,50 Z\"><Path Data=\"F1 M 10,20 L 90,20 90,50 10,50 Z\" Fill=\"#FFABCDEF\"/></Canvas>"
        ));

        let unsupported = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="ABCDEF"/></a:gs><a:gs pos="100000"><a:srgbClr val="123456"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="75000" t="0" r="50000" b="0"/></a:path></a:gradFill></a:tcPr>"#,
        )
        .unwrap();
        let fallback = direct_table_cell_style(unsupported.root_element(), &HashMap::new());
        assert!(fallback.gradient.is_none());
        assert_eq!(fallback.fill.as_deref(), Some("#FFABCDEF"));
    }

    #[test]
    fn table_cell_path_gradient_accepts_signed_int32_focus_offsets() {
        let large_outset = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="ABCDEF"/></a:gs><a:gs pos="100000"><a:srgbClr val="123456"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="-250000" t="-250000" r="-250000" b="-250000"/></a:path></a:gradFill></a:tcPr>"#,
        )
        .unwrap();
        let large_outset = direct_table_cell_style(large_outset.root_element(), &HashMap::new());
        assert!(matches!(
            large_outset
                .gradient
                .as_ref()
                .map(|gradient| &gradient.kind),
            Some(&TableGradientKind::RadialCircle { focus: Some(_) })
        ));

        let mut page = String::new();
        render_table_cell_style(
            &large_outset,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(
            page.contains("<Path Data=\"F1 M 10,20 L 90,20 90,50 10,50 Z\" Fill=\"#FFABCDEF\"/>")
        );

        let int32_edges = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="ABCDEF"/></a:gs><a:gs pos="100000"><a:srgbClr val="123456"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="-2147483648" t="0" r="2147483647" b="0"/></a:path></a:gradFill></a:tcPr>"#,
        )
        .unwrap();
        let int32_edges = direct_table_cell_style(int32_edges.root_element(), &HashMap::new());
        let focus = match &int32_edges.gradient.as_ref().unwrap().kind {
            TableGradientKind::RadialCircle { focus: Some(focus) } => focus,
            _ => panic!("signed int32 focus edges should be retained"),
        };
        assert_eq!(focus.left, f64::from(i32::MIN) / 100_000.0);
        assert_eq!(focus.right, f64::from(i32::MAX) / 100_000.0);
    }

    #[test]
    fn table_cell_rectangular_and_shape_path_gradients_render_bounded_color_bands() {
        for path_kind in ["rect", "shape"] {
            let xml = format!(
                r#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:path path="{path_kind}"><a:fillToRect l="25000" t="25000" r="25000" b="25000"/></a:path></a:gradFill></a:tcPr>"#
            );
            let xml = parse_xml(xml.as_bytes()).unwrap();
            let style = direct_table_cell_style(xml.root_element(), &HashMap::new());
            assert!(matches!(
                style.gradient.as_ref().map(|gradient| &gradient.kind),
                Some(&TableGradientKind::RadialRect { focus: Some(_) })
            ));

            let mut page = String::new();
            render_table_cell_style(
                &style,
                BoxGeometry {
                    x: 10.0,
                    y: 20.0,
                    width: 80.0,
                    height: 30.0,
                    transform: None,
                },
                &mut page,
            )
            .unwrap();
            assert!(
                page.contains(
                    "Data=\"F1 M 30,27.5 L 70,27.5 70,42.5 30,42.5 Z\" Fill=\"#FF000000\""
                )
            );
            assert!(page.contains("Fill=\"#FF7F7F7F\""));
            assert_eq!(
                page.matches("<Path Data=").count(),
                TABLE_PATH_GRADIENT_SEGMENTS * 4 + 1
            );
        }

        for path_kind in ["rect", "shape"] {
            let xml = format!(
                r#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="ABCDEF"/></a:gs><a:gs pos="100000"><a:srgbClr val="123456"/></a:gs></a:gsLst><a:path path="{path_kind}"><a:fillToRect l="-25000" t="0" r="25000" b="0"/></a:path></a:gradFill></a:tcPr>"#
            );
            let xml = parse_xml(xml.as_bytes()).unwrap();
            let outset = direct_table_cell_style(xml.root_element(), &HashMap::new());
            assert!(matches!(
                outset.gradient.as_ref().map(|gradient| &gradient.kind),
                Some(&TableGradientKind::RadialRect { focus: Some(_) })
            ));

            let mut page = String::new();
            render_table_cell_style(
                &outset,
                BoxGeometry {
                    x: 10.0,
                    y: 20.0,
                    width: 80.0,
                    height: 30.0,
                    transform: None,
                },
                &mut page,
            )
            .unwrap();
            assert!(page.contains("F1 M 10,20 L 70,20 70,50 10,50 Z\" Fill=\"#FFABCDEF\""));
            assert!(page.contains("#FF5E80A2"));
            assert_eq!(
                page.matches("<Path Data=").count(),
                TABLE_PATH_GRADIENT_SEGMENTS + 1
            );
        }
    }

    #[test]
    fn table_cell_pattern_fills_render_tiled_color_and_direct_precedence() {
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="pattern"><a:wholeTbl><a:tcStyle><a:fill><a:pattFill prst="cross"><a:fgClr><a:srgbClr val="112233"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill></a:fill></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#,
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let mut styled = table_style_for_cell(&styles["pattern"], None, 0, 0, 1, 1);
        assert_eq!(
            styled
                .pattern
                .as_ref()
                .map(|pattern| pattern.preset.as_str()),
            Some("cross")
        );
        assert_eq!(
            styled
                .pattern
                .as_ref()
                .and_then(|pattern| pattern.background.as_deref()),
            Some("#FFFFFFFF")
        );

        let direct = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pattFill prst="pct25"><a:fgClr><a:srgbClr val="00AA44"/></a:fgClr><a:bgClr><a:srgbClr val="000000"/></a:bgClr></a:pattFill></a:tcPr>"#,
        )
        .unwrap();
        styled.overlay(&direct_table_cell_style(
            direct.root_element(),
            &HashMap::new(),
        ));
        assert_eq!(
            styled
                .pattern
                .as_ref()
                .map(|pattern| pattern.preset.as_str()),
            Some("pct25")
        );
        assert_eq!(
            styled
                .pattern
                .as_ref()
                .map(|pattern| pattern.foreground.as_str()),
            Some("#FF00AA44")
        );

        let mut page = String::new();
        render_table_cell_style(
            &styled,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 64.0,
                height: 48.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("ViewboxUnits=\"Absolute\""));
        assert!(page.contains("TileMode=\"Tile\""));
        assert!(page.contains("Fill=\"#FF000000\""));
        assert!(page.contains("Fill=\"#FF00AA44\""));
    }

    #[test]
    fn every_drawingml_table_pattern_preset_has_bounded_vector_geometry() {
        const PRESETS: &[&str] = &[
            "pct5",
            "pct10",
            "pct20",
            "pct25",
            "pct30",
            "pct40",
            "pct50",
            "pct60",
            "pct70",
            "pct75",
            "pct80",
            "pct90",
            "horz",
            "vert",
            "ltHorz",
            "ltVert",
            "dkHorz",
            "dkVert",
            "narHorz",
            "narVert",
            "dashHorz",
            "dashVert",
            "cross",
            "dnDiag",
            "upDiag",
            "ltDnDiag",
            "ltUpDiag",
            "dkDnDiag",
            "dkUpDiag",
            "wdDnDiag",
            "wdUpDiag",
            "dashDnDiag",
            "dashUpDiag",
            "diagCross",
            "smCheck",
            "lgCheck",
            "smGrid",
            "lgGrid",
            "dotGrid",
            "smConfetti",
            "lgConfetti",
            "horzBrick",
            "diagBrick",
            "solidDmnd",
            "openDmnd",
            "dotDmnd",
            "plaid",
            "sphere",
            "weave",
            "divot",
            "shingle",
            "wave",
            "trellis",
            "zigZag",
        ];
        assert_eq!(PRESETS.len(), 54);
        for preset in PRESETS {
            assert_eq!(table_pattern_preset(preset).as_deref(), Some(*preset));
            let pattern = TableCellPattern {
                preset: (*preset).to_owned(),
                foreground: "#FF123456".to_owned(),
                background: Some("#FFFFFFFF".to_owned()),
            };
            let mut page = String::new();
            render_table_cell_pattern(
                &mut page,
                &pattern,
                BoxGeometry {
                    x: 0.0,
                    y: 0.0,
                    width: 64.0,
                    height: 48.0,
                    transform: None,
                },
            )
            .unwrap();
            assert!(page.contains("TileMode=\"Tile\""), "{preset}");
            assert!(page.len() < 8_192, "{preset}: {} bytes", page.len());
        }
    }

    #[test]
    fn explicit_no_fill_table_borders_clear_less_specific_edges() {
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="clear-borders"><a:wholeTbl><a:tcStyle><a:tcBdr><a:left><a:ln><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln></a:left><a:top><a:ln><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln></a:top><a:insideH><a:ln><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln></a:insideH></a:tcBdr></a:tcStyle></a:wholeTbl><a:firstRow><a:tcStyle><a:tcBdr><a:top><a:ln><a:noFill/></a:ln></a:top></a:tcBdr></a:tcStyle></a:firstRow><a:band1V><a:tcStyle><a:tcBdr><a:insideH><a:ln><a:noFill/></a:ln></a:insideH></a:tcBdr></a:tcStyle></a:band1V></a:tblStyle></a:tblStyleLst>"#,
            &HashMap::new(),
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let table_properties = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" firstRow="1" bandCol="1"/>"#,
        )
        .unwrap();
        let table_style = &styles["clear-borders"];

        let first_row = table_style_for_cell(
            table_style,
            Some(table_properties.root_element()),
            0,
            0,
            2,
            1,
        );
        assert!(first_row.borders[2].is_none());
        assert!(first_row.clear_borders[2]);

        let internal_row = table_style_for_cell(
            table_style,
            Some(table_properties.root_element()),
            1,
            0,
            2,
            1,
        );
        assert!(internal_row.borders[2].is_none());
        assert!(internal_row.clear_borders[2]);

        let direct_properties = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:lnL><a:noFill/></a:lnL></a:tcPr>"#,
        )
        .unwrap();
        let mut direct_override = table_style_for_cell(table_style, None, 0, 0, 2, 1);
        direct_override.overlay(&direct_table_cell_style(
            direct_properties.root_element(),
            &HashMap::new(),
        ));
        assert!(direct_override.borders[0].is_none());
        assert!(direct_override.clear_borders[0]);
    }

    #[test]
    fn table_style_theme_line_references_resolve_style_and_color_override() {
        let theme = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="112233"/></a:accent1><a:accent2><a:srgbClr val="ABCDEF"/></a:accent2></a:clrScheme><a:fmtScheme><a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:prstDash val="dash"/></a:ln><a:ln w="19050" cap="rnd"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:prstDash val="lgDashDot"/></a:ln></a:lnStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
        let colors = parse_theme_colors(theme).unwrap();
        let line_styles = parse_theme_line_styles(theme, &colors).unwrap();
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="theme-lines"><a:wholeTbl><a:tcStyle><a:tcBdr><a:left><a:lnRef idx="2"><a:schemeClr val="accent2"/></a:lnRef></a:left></a:tcBdr></a:tcStyle></a:wholeTbl><a:firstRow><a:tcStyle><a:tcBdr><a:top><a:lnRef idx="0"><a:schemeClr val="accent2"/></a:lnRef></a:top></a:tcBdr></a:tcStyle></a:firstRow><a:lastRow><a:tcStyle><a:tcBdr><a:bottom><a:lnRef idx="65"><a:schemeClr val="accent2"/></a:lnRef></a:bottom></a:tcBdr></a:tcStyle></a:lastRow><a:nwCell><a:tcStyle><a:tcBdr><a:right><a:lnRef idx="invalid"><a:schemeClr val="accent2"/></a:lnRef></a:right></a:tcBdr></a:tcStyle></a:nwCell></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &line_styles,
        )
        .unwrap();
        let style = &styles["theme-lines"];
        let whole = &style.regions["wholeTbl"].borders[0];
        let border = whole.as_ref().unwrap();

        assert_eq!(border.color, "#FFABCDEF");
        assert_eq!(border.thickness, 2.0);
        assert_eq!(border.dash_array.as_deref(), Some("8,2,1,2"));
        assert_eq!(border.dash_cap, None);
        assert!(style.regions["firstRow"].borders[2].is_none());
        assert!(style.regions["lastRow"].borders[3].is_none());
        assert!(style.regions["nwCell"].borders[1].is_none());
    }

    #[test]
    fn table_border_dash_presets_map_to_bounded_relative_patterns() {
        let cases = [
            ("solid", Some(None)),
            ("dot", Some(Some("1,1"))),
            ("sysDot", Some(Some("1,1"))),
            ("dash", Some(Some("4,2"))),
            ("sysDash", Some(Some("4,2"))),
            ("dashDot", Some(Some("4,2,1,2"))),
            ("sysDashDot", Some(Some("3,1,1,1"))),
            ("sysDashDotDot", Some(Some("3,1,1,1,1,1"))),
            ("lgDash", Some(Some("8,2"))),
            ("lgDashDot", Some(Some("8,2,1,2"))),
            ("lgDashDotDot", Some(Some("8,2,1,2,1,2"))),
            ("unsupported", None),
        ];

        for (preset, expected) in cases {
            let input = format!(
                r#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:prstDash val="{preset}"/></a:ln>"#
            );
            let xml = parse_xml(input.as_bytes()).unwrap();
            assert_eq!(
                table_border_dash(xml.root_element())
                    .as_ref()
                    .map(|pattern| pattern.as_deref()),
                expected,
                "{preset}"
            );
            let expected_cap = matches!(preset, "dot" | "sysDot").then_some("Round");
            assert_eq!(
                table_border_dash_cap(xml.root_element()),
                expected_cap,
                "{preset} dash cap"
            );
        }

        let xml = parse_xml(
            br#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#,
        )
        .unwrap();
        assert_eq!(
            table_border_dash(xml.root_element())
                .as_ref()
                .map(|pattern| pattern.as_deref()),
            Some(None)
        );
        assert_eq!(table_border_dash_cap(xml.root_element()), None);
    }

    #[test]
    fn table_border_compound_lines_parse_the_drawingml_values() {
        let cases = [
            ("sng", CompoundLine::Single, 1),
            ("dbl", CompoundLine::Double, 2),
            ("thickThin", CompoundLine::ThickThin, 2),
            ("thinThick", CompoundLine::ThinThick, 2),
            ("tri", CompoundLine::Triple, 3),
            ("unknown", CompoundLine::Single, 1),
        ];
        for (value, expected, component_count) in cases {
            let input = format!(
                r#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" cmpd="{value}"/>"#
            );
            let xml = parse_xml(input.as_bytes()).unwrap();
            let actual = table_border_compound(xml.root_element());
            assert_eq!(actual, expected, "{value}");
            let components = compound_line_components(actual);
            assert_eq!(components.len(), component_count, "{value}");
            assert!(components.iter().all(|(offset, width)| {
                offset.is_finite() && width.is_finite() && *width > 0.0 && *width <= 1.0
            }));
            let extent = components
                .iter()
                .map(|(offset, width)| offset.abs() + width / 2.0)
                .fold(0.0_f64, f64::max);
            assert!(extent <= 0.5 + f64::EPSILON, "{value}: {extent}");
        }
    }

    #[test]
    fn compound_table_borders_render_parallel_strokes_with_bounded_width() {
        let cases = [("dbl", 2), ("thickThin", 2), ("thinThick", 2), ("tri", 3)];
        for (value, expected_paths) in cases {
            let input = format!(
                r##"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" w="19050" cmpd="{value}"><a:solidFill><a:srgbClr val="123456"/></a:solidFill></a:ln>"##
            );
            let xml = parse_xml(input.as_bytes()).unwrap();
            let border = table_border_line(xml.root_element(), &HashMap::new()).unwrap();
            let mut page = String::new();
            render_table_border_segment(&mut page, &border, 10.0, 20.0, 40.0, 20.0).unwrap();

            assert_eq!(page.matches("<Path ").count(), expected_paths, "{value}");
            assert!(page.contains("Stroke=\"#FF123456\""));
            assert!(page.contains("StrokeThickness=\""));
            assert!(page.contains("M 10,") && page.contains(" L 40,"));
        }
    }

    #[test]
    fn custom_table_border_dash_lengths_are_bounded_and_scale_with_stroke_width() {
        let xml = parse_xml(
            br#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:custDash><a:ds d="250000" sp="100000"/><a:ds d="50000" sp="25000"/></a:custDash></a:ln>"#,
        )
        .unwrap();
        assert_eq!(
            table_border_dash(xml.root_element())
                .as_ref()
                .and_then(Option::as_deref),
            Some("2.5,1,0.5,0.25")
        );

        for custom in [
            r#"<a:custDash><a:ds d="0" sp="100000"/></a:custDash>"#,
            r#"<a:custDash><a:ds d="250000"/></a:custDash>"#,
            r#"<a:custDash><a:ds d="25600001" sp="100000"/></a:custDash>"#,
            r#"<a:custDash/>"#,
        ] {
            let input = format!(
                r#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{custom}</a:ln>"#
            );
            let invalid = parse_xml(input.as_bytes()).unwrap();
            assert_eq!(table_border_dash(invalid.root_element()), None);
        }
        let too_many_stops = format!(
            r#"<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:custDash>{}</a:custDash></a:ln>"#,
            r#"<a:ds d="100000" sp="100000"/>"#.repeat(MAX_CUSTOM_DASH_STOPS + 1)
        );
        let invalid = parse_xml(too_many_stops.as_bytes()).unwrap();
        assert_eq!(table_border_dash(invalid.root_element()), None);

        let colors = HashMap::new();
        let direct_cell = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:lnL><a:solidFill><a:srgbClr val="123456"/></a:solidFill><a:custDash><a:ds d="250000" sp="100000"/></a:custDash></a:lnL></a:tcPr>"#,
        )
        .unwrap();
        let direct = direct_table_cell_style(direct_cell.root_element(), &colors);
        assert_eq!(
            direct.borders[0]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            Some("2.5,1")
        );

        let table_styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="custom-dash"><a:wholeTbl><a:tcStyle><a:tcBdr><a:top><a:ln><a:solidFill><a:srgbClr val="654321"/></a:solidFill><a:custDash><a:ds d="250000" sp="100000"/><a:ds d="50000" sp="25000"/></a:custDash></a:ln></a:top></a:tcBdr></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let styled = table_style_for_cell(&table_styles["custom-dash"], None, 0, 0, 1, 1);
        let mut page = String::new();
        render_table_cell_style(
            &styled,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("StrokeDashArray=\"2.5,1,0.5,0.25\""));
    }

    #[test]
    fn table_style_and_direct_cell_borders_render_dash_patterns_with_direct_precedence() {
        let colors = HashMap::new();
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="dashed"><a:wholeTbl><a:tcStyle><a:tcBdr><a:top><a:ln w="12700"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:prstDash val="lgDashDot"/></a:ln></a:top></a:tcBdr></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let mut style = table_style_for_cell(&styles["dashed"], None, 0, 0, 1, 1);
        assert_eq!(
            style.borders[2]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            Some("8,2,1,2")
        );

        let direct_cell = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:lnT w="12700"><a:solidFill><a:srgbClr val="445566"/></a:solidFill><a:prstDash val="dot"/></a:lnT><a:lnL w="12700"><a:solidFill><a:srgbClr val="445566"/></a:solidFill><a:prstDash val="unsupported"/></a:lnL></a:tcPr>"#,
        )
        .unwrap();
        style.overlay(&direct_table_cell_style(
            direct_cell.root_element(),
            &colors,
        ));
        assert_eq!(
            style.borders[2]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            Some("1,1")
        );
        assert!(style.borders[0].is_none());

        let mut page = String::new();
        render_table_cell_style(
            &style,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("StrokeDashArray=\"1,1\""));
        assert!(page.contains("StrokeDashCap=\"Round\""));
        assert!(!page.contains("StrokeDashArray=\"8,2,1,2\""));
        assert_eq!(page.matches("StrokeDashArray=").count(), 1);
    }

    #[test]
    fn table_style_and_direct_cell_diagonal_borders_render_with_direct_precedence() {
        let colors = HashMap::new();
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="diagonal"><a:wholeTbl><a:tcStyle><a:tcBdr><a:tl2br><a:ln w="12700"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:prstDash val="dash"/></a:ln></a:tl2br><a:tr2bl><a:ln w="12700"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:prstDash val="sysDot"/></a:ln></a:tr2bl></a:tcBdr></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let mut style = table_style_for_cell(&styles["diagonal"], None, 0, 0, 1, 1);
        assert_eq!(
            style.diagonal_borders[0]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            Some("4,2")
        );
        assert_eq!(
            style.diagonal_borders[1]
                .as_ref()
                .and_then(|border| border.dash_cap),
            Some("Round")
        );

        let direct_cell = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:lnTlToBr w="12700"><a:solidFill><a:srgbClr val="445566"/></a:solidFill></a:lnTlToBr></a:tcPr>"#,
        )
        .unwrap();
        style.overlay(&direct_table_cell_style(
            direct_cell.root_element(),
            &colors,
        ));
        assert_eq!(
            style.diagonal_borders[0]
                .as_ref()
                .map(|border| border.color.as_str()),
            Some("#FF445566")
        );
        assert_eq!(
            style.diagonal_borders[0]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            None
        );

        let mut page = String::new();
        render_table_cell_style(
            &style,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("Data=\"M 10,20 L 90,50\""));
        assert!(page.contains("Data=\"M 90,20 L 10,50\""));
        assert_eq!(page.matches("StrokeDashArray=").count(), 1);
        assert!(page.contains("StrokeDashArray=\"1,1\""));
        assert_eq!(page.matches("StrokeDashCap=\"Round\"").count(), 1);
    }

    #[test]
    fn table_style_inside_borders_apply_only_to_internal_edges_and_follow_region_precedence() {
        let colors = HashMap::new();
        let styles = parse_table_styles(
            br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="inside"><a:wholeTbl><a:tcStyle><a:tcBdr><a:insideH><a:ln><a:solidFill><a:srgbClr val="111111"/></a:solidFill><a:prstDash val="dash"/></a:ln></a:insideH><a:insideV><a:ln><a:solidFill><a:srgbClr val="222222"/></a:solidFill><a:prstDash val="dot"/></a:ln></a:insideV></a:tcBdr></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr><a:insideV><a:ln><a:solidFill><a:srgbClr val="333333"/></a:solidFill><a:prstDash val="lgDash"/></a:ln></a:insideV></a:tcBdr></a:tcStyle></a:band1H></a:tblStyle></a:tblStyleLst>"#,
            &colors,
            &ThemeFonts::default(),
            &[],
        )
        .unwrap();
        let properties = parse_xml(
            br#"<a:tblPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" bandRow="1"/>"#,
        )
        .unwrap();
        let style = &styles["inside"];
        let exterior = table_style_for_cell(style, Some(properties.root_element()), 0, 0, 2, 2);
        assert!(exterior.borders.iter().all(Option::is_none));

        let band_cell = table_style_for_cell(style, Some(properties.root_element()), 0, 1, 2, 2);
        assert_eq!(
            band_cell.borders[0]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            Some("8,2")
        );

        let mut interior = table_style_for_cell(style, Some(properties.root_element()), 1, 1, 2, 2);
        assert_eq!(
            interior.borders[2]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            Some("4,2")
        );
        assert_eq!(
            interior.borders[0]
                .as_ref()
                .and_then(|border| border.dash_array.as_deref()),
            Some("1,1")
        );

        let direct_cell = parse_xml(
            br#"<a:tcPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:lnL><a:solidFill><a:srgbClr val="445566"/></a:solidFill></a:lnL></a:tcPr>"#,
        )
        .unwrap();
        interior.overlay(&direct_table_cell_style(
            direct_cell.root_element(),
            &colors,
        ));
        assert_eq!(
            interior.borders[0]
                .as_ref()
                .map(|border| border.color.as_str()),
            Some("#FF445566")
        );
        assert_eq!(interior.borders[0].as_ref().unwrap().dash_array, None);

        let mut page = String::new();
        render_table_cell_style(
            &interior,
            BoxGeometry {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 30.0,
                transform: None,
            },
            &mut page,
        )
        .unwrap();
        assert!(page.contains("Data=\"M 10,20 L 90,20\""));
        assert!(page.contains("StrokeDashArray=\"4,2\""));
        assert!(!page.contains("StrokeDashArray=\"1,1\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_import_places_merged_table_cells_across_the_declared_grid_span() {
        let input = sample_presentation(false, true, true, false, false);
        let fixed_bytes =
            open(Cursor::new(input.as_slice()), input.len() as u64, "sample").unwrap();
        let fixed = crate::xps::FixedSequence::open(fixed_bytes, "sample").unwrap();
        let text = fixed.page_text(0).unwrap().text;
        let page = String::from_utf8(fixed.page_xml(0).unwrap()).unwrap();

        assert_eq!(text.matches("Merged cell").count(), 1);
        let expected_x = number(48.0 + 4.8 + (320.0 - 9.6 - text_width("Merged cell", 24.0)) / 2.0);
        assert!(page.contains(&format!("OriginX=\"{expected_x}\"")));
        assert!(page.contains("OriginY=\"422.4\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_import_applies_paragraph_spacing_and_explicit_line_spacing() {
        let input = sample_presentation(true, false, false, true, false);
        let fixed_bytes =
            open(Cursor::new(input.as_slice()), input.len() as u64, "sample").unwrap();
        let fixed = crate::xps::FixedSequence::open(fixed_bytes, "sample").unwrap();
        let page = String::from_utf8(fixed.page_xml(0).unwrap()).unwrap();

        assert!(page.contains("OriginY=\"168\""));
    }

    #[test]
    fn drawingml_theme_color_applies_bounded_ordered_rgb_and_alpha_transforms() {
        let xml = parse_xml(
            br#"<a:solidFill xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:schemeClr val="accent1"><a:tint val="50000"/><a:shade val="50000"/><a:alpha val="50000"/></a:schemeClr></a:solidFill>"#,
        )
        .unwrap();
        let colors = HashMap::from([("accent1".to_owned(), "#FF336699".to_owned())]);

        assert_eq!(
            drawing_color(xml.root_element(), &colors).as_deref(),
            Some("#804D5966")
        );
    }

    #[test]
    fn drawingml_theme_color_applies_ordered_hue_saturation_and_luminance_transforms() {
        let xml = parse_xml(
            br#"<a:solidFill xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:schemeClr val="accent1"><a:hueOff val="1800000"/><a:satMod val="50000"/><a:lumMod val="50000"/></a:schemeClr></a:solidFill>"#,
        )
        .unwrap();
        let colors = HashMap::from([("accent1".to_owned(), "#FF336699".to_owned())]);

        assert_eq!(
            drawing_color(xml.root_element(), &colors).as_deref(),
            Some("#FF262640")
        );
    }

    #[test]
    fn drawingml_direct_color_bounds_signed_hsl_offsets_and_fixed_hue() {
        let xml = parse_xml(
            br#"<a:solidFill xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:srgbClr val="336699"><a:hue val="14400000"/><a:satOff val="-25000"/><a:lumOff val="10000"/></a:srgbClr></a:solidFill>"#,
        )
        .unwrap();
        let colors = HashMap::new();

        assert_eq!(
            drawing_color(xml.root_element(), &colors).as_deref(),
            Some("#FF60609F")
        );
    }

    #[test]
    fn drawingml_theme_color_applies_hue_modulation_and_absolute_sat_lum() {
        let xml = parse_xml(
            br#"<a:solidFill xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:schemeClr val="accent1"><a:hueMod val="200000"/><a:sat val="25000"/><a:lum val="50000"/></a:schemeClr></a:solidFill>"#,
        )
        .unwrap();
        let colors = HashMap::from([("accent1".to_owned(), "#FF336699".to_owned())]);

        assert_eq!(
            drawing_color(xml.root_element(), &colors).as_deref(),
            Some("#FF9F9F60")
        );
    }

    #[test]
    fn drawingml_paragraph_spacing_converts_point_units_to_reader_pixels() {
        let xml = parse_xml(
            br#"<a:pPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:spcBef><a:spcPts val="600"/></a:spcBef><a:lnSpc><a:spcPts val="3000"/></a:lnSpc></a:pPr>"#,
        )
        .unwrap();
        let properties = xml.root_element();

        assert_eq!(drawing_spacing(Some(properties), "spcBef", 48.0), Some(8.0));
        assert_eq!(drawing_spacing(Some(properties), "lnSpc", 48.0), Some(40.0));
    }

    #[test]
    fn chart_cached_category_and_number_values_keep_sparse_point_positions() {
        let xml = parse_xml(
            br#"<c:val xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:numRef><c:numCache><c:ptCount val="3"/><c:pt idx="0"><c:v>2.5</c:v></c:pt><c:pt idx="2"><c:v>-4</c:v></c:pt></c:numCache></c:numRef></c:val>"#,
        )
        .unwrap();
        let values = chart_numeric_cache(xml.root_element());

        assert_eq!(values, vec![Some(2.5), None, Some(-4.0)]);
    }

    #[test]
    fn cached_clustered_column_chart_renders_title_categories_and_series() {
        let series = [ChartSeries {
            name: "Visitors".into(),
            values: vec![Some(4.0), Some(9.0), Some(6.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let categories = [Some("Jan".into()), Some("Feb".into()), Some("Mar".into())];
        let mut page = String::new();
        let mut glyphs = 0;

        render_chart(
            BoxGeometry {
                x: 20.0,
                y: 30.0,
                width: 320.0,
                height: 220.0,
                transform: None,
            },
            ChartMode::Column,
            "Monthly visitors",
            &categories,
            &series,
            3,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Monthly visitors\""));
        assert!(page.contains("UnicodeString=\"Jan\""));
        assert!(page.contains("UnicodeString=\"Visitors\""));
        assert!(page.contains("UnicodeString=\"9\""));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.matches("<Path Data=\"F1 M ").count() >= 3);
    }

    #[test]
    fn standard_line_charts_render_breaks_categories_values_and_markers() {
        let xml = parse_xml(
            br#"<c:lineChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:grouping val="standard"/><c:marker val="1"/><c:ser/></c:lineChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        let ChartMode::Line { markers } = mode else {
            panic!("the standard line chart should select line rendering");
        };
        assert!(markers);

        let series = [ChartSeries {
            name: "Temperature".into(),
            values: vec![Some(10.0), None, Some(14.0), Some(12.0)],
            x_values: Vec::new(),
            color: "#FF663300".into(),
            markers,
            point_colors: Vec::new(),
        }];
        let categories = [
            Some("Mon".into()),
            Some("Tue".into()),
            Some("Wed".into()),
            Some("Thu".into()),
        ];
        let mut page = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            mode,
            "Weekly temperature",
            &categories,
            &series,
            4,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Temperature\""));
        assert!(page.contains("UnicodeString=\"Mon\""));
        assert!(page.contains("UnicodeString=\"14\""));
        assert!(page.contains("StrokeThickness=\"1.5\""));
        assert!(page.contains("Fill=\"#FF663300\""));
    }

    #[test]
    fn stacked_and_percent_stacked_line_charts_accumulate_and_keep_gaps() {
        let stacked_xml = parse_xml(
            br#"<c:lineChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:grouping val="stacked"/><c:marker val="1"/><c:ser/></c:lineChart>"#,
        )
        .unwrap();
        let mode = chart_mode(stacked_xml.root_element()).unwrap();
        assert!(matches!(
            mode,
            ChartMode::StackedLine {
                percent: false,
                markers: true
            }
        ));
        let percent_xml = parse_xml(
            br#"<c:lineChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:grouping val="percentStacked"/></c:lineChart>"#,
        )
        .unwrap();
        assert!(matches!(
            chart_mode(percent_xml.root_element()),
            Some(ChartMode::StackedLine { percent: true, .. })
        ));

        let series = [
            ChartSeries {
                name: "Direct".into(),
                values: vec![Some(2.0), None, Some(-2.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: true,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Partner".into(),
                values: vec![Some(3.0), Some(4.0), Some(-3.0)],
                x_values: Vec::new(),
                color: "#FF669933".into(),
                markers: true,
                point_colors: Vec::new(),
            },
        ];
        let boundaries = chart_stacked_line_boundaries(&series, 3, false);
        assert_eq!(boundaries[0], vec![Some(2.0), None, Some(-2.0)]);
        assert_eq!(boundaries[1], vec![Some(5.0), Some(4.0), Some(-5.0)]);
        let percent_series = [
            ChartSeries {
                values: vec![Some(25.0)],
                ..series[0].clone()
            },
            ChartSeries {
                values: vec![Some(75.0)],
                ..series[1].clone()
            },
        ];
        let percent_boundaries = chart_stacked_line_boundaries(&percent_series, 1, true);
        assert_eq!(percent_boundaries[0], vec![Some(25.0)]);
        assert_eq!(percent_boundaries[1], vec![Some(100.0)]);

        let mut page = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            mode,
            "Weekly traffic",
            &[Some("Mon".into()), Some("Tue".into()), Some("Wed".into())],
            &series,
            3,
            &mut page,
            &mut glyphs,
        )
        .unwrap();
        assert!(page.contains("UnicodeString=\"Direct\""));
        assert!(page.contains("UnicodeString=\"Partner\""));
        assert!(page.contains("UnicodeString=\"Mon\""));
        // The first series has only its legend sample because its middle point is missing.
        assert_eq!(
            page.matches("Stroke=\"#FF336699\" StrokeThickness=\"1.5\"")
                .count(),
            1
        );
        // The second series has its legend sample and two connected segments.
        assert_eq!(
            page.matches("Stroke=\"#FF669933\" StrokeThickness=\"1.5\"")
                .count(),
            3
        );
        assert!(page.matches("Fill=\"#FF336699\"").count() >= 3);
    }

    #[test]
    fn standard_area_charts_fill_each_cached_run_without_bridging_missing_values() {
        let xml = parse_xml(
            br#"<c:areaChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:grouping val="standard"/><c:ser/></c:areaChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        assert!(matches!(mode, ChartMode::Area { markers: false }));

        let series = [ChartSeries {
            name: "Rainfall".into(),
            values: vec![Some(3.0), None, Some(8.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let categories = [Some("Mon".into()), Some("Tue".into()), Some("Wed".into())];
        let mut page = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            mode,
            "Weekly rainfall",
            &categories,
            &series,
            3,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Rainfall\""));
        assert!(page.contains("UnicodeString=\"Mon\""));
        assert!(page.contains("Fill=\"#66336699\""));
        assert_eq!(page.matches("Fill=\"#66336699\"").count(), 3);
    }

    #[test]
    fn stacked_area_charts_accumulate_each_series_and_keep_missing_points_as_gaps() {
        let xml = parse_xml(
            br#"<c:areaChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:grouping val="stacked"/><c:ser/></c:areaChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        assert!(matches!(mode, ChartMode::StackedArea { percent: false }));

        let series = [
            ChartSeries {
                name: "Base".into(),
                values: vec![Some(2.0), None, Some(-1.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Upper".into(),
                values: vec![Some(3.0), Some(4.0), Some(-2.0)],
                x_values: Vec::new(),
                color: "#FFAA6633".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        assert_eq!(
            chart_stacked_area_bounds(&series, 3, false),
            vec![
                vec![Some((0.0, 2.0)), None, Some((-1.0, 0.0))],
                vec![Some((2.0, 5.0)), Some((0.0, 4.0)), Some((-3.0, -1.0))],
            ]
        );

        let categories = [Some("Mon".into()), Some("Tue".into()), Some("Wed".into())];
        let mut page = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            mode,
            "Weekly rainfall",
            &categories,
            &series,
            3,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Weekly rainfall\""));
        assert!(page.contains("UnicodeString=\"Mon\""));
        assert!(page.contains("UnicodeString=\"Upper\""));
        assert_eq!(page.matches("StrokeThickness=\"0.5\"").count(), 3);
        assert!(page.contains("Fill=\"#66336699\""));
        assert!(page.contains("Fill=\"#66AA6633\""));
    }

    #[test]
    fn percent_stacked_area_charts_normalize_positive_and_negative_runs_separately() {
        let xml = parse_xml(
            br#"<c:areaChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:grouping val="percentStacked"/><c:ser/></c:areaChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        assert!(matches!(mode, ChartMode::StackedArea { percent: true }));

        let series = [
            ChartSeries {
                name: "First".into(),
                values: vec![Some(2.0), Some(-1.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Second".into(),
                values: vec![Some(3.0), Some(-3.0)],
                x_values: Vec::new(),
                color: "#FFAA6633".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];

        assert_eq!(
            chart_stacked_area_bounds(&series, 2, true),
            vec![
                vec![Some((0.0, 40.0)), Some((-25.0, 0.0))],
                vec![Some((40.0, 100.0)), Some((-100.0, -25.0))],
            ]
        );
    }

    #[test]
    fn standard_pie_charts_render_cached_slices_and_per_point_colors() {
        let xml = parse_xml(
            br#"<c:pieChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:ser/></c:pieChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        assert!(matches!(
            mode,
            ChartMode::Pie {
                vary_colors: true,
                hole_size: None
            }
        ));
        let uniform_xml = parse_xml(
            br#"<c:pieChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:varyColors val="0"/></c:pieChart>"#,
        )
        .unwrap();
        assert!(matches!(
            chart_mode(uniform_xml.root_element()),
            Some(ChartMode::Pie {
                vary_colors: false,
                hole_size: None
            })
        ));

        let series = [ChartSeries {
            name: "Market share".into(),
            values: vec![Some(1.0), None, Some(3.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: vec!["#FFAA0000".into(), "#FF00AA00".into(), "#FF0000AA".into()],
        }];
        let categories = [
            Some("North".into()),
            Some("Missing".into()),
            Some("South".into()),
        ];
        let mut page = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            mode,
            "Market share",
            &categories,
            &series,
            3,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Market share\""));
        assert!(page.contains("UnicodeString=\"North  25%\""));
        assert!(page.contains("UnicodeString=\"South  75%\""));
        assert!(page.contains("Fill=\"#FFAA0000\""));
        assert!(page.contains("Fill=\"#FF0000AA\""));
        assert_eq!(page.matches("Stroke=\"#FFFFFFFF\"").count(), 2);
        assert!(!page.contains("UnicodeString=\"Missing\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn doughnut_charts_bound_hole_size_and_render_series_as_rings() {
        let xml = parse_xml(
            br#"<c:doughnutChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:varyColors val="1"/><c:holeSize val="65"/></c:doughnutChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        assert!(matches!(
            mode,
            ChartMode::Pie {
                vary_colors: true,
                hole_size: Some(65)
            }
        ));
        let oversized = parse_xml(
            br#"<c:doughnutChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:holeSize val="99"/></c:doughnutChart>"#,
        )
        .unwrap();
        assert!(matches!(
            chart_mode(oversized.root_element()),
            Some(ChartMode::Pie {
                hole_size: Some(50),
                ..
            })
        ));

        let mut page = String::new();
        append_doughnut_slice(
            &mut page,
            10.0,
            10.0,
            10.0,
            5.0,
            0.0,
            std::f64::consts::FRAC_PI_2,
            "#FF336699",
        )
        .unwrap();
        assert!(page.contains("M 20,10"));
        assert!(page.contains("L 15,10"));
        assert!(!page.contains("M 10,10"));

        let series = [
            ChartSeries {
                name: "First ring".into(),
                values: vec![Some(1.0), Some(3.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: vec!["#FFAA0000".into(), "#FF0000AA".into()],
            },
            ChartSeries {
                name: "Second ring".into(),
                values: vec![Some(2.0), Some(2.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: vec!["#FFAA0000".into(), "#FF0000AA".into()],
            },
        ];
        let categories = [Some("North".into()), Some("South".into())];
        let mut chart = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 0.0,
                y: 0.0,
                width: 220.0,
                height: 140.0,
                transform: None,
            },
            mode,
            "",
            &categories,
            &series,
            2,
            &mut chart,
            &mut glyphs,
        )
        .unwrap();
        assert_eq!(chart.matches("Fill=\"#FFAA0000\"").count(), 2);
        assert_eq!(chart.matches("Fill=\"#FF0000AA\"").count(), 2);
    }

    #[test]
    fn clustered_column_area_combo_resolves_category_and_value_axes() {
        let shared = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:axId val="1"/><c:axId val="2"/></c:barChart><c:areaChart><c:grouping val="percentStacked"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = shared
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (column, column_mode, area, area_mode) = column_area_combo_types(&groups).unwrap();
        assert!(is_chart_node(column, "barChart"));
        assert!(matches!(column_mode, ChartMode::Column));
        assert!(is_chart_node(area, "areaChart"));
        assert!(matches!(
            area_mode,
            ChartMode::StackedArea { percent: true }
        ));
        let (column_axis, area_axis) =
            column_area_combo_axes(shared.root_element(), &groups).unwrap();
        assert_eq!(column_axis.id, "2");
        assert_eq!(area_axis.id, "2");
        assert_eq!(column_axis.maximum, Some(100.0));

        let stacked_columns = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:areaChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:barChart><c:barDir val="col"/><c:grouping val="stacked"/><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = stacked_columns
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (_, column_mode, _, _) = column_area_combo_types(&groups).unwrap();
        assert!(matches!(
            column_mode,
            ChartMode::StackedColumn { percent: false }
        ));
        assert!(column_area_combo_axes(stacked_columns.root_element(), &groups).is_some());

        let separate = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:axId val="1"/><c:axId val="2"/></c:barChart><c:areaChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="3"/></c:areaChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx><c:valAx><c:axId val="3"/><c:axPos val="r"/><c:scaling><c:min val="0"/><c:max val="10"/></c:scaling></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = separate
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (column_axis, area_axis) =
            column_area_combo_axes(separate.root_element(), &groups).unwrap();
        assert_eq!(column_axis.maximum, Some(100.0));
        assert!(!column_axis.right);
        assert_eq!(area_axis.maximum, Some(10.0));
        assert!(area_axis.right);
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn clustered_column_area_combo_renders_independent_area_scale_and_columns() {
        let columns = [ChartSeries {
            name: "Units".into(),
            values: vec![Some(50.0), Some(100.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let areas = [ChartSeries {
            name: "Temperature".into(),
            values: vec![Some(0.0), Some(10.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let column_axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: false,
        };
        let area_axis = ChartValueAxis {
            id: "30".into(),
            minimum: Some(0.0),
            maximum: Some(10.0),
            right: true,
        };
        let categories = [Some("Mon".into()), Some("Tue".into())];
        let mut page = String::new();
        let mut glyphs = 0;
        render_column_area_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Units and temperature",
            &categories,
            &columns,
            ChartMode::Column,
            ChartMode::Area { markers: true },
            &areas,
            &column_axis,
            &area_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Units and temperature\""));
        assert!(page.contains("UnicodeString=\"Temperature\""));
        assert!(page.contains("UnicodeString=\"Units\""));
        assert!(page.contains("UnicodeString=\"100\""));
        assert!(page.contains("Fill=\"#66336699\""));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("Stroke=\"#FFAA3300\" StrokeThickness=\"1.5\""));
        assert!(page.matches("Fill=\"#FFAA3300\"").count() >= 2);
        let plot_top = 46.0;
        let plot_bottom = 210.0;
        let plot_left = 34.0;
        let plot_width = 286.0;
        let category_width = plot_width / 2.0;
        let expected_area = format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FFAA3300\" StrokeThickness=\"1.5\"/>",
            number(plot_left + category_width / 2.0),
            number(chart_value_y(0.0, 0.0, 10.0, plot_top, plot_bottom)),
            number(plot_left + category_width * 1.5),
            number(chart_value_y(10.0, 0.0, 10.0, plot_top, plot_bottom)),
        );
        assert!(page.contains(&expected_area));
    }

    #[test]
    fn percent_stacked_column_area_combo_keeps_stacks_and_separate_scales() {
        let columns = [
            ChartSeries {
                name: "Direct".into(),
                values: vec![Some(20.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Partner".into(),
                values: vec![Some(80.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FF669933".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        let areas = [ChartSeries {
            name: "Temperature".into(),
            values: vec![Some(0.0), Some(10.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let column_axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: false,
        };
        let area_axis = ChartValueAxis {
            id: "30".into(),
            minimum: Some(0.0),
            maximum: Some(10.0),
            right: true,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_column_area_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Traffic and temperature",
            &[Some("Mon".into()), Some("Tue".into())],
            &columns,
            ChartMode::StackedColumn { percent: true },
            ChartMode::Area { markers: false },
            &areas,
            &column_axis,
            &area_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Direct\""));
        assert!(page.contains("UnicodeString=\"Partner\""));
        assert!(page.contains("UnicodeString=\"Temperature\""));
        assert!(page.contains("UnicodeString=\"10\""));
        assert_eq!(page.matches("Fill=\"#FF336699\"").count(), 3);
        assert_eq!(page.matches("Fill=\"#FF669933\"").count(), 3);
        assert!(page.contains("Fill=\"#66AA3300\""));
    }

    #[test]
    fn area_line_combo_accepts_standard_or_stacked_areas_on_matching_categories() {
        let shared = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:areaChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:lineChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:lineChart></c:plotArea>"#,
        )
        .unwrap();
        let groups = shared
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (area, area_mode, line, line_mode) = area_line_combo_types(&groups).unwrap();
        assert!(matches!(area_mode, ChartMode::Area { .. }));
        assert!(matches!(line_mode, ChartMode::Line { .. }));
        assert!(is_chart_node(area, "areaChart"));
        assert!(is_chart_node(line, "lineChart"));

        let stacked = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:areaChart><c:grouping val="percentStacked"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:lineChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:lineChart></c:plotArea>"#,
        )
        .unwrap();
        let groups = stacked
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (_, stacked_mode, _, _) = area_line_combo_types(&groups).unwrap();
        assert!(matches!(
            stacked_mode,
            ChartMode::StackedArea { percent: true }
        ));

        let stacked_line = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:areaChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:lineChart><c:grouping val="stacked"/><c:axId val="1"/><c:axId val="3"/></c:lineChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/></c:valAx><c:valAx><c:axId val="3"/><c:axPos val="r"/></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = stacked_line
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (_, _, _, line_mode) = area_line_combo_types(&groups).unwrap();
        assert!(matches!(
            line_mode,
            ChartMode::StackedLine { percent: false, .. }
        ));
        assert!(area_line_combo_axes(stacked_line.root_element(), &groups).is_some());

        let separate = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:areaChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:lineChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="3"/></c:lineChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:scaling><c:min val="0"/><c:max val="10"/></c:scaling></c:valAx><c:valAx><c:axId val="3"/><c:axPos val="r"/><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = separate
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        assert!(area_line_combo_types(&groups).is_some());
        let (area_axis, line_axis) =
            area_line_combo_axes(separate.root_element(), &groups).unwrap();
        assert_eq!(area_axis.id, "2");
        assert_eq!(area_axis.minimum, Some(0.0));
        assert_eq!(area_axis.maximum, Some(10.0));
        assert_eq!(line_axis.id, "3");
        assert_eq!(line_axis.minimum, Some(0.0));
        assert_eq!(line_axis.maximum, Some(100.0));
        assert!(!area_axis.right);
        assert!(line_axis.right);

        let area_groups = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:areaChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:areaChart><c:grouping val="stacked"/><c:axId val="1"/><c:axId val="2"/></c:areaChart></c:plotArea>"#,
        )
        .unwrap();
        let groups = area_groups
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (_, first_mode, _, second_mode) = area_area_combo_types(&groups).unwrap();
        assert!(matches!(first_mode, ChartMode::Area { .. }));
        assert!(matches!(
            second_mode,
            ChartMode::StackedArea { percent: false }
        ));

        let separated_scales = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:areaChart><c:grouping val="standard"/><c:axId val="1"/><c:axId val="2"/></c:areaChart><c:areaChart><c:grouping val="percentStacked"/><c:axId val="1"/><c:axId val="3"/></c:areaChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:scaling><c:min val="0"/><c:max val="10"/></c:scaling></c:valAx><c:valAx><c:axId val="3"/><c:axPos val="r"/><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = separated_scales
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (first_axis, second_axis) =
            area_area_combo_axes(separated_scales.root_element(), &groups).unwrap();
        assert_eq!(first_axis.id, "2");
        assert_eq!(first_axis.maximum, Some(10.0));
        assert!(!first_axis.right);
        assert_eq!(second_axis.id, "3");
        assert_eq!(second_axis.maximum, Some(100.0));
        assert!(second_axis.right);
    }

    #[test]
    fn shared_area_combo_range_honors_valid_explicit_axis_bounds() {
        let bounded = ChartValueAxis {
            id: "20".into(),
            minimum: Some(-10.0),
            maximum: Some(100.0),
            right: false,
        };
        assert_eq!(
            chart_combo_range(-2.0, 75.0, Some(&bounded)),
            (-10.0, 100.0)
        );

        let invalid_partial = ChartValueAxis {
            id: "20".into(),
            minimum: Some(80.0),
            maximum: None,
            right: false,
        };
        assert_eq!(
            chart_combo_range(-2.0, 75.0, Some(&invalid_partial)),
            (-2.0, 75.0)
        );
        assert_eq!(chart_combo_range(-2.0, 75.0, None), (-2.0, 75.0));
    }

    #[test]
    fn area_line_combo_renders_both_groups_and_keeps_series_gaps() {
        let areas = [ChartSeries {
            name: "Revenue".into(),
            values: vec![Some(2.0), Some(4.0), None, Some(3.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let lines = [ChartSeries {
            name: "Target".into(),
            values: vec![Some(1.0), None, Some(3.0), Some(4.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let categories = [
            Some("Jan".into()),
            Some("Feb".into()),
            Some("Mar".into()),
            Some("Apr".into()),
        ];
        let mut page = String::new();
        let mut glyphs = 0;
        let shared_axis = ChartValueAxis {
            id: "20".into(),
            minimum: None,
            maximum: None,
            right: false,
        };
        render_area_line_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Quarterly revenue",
            ChartMode::Area { markers: false },
            &categories,
            &areas,
            &lines,
            ChartMode::Line { markers: false },
            &shared_axis,
            &shared_axis,
            4,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Quarterly revenue\""));
        assert!(page.contains("UnicodeString=\"Revenue\""));
        assert!(page.contains("UnicodeString=\"Target\""));
        assert!(page.contains("UnicodeString=\"Jan\""));
        assert!(page.contains("UnicodeString=\"Apr\""));
        assert!(page.contains("Fill=\"#66336699\""));
        // The legend plus one joined area edge and one Target segment; missing
        // values stay as gaps in their own chart group.
        assert_eq!(page.matches("StrokeThickness=\"1.5\"").count(), 3);
    }

    #[test]
    fn area_combo_renders_standard_and_percent_stacked_groups_together() {
        let standard = [ChartSeries {
            name: "Baseline".into(),
            values: vec![Some(10.0), Some(20.0)],
            x_values: Vec::new(),
            color: "#FF222288".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let stacked = [
            ChartSeries {
                name: "Direct".into(),
                values: vec![Some(40.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Partner".into(),
                values: vec![Some(60.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FF669933".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        let categories = [Some("Q1".into()), Some("Q2".into())];
        let mut page = String::new();
        let mut glyphs = 0;
        let shared_axis = ChartValueAxis {
            id: "20".into(),
            minimum: None,
            maximum: None,
            right: false,
        };
        render_area_area_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Sales channels",
            &categories,
            (ChartMode::Area { markers: true }, &standard),
            (ChartMode::StackedArea { percent: true }, &stacked),
            &shared_axis,
            &shared_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Baseline\""));
        assert!(page.contains("UnicodeString=\"Direct\""));
        assert!(page.contains("UnicodeString=\"Partner\""));
        assert!(page.contains("UnicodeString=\"Q1\""));
        assert!(page.contains("Stroke=\"#FF222288\""));
        assert_eq!(page.matches("StrokeThickness=\"0.5\"").count(), 2);
    }

    #[test]
    fn secondary_area_area_combo_uses_each_group_scale_and_right_axis_labels() {
        let standard = [ChartSeries {
            name: "Temperature".into(),
            values: vec![Some(0.0), Some(10.0)],
            x_values: Vec::new(),
            color: "#FF222288".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let stacked = [
            ChartSeries {
                name: "Direct".into(),
                values: vec![Some(20.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Partner".into(),
                values: vec![Some(80.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FF669933".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        let categories = [Some("Mon".into()), Some("Tue".into())];
        let left_axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(10.0),
            right: false,
        };
        let right_axis = ChartValueAxis {
            id: "30".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: true,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_area_area_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Weather by source",
            &categories,
            (ChartMode::Area { markers: false }, &standard),
            (ChartMode::StackedArea { percent: true }, &stacked),
            &left_axis,
            &right_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"100\""));
        assert!(page.contains("UnicodeString=\"Temperature\""));
        assert!(page.contains("UnicodeString=\"Partner\""));
        assert!(page.contains("Stroke=\"#FF202020\" StrokeThickness=\"1\""));
        let plot_top = 46.0;
        let plot_bottom = 210.0;
        let plot_left = 34.0;
        let plot_width = 286.0;
        let category_width = plot_width / 2.0;
        let expected_temperature = format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF222288\" StrokeThickness=\"1.5\"/>",
            number(plot_left + category_width / 2.0),
            number(chart_value_y(0.0, 0.0, 10.0, plot_top, plot_bottom)),
            number(plot_left + category_width * 1.5),
            number(chart_value_y(10.0, 0.0, 10.0, plot_top, plot_bottom)),
        );
        assert!(page.contains(&expected_temperature));
    }

    #[test]
    fn secondary_area_line_combo_shows_right_scale_and_maps_each_group_separately() {
        let areas = [ChartSeries {
            name: "Temperature".into(),
            values: vec![Some(0.0), Some(10.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let lines = [ChartSeries {
            name: "Rainfall".into(),
            values: vec![Some(10.0), Some(100.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let categories = [Some("Mon".into()), Some("Tue".into())];
        let area_axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(10.0),
            right: false,
        };
        let line_axis = ChartValueAxis {
            id: "30".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: true,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_area_line_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Weather",
            ChartMode::Area { markers: false },
            &categories,
            &areas,
            &lines,
            ChartMode::Line { markers: false },
            &area_axis,
            &line_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Rainfall\""));
        assert!(page.contains("UnicodeString=\"100\""));
        assert!(page.contains("UnicodeString=\"75\""));
        assert!(page.contains("Stroke=\"#FF202020\" StrokeThickness=\"1\""));
        assert!(page.contains("Stroke=\"#FFAA3300\""));
        let plot_top = 46.0;
        let plot_bottom = 210.0;
        let plot_left = 34.0;
        let plot_width = 286.0;
        let category_width = plot_width / 2.0;
        let expected_line = format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FFAA3300\" StrokeThickness=\"1.5\"/>",
            number(plot_left + category_width / 2.0),
            number(chart_value_y(10.0, 0.0, 100.0, plot_top, plot_bottom)),
            number(plot_left + category_width * 1.5),
            number(chart_value_y(100.0, 0.0, 100.0, plot_top, plot_bottom)),
        );
        assert!(page.contains(&expected_line));
    }

    #[test]
    fn area_combo_renders_stacked_line_group_on_its_secondary_scale() {
        let areas = [ChartSeries {
            name: "Temperature".into(),
            values: vec![Some(2.0), Some(8.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let lines = [
            ChartSeries {
                name: "Direct".into(),
                values: vec![Some(20.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FFAA3300".into(),
                markers: true,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Partner".into(),
                values: vec![Some(80.0), Some(50.0)],
                x_values: Vec::new(),
                color: "#FF339966".into(),
                markers: true,
                point_colors: Vec::new(),
            },
        ];
        let categories = [Some("A".into()), Some("B".into())];
        let area_axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(10.0),
            right: false,
        };
        let line_axis = ChartValueAxis {
            id: "30".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: true,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_area_line_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Weather and shares",
            ChartMode::Area { markers: false },
            &categories,
            &areas,
            &lines,
            ChartMode::StackedLine {
                percent: true,
                markers: true,
            },
            &area_axis,
            &line_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Direct\""));
        assert!(page.contains("UnicodeString=\"Partner\""));
        assert!(page.contains("UnicodeString=\"100\""));
        let plot_top = 46.0;
        let plot_bottom = 210.0;
        let plot_left = 34.0;
        let plot_width = 286.0;
        let category_width = plot_width / 2.0;
        let expected_partner = format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF339966\" StrokeThickness=\"1.5\"/>",
            number(plot_left + category_width / 2.0),
            number(chart_value_y(100.0, 0.0, 100.0, plot_top, plot_bottom)),
            number(plot_left + category_width * 1.5),
            number(chart_value_y(100.0, 0.0, 100.0, plot_top, plot_bottom)),
        );
        assert!(page.contains(&expected_partner));
    }

    #[test]
    fn percent_stacked_area_line_combo_renders_stack_fills_and_line_series() {
        let areas = [
            ChartSeries {
                name: "Direct".into(),
                values: vec![Some(2.0), Some(3.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Partner".into(),
                values: vec![Some(1.0), Some(1.0)],
                x_values: Vec::new(),
                color: "#FF669933".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        let lines = [ChartSeries {
            name: "Goal".into(),
            values: vec![Some(60.0), Some(75.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let categories = [Some("Q1".into()), Some("Q2".into())];
        let mut page = String::new();
        let mut glyphs = 0;
        let shared_axis = ChartValueAxis {
            id: "20".into(),
            minimum: None,
            maximum: None,
            right: false,
        };
        render_area_line_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Share and goal",
            ChartMode::StackedArea { percent: true },
            &categories,
            &areas,
            &lines,
            ChartMode::Line { markers: false },
            &shared_axis,
            &shared_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Direct\""));
        assert!(page.contains("UnicodeString=\"Partner\""));
        assert!(page.contains("UnicodeString=\"Goal\""));
        assert!(page.contains("UnicodeString=\"Q1\""));
        assert!(page.contains("Stroke=\"#FFAA3300\""));
        assert_eq!(page.matches("StrokeThickness=\"0.5\"").count(), 2);
        assert_eq!(page.matches("StrokeThickness=\"1.5\"").count(), 2);
    }

    #[test]
    fn clustered_column_and_line_combo_share_categories_and_break_line_gaps() {
        let geometry = BoxGeometry {
            x: 10.0,
            y: 12.0,
            width: 360.0,
            height: 220.0,
            transform: None,
        };
        let columns = [ChartSeries {
            name: "Sales".into(),
            values: vec![Some(2.0), Some(4.0), Some(6.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let lines = [ChartSeries {
            name: "Forecast".into(),
            values: vec![Some(1.0), None, Some(5.0), Some(6.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let categories = [
            Some("North".into()),
            Some("East".into()),
            Some("South".into()),
            Some("West".into()),
        ];
        let value_axis = ChartValueAxis {
            id: "20".into(),
            minimum: None,
            maximum: None,
            right: false,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_column_line_combo(
            geometry,
            "Quarterly sales",
            &categories,
            &columns,
            ChartMode::Column,
            &lines,
            ChartMode::Line { markers: false },
            &value_axis,
            &value_axis,
            4,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Quarterly sales\""));
        assert!(page.contains("UnicodeString=\"Sales\""));
        assert!(page.contains("UnicodeString=\"Forecast\""));
        assert!(page.contains("UnicodeString=\"North\""));
        assert!(page.contains("UnicodeString=\"West\""));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("Stroke=\"#FFAA3300\""));
        // One legend sample and one data segment: the missing East point breaks the line.
        assert_eq!(page.matches("StrokeThickness=\"1.5\"").count(), 2);
    }

    #[test]
    fn shared_column_line_combo_range_includes_both_chart_groups() {
        let columns = [ChartSeries {
            name: "Units".into(),
            values: vec![Some(1.0), Some(2.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let lines = [ChartSeries {
            name: "Target".into(),
            values: vec![Some(3.0), Some(6.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let axis = ChartValueAxis {
            id: "20".into(),
            minimum: None,
            maximum: None,
            right: false,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_column_line_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Units and target",
            &[Some("A".into()), Some("B".into())],
            &columns,
            ChartMode::Column,
            &lines,
            ChartMode::Line { markers: false },
            &axis,
            &axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        let plot_top = 46.0;
        let plot_bottom = 210.0;
        let plot_left = 34.0;
        let category_width = 164.0;
        let expected_line = format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FFAA3300\" StrokeThickness=\"1.5\"/>",
            number(plot_left + category_width / 2.0),
            number(chart_value_y(3.0, 0.0, 6.0, plot_top, plot_bottom)),
            number(plot_left + category_width * 1.5),
            number(chart_value_y(6.0, 0.0, 6.0, plot_top, plot_bottom)),
        );
        assert!(page.contains(&expected_line));
    }

    #[test]
    fn stacked_column_line_combo_preserves_stacks_and_shared_line_scale() {
        let columns = [
            ChartSeries {
                name: "Retail".into(),
                values: vec![Some(40.0), Some(20.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Online".into(),
                values: vec![Some(60.0), Some(80.0)],
                x_values: Vec::new(),
                color: "#FF669933".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        let lines = [ChartSeries {
            name: "Target".into(),
            values: vec![Some(50.0), Some(75.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: false,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_column_line_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Sales and target",
            &[Some("Q1".into()), Some("Q2".into())],
            &columns,
            ChartMode::StackedColumn { percent: false },
            &lines,
            ChartMode::Line { markers: false },
            &axis,
            &axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Retail\""));
        assert!(page.contains("UnicodeString=\"Online\""));
        assert!(page.contains("UnicodeString=\"Target\""));
        assert!(page.contains("Stroke=\"#FFAA3300\""));
        assert_eq!(page.matches("Fill=\"#FF336699\"").count(), 3);
        assert_eq!(page.matches("Fill=\"#FF669933\"").count(), 3);
    }

    #[test]
    fn column_combo_renders_percent_stacked_line_boundaries_on_secondary_axis() {
        let columns = [ChartSeries {
            name: "Units".into(),
            values: vec![Some(40.0), Some(60.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let lines = [
            ChartSeries {
                name: "Direct".into(),
                values: vec![Some(25.0), Some(10.0)],
                x_values: Vec::new(),
                color: "#FFAA3300".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Partner".into(),
                values: vec![Some(75.0), Some(90.0)],
                x_values: Vec::new(),
                color: "#FF339966".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        let column_axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: false,
        };
        let line_axis = ChartValueAxis {
            id: "30".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: true,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_column_line_combo(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            "Units and shares",
            &[Some("A".into()), Some("B".into())],
            &columns,
            ChartMode::Column,
            &lines,
            ChartMode::StackedLine {
                percent: true,
                markers: false,
            },
            &column_axis,
            &line_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Direct\""));
        assert!(page.contains("UnicodeString=\"Partner\""));
        assert!(page.contains("UnicodeString=\"100\""));
        let plot_top = 46.0;
        let plot_bottom = 210.0;
        let plot_left = 34.0;
        let plot_width = 286.0;
        let category_width = plot_width / 2.0;
        let expected_partner = format!(
            "<Path Data=\"M {},{} L {},{}\" Stroke=\"#FF339966\" StrokeThickness=\"1.5\"/>",
            number(plot_left + category_width / 2.0),
            number(chart_value_y(100.0, 0.0, 100.0, plot_top, plot_bottom)),
            number(plot_left + category_width * 1.5),
            number(chart_value_y(100.0, 0.0, 100.0, plot_top, plot_bottom)),
        );
        assert!(page.contains(&expected_partner));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn secondary_combo_axis_draws_its_own_scale_and_maps_line_values() {
        let geometry = BoxGeometry {
            x: 10.0,
            y: 12.0,
            width: 360.0,
            height: 220.0,
            transform: None,
        };
        let columns = [ChartSeries {
            name: "Count".into(),
            values: vec![Some(50.0), Some(100.0)],
            x_values: Vec::new(),
            color: "#FF336699".into(),
            markers: false,
            point_colors: Vec::new(),
        }];
        let lines = [ChartSeries {
            name: "Rate".into(),
            values: vec![Some(10.0), Some(20.0)],
            x_values: Vec::new(),
            color: "#FFAA3300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let categories = [Some("A".into()), Some("B".into())];
        let column_axis = ChartValueAxis {
            id: "20".into(),
            minimum: Some(0.0),
            maximum: Some(100.0),
            right: false,
        };
        let line_axis = ChartValueAxis {
            id: "30".into(),
            minimum: Some(0.0),
            maximum: Some(20.0),
            right: false,
        };
        let mut page = String::new();
        let mut glyphs = 0;
        render_column_line_combo(
            geometry,
            "Count and rate",
            &categories,
            &columns,
            ChartMode::Column,
            &lines,
            ChartMode::Line { markers: false },
            &column_axis,
            &line_axis,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.matches("UnicodeString=\"100\"").count() >= 2);
        assert!(page.matches("UnicodeString=\"20\"").count() >= 2);
        assert!(page.contains("UnicodeString=\"0\""));
        assert!(page.contains("Stroke=\"#FF202020\""));
        assert!(page.contains("Stroke=\"#FFAA3300\""));
    }

    #[test]
    fn combo_charts_resolve_shared_and_secondary_value_axes() {
        let primary = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:axId val="10"/><c:axId val="20"/></c:barChart><c:lineChart><c:axId val="10"/><c:axId val="20"/></c:lineChart><c:valAx><c:axId val="20"/></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = primary
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        assert_eq!(groups.len(), 2);
        let (columns_axis, line_axis) =
            column_line_combo_axes(primary.root_element(), &groups).unwrap();
        assert_eq!(columns_axis.id, "20");
        assert_eq!(line_axis.id, "20");
        assert_eq!(combo_chart_categories(&groups), Some(Vec::new()));

        let multiple_lines = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:axId val="10"/><c:axId val="20"/><c:ser><c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>Month</c:v></c:pt></c:strCache></c:strRef></c:cat><c:tx><c:v>Columns</c:v></c:tx><c:val><c:numCache><c:pt idx="0"><c:v>4</c:v></c:pt></c:numCache></c:val></c:ser></c:barChart><c:lineChart><c:axId val="10"/><c:axId val="30"/><c:ser><c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>Month</c:v></c:pt></c:strCache></c:strRef></c:cat><c:tx><c:v>Readers</c:v></c:tx><c:val><c:numCache><c:pt idx="0"><c:v>8</c:v></c:pt></c:numCache></c:val></c:ser></c:lineChart><c:lineChart><c:axId val="10"/><c:axId val="30"/><c:ser><c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>Month</c:v></c:pt></c:strCache></c:strRef></c:cat><c:tx><c:v>Pages</c:v></c:tx><c:val><c:numCache><c:pt idx="0"><c:v>12</c:v></c:pt></c:numCache></c:val></c:ser></c:lineChart><c:valAx><c:axId val="20"/></c:valAx><c:valAx><c:axId val="30"/></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = multiple_lines
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        assert_eq!(groups.len(), 3);
        let (column_axis, line_axis) =
            column_line_combo_axes(multiple_lines.root_element(), &groups).unwrap();
        assert_eq!(column_axis.id, "20");
        assert_eq!(line_axis.id, "30");
        let (columns, lines) = column_line_combo_series(&groups, &HashMap::new());
        assert_eq!(columns.len(), 1);
        assert_eq!(columns[0].name, "Columns");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].name, "Readers");
        assert_eq!(lines[1].name, "Pages");
        assert_eq!(lines[1].values, vec![Some(12.0)]);
        assert_eq!(
            multi_group_chart_categories(&groups),
            Some(vec![Some("Month".into())])
        );

        let mismatched_line_axes = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:axId val="10"/><c:axId val="20"/></c:barChart><c:lineChart><c:axId val="10"/><c:axId val="30"/></c:lineChart><c:lineChart><c:axId val="10"/><c:axId val="40"/></c:lineChart><c:valAx><c:axId val="20"/></c:valAx><c:valAx><c:axId val="30"/><c:axId val="40"/></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = mismatched_line_axes
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        assert!(column_line_combo_axes(mismatched_line_axes.root_element(), &groups).is_none());

        let mixed_line_modes = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:axId val="10"/><c:axId val="20"/></c:barChart><c:lineChart><c:grouping val="stacked"/><c:axId val="10"/><c:axId val="30"/></c:lineChart><c:lineChart><c:axId val="10"/><c:axId val="30"/></c:lineChart><c:valAx><c:axId val="20"/></c:valAx><c:valAx><c:axId val="30"/></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = mixed_line_modes
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        assert!(column_line_combo_axes(mixed_line_modes.root_element(), &groups).is_none());

        let stacked = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:grouping val="percentStacked"/><c:axId val="10"/><c:axId val="20"/></c:barChart><c:lineChart><c:axId val="10"/><c:axId val="20"/></c:lineChart><c:valAx><c:axId val="20"/><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = stacked
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        assert!(matches!(
            groups[0].1,
            ChartMode::StackedColumn { percent: true }
        ));
        assert!(is_column_chart_mode(groups[0].1));
        assert!(column_line_combo_axes(stacked.root_element(), &groups).is_some());

        let stacked_lines = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:grouping val="stacked"/><c:axId val="10"/><c:axId val="20"/></c:barChart><c:lineChart><c:grouping val="percentStacked"/><c:axId val="10"/><c:axId val="30"/></c:lineChart><c:catAx><c:axId val="10"/></c:catAx><c:valAx><c:axId val="20"/></c:valAx><c:valAx><c:axId val="30"/></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = stacked_lines
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (_, line_mode) = groups
            .iter()
            .find(|(_, mode)| matches!(mode, ChartMode::StackedLine { .. }))
            .unwrap();
        assert!(matches!(
            line_mode,
            ChartMode::StackedLine { percent: true, .. }
        ));
        assert!(column_line_combo_axes(stacked_lines.root_element(), &groups).is_some());

        let secondary = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:axId val="10"/><c:axId val="20"/></c:barChart><c:lineChart><c:axId val="10"/><c:axId val="30"/></c:lineChart><c:valAx><c:axId val="20"/><c:scaling><c:min val="0"/><c:max val="100"/></c:scaling></c:valAx><c:valAx><c:axId val="30"/><c:scaling><c:min val="0"/><c:max val="20"/></c:scaling></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = secondary
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        let (columns_axis, line_axis) =
            column_line_combo_axes(secondary.root_element(), &groups).unwrap();
        assert_eq!(columns_axis.id, "20");
        assert_eq!(columns_axis.minimum, Some(0.0));
        assert_eq!(columns_axis.maximum, Some(100.0));
        assert_eq!(line_axis.id, "30");
        assert_eq!(line_axis.minimum, Some(0.0));
        assert_eq!(line_axis.maximum, Some(20.0));

        let mismatched_categories = parse_xml(
            br#"<c:plotArea xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barChart><c:barDir val="col"/><c:axId val="10"/><c:axId val="20"/><c:ser><c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>North</c:v></c:pt></c:strCache></c:strRef></c:cat></c:ser></c:barChart><c:lineChart><c:axId val="10"/><c:axId val="20"/><c:ser><c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>South</c:v></c:pt></c:strCache></c:strRef></c:cat></c:ser></c:lineChart><c:valAx><c:axId val="20"/></c:valAx></c:plotArea>"#,
        )
        .unwrap();
        let groups = mismatched_categories
            .root_element()
            .children()
            .filter_map(|node| chart_mode(node).map(|mode| (node, mode)))
            .collect::<Vec<_>>();
        assert!(column_line_combo_axes(mismatched_categories.root_element(), &groups).is_some());
        assert!(combo_chart_categories(&groups).is_none());
        assert!(multi_group_chart_categories(&groups).is_none());
    }

    #[test]
    fn scatter_line_charts_map_numeric_coordinates_and_preserve_missing_pairs() {
        let xml = parse_xml(
            br#"<c:scatterChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:scatterStyle val="lineMarker"/></c:scatterChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        assert!(matches!(
            mode,
            ChartMode::Scatter {
                lines: true,
                markers: true
            }
        ));

        let series = [ChartSeries {
            name: "Measured".into(),
            values: vec![Some(2.0), Some(4.0), None, Some(8.0)],
            x_values: vec![Some(1.0), Some(2.0), None, Some(4.0)],
            color: "#FF663300".into(),
            markers: true,
            point_colors: Vec::new(),
        }];
        let mut page = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            mode,
            "Measurements",
            &[],
            &series,
            4,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"Measurements\""));
        assert!(page.contains("UnicodeString=\"Measured\""));
        assert!(page.contains("StrokeThickness=\"1.5\""));
        assert_eq!(page.matches("StrokeThickness=\"1.5\"").count(), 2);
        assert!(page.contains("Fill=\"#FF663300\""));
    }

    #[test]
    fn percent_stacked_charts_normalize_each_category_and_draw_series_segments() {
        let xml = parse_xml(
            br#"<c:barChart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:barDir val="col"/><c:grouping val="percentStacked"/></c:barChart>"#,
        )
        .unwrap();
        let mode = chart_mode(xml.root_element()).unwrap();
        assert!(matches!(mode, ChartMode::StackedColumn { percent: true }));

        let series = [
            ChartSeries {
                name: "Desktop".into(),
                values: vec![Some(2.0), Some(3.0)],
                x_values: Vec::new(),
                color: "#FF336699".into(),
                markers: false,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Mobile".into(),
                values: vec![Some(2.0), Some(1.0)],
                x_values: Vec::new(),
                color: "#FF993333".into(),
                markers: false,
                point_colors: Vec::new(),
            },
        ];
        let categories = [Some("North".into()), Some("South".into())];
        let mut page = String::new();
        let mut glyphs = 0;
        render_chart(
            BoxGeometry {
                x: 10.0,
                y: 12.0,
                width: 360.0,
                height: 220.0,
                transform: None,
            },
            mode,
            "Share by region",
            &categories,
            &series,
            2,
            &mut page,
            &mut glyphs,
        )
        .unwrap();

        assert!(page.contains("UnicodeString=\"North\""));
        assert!(page.contains("UnicodeString=\"South\""));
        assert!(page.contains("UnicodeString=\"50%\""));
        assert!(page.contains("Fill=\"#FF336699\""));
        assert!(page.contains("Fill=\"#FF993333\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_import_reads_and_renders_a_cached_pptx_column_chart() {
        let entries = [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="office" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#,
            ),
            (
                "ppt/presentation.xml",
                r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldSz cx="9144000" cy="5143500"/><p:sldIdLst><p:sldId id="1" r:id="slide1"/></p:sldIdLst></p:presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="slide1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>"#,
            ),
            (
                "ppt/slides/slide1.xml",
                r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/><p:graphicFrame><p:nvGraphicFramePr/><p:xfrm><a:off x="0" y="0"/><a:ext cx="4572000" cy="3048000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="chart1"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld></p:sld>"#,
            ),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="chart1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/></Relationships>"#,
            ),
            (
                "ppt/charts/chart1.xml",
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Monthly visitors</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:tx><c:v>Visitors</c:v></c:tx><c:cat><c:strRef><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Jan</c:v></c:pt><c:pt idx="1"><c:v>Feb</c:v></c:pt><c:pt idx="2"><c:v>Mar</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="3"/><c:pt idx="0"><c:v>4</c:v></c:pt><c:pt idx="1"><c:v>9</c:v></c:pt><c:pt idx="2"><c:v>6</c:v></c:pt></c:numCache></c:numRef></c:val><c:spPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></c:spPr></c:ser></c:barChart><c:catAx/><c:valAx/></c:plotArea></c:chart></c:chartSpace>"#,
            ),
        ];
        let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (path, xml) in entries {
            zip.start_file(path, options).unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        let input = zip.finish().unwrap().into_inner();
        let fixed_bytes = open(Cursor::new(&input), input.len() as u64, "chart").unwrap();
        let fixed = crate::xps::FixedSequence::open(fixed_bytes, "chart").unwrap();
        let text = fixed.page_text(0).unwrap().text;
        let page = String::from_utf8(fixed.page_xml(0).unwrap()).unwrap();

        assert!(text.contains("Monthly visitors"));
        assert!(text.contains("Jan"));
        assert!(text.contains("Visitors"));
        assert!(text.contains("9"));
        assert!(page.contains("Fill=\"#FF336699\""));
    }
}
