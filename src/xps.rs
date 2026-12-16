//! Bounded, read-only XPS and OpenXPS package reading.
//!
//! The reflow adapter exposes fixed pages in package order as Reader sections.
//! A separate bounded fixed-page source retains declared page geometry and
//! package parts for the fixed renderer. Text runs and safe HTTP(S), mailto,
//! and package-local navigation are retained by the adapter.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{Read, Seek};
use std::sync::Arc;

use kurbo::{
    Affine, BezPath, CubicBez, Line, ParamCurve, ParamCurveArclen, ParamCurveDeriv, PathEl,
    PathSeg, QuadBez,
};
use roxmltree::{Document as Xml, Node, ParsingOptions};
use skrifa::{
    FontRef, GlyphId, MetadataProvider, Tag,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use zip::{CompressionMethod, ZipArchive};

use crate::Result;
use crate::epub::{Destination, TocEntry, check_zip_directory, is_archive_path};
use crate::fixed::{PdfLink, PdfLinkTarget};
use crate::fixed_text::{PdfPageText, PdfTextRect, PdfTextSpan};
use crate::loose::{CHAPTER_PATH, Document};

pub(crate) const MAX_INPUT: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 2048;
const MAX_EXPANDED_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PART_BYTES: usize = 4 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_PAGES: usize = 2048;
const MAX_DOCUMENTS: usize = 256;
const MAX_PAGE_RESOURCES: usize = 256;
const MAX_RESOURCE_BYTES: usize = 8 * 1024 * 1024;
const MAX_PAGE_IMAGE_RESOURCES: usize = 8;
const MAX_PAGE_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_PAGE_FONT_BYTES: usize = 32 * 1024 * 1024;
const MAX_VECTOR_NODES: usize = 4096;
const MAX_XPS_CLIP_GROUP_CHILDREN: usize = 64;
const MAX_XPS_CLIP_GROUP_DEPTH: usize = 16;
const MAX_XPS_CLIP_GROUP_PATHS: usize = 256;
const MAX_XPS_STROKE_CAP_SUBPATHS: usize = 256;
const MAX_XPS_STROKE_CAP_SEGMENTS: usize = 16_384;
const MAX_XPS_DASH_CAPS: usize = 512;
const XPS_STROKE_ARCLEN_ACCURACY: f64 = 0.01;
const MAX_XPS_SCRGB_GRADIENT_STOPS: usize = 3072;
const MAX_XPS_SCRGB_COLOR_BYTES: usize = 128;
const MAX_XPS_COLOR_COMPONENT_BYTES: usize = 32;
const XPS_SCRGB_CHANNEL_MIN: f64 = -0.5;
const XPS_SCRGB_CHANNEL_MAX: f64 = 7.5;
const MAX_TRANSFORM_NODES: usize = 64;
const MAX_VECTOR_PATH_BYTES: usize = 128 * 1024;
const MAX_VECTOR_SVG_BYTES: usize = 256 * 1024;
// `loose::html_document` caps parsed output at 80,000 XML nodes. The two
// generated-node caps leave room for one paragraph and one anchor per run.
const MAX_GLYPHS: usize = 10_000;
const MAX_XPS_TEXT_EFFECT_LAYERS: usize = 8;
const MAX_XPS_TEXT_EFFECT_PIXEL_WORK: usize = 16 * crate::svg_image::MAX_SVG_PIXELS;
const MAX_XPS_VISUAL_BRUSH_DEPTH: usize = 16;
const MAX_XPS_NESTED_VISUAL_BRUSH_DEPTH: usize = 8;
const MAX_XPS_VISUAL_BRUSH_PATHS: usize = 64;
const MAX_XPS_VISUAL_BRUSH_ELEMENTS: usize = 128;
const MAX_NAMED_ELEMENTS: usize = 10_000;
const XPS_UNITS_PER_READER_EM: f64 = 16.0;
const MIN_GLYPH_SIZE_UNITS: f64 = 2.0;
const MAX_GLYPH_SIZE_UNITS: f64 = 128.0;
const SAME_BASELINE_TOLERANCE_UNITS: f64 = 0.5;
const MAX_FIXED_PAGE_SIDE_UNITS: f64 = 1_000_000.0;
const MAX_TRANSFORMED_ORIGIN_UNITS: f64 = 1_000_000_000.0;
const MAX_PATH_BYTES: usize = 512;
const MAX_XML_NODES: u32 = 500_000;

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CONTENT_TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const XPS_NS: &str = "http://schemas.microsoft.com/xps/2005/06";
const OXPS_NS: &str = "http://schemas.openxps.org/oxps/v1.0";
const XPS_STRUCTURE_NS: &str = "http://schemas.microsoft.com/xps/2005/06/documentstructure";
const OXPS_STRUCTURE_NS: &str = "http://schemas.openxps.org/oxps/v1.0/documentstructure";
const XPS_RESOURCE_KEY_NS: &str = "http://schemas.microsoft.com/xps/2005/06/resourcedictionary-key";
const OXPS_RESOURCE_KEY_NS: &str = "http://schemas.openxps.org/oxps/v1.0/resourcedictionary-key";
const CORE_NS: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const XPS_SEQUENCE_TYPE: &str = "application/vnd.ms-package.xps-fixeddocumentsequence+xml";
const OXPS_SEQUENCE_TYPE: &str = "application/oxps-fixeddocumentsequence+xml";
const XPS_DOCUMENT_STRUCTURE_RELATIONSHIP: &str =
    "http://schemas.microsoft.com/xps/2005/06/documentstructure";
const OXPS_DOCUMENT_STRUCTURE_RELATIONSHIP: &str =
    "http://schemas.openxps.org/oxps/v1.0/documentstructure";

#[derive(Clone)]
struct Page {
    path: String,
    document_path: String,
    label: String,
    width: f64,
    height: f64,
    names: BTreeMap<String, String>,
    /// Addressable XPS fragment id -> top-left page-space destination.
    anchor_points: BTreeMap<String, (f64, f64)>,
    dictionary_paths: Vec<String>,
    resources: Vec<String>,
}

#[derive(Clone)]
enum BrushResource<'a, 'input> {
    Inline(Node<'a, 'input>, usize),
    Remote {
        bytes: Arc<[u8]>,
        part_path: String,
        key: String,
        source_order: usize,
    },
    Transform([f64; 6], usize),
    Unsupported(usize),
}

impl BrushResource<'_, '_> {
    fn source_order(&self) -> usize {
        match self {
            Self::Inline(_, order) | Self::Transform(_, order) | Self::Unsupported(order) => *order,
            Self::Remote { source_order, .. } => *source_order,
        }
    }
}

type XpsBrushResources<'a, 'input> = HashMap<String, BrushResource<'a, 'input>>;

struct ParsedPackage<R: Read + Seek> {
    zip: ZipArchive<R>,
    parts: BTreeMap<String, usize>,
    part_sizes: BTreeMap<String, u64>,
    pages: Vec<Page>,
    page_numbers: HashMap<String, usize>,
    title: String,
    author: Option<String>,
    metadata: crate::publication_metadata::Metadata,
    obfuscated_fonts: HashSet<String>,
    outline: Vec<crate::fixed::PdfOutlineItem>,
}

/// Immutable, bounded page source for the fixed-page XPS reader. The package
/// bytes stay in memory and the page index retains declared order, dimensions,
/// named anchors, resource paths, and validated part indexes; page and
/// resource bytes are decoded on demand.
pub(crate) struct FixedSequence {
    bytes: Vec<u8>,
    parts: BTreeMap<String, usize>,
    part_sizes: BTreeMap<String, u64>,
    pages: Vec<Page>,
    title: String,
    author: Option<String>,
    fonts: Option<parley::FontContext>,
    obfuscated_fonts: HashSet<String>,
    outline: Vec<crate::fixed::PdfOutlineItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FixedTextRun {
    pub(crate) text: String,
    pub(crate) origin: Option<(f32, f32)>,
    pub(crate) shape_transform: [f64; 4],
    pub(crate) sideways: bool,
    pub(crate) bidi_level: u8,
    pub(crate) indices: Option<Vec<XpsGlyphIndex>>,
    pub(crate) caret_stops: Option<Vec<bool>>,
    pub(crate) glyph_character_spans: Option<Vec<PdfTextSpan>>,
    pub(crate) relative_em: Option<f32>,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) link: Option<String>,
}

/// One bounded OpenXPS glyph mapping. A cluster's first glyph carries its
/// code-unit and glyph counts; subsequent glyphs in that cluster carry zero
/// code units so consumers can keep Unicode selection aligned with the run.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct XpsGlyphIndex {
    pub(crate) glyph: Option<u16>,
    pub(crate) cluster_code_units: usize,
    pub(crate) cluster_glyph_count: Option<usize>,
    pub(crate) advance: Option<f64>,
    pub(crate) u_offset: Option<f64>,
    pub(crate) v_offset: Option<f64>,
}

struct FixedGlyphPaint {
    font: parley::FontData,
    size: f32,
    gray: u8,
    opacity: u8,
    skew: f32,
    strength: f32,
    transform: [f32; 4],
    positions: Vec<(u32, f32, f32)>,
}

#[derive(Clone)]
struct RegisteredXpsFont {
    family: String,
    data: parley::FontData,
}

#[derive(Clone)]
struct XpsVisualFont {
    bytes: Arc<[u8]>,
    face_index: u32,
}

#[derive(Clone, Copy)]
struct XpsVisualGlyph {
    glyph: GlyphId,
    advance: f64,
    u_offset: f64,
    v_offset: f64,
    sideways_origin: Option<(f64, f64)>,
}

fn is_structure_node(node: Node<'_, '_>, name: &str) -> bool {
    node.tag_name().name() == name
        && node.tag_name().namespace().is_some_and(|namespace| {
            namespace == XPS_STRUCTURE_NS || namespace == OXPS_STRUCTURE_NS
        })
}

fn xps_visual_font_resource(base_path: &str, uri: &str) -> Result<(String, u32)> {
    let (target, face) = uri
        .split_once('#')
        .map_or((uri, None), |(path, index)| (path, Some(index)));
    let face = face
        .map(|index| {
            index
                .parse::<u32>()
                .map_err(|_| "An XPS visual font face index is invalid")
        })
        .transpose()?
        .unwrap_or(0);
    Ok((resolve_target(base_path, target)?, face))
}

fn is_xps_visual_glyph(node: Node<'_, '_>) -> bool {
    node.ancestors().skip(1).any(|ancestor| {
        is_fixed_node(ancestor, "VisualBrush") || is_fixed_node(ancestor, "ResourceDictionary")
    })
}

fn is_xps_reading_glyph(node: Node<'_, '_>) -> bool {
    !is_xps_visual_glyph(node)
}

fn xps_visual_resource_references(root: Node<'_, '_>) -> HashSet<String> {
    root.descendants()
        .filter(|node| is_fixed_node(*node, "VisualBrush"))
        .filter_map(|brush| brush.attribute("Visual"))
        .filter_map(static_brush_resource_key)
        .map(str::to_owned)
        .collect()
}

fn xps_visual_resource_key<'a, 'input>(node: Node<'a, 'input>) -> Option<&'a str> {
    node.attribute((XPS_RESOURCE_KEY_NS, "Key"))
        .or_else(|| node.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
}

fn xps_visual_font_is_referenced(glyph: Node<'_, '_>, resource_keys: &HashSet<String>) -> bool {
    if glyph
        .ancestors()
        .skip(1)
        .any(|ancestor| is_fixed_node(ancestor, "VisualBrush"))
    {
        return true;
    }
    let in_dictionary = glyph
        .ancestors()
        .any(|ancestor| is_fixed_node(ancestor, "ResourceDictionary"));
    in_dictionary
        && std::iter::once(glyph)
            .chain(glyph.ancestors())
            .filter_map(xps_visual_resource_key)
            .any(|key| resource_keys.contains(key))
}

fn collect_xps_visual_fonts(
    document: &FixedSequence,
    source: &Page,
    base_path: &str,
    root: Node<'_, '_>,
    resource_keys: &HashSet<String>,
    fonts: &mut HashMap<String, XpsVisualFont>,
    loaded_bytes: &mut usize,
) -> Result<()> {
    for glyph in root.descendants().filter(|node| {
        is_fixed_node(*node, "Glyphs") && xps_visual_font_is_referenced(*node, resource_keys)
    }) {
        let Some(uri) = glyph.attribute("FontUri") else {
            continue;
        };
        let (path, face_index) = xps_visual_font_resource(base_path, uri)?;
        if !source.resources.iter().any(|resource| resource == &path) {
            return Err("An XPS visual font is not listed as a page resource".into());
        }
        let key = format!("{path}#{face_index}");
        if fonts.contains_key(&key) {
            continue;
        }
        let mut bytes = document.resource_bytes_by_path(&path)?;
        *loaded_bytes = loaded_bytes
            .checked_add(bytes.len())
            .ok_or("The XPS visual font resource budget overflows")?;
        if *loaded_bytes > MAX_PAGE_FONT_BYTES {
            return Err("The XPS page exceeds its 32 MiB visual-font budget".into());
        }
        if document.obfuscated_fonts.contains(&path) {
            deobfuscate_font(&path, &mut bytes)?;
        }
        FontRef::from_index(&bytes, face_index)
            .map_err(|_| "An XPS visual font face is invalid")?;
        fonts.insert(
            key,
            XpsVisualFont {
                bytes: Arc::from(bytes),
                face_index,
            },
        );
    }
    Ok(())
}

fn element_brush_resources<'a, 'input>(
    element: Node<'a, 'input>,
    property_name: &str,
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
) -> Result<HashMap<String, BrushResource<'a, 'input>>> {
    let properties = element
        .children()
        .filter(|node| node.is_element() && is_fixed_node(*node, property_name))
        .collect::<Vec<_>>();
    if properties.len() > 1 {
        return Err("An XPS element repeats its resource property".into());
    }
    let mut resources = HashMap::new();
    let Some(property) = properties.first().copied() else {
        return Ok(resources);
    };
    let mut dictionaries = 0usize;
    for dictionary in property.children().filter(|node| node.is_element()) {
        if !is_fixed_node(dictionary, "ResourceDictionary") {
            return Err("An XPS element has an unsupported resources property".into());
        }
        dictionaries += 1;
        if dictionaries > 1 {
            return Err("An XPS element has multiple resource dictionaries".into());
        }
        let children = dictionary
            .children()
            .filter(|node| node.is_element())
            .collect::<Vec<_>>();
        if dictionary.attribute("Source").is_some() && !children.is_empty() {
            return Err("An XPS resource dictionary mixes a part source and inline entries".into());
        }
        if let Some(source) = dictionary.attribute("Source") {
            let source_path = resolve_target(page_path, source)?;
            let bytes = remote_dictionaries
                .get(&source_path)
                .ok_or("An XPS remote resource dictionary is not indexed")?;
            let remote = parse_xml(bytes)?;
            if !is_fixed_node(remote.root_element(), "ResourceDictionary") {
                return Err("An XPS remote resource part is not a resource dictionary".into());
            }
            let entries = remote
                .root_element()
                .children()
                .filter(|node| node.is_element())
                .collect::<Vec<_>>();
            if entries.len() > MAX_PAGE_RESOURCES {
                return Err("An XPS resource dictionary has too many entries".into());
            }
            for resource in entries {
                let Some(key) = resource
                    .attribute((XPS_RESOURCE_KEY_NS, "Key"))
                    .or_else(|| resource.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
                else {
                    return Err("An XPS remote dictionary entry has no key".into());
                };
                if key.is_empty() || key.len() > 256 || key.chars().any(char::is_control) {
                    return Err("An XPS remote resource has an invalid key".into());
                }
                let value = if is_transform_node(resource) {
                    let mut node_count = 0;
                    BrushResource::Transform(
                        transform_node_matrix(resource, 0, &mut node_count)?,
                        resource.range().start,
                    )
                } else if [
                    "SolidColorBrush",
                    "LinearGradientBrush",
                    "RadialGradientBrush",
                    "ImageBrush",
                    "VisualBrush",
                    "PathGeometry",
                    "GeometryGroup",
                    "RectangleGeometry",
                    "EllipseGeometry",
                    "Canvas",
                    "Path",
                    "Glyphs",
                ]
                .iter()
                .any(|name| is_fixed_node(resource, name))
                {
                    BrushResource::Remote {
                        bytes: Arc::clone(bytes),
                        part_path: source_path.clone(),
                        key: key.to_owned(),
                        source_order: resource.range().start,
                    }
                } else {
                    BrushResource::Unsupported(resource.range().start)
                };
                if resources.insert(key.to_owned(), value).is_some() {
                    return Err("An XPS resource dictionary repeats a key".into());
                }
            }
            continue;
        }
        if children.len() > MAX_PAGE_RESOURCES {
            return Err("An XPS resource dictionary has too many entries".into());
        }
        for resource in children {
            let Some(key) = resource
                .attribute((XPS_RESOURCE_KEY_NS, "Key"))
                .or_else(|| resource.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
            else {
                return Err("An XPS resource dictionary entry has no key".into());
            };
            if key.is_empty() || key.len() > 256 || key.chars().any(char::is_control) {
                return Err("An XPS brush resource has an invalid key".into());
            }
            let value = if is_transform_node(resource) {
                let mut node_count = 0;
                BrushResource::Transform(
                    transform_node_matrix(resource, 0, &mut node_count)?,
                    resource.range().start,
                )
            } else if [
                "SolidColorBrush",
                "LinearGradientBrush",
                "RadialGradientBrush",
                "ImageBrush",
                "VisualBrush",
                "PathGeometry",
                "GeometryGroup",
                "RectangleGeometry",
                "EllipseGeometry",
                "Canvas",
                "Path",
                "Glyphs",
            ]
            .iter()
            .any(|name| is_fixed_node(resource, name))
            {
                BrushResource::Inline(resource, resource.range().start)
            } else {
                BrushResource::Unsupported(resource.range().start)
            };
            if resources.insert(key.to_owned(), value).is_some() {
                return Err("An XPS element repeats a brush resource key".into());
            }
        }
    }
    if dictionaries != 1 {
        return Err("An XPS resources property must contain one resource dictionary".into());
    }
    Ok(resources)
}

fn xps_resource_definition_scopes<'a, 'input>(
    resource: Node<'a, 'input>,
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    inherited_scopes: &[XpsBrushResources<'a, 'input>],
) -> Result<Vec<XpsBrushResources<'a, 'input>>> {
    let mut definition_scopes =
        xps_brush_resource_scopes_for_node(resource, page_path, remote_dictionaries)?;
    let has_fixed_page_ancestor = resource
        .ancestors()
        .any(|ancestor| is_fixed_node(ancestor, "FixedPage"));
    let mut scopes = if has_fixed_page_ancestor {
        definition_scopes
    } else {
        // A Source-backed dictionary has no FixedPage ancestor in its XML
        // document. Preserve the source dictionary scope passed by its caller,
        // then append scopes from any inline Canvas ancestors in that part.
        let canvas_ancestors = resource
            .ancestors()
            .filter(|ancestor| is_fixed_node(*ancestor, "Canvas"))
            .count();
        let inherited_count = inherited_scopes.len().saturating_sub(canvas_ancestors);
        let mut source_scopes = inherited_scopes[..inherited_count].to_vec();
        source_scopes.append(&mut definition_scopes);
        source_scopes
    };
    if let Some(definition_scope) = scopes.last_mut() {
        let definition_order = resource.range().start;
        definition_scope.retain(|_, earlier| earlier.source_order() < definition_order);
    }
    Ok(scopes)
}

fn xps_remote_resource_definition_scope<'a, 'input>(
    dictionary: Node<'a, 'input>,
    definition: Node<'a, 'input>,
    bytes: &Arc<[u8]>,
    part_path: &str,
) -> Result<XpsBrushResources<'a, 'input>> {
    if !is_fixed_node(dictionary, "ResourceDictionary") {
        return Err("An XPS remote resource part is not a resource dictionary".into());
    }
    let mut resources = HashMap::new();
    for resource in dictionary
        .children()
        .filter(|node| node.is_element() && node.range().start < definition.range().start)
    {
        let key = resource
            .attribute((XPS_RESOURCE_KEY_NS, "Key"))
            .or_else(|| resource.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
            .ok_or("An XPS remote dictionary entry has no key")?;
        let value = if is_transform_node(resource) {
            let mut node_count = 0;
            BrushResource::Transform(
                transform_node_matrix(resource, 0, &mut node_count)?,
                resource.range().start,
            )
        } else if [
            "SolidColorBrush",
            "LinearGradientBrush",
            "RadialGradientBrush",
            "ImageBrush",
            "VisualBrush",
            "PathGeometry",
            "GeometryGroup",
            "RectangleGeometry",
            "EllipseGeometry",
            "Canvas",
            "Path",
            "Glyphs",
        ]
        .iter()
        .any(|name| is_fixed_node(resource, name))
        {
            BrushResource::Remote {
                bytes: Arc::clone(bytes),
                part_path: part_path.to_owned(),
                key: key.to_owned(),
                source_order: resource.range().start,
            }
        } else {
            BrushResource::Unsupported(resource.range().start)
        };
        if resources.insert(key.to_owned(), value).is_some() {
            return Err("An XPS remote resource dictionary repeats a key".into());
        }
    }
    Ok(resources)
}

fn static_brush_resource_key(value: &str) -> Option<&str> {
    let body = value
        .trim_end()
        .strip_prefix("{StaticResource")?
        .strip_suffix('}')?;
    let key = body.trim_start();
    (!key.is_empty()
        && key.len() < body.len()
        && key.len() <= 256
        && !key.chars().any(|character| {
            character.is_control() || character.is_whitespace() || matches!(character, '{' | '}')
        }))
    .then_some(key)
}

fn relationship_part_path(source: &str) -> Option<String> {
    let (directory, name) = source.rsplit_once('/').unwrap_or(("", source));
    let path = if directory.is_empty() {
        format!("_rels/{name}.rels")
    } else {
        format!("{directory}/_rels/{name}.rels")
    };
    (path.len() <= MAX_PATH_BYTES && is_archive_path(&path)).then_some(path)
}

fn document_structure_path<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    content_types: Node<'_, '_>,
    document_path: &str,
) -> Option<String> {
    let relationships_path = relationship_part_path(document_path)?;
    if !parts.contains_key(&relationships_path) {
        return None;
    }
    let bytes = read_xml(zip, parts, &relationships_path).ok()?;
    let relationships = parse_xml(&bytes).ok()?;
    let root = relationships.root_element();
    if !root.has_tag_name((RELS_NS, "Relationships")) {
        return None;
    }
    let mut matches = root.children().filter(|node| {
        node.has_tag_name((RELS_NS, "Relationship"))
            && node.attribute("Type").is_some_and(|kind| {
                kind == XPS_DOCUMENT_STRUCTURE_RELATIONSHIP
                    || kind == OXPS_DOCUMENT_STRUCTURE_RELATIONSHIP
            })
    });
    let relationship = matches.next()?;
    if matches.next().is_some() || relationship.attribute("TargetMode") == Some("External") {
        return None;
    }
    let target = relationship.attribute("Target")?;
    if target.contains('#') {
        return None;
    }
    let path = resolve_target(document_path, target).ok()?;
    if !parts.contains_key(&path) {
        return None;
    }
    let override_type = content_types
        .children()
        .filter(|node| node.has_tag_name((CONTENT_TYPES_NS, "Override")))
        .find(|node| {
            node.attribute("PartName")
                .is_some_and(|name| name.trim_start_matches('/') == path)
        })
        .and_then(|node| node.attribute("ContentType"));
    let extension = path.rsplit_once('.').map(|(_, extension)| extension);
    let default_type = extension.and_then(|extension| {
        content_types
            .children()
            .filter(|node| node.has_tag_name((CONTENT_TYPES_NS, "Default")))
            .find(|node| {
                node.attribute("Extension")
                    .is_some_and(|value| value.eq_ignore_ascii_case(extension))
            })
            .and_then(|node| node.attribute("ContentType"))
    });
    (override_type.or(default_type) == Some("application/vnd.ms-package.xps-documentstructure+xml"))
        .then_some(path)
}

fn outline_target_page(
    target: &str,
    structure_path: &str,
    document_path: &str,
    pages: &[Page],
    page_numbers: &HashMap<String, usize>,
    document_anchors: &HashMap<String, Option<usize>>,
) -> Option<(usize, Option<(f64, f64)>)> {
    if target.len() > 2048 || target.chars().any(char::is_control) {
        return None;
    }
    let (path, fragment) = target.split_once('#').unwrap_or((target, ""));
    if path.starts_with("http://") || path.starts_with("https://") || path.starts_with("mailto:") {
        return None;
    }
    let fragment = if fragment.is_empty() {
        None
    } else {
        Some(decode_part_uri(fragment).ok()?)
    };
    let path = if path.is_empty() {
        None
    } else {
        Some(resolve_target(structure_path, path).ok()?)
    };
    if path.as_deref() == Some(document_path) {
        let fragment = fragment.as_deref()?;
        let page = document_anchors.get(fragment).copied().flatten()?;
        let page_model = pages.get(page)?;
        let point = page_model
            .names
            .get(fragment)
            .and_then(|anchor| page_model.anchor_points.get(anchor))
            .copied();
        return Some((page, point));
    }
    let path = path?;
    let page = *page_numbers.get(&path)?;
    if let Some(fragment) = fragment {
        let page_model = pages.get(page)?;
        let anchor = page_model.names.get(&fragment)?;
        Some((page, page_model.anchor_points.get(anchor).copied()))
    } else {
        Some((page, None))
    }
}

fn parse_xps_indices(value: &str, unicode: &str) -> Result<Vec<XpsGlyphIndex>> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    if value.len() > MAX_VECTOR_SVG_BYTES {
        return Err("An XPS Indices value exceeds the text limit".into());
    }
    let mut result = Vec::new();
    let mut remaining_cluster_glyphs = 0usize;
    let mut code_units = 0usize;
    let unicode_units = unicode.encode_utf16().count();
    for segment in value.split(';') {
        if result.len() >= MAX_GLYPHS {
            return Err("An XPS Indices value has too many glyphs".into());
        }
        let (cluster_code_units, cluster_glyph_count, remainder) =
            if let Some(remainder) = segment.strip_prefix('(') {
                let end = remainder
                    .find(')')
                    .ok_or("An XPS cluster mapping is not closed")?;
                let mapping = &remainder[..end];
                let (units, glyphs) = match mapping.split_once(':') {
                    Some(("", _)) => return Err("An XPS cluster code-unit count is missing".into()),
                    Some((units, glyphs)) => (units, Some(glyphs)),
                    None => (mapping, None),
                };
                let units = if units.is_empty() {
                    1
                } else {
                    parse_xps_cluster_count(units)?
                };
                let glyphs = glyphs
                    .map(parse_xps_cluster_count)
                    .transpose()?
                    .unwrap_or(1);
                (units, Some(glyphs), &remainder[end + 1..])
            } else {
                (1, None, segment)
            };

        let (glyph_text, metrics_text) = remainder
            .split_once(',')
            .map_or((remainder, None), |(glyph, metrics)| (glyph, Some(metrics)));
        let glyph = if glyph_text.is_empty() {
            None
        } else if glyph_text.bytes().all(|byte| byte.is_ascii_digit()) {
            Some(
                glyph_text
                    .parse::<u16>()
                    .map_err(|_| "An XPS glyph index is outside the 16-bit range")?,
            )
        } else {
            return Err("An XPS glyph index is invalid".into());
        };
        let (advance, u_offset, v_offset) = match metrics_text {
            Some(metrics) => parse_xps_glyph_metrics(metrics)?,
            None => (None, None, None),
        };

        let continuation = remaining_cluster_glyphs > 0;
        if continuation {
            if cluster_glyph_count.is_some() {
                return Err("An XPS cluster mapping overlaps another cluster".into());
            }
            remaining_cluster_glyphs -= 1;
        } else {
            code_units = code_units
                .checked_add(cluster_code_units)
                .ok_or("An XPS cluster code-unit count overflows")?;
            remaining_cluster_glyphs = cluster_glyph_count
                .unwrap_or(1)
                .checked_sub(1)
                .ok_or("An XPS cluster glyph count is invalid")?;
        }
        if code_units > unicode_units {
            return Err("An XPS Indices value maps beyond its UnicodeString".into());
        }
        result.push(XpsGlyphIndex {
            glyph,
            cluster_code_units: if continuation { 0 } else { cluster_code_units },
            cluster_glyph_count: if continuation {
                None
            } else {
                cluster_glyph_count
            },
            advance,
            u_offset,
            v_offset,
        });
    }
    if remaining_cluster_glyphs != 0 {
        return Err("An XPS cluster mapping has too few glyphs".into());
    }
    Ok(result)
}

fn parse_xps_cluster_count(value: &str) -> Result<usize> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("An XPS cluster count is invalid".into());
    }
    let count = value
        .parse::<usize>()
        .map_err(|_| "An XPS cluster count is outside the supported range")?;
    if count == 0 || count > MAX_GLYPHS {
        return Err("An XPS cluster count is outside the supported range".into());
    }
    Ok(count)
}

fn parse_xps_glyph_metrics(value: &str) -> Result<(Option<f64>, Option<f64>, Option<f64>)> {
    let mut fields = value.split(',');
    let mut parsed = [None; 3];
    for field in &mut parsed {
        let Some(value) = fields.next() else {
            break;
        };
        if value.is_empty() {
            continue;
        }
        let number = value
            .parse::<f64>()
            .map_err(|_| "An XPS glyph metric is invalid")?;
        if !number.is_finite() || number.abs() > MAX_FIXED_PAGE_SIDE_UNITS {
            return Err("An XPS glyph metric exceeds the coordinate limit".into());
        }
        *field = Some(number);
    }
    if fields.next().is_some() {
        return Err("An XPS glyph has too many metrics".into());
    }
    if parsed[0].is_some_and(|advance| advance < 0.0) {
        return Err("An XPS glyph advance cannot be negative".into());
    }
    Ok((parsed[0], parsed[1], parsed[2]))
}

fn parse_xps_caret_stops(value: &str, unicode: &str) -> Result<Vec<bool>> {
    let code_units = unicode.encode_utf16().count();
    let expected = code_units
        .checked_add(1)
        .ok_or("An XPS caret-stop count overflows")?;
    if value.len() > (MAX_OUTPUT_BYTES / 4) {
        return Err("An XPS CaretStops value exceeds the text limit".into());
    }
    let mut result = Vec::with_capacity(expected);
    for digit in value.bytes() {
        let nibble = (digit as char)
            .to_digit(16)
            .ok_or("An XPS CaretStops value is not hexadecimal")? as u8;
        for bit in (0..4).rev() {
            let flag = nibble & (1 << bit) != 0;
            if result.len() < expected {
                result.push(flag);
            } else if flag {
                return Err("An XPS CaretStops value sets an unused flag".into());
            }
        }
    }
    result.resize(expected, true);
    Ok(result)
}

fn xps_unicode_string(value: &str) -> &str {
    value.strip_prefix("{}").unwrap_or(value)
}

fn xps_character_advances(
    text: &str,
    indices: Option<&[XpsGlyphIndex]>,
    em: f64,
) -> Option<Vec<f64>> {
    let indices = indices?;
    if indices.is_empty() || !em.is_finite() || em <= 0.0 {
        return None;
    }
    let mut unit_advances = Vec::with_capacity(text.encode_utf16().count());
    let mut cursor = 0usize;
    while cursor < indices.len() {
        let first = &indices[cursor];
        if first.cluster_code_units == 0 {
            return None;
        }
        let glyph_count = first.cluster_glyph_count.unwrap_or(1);
        let end = cursor.checked_add(glyph_count)?;
        let group = indices.get(cursor..end)?;
        let cluster_advance = group
            .iter()
            .map(|glyph| glyph.advance)
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .sum::<f64>()
            * em
            / 100.0;
        let per_unit = cluster_advance / first.cluster_code_units as f64;
        unit_advances.extend(std::iter::repeat_n(per_unit, first.cluster_code_units));
        cursor = end;
    }
    if unit_advances.len() != text.encode_utf16().count() {
        return None;
    }
    let mut unit_cursor = 0usize;
    Some(
        text.chars()
            .map(|character| {
                let count = character.len_utf16();
                let advance = unit_advances[unit_cursor..unit_cursor + count].iter().sum();
                unit_cursor += count;
                advance
            })
            .collect(),
    )
}

fn xps_caret_adjusted_word(
    text: &str,
    range: std::ops::Range<usize>,
    caret_stops: Option<&[bool]>,
) -> std::ops::Range<usize> {
    let Some(caret_stops) = caret_stops else {
        return range;
    };
    if range.start > range.end
        || range.end > text.len()
        || !text.is_char_boundary(range.start)
        || !text.is_char_boundary(range.end)
    {
        return range;
    }
    let mut start_units = text[..range.start].encode_utf16().count();
    let mut end_units = text[..range.end].encode_utf16().count();
    let total_units = text.encode_utf16().count();
    while start_units > 0 && caret_stops.get(start_units) == Some(&false) {
        start_units -= 1;
    }
    while end_units < total_units && caret_stops.get(end_units) == Some(&false) {
        end_units += 1;
    }
    let start = xps_utf16_boundary_byte(text, start_units, false);
    let end = xps_utf16_boundary_byte(text, end_units, true);
    start..end
}

fn xps_legal_caret_ranges(
    text: &str,
    caret_stops: Option<&[bool]>,
    indices: Option<&[XpsGlyphIndex]>,
) -> Option<Vec<std::ops::Range<usize>>> {
    let character_count = text.chars().count();
    if character_count > MAX_GLYPHS {
        return None;
    }
    let total_units = text.encode_utf16().count();
    let cluster_boundaries = match indices {
        Some(indices) => Some(xps_cluster_boundaries(text, indices)?),
        None => None,
    };
    let mut boundaries = Vec::with_capacity(character_count.saturating_add(1));
    boundaries.push(0);
    let mut units = 0;
    for character in text.chars() {
        units += character.len_utf16();
        if units < total_units
            && caret_stops.is_none_or(|stops| stops.get(units).copied().unwrap_or(false))
            && cluster_boundaries
                .as_ref()
                .is_none_or(|stops| stops.get(units).copied().unwrap_or(false))
        {
            boundaries.push(units);
        }
    }
    if total_units > 0 {
        boundaries.push(total_units);
    }
    Some(
        boundaries
            .windows(2)
            .filter_map(|pair| {
                let start = xps_utf16_boundary_byte(text, pair[0], false);
                let end = xps_utf16_boundary_byte(text, pair[1], true);
                (start < end).then_some(start..end)
            })
            .collect(),
    )
}

fn xps_cluster_boundaries(text: &str, indices: &[XpsGlyphIndex]) -> Option<Vec<bool>> {
    let total_units = text.encode_utf16().count();
    let mut boundaries = vec![false; total_units.checked_add(1)?];
    boundaries[0] = true;
    let mut glyph = 0usize;
    let mut units = 0usize;
    while glyph < indices.len() {
        let first = &indices[glyph];
        if first.cluster_code_units == 0 {
            return None;
        }
        let glyph_count = first.cluster_glyph_count.unwrap_or(1);
        let next_glyph = glyph.checked_add(glyph_count)?;
        if indices
            .get(glyph..next_glyph)?
            .iter()
            .any(|entry| entry.glyph.is_none())
        {
            return None;
        }
        units = units.checked_add(first.cluster_code_units)?;
        if units > total_units {
            return None;
        }
        if xps_utf16_boundary_byte(text, units, false) != xps_utf16_boundary_byte(text, units, true)
        {
            return None;
        }
        boundaries[units] = true;
        glyph = next_glyph;
    }
    (units == total_units).then_some(boundaries)
}

fn xps_utf16_boundary_byte(text: &str, units: usize, round_up: bool) -> usize {
    let mut cursor = 0usize;
    for (byte, character) in text.char_indices() {
        if cursor == units {
            return byte;
        }
        let next = cursor + character.len_utf16();
        if units < next {
            return if round_up {
                byte + character.len_utf8()
            } else {
                byte
            };
        }
        cursor = next;
    }
    text.len()
}

impl FixedSequence {
    pub(crate) fn open(bytes: Vec<u8>, fallback: &str) -> Result<Self> {
        Self::open_with_font_context(bytes, fallback, None)
    }

    pub(crate) fn open_with_fonts(
        bytes: Vec<u8>,
        fallback: &str,
        fonts: parley::FontContext,
    ) -> Result<Self> {
        Self::open_with_font_context(bytes, fallback, Some(fonts))
    }

    fn open_with_font_context(
        bytes: Vec<u8>,
        fallback: &str,
        fonts: Option<parley::FontContext>,
    ) -> Result<Self> {
        let len = bytes.len() as u64;
        let ParsedPackage {
            parts,
            part_sizes,
            pages,
            title,
            author,
            obfuscated_fonts,
            outline,
            ..
        } = parse_package(std::io::Cursor::new(bytes.as_slice()), len, fallback)?;
        Ok(Self {
            bytes,
            parts,
            part_sizes,
            pages,
            title,
            author,
            fonts,
            obfuscated_fonts,
            outline,
        })
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    pub(crate) fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub(crate) fn outline(&self) -> Vec<crate::fixed::PdfOutlineItem> {
        if !self.outline.is_empty() {
            return self.outline.clone();
        }
        self.pages
            .iter()
            .enumerate()
            .map(|(page, item)| crate::fixed::PdfOutlineItem {
                title: item.label.clone(),
                page: Some(page),
                depth: 0,
                destination_point: None,
                destination_partial: None,
            })
            .collect()
    }

    pub(crate) fn page_size(&self, page: usize) -> Result<(f32, f32)> {
        let page = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        Ok((page.width as f32, page.height as f32))
    }

    pub(crate) fn page_label(&self, page: usize) -> Option<&str> {
        self.pages.get(page).map(|page| page.label.as_str())
    }

    pub(crate) fn find_page_label(&self, label: &str) -> Option<usize> {
        self.pages.iter().position(|page| page.label == label)
    }

    pub(crate) fn page_xml(&self, page: usize) -> Result<Vec<u8>> {
        let page = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let mut zip = ZipArchive::new(std::io::Cursor::new(self.bytes.as_slice()))?;
        read_xml(&mut zip, &self.parts, &page.path)
    }

    /// Extract one page's reading text and safe link destinations in visual
    /// order when all glyphs have bounded page coordinates. Incomplete pages
    /// retain their declared source order for later selection/search handling.
    pub(crate) fn text_runs(&self, page: usize) -> Result<Vec<FixedTextRun>> {
        let page_model = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let bytes = self.page_xml(page)?;
        let xml = parse_xml(&bytes)?;
        let mut nodes = xml
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs") && is_xps_reading_glyph(*node))
            .filter(|node| {
                node.attribute("UnicodeString")
                    .is_some_and(|text| !xps_unicode_string(text).is_empty())
            })
            .collect::<Vec<_>>();
        if nodes.len() > MAX_GLYPHS {
            return Err("An XPS page has too many text runs".into());
        }
        let ordered = nodes
            .iter()
            .map(|node| glyph_position(*node).map(|position| (*node, position)))
            .collect::<Option<Vec<_>>>();
        if let Some(mut runs) = ordered {
            runs.sort_by(|left, right| {
                let (_, (left_x, left_y)) = *left;
                let (_, (right_x, right_y)) = *right;
                left_y
                    .total_cmp(&right_y)
                    .then_with(|| left_x.total_cmp(&right_x))
            });
            nodes = runs.into_iter().map(|(node, _)| node).collect();
        }
        let pages = &self.pages;
        let page_numbers = pages
            .iter()
            .enumerate()
            .map(|(index, page)| (page.path.clone(), index))
            .collect::<HashMap<_, _>>();
        let mut result = Vec::new();
        for node in nodes {
            let text = xps_unicode_string(node.attribute("UnicodeString").unwrap_or_default());
            let (relative_em, bold, italic) = glyph_style_values(node);
            let indices = node
                .attribute("Indices")
                .map(|value| parse_xps_indices(value, text))
                .transpose()?;
            let caret_stops = node
                .attribute("CaretStops")
                .map(|value| parse_xps_caret_stops(value, text))
                .transpose()?;
            let bidi_level = glyph_bidi_level(node)?;
            let sideways = glyph_sideways(node)?;
            if sideways && !bidi_level.is_multiple_of(2) {
                return Err("An XPS sideways glyph run cannot be right-to-left".into());
            }
            let origin = glyph_position(node)
                .filter(|(x, y)| {
                    x.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
                        && y.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
                })
                .map(|(x, y)| (x as f32, y as f32));
            let glyph_character_spans = self.glyph_character_spans(
                page_model,
                node,
                text,
                page_model.width,
                page_model.height,
                indices.as_deref(),
                caret_stops.as_deref(),
                sideways,
            );
            let link = link_target(node, &page_model.path, pages, &page_numbers);
            result.push(FixedTextRun {
                text: text.to_owned(),
                origin,
                shape_transform: glyph_reading_shape_transform(node, sideways)
                    .unwrap_or([1.0, 0.0, 0.0, 1.0]),
                sideways,
                bidi_level,
                indices,
                caret_stops,
                glyph_character_spans,
                relative_em: relative_em.map(|size| size as f32),
                bold,
                italic,
                link,
            });
        }
        Ok(result)
    }

    fn glyph_character_spans(
        &self,
        page_model: &Page,
        node: Node<'_, '_>,
        text: &str,
        page_width: f64,
        page_height: f64,
        indices: Option<&[XpsGlyphIndex]>,
        caret_stops: Option<&[bool]>,
        sideways: bool,
    ) -> Option<Vec<PdfTextSpan>> {
        let indices = indices?;
        if indices.is_empty() || text.chars().count() > MAX_GLYPHS {
            return None;
        }
        let ranges = xps_legal_caret_ranges(text, caret_stops, Some(indices))?;
        let (_, bold, italic) = glyph_style_values(node);
        let em_size = finite_attribute(node, "FontRenderingEmSize")?;
        if !(MIN_GLYPH_SIZE_UNITS..=MAX_GLYPH_SIZE_UNITS).contains(&em_size) {
            return None;
        }
        let uri = node.attribute("FontUri")?;
        let (target, face_index) = uri
            .split_once('#')
            .map_or((uri, Some(0_u32)), |(path, face)| {
                (path, face.parse::<u32>().ok())
            });
        let face_index = face_index?;
        let font_path = resolve_target(&page_model.path, target).ok()?;
        if !page_model
            .resources
            .iter()
            .any(|resource| resource == &font_path)
        {
            return None;
        }
        let mut font_bytes = self.resource_bytes_by_path(&font_path).ok()?;
        if self.obfuscated_fonts.contains(&font_path) {
            deobfuscate_font(&font_path, &mut font_bytes).ok()?;
        }
        let face = FontRef::from_index(&font_bytes, face_index).ok()?;
        let vorg = if sideways {
            match xps_table_bytes(&face, b"VORG") {
                Some(table) => Some(XpsVorg::parse(table)?),
                None => None,
            }
        } else {
            None
        };
        let metrics = face.glyph_metrics(Size::new(em_size as f32), LocationRef::default());
        let origin = glyph_position(node)?;
        let shape = glyph_reading_shape_transform(node, sideways)?;
        let advance_transform = glyph_transform(node)?;
        let bidi_level = glyph_bidi_level(node).ok()?;
        let direction = xps_bidi_advance_direction(bidi_level);
        let mut cursor_x = 0.0_f64;
        let mut cursor_y = 0.0_f64;
        let mut unit_cursor = 0usize;
        let mut glyph_cursor = 0usize;
        let mut clusters = Vec::new();

        while glyph_cursor < indices.len() {
            let first = &indices[glyph_cursor];
            if first.cluster_code_units == 0 {
                return None;
            }
            let glyph_count = first.cluster_glyph_count.unwrap_or(1);
            let glyph_end = glyph_cursor.checked_add(glyph_count)?;
            let glyph_group = indices.get(glyph_cursor..glyph_end)?;
            let cluster_start = xps_utf16_boundary_byte(text, unit_cursor, false);
            unit_cursor = unit_cursor.checked_add(first.cluster_code_units)?;
            let cluster_end = xps_utf16_boundary_byte(text, unit_cursor, true);
            let cluster_bytes = cluster_start..cluster_end;
            let mut bounds: Option<[f64; 4]> = None;

            for entry in glyph_group {
                let glyph_id = GlyphId::new(u32::from(entry.glyph?));
                let horizontal_advance = f64::from(metrics.advance_width(glyph_id)?);
                let (center, top, default_advance) = if sideways {
                    xps_sideways_font_metrics(
                        &face,
                        glyph_id,
                        em_size,
                        horizontal_advance,
                        &metrics,
                        vorg.as_ref(),
                    )?
                } else {
                    (0.0, 0.0, horizontal_advance)
                };
                let (advance, u_offset, v_offset) = xps_directional_glyph_metrics(
                    entry,
                    default_advance,
                    em_size,
                    bold,
                    bidi_level,
                );
                let offset_x = advance_transform[0] * u_offset - advance_transform[2] * v_offset;
                let offset_y = advance_transform[1] * u_offset - advance_transform[3] * v_offset;
                let glyph_x = origin.0 + cursor_x - (shape[0] * center - shape[2] * top) + offset_x;
                let glyph_y = origin.1 + cursor_y - (shape[1] * center - shape[3] * top) + offset_y;
                let glyph_bounds = metrics.bounds(glyph_id);
                let (x_min, y_min, x_max, y_max) = glyph_bounds.map_or_else(
                    || {
                        (
                            -em_size * 0.25,
                            -em_size * 0.35,
                            em_size * 0.25,
                            em_size * 0.35,
                        )
                    },
                    |bounds| {
                        (
                            f64::from(bounds.x_min),
                            f64::from(bounds.y_min),
                            f64::from(bounds.x_max),
                            f64::from(bounds.y_max),
                        )
                    },
                );
                let bold_pad = if bold { em_size * 0.02 } else { 0.0 };
                let corners = [
                    (x_min - bold_pad, -y_min - bold_pad),
                    (x_max + bold_pad, -y_min - bold_pad),
                    (x_min - bold_pad, -y_max + bold_pad),
                    (x_max + bold_pad, -y_max + bold_pad),
                ]
                .map(|(x, y)| {
                    (
                        glyph_x + shape[0] * x + shape[2] * y,
                        glyph_y + shape[1] * x + shape[3] * y,
                    )
                });
                let glyph_rect = xps_page_rect(&corners, page_width, page_height)?;
                bounds = Some(match bounds {
                    Some([x0, y0, x1, y1]) => [
                        x0.min(f64::from(glyph_rect.x0)),
                        y0.min(f64::from(glyph_rect.y0)),
                        x1.max(f64::from(glyph_rect.x1)),
                        y1.max(f64::from(glyph_rect.y1)),
                    ],
                    None => [
                        f64::from(glyph_rect.x0),
                        f64::from(glyph_rect.y0),
                        f64::from(glyph_rect.x1),
                        f64::from(glyph_rect.y1),
                    ],
                });
                cursor_x += advance_transform[0] * advance * direction;
                cursor_y += advance_transform[1] * advance * direction;
            }

            clusters.push(PdfTextSpan {
                bytes: cluster_bytes,
                bounds: PdfTextRect {
                    x0: bounds?[0] as f32,
                    y0: bounds?[1] as f32,
                    x1: bounds?[2] as f32,
                    y1: bounds?[3] as f32,
                },
            });
            glyph_cursor = glyph_end;
        }
        if unit_cursor != text.encode_utf16().count() {
            return None;
        }

        let mut spans = Vec::with_capacity(ranges.len());
        for range in ranges {
            let selected = clusters
                .iter()
                .filter(|cluster| {
                    cluster.bytes.start < range.end && range.start < cluster.bytes.end
                })
                .map(|cluster| cluster.bounds)
                .reduce(|left, right| PdfTextRect {
                    x0: left.x0.min(right.x0),
                    y0: left.y0.min(right.y0),
                    x1: left.x1.max(right.x1),
                    y1: left.y1.max(right.y1),
                })?;
            spans.push(PdfTextSpan {
                bytes: range,
                bounds: selected,
            });
        }
        Some(spans)
    }

    pub(crate) fn page_text(&self, page: usize) -> Result<PdfPageText> {
        let (page_width, page_height) = self.page_size(page)?;
        let runs = self.text_runs(page)?;
        let mut result = PdfPageText::default();
        let mut character_spans_supported = true;
        let mut previous_baseline: Option<f64> = None;
        let mut fallback_y = 0.0_f64;
        for run in runs {
            let size = f64::from(run.relative_em.unwrap_or(1.0)) * XPS_UNITS_PER_READER_EM;
            let character_advances =
                xps_character_advances(&run.text, run.indices.as_deref(), size);
            let (x, y) = run
                .origin
                .map(|(x, y)| (f64::from(x), f64::from(y)))
                .unwrap_or((0.0, fallback_y));
            if previous_baseline
                .is_some_and(|previous| (previous - y).abs() > SAME_BASELINE_TOLERANCE_UNITS)
            {
                result.text.push('\n');
            }
            previous_baseline = Some(y);
            let start = result.text.len();
            result.text.push_str(&run.text);
            if result.text.len() > MAX_OUTPUT_BYTES {
                return Err("The XPS page text exceeds the 8 MiB limit".into());
            }
            let advance = character_advances
                .as_ref()
                .map(|advances| advances.iter().sum::<f64>())
                .unwrap_or_else(|| {
                    run.text
                        .chars()
                        .map(|character| glyph_advance(character, size))
                        .sum::<f64>()
                });
            let shape = run.shape_transform;
            let rtl = !run.bidi_level.is_multiple_of(2);
            let bounds = glyph_bounds(x, y, size, advance, page_width, page_height, shape, rtl);
            let end = result.text.len();
            if start < end {
                result.lines.push(PdfTextSpan {
                    bytes: start..end,
                    bounds,
                });
                if character_spans_supported {
                    if let Some(spans) = run.glyph_character_spans.as_ref() {
                        result
                            .character_spans
                            .extend(spans.iter().map(|span| PdfTextSpan {
                                bytes: (start + span.bytes.start)..(start + span.bytes.end),
                                bounds: span.bounds,
                            }));
                        if result.character_spans.len() > MAX_GLYPHS {
                            character_spans_supported = false;
                        }
                    } else if !run.sideways
                        && let Some(advances) = character_advances.as_ref()
                    {
                        if let Some(ranges) = xps_legal_caret_ranges(
                            &run.text,
                            run.caret_stops.as_deref(),
                            run.indices.as_deref(),
                        ) {
                            let direction = if rtl { -1.0 } else { 1.0 };
                            for range in ranges {
                                let first_character = run.text[..range.start].chars().count();
                                let character_end = run.text[..range.end].chars().count();
                                let before = advances[..first_character].iter().sum::<f64>();
                                let width =
                                    advances[first_character..character_end].iter().sum::<f64>();
                                result.character_spans.push(PdfTextSpan {
                                    bytes: (start + range.start)..(start + range.end),
                                    bounds: glyph_bounds(
                                        x + shape[0] * before * direction,
                                        y + shape[1] * before * direction,
                                        size,
                                        width,
                                        page_width,
                                        page_height,
                                        shape,
                                        rtl,
                                    ),
                                });
                                if result.character_spans.len() > MAX_GLYPHS {
                                    character_spans_supported = false;
                                    break;
                                }
                            }
                        } else {
                            character_spans_supported = false;
                        }
                    } else {
                        character_spans_supported = false;
                    }
                }
                for word in crate::selection::word_ranges(&run.text) {
                    let word = xps_caret_adjusted_word(&run.text, word, run.caret_stops.as_deref());
                    let chars_before = run.text[..word.start].chars().count();
                    let chars_in_word = run.text[word.clone()].chars().count();
                    let before = character_advances
                        .as_ref()
                        .map(|advances| advances[..chars_before].iter().sum::<f64>())
                        .unwrap_or_else(|| {
                            run.text[..word.start]
                                .chars()
                                .map(|character| glyph_advance(character, size))
                                .sum::<f64>()
                        });
                    let width = character_advances
                        .as_ref()
                        .map(|advances| {
                            advances[chars_before..chars_before + chars_in_word]
                                .iter()
                                .sum::<f64>()
                        })
                        .unwrap_or_else(|| {
                            run.text[word.clone()]
                                .chars()
                                .map(|character| glyph_advance(character, size))
                                .sum::<f64>()
                        });
                    let direction = if rtl { -1.0 } else { 1.0 };
                    let word_bounds = glyph_bounds(
                        x + shape[0] * before * direction,
                        y + shape[1] * before * direction,
                        size,
                        width,
                        page_width,
                        page_height,
                        shape,
                        rtl,
                    );
                    result.words.push(PdfTextSpan {
                        bytes: (start + word.start)..(start + word.end),
                        bounds: word_bounds,
                    });
                }
            }
            fallback_y = y + size * 1.25;
        }
        if !character_spans_supported {
            result.character_spans.clear();
        }
        Ok(result)
    }

    pub(crate) fn page_links(&self, page: usize) -> Result<Vec<PdfLink>> {
        let page_model = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let (page_width, page_height) = self.page_size(page)?;
        let bytes = self.page_xml(page)?;
        let xml = parse_xml(&bytes)?;
        let page_numbers = self
            .pages
            .iter()
            .enumerate()
            .map(|(index, page)| (page.path.clone(), index))
            .collect::<HashMap<_, _>>();
        let mut links = Vec::new();
        for glyph in xml
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs") && is_xps_reading_glyph(*node))
        {
            let Some(target) = link_target(glyph, &page_model.path, &self.pages, &page_numbers)
            else {
                continue;
            };
            let Some((x, y)) = glyph_position(glyph) else {
                continue;
            };
            let size = glyph
                .attribute("FontRenderingEmSize")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|size| {
                    size.is_finite() && (MIN_GLYPH_SIZE_UNITS..=MAX_GLYPH_SIZE_UNITS).contains(size)
                })
                .unwrap_or(XPS_UNITS_PER_READER_EM);
            let text = xps_unicode_string(glyph.attribute("UnicodeString").unwrap_or_default());
            let indices = glyph
                .attribute("Indices")
                .map(|value| parse_xps_indices(value, text))
                .transpose()?;
            let caret_stops = glyph
                .attribute("CaretStops")
                .map(|value| parse_xps_caret_stops(value, text))
                .transpose()?;
            let width = xps_character_advances(text, indices.as_deref(), size)
                .map(|advances| advances.iter().sum::<f64>())
                .unwrap_or_else(|| {
                    text.chars()
                        .map(|character| glyph_advance(character, size))
                        .sum::<f64>()
                });
            let bidi_level = glyph_bidi_level(glyph)?;
            let sideways = glyph_sideways(glyph)?;
            if sideways && !bidi_level.is_multiple_of(2) {
                return Err("An XPS sideways glyph run cannot be right-to-left".into());
            }
            let shape =
                glyph_reading_shape_transform(glyph, sideways).unwrap_or([1.0, 0.0, 0.0, 1.0]);
            let precise_bounds = self
                .glyph_character_spans(
                    page_model,
                    glyph,
                    text,
                    f64::from(page_width),
                    f64::from(page_height),
                    indices.as_deref(),
                    caret_stops.as_deref(),
                    sideways,
                )
                .and_then(|spans| spans.iter().map(|span| span.bounds).reduce(union_text_rect));
            let bounds = precise_bounds.unwrap_or_else(|| {
                glyph_bounds(
                    x,
                    y,
                    size,
                    width,
                    page_width,
                    page_height,
                    shape,
                    !bidi_level.is_multiple_of(2),
                )
            });
            let (target, uri, destination) = if target.starts_with("https://")
                || target.starts_with("http://")
                || target.starts_with("mailto:")
            {
                (PdfLinkTarget::External, Some(target), None)
            } else {
                let anchor = target.strip_prefix('#').unwrap_or_default();
                let Some((page, destination)) = page_anchor_destination(anchor, &self.pages) else {
                    continue;
                };
                (
                    PdfLinkTarget::Page(page),
                    None,
                    destination.map(|(x, y)| hayro::kurbo::Point::new(x, y)),
                )
            };
            links.push(PdfLink {
                bounds,
                target,
                uri,
                destination_point: destination,
                destination_partial: None,
            });
        }
        Ok(links)
    }

    /// Convert a visible XPS page window into the static SVG subset used by
    /// Reader's bounded rasterizer. Package images are represented by opaque
    /// local keys and resolved separately from the package index.
    pub(crate) fn vector_svg(
        &self,
        page: usize,
        request: crate::fixed::RenderRequest,
    ) -> Result<String> {
        self.vector_svg_with_resources(page, request)
            .map(|(svg, _)| svg)
    }

    fn visual_brush_fonts(
        &self,
        page: usize,
        page_root: Node<'_, '_>,
        remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    ) -> Result<HashMap<String, XpsVisualFont>> {
        let source = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let mut fonts = HashMap::new();
        let mut loaded_bytes = 0usize;
        let mut resource_keys = xps_visual_resource_references(page_root);
        for bytes in remote_dictionaries.values() {
            let dictionary = parse_xml(bytes)?;
            resource_keys.extend(xps_visual_resource_references(dictionary.root_element()));
        }
        collect_xps_visual_fonts(
            self,
            source,
            &source.path,
            page_root,
            &resource_keys,
            &mut fonts,
            &mut loaded_bytes,
        )?;
        for (part_path, bytes) in remote_dictionaries {
            let dictionary = parse_xml(bytes)?;
            collect_xps_visual_fonts(
                self,
                source,
                part_path,
                dictionary.root_element(),
                &resource_keys,
                &mut fonts,
                &mut loaded_bytes,
            )?;
        }
        Ok(fonts)
    }

    fn vector_svg_with_resources(
        &self,
        page: usize,
        request: crate::fixed::RenderRequest,
    ) -> Result<(String, HashMap<String, String>)> {
        if request.width == 0
            || request.height == 0
            || request.width > crate::svg_image::MAX_SVG_SIDE
            || request.height > crate::svg_image::MAX_SVG_SIDE
            || request.width as usize * request.height as usize > crate::svg_image::MAX_SVG_PIXELS
            || !request.scale.is_finite()
            || request.scale <= 0.0
            || !request.x.is_finite()
            || !request.y.is_finite()
        {
            return Err("The XPS page view exceeds Reader's vector limits".into());
        }
        let source = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let turns = request.turns % 4;
        let view_x = -f64::from(request.x) / f64::from(request.scale);
        let view_y = -f64::from(request.y) / f64::from(request.scale);
        let view_width = f64::from(request.width) / f64::from(request.scale);
        let view_height = f64::from(request.height) / f64::from(request.scale);
        if [view_x, view_y, view_width, view_height]
            .iter()
            .any(|value| !value.is_finite() || value.abs() > MAX_TRANSFORMED_ORIGIN_UNITS)
            || view_width <= 0.0
            || view_height <= 0.0
        {
            return Err("The XPS page view has unsupported coordinates".into());
        }
        let bytes = self.page_xml(page)?;
        let xml = parse_xml(&bytes)?;
        let mut svg = String::with_capacity(4096);
        write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{view_x} {view_y} {view_width} {view_height}\">",
            request.width, request.height
        )?;
        write!(
            svg,
            "<rect x=\"{view_x}\" y=\"{view_y}\" width=\"{view_width}\" height=\"{view_height}\" fill=\"white\"/>"
        )?;
        if turns != 0 {
            let matrix = match turns {
                1 => [0.0, 1.0, -1.0, 0.0, source.height, 0.0],
                2 => [-1.0, 0.0, 0.0, -1.0, source.width, source.height],
                _ => [0.0, -1.0, 1.0, 0.0, 0.0, source.width],
            };
            svg.push_str("<g");
            write_svg_transform(&mut svg, matrix)?;
            svg.push('>');
        }
        let fixed_page_transform = matrix_transform(
            xml.root_element(),
            Some("RenderTransform"),
            Some("FixedPage.RenderTransform"),
            "An XPS FixedPage",
        )?;
        if let Some(matrix) = fixed_page_transform {
            svg.push_str("<g");
            write_svg_transform(&mut svg, matrix)?;
            svg.push('>');
        }
        let mut node_count = 0;
        let mut brush_count = 0;
        let mut image_resources = HashMap::new();
        let mut remote_dictionaries = HashMap::new();
        for dictionary_path in &source.dictionary_paths {
            let bytes = self.resource_bytes_by_path(dictionary_path)?;
            remote_dictionaries
                .entry(dictionary_path.clone())
                .or_insert_with(|| Arc::<[u8]>::from(bytes));
        }
        let visual_fonts =
            self.visual_brush_fonts(page, xml.root_element(), &remote_dictionaries)?;
        let mut brush_resource_scopes = vec![element_brush_resources(
            xml.root_element(),
            "FixedPage.Resources",
            &source.path,
            &remote_dictionaries,
        )?];
        let pattern_region = visible_page_region(
            turns,
            source.width,
            source.height,
            view_x,
            view_y,
            view_width,
            view_height,
        );
        let fixed_page_mask = write_opacity_mask_definition(
            xml.root_element(),
            "FixedPage.OpacityMask",
            &source.path,
            &source.resources,
            &remote_dictionaries,
            &brush_resource_scopes,
            pattern_region,
            &mut svg,
            &mut brush_count,
            &mut image_resources,
            &visual_fonts,
            0,
        )?;
        let fixed_page_opacity = xml.root_element().attribute("Opacity");
        let has_fixed_page_effect = fixed_page_mask.is_some() || fixed_page_opacity.is_some();
        if has_fixed_page_effect {
            svg.push_str("<g");
            if let Some(mask) = fixed_page_mask {
                write!(svg, " mask=\"{mask}\"")?;
            }
            if let Some(opacity) = fixed_page_opacity {
                write_svg_opacity(&mut svg, opacity)?;
            }
            svg.push('>');
        }
        write_vector_children(
            xml.root_element(),
            &mut svg,
            &mut node_count,
            &source.path,
            &source.resources,
            &remote_dictionaries,
            pattern_region,
            &mut brush_resource_scopes,
            &mut brush_count,
            &mut image_resources,
            &visual_fonts,
            false,
            0,
        )?;
        if has_fixed_page_effect {
            svg.push_str("</g>");
        }
        if fixed_page_transform.is_some() {
            svg.push_str("</g>");
        }
        if turns != 0 {
            svg.push_str("</g>");
        }
        svg.push_str("</svg>");
        if svg.len() > MAX_VECTOR_SVG_BYTES {
            return Err("The XPS vector page exceeds the SVG output limit".into());
        }
        Ok((svg, image_resources))
    }

    pub(crate) fn render_vectors(
        &self,
        page: usize,
        request: crate::fixed::RenderRequest,
    ) -> Result<Vec<u8>> {
        let (svg, image_paths) = self.vector_svg_with_resources(page, request)?;
        let image_resources = self.load_image_resources(image_paths)?;
        let image = if image_resources.is_empty() {
            crate::svg_image::rasterize(
                svg.as_bytes(),
                request.width,
                request.height,
                crate::svg_image::MAX_SVG_PIXELS,
            )?
        } else {
            crate::svg_image::rasterize_with_resources(
                svg.as_bytes(),
                request.width,
                request.height,
                crate::svg_image::MAX_SVG_PIXELS,
                &image_resources,
            )?
        };
        let mut pixels = image.into_raw();
        if let Some(fonts) = &self.fonts {
            let text = self.render_glyphs(page, request, fonts.clone())?;
            for (pixel, glyph) in pixels.iter_mut().zip(text) {
                *pixel = (*pixel).min(glyph);
            }
        }
        Ok(pixels)
    }

    fn load_image_resources(
        &self,
        image_paths: HashMap<String, String>,
    ) -> Result<HashMap<String, Vec<u8>>> {
        if image_paths.len() > MAX_PAGE_IMAGE_RESOURCES {
            return Err("An XPS page has too many image brush resources".into());
        }
        let mut image_resources = HashMap::with_capacity(image_paths.len());
        let mut image_bytes = 0usize;
        for (key, path) in image_paths {
            let bytes = self.resource_bytes_by_path(&path)?;
            image_bytes = image_bytes
                .checked_add(bytes.len())
                .ok_or("The XPS image resource size overflows")?;
            if image_bytes > MAX_PAGE_IMAGE_BYTES {
                return Err("An XPS page exceeds the 8 MiB image resource limit".into());
            }
            image_resources.insert(key, bytes);
        }
        Ok(image_resources)
    }

    fn render_text_effect_field(
        &self,
        page: usize,
        request: crate::fixed::RenderRequest,
        effect_node: Node<'_, '_>,
        effect: XpsTextEffect,
        remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    ) -> Result<Vec<u8>> {
        let source = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let turns = request.turns % 4;
        let view_x = -f64::from(request.x) / f64::from(request.scale);
        let view_y = -f64::from(request.y) / f64::from(request.scale);
        let view_width = f64::from(request.width) / f64::from(request.scale);
        let view_height = f64::from(request.height) / f64::from(request.scale);
        let visible_region = visible_page_region(
            turns,
            source.width,
            source.height,
            view_x,
            view_y,
            view_width,
            view_height,
        );
        let mut svg = String::with_capacity(2048);
        write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{view_x} {view_y} {view_width} {view_height}\">",
            request.width, request.height
        )?;
        let mut group_depth = 0usize;
        if turns != 0 {
            let matrix = match turns {
                1 => [0.0, 1.0, -1.0, 0.0, source.height, 0.0],
                2 => [-1.0, 0.0, 0.0, -1.0, source.width, source.height],
                _ => [0.0, -1.0, 1.0, 0.0, 0.0, source.width],
            };
            svg.push_str("<g");
            write_svg_transform(&mut svg, matrix)?;
            svg.push('>');
            group_depth += 1;
        }
        let mut ancestors = effect_node
            .ancestors()
            .filter(|node| {
                is_fixed_node(*node, "FixedPage")
                    || is_fixed_node(*node, "Canvas")
                    || is_fixed_node(*node, "Path")
            })
            .collect::<Vec<_>>();
        ancestors.reverse();
        for ancestor in ancestors {
            let (attribute, property, label) = if is_fixed_node(ancestor, "FixedPage") {
                (
                    Some("RenderTransform"),
                    Some("FixedPage.RenderTransform"),
                    "An XPS FixedPage",
                )
            } else if is_fixed_node(ancestor, "Canvas") {
                (
                    Some("RenderTransform"),
                    Some("Canvas.RenderTransform"),
                    "An XPS Canvas",
                )
            } else {
                (
                    Some("RenderTransform"),
                    Some("Path.RenderTransform"),
                    "An XPS Path",
                )
            };
            let scopes =
                xps_brush_resource_scopes_for_node(ancestor, &source.path, remote_dictionaries)?;
            if let Some(matrix) =
                matrix_transform_with_resources(ancestor, attribute, property, label, &scopes)?
            {
                svg.push_str("<g");
                write_svg_transform(&mut svg, matrix)?;
                svg.push('>');
                group_depth += 1;
            }
        }
        let scopes =
            xps_brush_resource_scopes_for_node(effect_node, &source.path, remote_dictionaries)?;
        let mut image_paths = HashMap::new();
        let mut brush_count = 0usize;
        match effect {
            XpsTextEffect::Clip => {
                let property_name = xps_clip_property_name(effect_node)
                    .ok_or("An XPS clip is attached to an unsupported element")?;
                let clip = write_clip_definition(
                    effect_node,
                    property_name,
                    &scopes,
                    &source.path,
                    remote_dictionaries,
                    &mut svg,
                    &mut brush_count,
                )?
                .ok_or("An XPS text clip has no supported geometry")?;
                write!(
                    svg,
                    "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"black\" clip-path=\"{clip}\"/>",
                    source.width, source.height
                )?;
            }
            XpsTextEffect::OpacityMask => {
                let property_name = xps_opacity_mask_property_name(effect_node)
                    .ok_or("An XPS opacity mask is attached to an unsupported element")?;
                let page_root = effect_node
                    .ancestors()
                    .find(|ancestor| is_fixed_node(*ancestor, "FixedPage"))
                    .ok_or("An XPS text effect has no FixedPage root")?;
                let visual_fonts = self.visual_brush_fonts(page, page_root, remote_dictionaries)?;
                let mask = write_opacity_mask_definition(
                    effect_node,
                    property_name,
                    &source.path,
                    &source.resources,
                    remote_dictionaries,
                    &scopes,
                    visible_region,
                    &mut svg,
                    &mut brush_count,
                    &mut image_paths,
                    &visual_fonts,
                    0,
                )?
                .ok_or("An XPS text opacity mask has no supported brush")?;
                write!(
                    svg,
                    "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"black\" mask=\"{mask}\"/>",
                    source.width, source.height
                )?;
            }
        }
        for _ in 0..group_depth {
            svg.push_str("</g>");
        }
        svg.push_str("</svg>");
        if svg.len() > MAX_VECTOR_SVG_BYTES {
            return Err("The XPS text effect field exceeds the SVG output limit".into());
        }
        let image_resources = self.load_image_resources(image_paths)?;
        let image = if image_resources.is_empty() {
            crate::svg_image::rasterize(
                svg.as_bytes(),
                request.width,
                request.height,
                crate::svg_image::MAX_SVG_PIXELS,
            )?
        } else {
            crate::svg_image::rasterize_with_resources(
                svg.as_bytes(),
                request.width,
                request.height,
                crate::svg_image::MAX_SVG_PIXELS,
                &image_resources,
            )?
        };
        Ok(image.into_raw())
    }

    fn render_text_page(
        &self,
        page: usize,
        html: &str,
        fonts: parley::FontContext,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let chapter_path = format!("xps/page-{page}.xhtml");
        let document = crate::loose::Document {
            metadata: crate::publication_metadata::Metadata::default(),
            title: self.title.clone(),
            author: self.author.clone(),
            cover: None,
            chapter_path: chapter_path.clone(),
            xhtml: html.to_owned(),
            toc: Vec::new(),
            resources: BTreeMap::new(),
            fb2_note_sections: BTreeMap::new(),
            text_layout_detected: false,
            text_paragraph_start_breaks: BTreeSet::new(),
            auto_text_xhtml: None,
            generated_list_markers: Vec::new(),
            generated_paragraph_styles: Vec::new(),
        };
        let book = crate::epub::Book::from_loose(document, crate::loose::Format::Html);
        crate::blitz::fixed_page(
            book,
            &chapter_path,
            html,
            fonts,
            (width, height),
            BTreeMap::new(),
        )
    }

    fn render_glyphs(
        &self,
        page: usize,
        request: crate::fixed::RenderRequest,
        mut fonts: parley::FontContext,
    ) -> Result<Vec<u8>> {
        let source = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let bytes = self.page_xml(page)?;
        let xml = parse_xml(&bytes)?;
        let font_families = self.register_page_fonts(page, xml.root_element(), &mut fonts)?;
        let mut remote_dictionaries = HashMap::new();
        for dictionary_path in &source.dictionary_paths {
            let bytes = self.resource_bytes_by_path(dictionary_path)?;
            remote_dictionaries
                .entry(dictionary_path.clone())
                .or_insert_with(|| Arc::<[u8]>::from(bytes));
        }
        let mut text = String::with_capacity(4096);
        let mut direct_glyphs = Vec::new();
        let matrix = page_matrix(request, source.width, source.height);
        write!(
            text,
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><meta charset=\"utf-8\"/><title>Page</title><style>html,body{{margin:0;padding:0;width:{}px;height:{}px;overflow:hidden;background:#fff}}#page{{position:absolute;left:0;top:0;width:{}px;height:{}px;transform-origin:0 0;transform:matrix({},{},{},{},{},{})}}.glyph{{position:absolute;display:block;white-space:pre;line-height:1;color:#000;font-family:serif}}</style></head><body><div id=\"page\">",
            request.width,
            request.height,
            source.width,
            source.height,
            matrix[0],
            matrix[1],
            matrix[2],
            matrix[3],
            matrix[4],
            matrix[5],
        )?;
        let text_header_len = text.len();
        let mut glyph_count = 0usize;
        let mut text_bytes = 0usize;
        let mut glyph_markup_bytes = 0usize;
        let mut text_effect_groups = Vec::new();
        let mut exact_text_effect_groups = Vec::new();
        let mut opacity_mask_cache = HashMap::new();
        let mut transform_cache = HashMap::new();
        let mut fallback_y = 0.0;
        for glyph in xml
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs") && is_xps_reading_glyph(*node))
            .filter(|node| {
                node.attribute("UnicodeString")
                    .is_some_and(|value| !xps_unicode_string(value).is_empty())
            })
        {
            glyph_count += 1;
            if glyph_count > MAX_GLYPHS {
                return Err("An XPS page has too many text runs".into());
            }
            let value = xps_unicode_string(glyph.attribute("UnicodeString").unwrap_or_default());
            text_bytes = text_bytes
                .checked_add(value.len())
                .ok_or("The XPS page text size overflows")?;
            if text_bytes > MAX_VECTOR_SVG_BYTES {
                return Err("The XPS glyph layout exceeds its output limit".into());
            }
            let sideways = glyph_sideways(glyph)?;
            let bidi_level = glyph_bidi_level(glyph)?;
            if sideways && !bidi_level.is_multiple_of(2) {
                return Err("An XPS sideways glyph run cannot be right-to-left".into());
            }
            let (text_opacity, context_opacity, mask_nodes, clip_nodes) =
                xps_glyph_render_opacities_with_cache(
                    glyph,
                    &source.path,
                    &source.resources,
                    &remote_dictionaries,
                    &mut opacity_mask_cache,
                )?;
            if let Some(paint) =
                self.exact_glyph_run(source, glyph, request, &font_families, context_opacity)?
            {
                if mask_nodes.is_empty() && clip_nodes.is_empty() {
                    direct_glyphs.push(paint);
                    continue;
                }
                let mask_key = mask_nodes
                    .iter()
                    .map(|node| node.range().start)
                    .collect::<Vec<_>>();
                let clip_key = clip_nodes
                    .iter()
                    .map(|node| node.range().start)
                    .collect::<Vec<_>>();
                let group_index = exact_text_effect_groups
                    .iter()
                    .position(|(masks, _, clips, _, _)| masks == &mask_key && clips == &clip_key);
                let group_index = match group_index {
                    Some(index) => index,
                    None if text_effect_groups.len() + exact_text_effect_groups.len()
                        < MAX_XPS_TEXT_EFFECT_LAYERS =>
                    {
                        exact_text_effect_groups.push((
                            mask_key,
                            mask_nodes,
                            clip_key,
                            clip_nodes,
                            vec![paint],
                        ));
                        continue;
                    }
                    None => {
                        return Err(
                            "An XPS page has too many separately clipped or masked text layers"
                                .into(),
                        );
                    }
                };
                exact_text_effect_groups[group_index].4.push(paint);
                continue;
            }
            let shape = glyph_shape_transform(glyph, sideways).unwrap_or([1.0, 0.0, 0.0, 1.0]);
            let (x, y) = glyph_position(glyph).unwrap_or((0.0, fallback_y));
            if x.abs().max(y.abs()) > MAX_FIXED_PAGE_SIDE_UNITS {
                return Err("An XPS glyph origin exceeds the coordinate limit".into());
            }
            let (relative_em, bold, italic) = glyph_style_values(glyph);
            let relative_em = relative_em.unwrap_or(1.0);
            let size = relative_em * XPS_UNITS_PER_READER_EM;
            fallback_y = y + size;
            let local_left = x - shape[2] * size * 0.8;
            let local_top = y - shape[3] * size * 0.8;
            let ancestor_transform = glyph_transform_with_resources(
                glyph,
                &source.path,
                &remote_dictionaries,
                &mut transform_cache,
            )?
            .ok_or("An XPS glyph has an unsupported ancestor transform")?;
            let (left, top) = transform_point(ancestor_transform, (local_left, local_top));
            let shape_transform = compose_transform(
                ancestor_transform,
                [shape[0], shape[1], shape[2], shape[3], 0.0, 0.0],
            );
            if left.abs().max(top.abs()) > MAX_TRANSFORMED_ORIGIN_UNITS {
                return Err("An XPS glyph origin exceeds the transformed coordinate limit".into());
            }
            let span_start = text.len();
            write!(
                text,
                "<span class=\"glyph\" style=\"left:{left}px;top:{top}px;font-size:{size}px;transform-origin:0 0;transform:matrix({},{},{},{},0,0);{}{}{}font-family:",
                shape_transform[0],
                shape_transform[1],
                shape_transform[2],
                shape_transform[3],
                if bold { "font-weight:bold;" } else { "" },
                if italic { "font-style:italic;" } else { "" },
                if !bidi_level.is_multiple_of(2) {
                    "direction:rtl;unicode-bidi:embed;"
                } else {
                    ""
                },
            )?;
            let family = glyph
                .attribute("FontUri")
                .and_then(|uri| font_families.get(uri))
                .map(|font| css_string(&font.family))
                .or_else(|| {
                    glyph
                        .attribute("ReaderFontFamily")
                        .and_then(reader_font_family)
                        .map(css_string)
                })
                .unwrap_or_else(|| "\"serif\"".to_owned());
            escape_into(&mut text, &family);
            text.push_str(";color:");
            let color = glyph
                .attribute("Fill")
                .and_then(|value| xps_color(value).ok())
                .unwrap_or_else(|| "#000000".to_owned());
            escape_into(&mut text, &color);
            if text_opacity < 1.0 {
                write!(text, ";opacity:{text_opacity}")?;
            }
            text.push_str(";\">");
            if value.len().checked_mul(6).is_none_or(|escaped_max| {
                escaped_max > MAX_VECTOR_SVG_BYTES.saturating_sub(text.len())
            }) {
                return Err("The XPS glyph layout exceeds its output limit".into());
            }
            escape_into(&mut text, value);
            text.push_str("</span>");
            let span_len = text.len().saturating_sub(span_start);
            glyph_markup_bytes = glyph_markup_bytes
                .checked_add(span_len)
                .ok_or("The XPS glyph layout exceeds its output limit")?;
            if text_header_len
                .checked_add(glyph_markup_bytes)
                .is_none_or(|size| size > MAX_VECTOR_SVG_BYTES)
            {
                return Err("The XPS glyph layout exceeds its output limit".into());
            }
            if !mask_nodes.is_empty() || !clip_nodes.is_empty() {
                let mask_key = mask_nodes
                    .iter()
                    .map(|node| node.range().start)
                    .collect::<Vec<_>>();
                let clip_key = clip_nodes
                    .iter()
                    .map(|node| node.range().start)
                    .collect::<Vec<_>>();
                let span = text.split_off(span_start);
                let group_index = text_effect_groups
                    .iter()
                    .position(|(masks, _, clips, _, _)| masks == &mask_key && clips == &clip_key);
                let group_index = match group_index {
                    Some(index) => index,
                    None if text_effect_groups.len() + exact_text_effect_groups.len()
                        < MAX_XPS_TEXT_EFFECT_LAYERS =>
                    {
                        text_effect_groups.push((
                            mask_key,
                            mask_nodes,
                            clip_key,
                            clip_nodes,
                            String::new(),
                        ));
                        text_effect_groups.len() - 1
                    }
                    None => {
                        return Err(
                            "An XPS page has too many separately clipped or masked text layers"
                                .into(),
                        );
                    }
                };
                text_effect_groups[group_index].4.push_str(&span);
            }
        }
        text.push_str("</div></body></html>");
        let mut pixels =
            self.render_text_page(page, &text, fonts.clone(), request.width, request.height)?;
        let pixel_count = (request.width as usize)
            .checked_mul(request.height as usize)
            .ok_or("The XPS text layer dimensions overflow")?;
        if pixels.len() != pixel_count {
            return Err("The XPS text layer has unexpected dimensions".into());
        }
        let mut pixel_work = pixel_count;
        for (_, mask_nodes, _, clip_nodes, body) in text_effect_groups {
            let mut layer_html = text[..text_header_len].to_owned();
            layer_html.push_str(&body);
            layer_html.push_str("</div></body></html>");
            pixel_work = pixel_work
                .checked_add(pixel_count)
                .ok_or("The XPS text-effect pixel budget overflows")?;
            if pixel_work > MAX_XPS_TEXT_EFFECT_PIXEL_WORK {
                return Err("XPS text effects exceed the page pixel-work limit".into());
            }
            let text_layer = self.render_text_page(
                page,
                &layer_html,
                fonts.clone(),
                request.width,
                request.height,
            )?;
            if text_layer.len() != pixel_count {
                return Err("The XPS text-effect layer has unexpected dimensions".into());
            }
            let mut ink = text_layer
                .iter()
                .map(|gray| 255_u8.saturating_sub(*gray))
                .collect::<Vec<_>>();
            for (nodes, effect) in [
                (&mask_nodes, XpsTextEffect::OpacityMask),
                (&clip_nodes, XpsTextEffect::Clip),
            ] {
                for effect_node in nodes {
                    pixel_work = pixel_work
                        .checked_add(pixel_count)
                        .ok_or("The XPS text-effect pixel budget overflows")?;
                    if pixel_work > MAX_XPS_TEXT_EFFECT_PIXEL_WORK {
                        return Err("XPS text effects exceed the page pixel-work limit".into());
                    }
                    let field = self.render_text_effect_field(
                        page,
                        request,
                        *effect_node,
                        effect,
                        &remote_dictionaries,
                    )?;
                    if field.len() != ink.len() {
                        return Err("An XPS text effect has unexpected dimensions".into());
                    }
                    for (ink, gray) in ink.iter_mut().zip(field) {
                        let alpha = 255_u16 - u16::from(gray);
                        *ink = ((u16::from(*ink) * alpha + 127) / 255) as u8;
                    }
                }
            }
            for (pixel, ink) in pixels.iter_mut().zip(ink) {
                *pixel = (*pixel).min(255_u8.saturating_sub(ink));
            }
        }
        for (_, mask_nodes, _, clip_nodes, paints) in exact_text_effect_groups {
            pixel_work = pixel_work
                .checked_add(pixel_count)
                .ok_or("The XPS text-effect pixel budget overflows")?;
            if pixel_work > MAX_XPS_TEXT_EFFECT_PIXEL_WORK {
                return Err("XPS text effects exceed the page pixel-work limit".into());
            }
            let mut glyph_layer = vec![u8::MAX; pixel_count];
            let mut cache = crate::gray_glyph::GlyphCache::with_hinting(
                true,
                crate::FontHinting::Off,
                std::sync::Arc::default(),
            );
            cache.begin_paint();
            for paint in paints {
                cache.draw_xps_glyphs(
                    &mut glyph_layer,
                    request.width as usize,
                    &paint.font,
                    paint.size,
                    paint.gray,
                    paint.opacity,
                    paint.skew,
                    paint.strength,
                    paint.transform,
                    paint.positions.into_iter(),
                );
            }
            cache.check_paint()?;
            let mut ink = glyph_layer
                .iter()
                .map(|gray| 255_u8.saturating_sub(*gray))
                .collect::<Vec<_>>();
            for (nodes, effect) in [
                (&mask_nodes, XpsTextEffect::OpacityMask),
                (&clip_nodes, XpsTextEffect::Clip),
            ] {
                for effect_node in nodes {
                    pixel_work = pixel_work
                        .checked_add(pixel_count)
                        .ok_or("The XPS text-effect pixel budget overflows")?;
                    if pixel_work > MAX_XPS_TEXT_EFFECT_PIXEL_WORK {
                        return Err("XPS text effects exceed the page pixel-work limit".into());
                    }
                    let field = self.render_text_effect_field(
                        page,
                        request,
                        *effect_node,
                        effect,
                        &remote_dictionaries,
                    )?;
                    if field.len() != ink.len() {
                        return Err("An XPS text effect has unexpected dimensions".into());
                    }
                    for (ink, gray) in ink.iter_mut().zip(field) {
                        let alpha = 255_u16 - u16::from(gray);
                        *ink = ((u16::from(*ink) * alpha + 127) / 255) as u8;
                    }
                }
            }
            for (pixel, ink) in pixels.iter_mut().zip(ink) {
                *pixel = (*pixel).min(255_u8.saturating_sub(ink));
            }
        }
        if !direct_glyphs.is_empty()
            && request.width != 0
            && request.width <= 4096
            && request.height <= 4096
            && pixels.len() == (request.width as usize).saturating_mul(request.height as usize)
        {
            let mut cache = crate::gray_glyph::GlyphCache::with_hinting(
                true,
                crate::FontHinting::Off,
                std::sync::Arc::default(),
            );
            cache.begin_paint();
            for paint in direct_glyphs {
                cache.draw_xps_glyphs(
                    &mut pixels,
                    request.width as usize,
                    &paint.font,
                    paint.size,
                    paint.gray,
                    paint.opacity,
                    paint.skew,
                    paint.strength,
                    paint.transform,
                    paint.positions.into_iter(),
                );
            }
            cache.check_paint()?;
        }
        Ok(pixels)
    }

    fn exact_glyph_run(
        &self,
        source: &Page,
        glyph: Node<'_, '_>,
        request: crate::fixed::RenderRequest,
        font_families: &HashMap<String, RegisteredXpsFont>,
        context_opacity: f32,
    ) -> Result<Option<FixedGlyphPaint>> {
        if request.width == 0
            || request.height == 0
            || request.width > 4096
            || request.height > 4096
            || !request.scale.is_finite()
            || request.scale <= 0.0
            || glyph.attribute("StyleSimulations").is_some_and(|style| {
                !matches!(
                    style,
                    "None" | "ItalicSimulation" | "BoldSimulation" | "BoldItalicSimulation"
                )
            })
        {
            return Ok(None);
        }
        if glyph
            .children()
            .any(|child| child.is_element() && is_fixed_node(child, "Glyphs.Fill"))
        {
            return Ok(None);
        }
        let Some((gray, color_opacity)) =
            xps_gray_ink(glyph.attribute("Fill").unwrap_or("#FF000000"))
        else {
            return Ok(None);
        };
        let Some(opacity) = xps_glyph_opacity(glyph, color_opacity, context_opacity) else {
            return Ok(None);
        };
        let Some(indices) = glyph
            .attribute("Indices")
            .map(|value| {
                parse_xps_indices(
                    value,
                    xps_unicode_string(glyph.attribute("UnicodeString").unwrap_or_default()),
                )
            })
            .transpose()?
        else {
            return Ok(None);
        };
        if indices.is_empty() || indices.iter().any(|entry| entry.glyph.is_none()) {
            return Ok(None);
        }
        if let Some(caret_stops) = glyph.attribute("CaretStops") {
            let _ = parse_xps_caret_stops(
                caret_stops,
                xps_unicode_string(glyph.attribute("UnicodeString").unwrap_or_default()),
            )?;
        }
        let sideways = glyph_sideways(glyph)?;
        if sideways && italic_simulation(glyph) {
            return Ok(None);
        }
        let bidi_level = glyph_bidi_level(glyph)?;
        let advance_direction = xps_bidi_advance_direction(bidi_level);
        let Some(origin) = glyph_position(glyph) else {
            return Ok(None);
        };
        let Some(run_transform) = glyph_transform(glyph) else {
            return Ok(None);
        };
        let Some(em_size) = finite_attribute(glyph, "FontRenderingEmSize") else {
            return Ok(None);
        };
        if !(MIN_GLYPH_SIZE_UNITS..=MAX_GLYPH_SIZE_UNITS).contains(&em_size) {
            return Ok(None);
        }
        let page_transform = page_matrix(request, source.width, source.height);
        let combined = compose_transform(page_transform, run_transform);
        let shape_transform = if sideways {
            compose_transform(combined, [0.0, -1.0, 1.0, 0.0, 0.0, 0.0])
        } else {
            combined
        };
        let transform = [
            shape_transform[0],
            shape_transform[1],
            shape_transform[2],
            shape_transform[3],
        ];
        let advance_transform = [combined[0], combined[1], combined[2], combined[3]];
        if transform
            .iter()
            .any(|value| !value.is_finite() || value.abs() > 16.0)
        {
            return Ok(None);
        }
        let italic = italic_simulation(glyph);
        let bold = matches!(
            glyph.attribute("StyleSimulations"),
            Some("BoldSimulation" | "BoldItalicSimulation")
        );
        let determinant = transform[0] * transform[3] - transform[1] * transform[2];
        if bold && (!determinant.is_finite() || determinant.abs() < 1.0e-8) {
            return Ok(None);
        }
        let Some(uri) = glyph.attribute("FontUri") else {
            return Ok(None);
        };
        let Some(registered_font) = font_families.get(uri) else {
            return Ok(None);
        };
        let font = registered_font.data.clone();
        let Ok(face) = FontRef::from_index(font.data.data(), font.index) else {
            return Ok(None);
        };
        let vorg = if sideways {
            match xps_table_bytes(&face, b"VORG") {
                Some(table) => {
                    let Some(vorg) = XpsVorg::parse(table) else {
                        return Ok(None);
                    };
                    Some(vorg)
                }
                None => None,
            }
        } else {
            None
        };
        let metrics = face.glyph_metrics(Size::new(em_size as f32), LocationRef::default());
        let base = transform_point(page_transform, origin);
        let mut cursor_x = 0.0_f64;
        let mut cursor_y = 0.0_f64;
        let mut positions = Vec::with_capacity(indices.len());
        for entry in &indices {
            let glyph_index = entry.glyph.unwrap();
            let glyph_id = GlyphId::new(u32::from(glyph_index));
            let Some(default_advance) = metrics.advance_width(glyph_id) else {
                return Err("An XPS Indices value references a missing font glyph".into());
            };
            let (default_advance, sideways_center, sideways_top) = if sideways {
                let Some((center, top, advance)) = xps_sideways_font_metrics(
                    &face,
                    glyph_id,
                    em_size,
                    f64::from(default_advance),
                    &metrics,
                    vorg.as_ref(),
                ) else {
                    return Ok(None);
                };
                (advance, center, top)
            } else {
                (f64::from(default_advance), 0.0, 0.0)
            };
            let (advance, u_offset, v_offset) =
                xps_directional_glyph_metrics(entry, default_advance, em_size, bold, bidi_level);
            let offset_transform = if sideways {
                advance_transform
            } else {
                transform
            };
            let offset_x = f64::from(offset_transform[0]) * u_offset
                - f64::from(offset_transform[2]) * v_offset;
            let offset_y = f64::from(offset_transform[1]) * u_offset
                - f64::from(offset_transform[3]) * v_offset;
            let sideways_x = if sideways {
                -(f64::from(transform[0]) * sideways_center
                    - f64::from(transform[2]) * sideways_top)
            } else {
                0.0
            };
            let sideways_y = if sideways {
                -(f64::from(transform[1]) * sideways_center
                    - f64::from(transform[3]) * sideways_top)
            } else {
                0.0
            };
            let x = (base.0 + cursor_x + sideways_x + offset_x) as f32;
            let y = (base.1 + cursor_y + sideways_y + offset_y) as f32;
            if !x.is_finite()
                || !y.is_finite()
                || x.abs() > MAX_TRANSFORMED_ORIGIN_UNITS as f32
                || y.abs() > MAX_TRANSFORMED_ORIGIN_UNITS as f32
            {
                return Ok(None);
            }
            positions.push((u32::from(glyph_index), x, y));
            cursor_x += f64::from(advance_transform[0]) * advance * advance_direction;
            cursor_y += f64::from(advance_transform[1]) * advance * advance_direction;
        }
        let size = em_size as f32;
        if !size.is_finite() || !(1.0..=340.0).contains(&size) {
            return Ok(None);
        }
        Ok(Some(FixedGlyphPaint {
            font,
            size,
            gray,
            opacity,
            skew: if italic && !sideways { 20.0 } else { 0.0 },
            strength: if bold { (em_size * 0.02) as f32 } else { 0.0 },
            transform: transform.map(|value| value as f32),
            positions,
        }))
    }

    fn register_page_fonts(
        &self,
        page: usize,
        root: Node<'_, '_>,
        fonts: &mut parley::FontContext,
    ) -> Result<HashMap<String, RegisteredXpsFont>> {
        let source = self
            .pages
            .get(page)
            .ok_or("That XPS page is outside the document")?;
        let mut families = HashMap::new();
        let mut registered_by_path = HashMap::<String, Vec<(u32, RegisteredXpsFont)>>::new();
        let mut loaded_bytes = 0usize;
        for glyph in root
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs") && is_xps_reading_glyph(*node))
        {
            let Some(uri) = glyph.attribute("FontUri") else {
                continue;
            };
            if let Some(family) = families.get(uri) {
                let _ = family;
                continue;
            }
            let (target, face) = uri
                .split_once('#')
                .map_or((uri, None), |(path, index)| (path, Some(index)));
            let face = face
                .map(|index| {
                    index
                        .parse::<u32>()
                        .map_err(|_| "An XPS font face index is invalid")
                })
                .transpose()?
                .unwrap_or(0);
            let path = resolve_target(&source.path, target)?;
            if !source.resources.iter().any(|resource| resource == &path) {
                return Err("An XPS font is not listed as a page resource".into());
            }
            if let Some(registered) = registered_by_path.get(&path) {
                if let Some((_, font)) = registered.iter().find(|(index, _)| *index == face) {
                    families.insert(uri.to_owned(), font.clone());
                }
                continue;
            }
            let mut data = self.resource_bytes_by_path(&path)?;
            loaded_bytes = loaded_bytes
                .checked_add(data.len())
                .ok_or("The XPS font resource budget overflows")?;
            if loaded_bytes > MAX_PAGE_FONT_BYTES {
                return Err("The XPS page exceeds its 32 MiB embedded-font budget".into());
            }
            if self.obfuscated_fonts.contains(&path) {
                deobfuscate_font(&path, &mut data)?;
            }
            let registered = fonts
                .collection
                .register_fonts(parley::fontique::Blob::new(std::sync::Arc::new(data)), None);
            let registered = registered
                .into_iter()
                .flat_map(|(id, faces)| {
                    let family = fonts.collection.family_name(id).map(str::to_owned);
                    faces.into_iter().filter_map(move |font| {
                        let family = family.as_ref()?.clone();
                        let index = font.index();
                        let data = font.load(None)?;
                        Some((
                            index,
                            RegisteredXpsFont {
                                family,
                                data: parley::FontData::new(data, index),
                            },
                        ))
                    })
                })
                .collect::<Vec<_>>();
            if let Some((_, font)) = registered.iter().find(|(index, _)| *index == face) {
                families.insert(uri.to_owned(), font.clone());
            }
            registered_by_path.insert(path, registered);
        }
        Ok(families)
    }

    pub(crate) fn resource_count(&self, page: usize) -> usize {
        self.pages.get(page).map_or(0, |page| page.resources.len())
    }

    pub(crate) fn resource_size(&self, page: usize, resource: usize) -> Option<u64> {
        let path = self.pages.get(page)?.resources.get(resource)?;
        self.part_sizes.get(path).copied()
    }

    pub(crate) fn resource_bytes(&self, page: usize, resource: usize) -> Result<Vec<u8>> {
        let path = self
            .pages
            .get(page)
            .and_then(|page| page.resources.get(resource))
            .ok_or("That XPS resource is outside the page")?;
        let size = self
            .part_sizes
            .get(path)
            .copied()
            .ok_or("An XPS page resource is missing")?;
        if size > MAX_RESOURCE_BYTES as u64 {
            return Err("An XPS page resource exceeds the 8 MiB limit".into());
        }
        self.resource_bytes_by_path(path)
    }

    fn resource_bytes_by_path(&self, path: &str) -> Result<Vec<u8>> {
        let size = self
            .part_sizes
            .get(path)
            .copied()
            .ok_or("An XPS page resource is missing")?;
        if size > MAX_RESOURCE_BYTES as u64 {
            return Err("An XPS page resource exceeds the 8 MiB limit".into());
        }
        let mut zip = ZipArchive::new(std::io::Cursor::new(self.bytes.as_slice()))?;
        read_part(
            &mut zip,
            &self.parts,
            path,
            MAX_RESOURCE_BYTES,
            "An XPS page resource exceeds the 8 MiB limit",
        )
    }
}

fn page_matrix(request: crate::fixed::RenderRequest, width: f64, height: f64) -> [f64; 6] {
    let scale = f64::from(request.scale);
    let (a, b, c, d, x, y) = match request.turns % 4 {
        0 => (
            scale,
            0.0,
            0.0,
            scale,
            f64::from(request.x),
            f64::from(request.y),
        ),
        1 => (
            0.0,
            scale,
            -scale,
            0.0,
            f64::from(request.x) + scale * height,
            f64::from(request.y),
        ),
        2 => (
            -scale,
            0.0,
            0.0,
            -scale,
            f64::from(request.x) + scale * width,
            f64::from(request.y) + scale * height,
        ),
        _ => (
            0.0,
            -scale,
            scale,
            0.0,
            f64::from(request.x),
            f64::from(request.y) + scale * width,
        ),
    };
    [a, b, c, d, x, y]
}

fn visible_page_region(
    turns: u8,
    page_width: f64,
    page_height: f64,
    view_x: f64,
    view_y: f64,
    view_width: f64,
    view_height: f64,
) -> [f64; 4] {
    let (x, y, width, height) = match turns % 4 {
        0 => (view_x, view_y, view_width, view_height),
        1 => (
            view_y,
            page_height - view_x - view_width,
            view_height,
            view_width,
        ),
        2 => (
            page_width - view_x - view_width,
            page_height - view_y - view_height,
            view_width,
            view_height,
        ),
        _ => (
            page_width - view_y - view_height,
            view_x,
            view_height,
            view_width,
        ),
    };
    let x0 = x.clamp(0.0, page_width);
    let y0 = y.clamp(0.0, page_height);
    let x1 = (x + width).clamp(0.0, page_width).max(x0);
    let y1 = (y + height).clamp(0.0, page_height).max(y0);
    [x0, y0, (x1 - x0).max(0.001), (y1 - y0).max(0.001)]
}

fn css_string(value: &str) -> String {
    let mut result = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' | '"' => {
                result.push('\\');
                result.push(character);
            }
            character if character.is_control() => {
                write!(result, "\\{:x} ", character as u32).unwrap();
            }
            character => result.push(character),
        }
    }
    result.push('"');
    result
}

fn reader_font_family(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|character| character.is_alphanumeric() || " .,_-".contains(character)))
    .then_some(value)
}

fn deobfuscate_font(path: &str, data: &mut [u8]) -> Result<()> {
    let file_name = path
        .rsplit('/')
        .next()
        .ok_or("An obfuscated XPS font has no part name")?;
    let guid = file_name
        .rsplit_once('.')
        .map_or(file_name, |(guid, _)| guid);
    let segments = guid.split('-').collect::<Vec<_>>();
    if segments.len() != 5
        || [8, 4, 4, 4, 12]
            .iter()
            .zip(&segments)
            .any(|(expected, segment)| {
                segment.len() != *expected || !segment.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    {
        return Err("An obfuscated XPS font has an invalid GUID part name".into());
    }
    if data.len() < 32 {
        return Err("An obfuscated XPS font is shorter than 32 bytes".into());
    }
    let mut key = [0_u8; 16];
    let mut index = 0;
    for segment in segments {
        for pair in segment.as_bytes().chunks_exact(2) {
            key[index] = u8::from_str_radix(std::str::from_utf8(pair)?, 16)?;
            index += 1;
        }
    }
    key.reverse();
    for (index, byte) in data.iter_mut().take(32).enumerate() {
        *byte ^= key[index % key.len()];
    }
    Ok(())
}

#[derive(Clone)]
struct SolidBrush {
    color: String,
    opacity: Option<f32>,
}

struct ImageBrush {
    key: String,
    viewbox: [f64; 4],
    viewport: [f64; 4],
    tile_mode: &'static str,
    opacity: Option<f32>,
    transform: Option<[f64; 6]>,
}

struct VisualBrush {
    content: String,
    viewbox: [f64; 4],
    viewport: [f64; 4],
    tile_mode: &'static str,
    opacity: Option<f32>,
    transform: Option<[f64; 6]>,
}

struct LinearGradientBrush {
    start: [f64; 2],
    end: [f64; 2],
    spread: &'static str,
    transform: Option<[f64; 6]>,
    opacity: Option<f32>,
    stops: Vec<(f64, String)>,
}

struct RadialGradientBrush {
    focus: [f64; 2],
    transform: [f64; 6],
    spread: &'static str,
    opacity: Option<f32>,
    stops: Vec<(f64, String)>,
}

struct VectorGeometry {
    data: String,
    stroke_data: String,
    stroke_subpath_caps: Vec<XpsStrokeSubpathCaps>,
    has_segment_gaps: bool,
    closed_mixed_stroke_gaps: bool,
    fill_rule: &'static str,
    transform: Option<[f64; 6]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct XpsStrokeSubpathCaps {
    start_line_cap: bool,
    end_line_cap: bool,
}

#[derive(Clone, Copy)]
enum XpsTextEffect {
    Clip,
    OpacityMask,
}

fn write_vector_children<'a, 'input>(
    parent: Node<'a, 'input>,
    svg: &mut String,
    node_count: &mut usize,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    pattern_region: [f64; 4],
    brush_resource_scopes: &mut Vec<XpsBrushResources<'a, 'input>>,
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    allow_glyphs_visual: bool,
    visual_brush_depth: usize,
) -> Result<()> {
    for node in parent.children().filter(|node| node.is_element()) {
        if is_fixed_node(node, "Canvas") {
            *node_count += 1;
            check_vector_node_count(*node_count)?;
            brush_resource_scopes.push(element_brush_resources(
                node,
                "Canvas.Resources",
                page_path,
                remote_dictionaries,
            )?);
            let clip = write_clip_definition(
                node,
                "Canvas.Clip",
                brush_resource_scopes,
                page_path,
                remote_dictionaries,
                svg,
                brush_count,
            )?;
            let mask = write_opacity_mask_definition(
                node,
                "Canvas.OpacityMask",
                page_path,
                page_resources,
                remote_dictionaries,
                brush_resource_scopes,
                pattern_region,
                svg,
                brush_count,
                image_resources,
                visual_fonts,
                visual_brush_depth,
            )?;
            svg.push_str("<g");
            if let Some(matrix) = matrix_transform_with_resources(
                node,
                Some("RenderTransform"),
                Some("Canvas.RenderTransform"),
                "An XPS Canvas",
                brush_resource_scopes,
            )? {
                write_svg_transform(svg, matrix)?;
            }
            if let Some(clip) = clip {
                write!(svg, " clip-path=\"{clip}\"")?;
            }
            if let Some(mask) = mask {
                write!(svg, " mask=\"{mask}\"")?;
            }
            if let Some(opacity) = node.attribute("Opacity") {
                write_svg_opacity(svg, opacity)?;
            }
            svg.push('>');
            write_vector_children(
                node,
                svg,
                node_count,
                page_path,
                page_resources,
                remote_dictionaries,
                pattern_region,
                brush_resource_scopes,
                brush_count,
                image_resources,
                visual_fonts,
                allow_glyphs_visual,
                visual_brush_depth,
            )?;
            brush_resource_scopes
                .pop()
                .ok_or("An XPS resource scope was lost")?;
            svg.push_str("</g>");
        } else if is_fixed_node(node, "Path") {
            *node_count += 1;
            check_vector_node_count(*node_count)?;
            write_vector_path(
                node,
                svg,
                page_path,
                page_resources,
                remote_dictionaries,
                pattern_region,
                brush_resource_scopes,
                brush_count,
                image_resources,
                visual_fonts,
                visual_brush_depth,
            )?;
        } else if allow_glyphs_visual && is_fixed_node(node, "Glyphs") {
            *node_count += 1;
            check_vector_node_count(*node_count)?;
            write_xps_visual_brush_glyphs(
                node,
                svg,
                page_path,
                page_resources,
                remote_dictionaries,
                brush_resource_scopes,
                brush_count,
                image_resources,
                visual_fonts,
                visual_brush_depth,
            )?;
        }
        if svg.len() > MAX_VECTOR_SVG_BYTES {
            return Err("The XPS vector page exceeds the SVG output limit".into());
        }
    }
    Ok(())
}

fn check_vector_node_count(count: usize) -> Result<()> {
    if count > MAX_VECTOR_NODES {
        Err("The XPS page exceeds the vector element limit".into())
    } else {
        Ok(())
    }
}

fn write_vector_path(
    path: Node<'_, '_>,
    svg: &mut String,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    pattern_region: [f64; 4],
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<()> {
    let Some(geometry) = path_geometry_data_with_resources(
        path,
        brush_resource_scopes,
        page_path,
        remote_dictionaries,
    )?
    else {
        return Ok(());
    };
    let clip = write_clip_definition(
        path,
        "Path.Clip",
        brush_resource_scopes,
        page_path,
        remote_dictionaries,
        svg,
        brush_count,
    )?;
    let mask = write_opacity_mask_definition(
        path,
        "Path.OpacityMask",
        page_path,
        page_resources,
        remote_dictionaries,
        brush_resource_scopes,
        pattern_region,
        svg,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )?;
    if geometry.data.len().max(geometry.stroke_data.len()) > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS path exceeds the geometry limit".into());
    }
    let geometry_size = geometry
        .data
        .len()
        .checked_add(geometry.stroke_data.len())
        .ok_or("The XPS vector page exceeds the SVG output limit")?;
    if geometry_size
        .checked_mul(6)
        .is_none_or(|escaped_max| escaped_max > MAX_VECTOR_SVG_BYTES.saturating_sub(svg.len()))
    {
        return Err("The XPS vector page exceeds the SVG output limit".into());
    }
    let fill = xps_brush_with_visual_fonts(
        path,
        "Path.Fill",
        "Fill",
        page_path,
        page_resources,
        remote_dictionaries,
        brush_resource_scopes,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )?;
    let stroke = xps_brush_with_visual_fonts(
        path,
        "Path.Stroke",
        "Stroke",
        page_path,
        page_resources,
        remote_dictionaries,
        brush_resource_scopes,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )?;
    if geometry.closed_mixed_stroke_gaps && stroke.is_some() {
        return Err("A closed XPS path cannot mix stroked and unstroked segments".into());
    }
    let fill = write_brush_definition(fill, svg, pattern_region, brush_count)?;
    let stroke = write_brush_definition(stroke, svg, pattern_region, brush_count)?;
    let path_transform = matrix_transform_with_resources(
        path,
        Some("RenderTransform"),
        Some("Path.RenderTransform"),
        "An XPS Path",
        brush_resource_scopes,
    )?;
    let needs_group = path_transform.is_some()
        || clip.is_some()
        || mask.is_some()
        || path.attribute("Opacity").is_some();
    if needs_group {
        svg.push_str("<g");
        if let Some(matrix) = path_transform {
            write_svg_transform(svg, matrix)?;
        }
        if let Some(clip) = clip.as_deref() {
            write!(svg, " clip-path=\"{clip}\"")?;
        }
        if let Some(mask) = mask.as_deref() {
            write!(svg, " mask=\"{mask}\"")?;
        }
        if let Some(opacity) = path.attribute("Opacity") {
            write_svg_opacity(svg, opacity)?;
        }
        svg.push('>');
    }
    let stroke_width = path
        .attribute("StrokeThickness")
        .map(parse_vector_number)
        .transpose()?
        .unwrap_or(1.0);
    if stroke_width < 0.0 || f64::from(stroke_width) > MAX_FIXED_PAGE_SIDE_UNITS {
        return Err("An XPS path has an unsupported stroke width".into());
    }
    if !geometry.data.is_empty() && fill.is_some() {
        svg.push_str("<path d=\"");
        escape_svg_attribute(&geometry.data, svg);
        svg.push_str("\" fill=\"");
        escape_svg_attribute(fill.as_ref().map_or("none", SvgBrush::paint), svg);
        svg.push_str("\" stroke=\"none\"");
        write!(svg, " fill-rule=\"{}\"", geometry.fill_rule)?;
        if let Some(transform) = geometry.transform {
            write_svg_transform(svg, transform)?;
        }
        if let Some(opacity) = fill.as_ref().and_then(SvgBrush::opacity) {
            write!(svg, " fill-opacity=\"{opacity}\"")?;
        }
        svg.push_str("/>");
    }
    if !geometry.stroke_data.is_empty() && stroke.is_some() {
        svg.push_str("<path d=\"");
        escape_svg_attribute(&geometry.stroke_data, svg);
        svg.push_str("\" fill=\"none\" stroke=\"");
        escape_svg_attribute(stroke.as_ref().map_or("none", SvgBrush::paint), svg);
        svg.push_str("\"");
        if let Some(transform) = geometry.transform {
            write_svg_transform(svg, transform)?;
        }
        write!(svg, " stroke-width=\"{stroke_width}\"")?;
        let stroke_decorations =
            write_xps_stroke_style(path, svg, stroke_width, geometry.has_segment_gaps)?;
        if let Some(opacity) = stroke.as_ref().and_then(SvgBrush::opacity) {
            write!(svg, " stroke-opacity=\"{opacity}\"")?;
        }
        svg.push_str("/>");
        if let Some(stroke_decorations) = stroke_decorations {
            let mut cap_data = String::new();
            if let Some((start_cap, end_cap)) = stroke_decorations.line_caps {
                cap_data.push_str(&xps_stroke_cap_path_data(
                    &geometry.stroke_data,
                    stroke_width,
                    start_cap,
                    end_cap,
                    &geometry.stroke_subpath_caps,
                )?);
            }
            if let Some(dash_caps) = stroke_decorations.dash_caps {
                cap_data.push_str(&xps_dash_cap_path_data(
                    &geometry.stroke_data,
                    stroke_width,
                    &dash_caps.lengths,
                    dash_caps.offset,
                    dash_caps.dash_cap,
                    dash_caps.start_cap,
                    dash_caps.end_cap,
                    &geometry.stroke_subpath_caps,
                )?);
            }
            write_xps_stroke_cap_path(
                svg,
                stroke.as_ref().map_or("none", SvgBrush::paint),
                stroke.as_ref().and_then(SvgBrush::opacity),
                geometry.transform,
                &cap_data,
            )?;
        }
    }
    if needs_group {
        svg.push_str("</g>");
    }
    if svg.len() > MAX_VECTOR_SVG_BYTES {
        return Err("The XPS vector page exceeds the SVG output limit".into());
    }
    Ok(())
}

struct XpsStrokeDecorations {
    line_caps: Option<(XpsLineCap, XpsLineCap)>,
    dash_caps: Option<XpsDashCapPattern>,
}

struct XpsDashCapPattern {
    lengths: Vec<f64>,
    offset: f64,
    dash_cap: XpsLineCap,
    start_cap: XpsLineCap,
    end_cap: XpsLineCap,
}

fn write_xps_stroke_style(
    path: Node<'_, '_>,
    svg: &mut String,
    stroke_width: f32,
    has_segment_gaps: bool,
) -> Result<Option<XpsStrokeDecorations>> {
    let line_join = match path.attribute("StrokeLineJoin").unwrap_or("Miter") {
        "Miter" => "miter",
        "Bevel" => "bevel",
        "Round" => "round",
        _ => return Err("An XPS path has an unsupported stroke line join".into()),
    };
    let start_cap = xps_line_cap(path.attribute("StrokeStartLineCap").unwrap_or("Flat"))?;
    let end_cap = xps_line_cap(path.attribute("StrokeEndLineCap").unwrap_or("Flat"))?;
    let dash_array = path
        .attribute("StrokeDashArray")
        .map(|value| parse_xps_dash_values(value, stroke_width))
        .transpose()?;
    let has_nonzero_dash_array = dash_array
        .as_ref()
        .is_some_and(|values| values.iter().any(|length| *length > 0.0));

    let mut line_caps = None;
    let mut dash_caps = None;
    let line_cap = if has_nonzero_dash_array {
        let dash_cap = xps_line_cap(path.attribute("StrokeDashCap").unwrap_or("Flat"))?;
        if start_cap == XpsLineCap::Flat
            && end_cap == XpsLineCap::Flat
            && dash_cap == XpsLineCap::Flat
        {
            "butt"
        } else {
            let lengths = dash_array
                .as_ref()
                .expect("a nonzero XPS dash array was checked")
                .clone();
            let offset = path
                .attribute("StrokeDashOffset")
                .map(|value| parse_xps_dash_offset(value, stroke_width))
                .transpose()?
                .unwrap_or(0.0);
            dash_caps = Some(XpsDashCapPattern {
                lengths,
                offset,
                dash_cap,
                start_cap,
                end_cap,
            });
            "butt"
        }
    } else if has_segment_gaps {
        if start_cap != XpsLineCap::Flat || end_cap != XpsLineCap::Flat {
            line_caps = Some((start_cap, end_cap));
        }
        "butt"
    } else if start_cap == end_cap && start_cap != XpsLineCap::Triangle {
        start_cap.svg_name()
    } else {
        line_caps = Some((start_cap, end_cap));
        "butt"
    };

    let miter_limit = path
        .attribute("StrokeMiterLimit")
        .map(parse_xps_miter_limit)
        .transpose()?
        .unwrap_or(10.0);
    write!(
        svg,
        " stroke-linejoin=\"{line_join}\" stroke-linecap=\"{line_cap}\" stroke-miterlimit=\"{miter_limit}\""
    )?;
    if let Some(dash_array) = dash_array.as_ref() {
        let formatted_dash_array = format_xps_dash_array(dash_array)?;
        let offset = path
            .attribute("StrokeDashOffset")
            .map(|value| parse_xps_dash_offset(value, stroke_width))
            .transpose()?
            .unwrap_or(0.0);
        write!(
            svg,
            " stroke-dasharray=\"{formatted_dash_array}\" stroke-dashoffset=\"{offset}\""
        )?;
    }
    Ok(
        (line_caps.is_some() || dash_caps.is_some()).then_some(XpsStrokeDecorations {
            line_caps,
            dash_caps,
        }),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum XpsLineCap {
    Flat,
    Square,
    Triangle,
    Round,
}

impl XpsLineCap {
    fn svg_name(self) -> &'static str {
        match self {
            Self::Flat => "butt",
            Self::Square => "square",
            Self::Triangle => "butt",
            Self::Round => "round",
        }
    }
}

fn xps_line_cap(value: &str) -> Result<XpsLineCap> {
    match value {
        "Flat" => Ok(XpsLineCap::Flat),
        "Square" => Ok(XpsLineCap::Square),
        "Round" => Ok(XpsLineCap::Round),
        "Triangle" => Ok(XpsLineCap::Triangle),
        _ => Err("An XPS path has an invalid stroke cap".into()),
    }
}

fn write_xps_stroke_cap_path(
    svg: &mut String,
    paint: &str,
    opacity: Option<f32>,
    transform: Option<[f64; 6]>,
    cap_data: &str,
) -> Result<()> {
    if cap_data.is_empty() {
        return Ok(());
    }
    svg.push_str("<path d=\"");
    escape_svg_attribute(&cap_data, svg);
    svg.push_str("\" fill=\"");
    escape_svg_attribute(paint, svg);
    svg.push_str("\" stroke=\"none\"");
    if let Some(transform) = transform {
        write_svg_transform(svg, transform)?;
    }
    if let Some(opacity) = opacity {
        write!(svg, " fill-opacity=\"{opacity}\"")?;
    }
    svg.push_str("/>");
    Ok(())
}

fn xps_stroke_cap_path_data(
    path_data: &str,
    stroke_width: f32,
    start_cap: XpsLineCap,
    end_cap: XpsLineCap,
    stroke_subpath_caps: &[XpsStrokeSubpathCaps],
) -> Result<String> {
    let subpaths = xps_stroke_subpaths(path_data)?;
    let mut output = String::new();
    let radius = f64::from(stroke_width) * 0.5;
    for (index, subpath) in subpaths.into_iter().enumerate() {
        let subpath = measure_xps_stroke_subpath(subpath)?;
        if subpath.closed || subpath.length <= 0.0 {
            continue;
        }
        let path_caps = stroke_subpath_caps
            .get(index)
            .copied()
            .unwrap_or(XpsStrokeSubpathCaps {
                start_line_cap: true,
                end_line_cap: true,
            });
        let start_cap = if path_caps.start_line_cap {
            start_cap
        } else {
            XpsLineCap::Flat
        };
        let end_cap = if path_caps.end_line_cap {
            end_cap
        } else {
            XpsLineCap::Flat
        };
        if let Some((point, tangent)) = xps_stroke_position(&subpath, 0.0, true)? {
            append_xps_stroke_cap(&mut output, point, tangent, start_cap, radius, true)?;
        }
        if let Some((point, tangent)) = xps_stroke_position(&subpath, subpath.length, false)? {
            append_xps_stroke_cap(&mut output, point, tangent, end_cap, radius, false)?;
        }
        if output.len() > MAX_VECTOR_PATH_BYTES {
            return Err("An XPS stroke cap path exceeds the geometry limit".into());
        }
    }
    Ok(output)
}

struct XpsStrokeSubpath {
    segments: Vec<PathSeg>,
    closed: bool,
}

struct MeasuredXpsStrokeSubpath {
    segments: Vec<PathSeg>,
    cumulative_lengths: Vec<f64>,
    length: f64,
    closed: bool,
}

fn xps_stroke_subpaths(path_data: &str) -> Result<Vec<XpsStrokeSubpath>> {
    if path_data.len() > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS stroke path exceeds the geometry limit".into());
    }
    let path = BezPath::from_svg(path_data).map_err(|_| "An XPS stroke path cannot be parsed")?;
    if path.elements().len() > MAX_XPS_STROKE_CAP_SEGMENTS {
        return Err("An XPS stroke path has too many segments for dash caps".into());
    }

    let mut subpaths = Vec::new();
    let mut segments = Vec::new();
    let mut start = None;
    let mut current = None;
    let mut closed = false;
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(point) => {
                push_xps_stroke_subpath(&mut subpaths, &mut segments, closed)?;
                check_xps_stroke_point(point)?;
                start = Some(point);
                current = Some(point);
                closed = false;
            }
            PathEl::LineTo(point) => {
                check_xps_stroke_point(point)?;
                if let Some(from) = current {
                    segments.push(PathSeg::Line(Line::new(from, point)));
                }
                current = Some(point);
            }
            PathEl::QuadTo(control, point) => {
                check_xps_stroke_point(control)?;
                check_xps_stroke_point(point)?;
                if let Some(from) = current {
                    segments.push(PathSeg::Quad(QuadBez::new(from, control, point)));
                }
                current = Some(point);
            }
            PathEl::CurveTo(first, second, point) => {
                check_xps_stroke_point(first)?;
                check_xps_stroke_point(second)?;
                check_xps_stroke_point(point)?;
                if let Some(from) = current {
                    segments.push(PathSeg::Cubic(CubicBez::new(from, first, second, point)));
                }
                current = Some(point);
            }
            PathEl::ClosePath => {
                if let (Some(from), Some(to)) = (current, start) {
                    if from != to {
                        segments.push(PathSeg::Line(Line::new(from, to)));
                    }
                }
                push_xps_stroke_subpath(&mut subpaths, &mut segments, true)?;
                start = None;
                current = None;
                closed = false;
            }
        }
        if segments.len() > MAX_XPS_STROKE_CAP_SEGMENTS {
            return Err("An XPS stroke path has too many segments for dash caps".into());
        }
    }
    push_xps_stroke_subpath(&mut subpaths, &mut segments, closed)?;
    Ok(subpaths)
}

fn push_xps_stroke_subpath(
    subpaths: &mut Vec<XpsStrokeSubpath>,
    segments: &mut Vec<PathSeg>,
    closed: bool,
) -> Result<()> {
    if segments.is_empty() {
        return Ok(());
    }
    if subpaths.len() >= MAX_XPS_STROKE_CAP_SUBPATHS {
        return Err("An XPS stroke path has too many dash-cap subpaths".into());
    }
    subpaths.push(XpsStrokeSubpath {
        segments: std::mem::take(segments),
        closed,
    });
    Ok(())
}

fn measure_xps_stroke_subpath(subpath: XpsStrokeSubpath) -> Result<MeasuredXpsStrokeSubpath> {
    let mut cumulative_lengths = Vec::with_capacity(subpath.segments.len());
    let mut length = 0.0;
    for segment in &subpath.segments {
        let segment_length = segment.arclen(XPS_STROKE_ARCLEN_ACCURACY);
        if !segment_length.is_finite() || segment_length < 0.0 {
            return Err("An XPS stroke path has an invalid dash length".into());
        }
        length += segment_length;
        if !length.is_finite() || length > MAX_TRANSFORMED_ORIGIN_UNITS {
            return Err("An XPS stroke path exceeds the dash-length limit".into());
        }
        cumulative_lengths.push(length);
    }
    Ok(MeasuredXpsStrokeSubpath {
        segments: subpath.segments,
        cumulative_lengths,
        length,
        closed: subpath.closed,
    })
}

fn xps_stroke_position(
    subpath: &MeasuredXpsStrokeSubpath,
    distance: f64,
    prefer_after: bool,
) -> Result<Option<(kurbo::Point, (f64, f64))>> {
    if subpath.segments.is_empty() {
        return Ok(None);
    }
    let distance = distance.clamp(0.0, subpath.length);
    let mut index = if prefer_after {
        subpath
            .cumulative_lengths
            .partition_point(|end| *end <= distance)
    } else {
        subpath
            .cumulative_lengths
            .partition_point(|end| *end < distance)
    };
    index = index.min(subpath.segments.len() - 1);
    let segment_start = if index == 0 {
        0.0
    } else {
        subpath.cumulative_lengths[index - 1]
    };
    let segment_length = subpath.cumulative_lengths[index] - segment_start;
    let local_distance = (distance - segment_start).clamp(0.0, segment_length);
    let segment = subpath.segments[index];
    let t = if segment_length > 0.0 {
        segment.inv_arclen(local_distance, XPS_STROKE_ARCLEN_ACCURACY)
    } else if prefer_after {
        0.0
    } else {
        1.0
    };
    let point = segment.eval(t);
    check_xps_stroke_point(point)?;
    if let Some(tangent) = xps_stroke_segment_tangent(segment, t, prefer_after) {
        return Ok(Some((point, tangent)));
    }

    for distance_from_segment in 1..subpath.segments.len() {
        let neighbor = if prefer_after {
            index.checked_add(distance_from_segment)
        } else {
            index.checked_sub(distance_from_segment)
        };
        let Some(neighbor) = neighbor.filter(|neighbor| *neighbor < subpath.segments.len()) else {
            continue;
        };
        let neighbor_t = if prefer_after { 0.0 } else { 1.0 };
        if let Some(tangent) =
            xps_stroke_segment_tangent(subpath.segments[neighbor], neighbor_t, prefer_after)
        {
            return Ok(Some((point, tangent)));
        }
    }
    Ok(None)
}

fn xps_stroke_segment_tangent(segment: PathSeg, t: f64, prefer_after: bool) -> Option<(f64, f64)> {
    let derivative = match segment {
        PathSeg::Line(line) => line.deriv().eval(t),
        PathSeg::Quad(quad) => quad.deriv().eval(t),
        PathSeg::Cubic(cubic) => cubic.deriv().eval(t),
    };
    if let Some(direction) = xps_stroke_direction(
        kurbo::Point::new(0.0, 0.0),
        kurbo::Point::new(derivative.x, derivative.y),
    ) {
        return Some(direction);
    }
    let delta = 1e-5;
    if prefer_after && t < 1.0 {
        let after = segment.eval((t + delta).min(1.0));
        if let Some(direction) = xps_stroke_direction(segment.eval(t), after) {
            return Some(direction);
        }
    }
    if t > 0.0 {
        let before = segment.eval((t - delta).max(0.0));
        if let Some(direction) = xps_stroke_direction(before, segment.eval(t)) {
            return Some(direction);
        }
    }
    if !prefer_after && t < 1.0 {
        let after = segment.eval((t + delta).min(1.0));
        xps_stroke_direction(segment.eval(t), after)
    } else {
        xps_stroke_direction(segment.start(), segment.end())
    }
}

fn xps_dash_cap_path_data(
    path_data: &str,
    stroke_width: f32,
    dash_lengths: &[f64],
    dash_offset: f64,
    dash_cap: XpsLineCap,
    start_cap: XpsLineCap,
    end_cap: XpsLineCap,
    stroke_subpath_caps: &[XpsStrokeSubpathCaps],
) -> Result<String> {
    if stroke_width == 0.0
        || (dash_cap == XpsLineCap::Flat
            && start_cap == XpsLineCap::Flat
            && end_cap == XpsLineCap::Flat)
    {
        return Ok(String::new());
    }
    let period = dash_lengths.iter().sum::<f64>();
    if !period.is_finite() || period <= 0.0 || dash_lengths.is_empty() {
        return Ok(String::new());
    }
    let subpaths = xps_stroke_subpaths(path_data)?;
    let radius = f64::from(stroke_width) * 0.5;
    let mut output = String::new();
    let mut emitted_caps = 0usize;
    for (subpath_index, subpath) in subpaths.into_iter().enumerate() {
        let path_caps =
            stroke_subpath_caps
                .get(subpath_index)
                .copied()
                .unwrap_or(XpsStrokeSubpathCaps {
                    start_line_cap: true,
                    end_line_cap: true,
                });
        let subpath = measure_xps_stroke_subpath(subpath)?;
        if subpath.length <= 0.0 {
            continue;
        }
        let phase = dash_offset.rem_euclid(period);
        let max_cycle = ((subpath.length + phase) / period).ceil() + 1.0;
        let estimated_cycles = max_cycle + 2.0;
        let estimated_cap_count = estimated_cycles * (dash_lengths.len() / 2) as f64 * 2.0 + 2.0;
        if !estimated_cap_count.is_finite() || estimated_cap_count > MAX_XPS_DASH_CAPS as f64 {
            return Err("An XPS dashed stroke has too many custom caps".into());
        }
        let max_cycle = max_cycle as i64;
        let position_epsilon = period * f64::EPSILON * 64.0;
        let end_phase = (subpath.length + phase).rem_euclid(period);
        let start_line_cap_active = !subpath.closed
            && path_caps.start_line_cap
            && (xps_dash_active_at(dash_lengths, phase, true)
                || xps_dash_active_at(dash_lengths, phase, false));
        let end_line_cap_active = !subpath.closed
            && path_caps.end_line_cap
            && (xps_dash_active_at(dash_lengths, end_phase, true)
                || xps_dash_active_at(dash_lengths, end_phase, false));
        let mut emitted_start_line_cap = false;
        let mut emitted_end_line_cap = false;
        let mut pattern_start = 0.0;
        for dash_index in (0..dash_lengths.len()).step_by(2) {
            let dash_length = dash_lengths[dash_index];
            for cycle in -1..=max_cycle {
                let start = pattern_start - phase + cycle as f64 * period;
                if dash_length == 0.0 {
                    if start >= -position_epsilon && start <= subpath.length + position_epsilon {
                        let position = start.clamp(0.0, subpath.length);
                        let Some((point, tangent)) = xps_stroke_position(&subpath, position, true)?
                        else {
                            continue;
                        };
                        let use_start_cap = start_line_cap_active && position <= position_epsilon;
                        let use_end_cap =
                            end_line_cap_active && position >= subpath.length - position_epsilon;
                        emitted_start_line_cap |= use_start_cap;
                        emitted_end_line_cap |= use_end_cap;
                        let interval_start_cap = if use_start_cap { start_cap } else { dash_cap };
                        let interval_end_cap = if use_end_cap { end_cap } else { dash_cap };
                        append_xps_dash_cap(
                            &mut output,
                            point,
                            tangent,
                            true,
                            radius,
                            interval_start_cap,
                            &mut emitted_caps,
                        )?;
                        append_xps_dash_cap(
                            &mut output,
                            point,
                            tangent,
                            false,
                            radius,
                            interval_end_cap,
                            &mut emitted_caps,
                        )?;
                    }
                } else {
                    let end = start + dash_length;
                    if end > 0.0 && start < subpath.length {
                        let visible_start = start.max(0.0);
                        let visible_end = end.min(subpath.length);
                        if visible_start < visible_end {
                            if subpath.closed {
                                if visible_start > position_epsilon
                                    && visible_start < subpath.length - position_epsilon
                                    && let Some((point, tangent)) =
                                        xps_stroke_position(&subpath, visible_start, true)?
                                {
                                    append_xps_dash_cap(
                                        &mut output,
                                        point,
                                        tangent,
                                        true,
                                        radius,
                                        dash_cap,
                                        &mut emitted_caps,
                                    )?;
                                }
                                if visible_end > position_epsilon
                                    && visible_end < subpath.length - position_epsilon
                                    && let Some((point, tangent)) =
                                        xps_stroke_position(&subpath, visible_end, false)?
                                {
                                    append_xps_dash_cap(
                                        &mut output,
                                        point,
                                        tangent,
                                        false,
                                        radius,
                                        dash_cap,
                                        &mut emitted_caps,
                                    )?;
                                }
                            } else {
                                let use_start_cap =
                                    start_line_cap_active && visible_start <= position_epsilon;
                                let use_end_cap = end_line_cap_active
                                    && visible_end >= subpath.length - position_epsilon;
                                emitted_start_line_cap |= use_start_cap;
                                emitted_end_line_cap |= use_end_cap;
                                let interval_start_cap =
                                    if use_start_cap { start_cap } else { dash_cap };
                                let interval_end_cap = if use_end_cap { end_cap } else { dash_cap };
                                if let Some((point, tangent)) =
                                    xps_stroke_position(&subpath, visible_start, true)?
                                {
                                    append_xps_dash_cap(
                                        &mut output,
                                        point,
                                        tangent,
                                        true,
                                        radius,
                                        interval_start_cap,
                                        &mut emitted_caps,
                                    )?;
                                }
                                if let Some((point, tangent)) =
                                    xps_stroke_position(&subpath, visible_end, false)?
                                {
                                    append_xps_dash_cap(
                                        &mut output,
                                        point,
                                        tangent,
                                        false,
                                        radius,
                                        interval_end_cap,
                                        &mut emitted_caps,
                                    )?;
                                }
                            }
                        }
                    }
                }
            }
            pattern_start += dash_lengths[dash_index] + dash_lengths[dash_index + 1];
        }

        if start_line_cap_active && !emitted_start_line_cap {
            if let Some((point, tangent)) = xps_stroke_position(&subpath, 0.0, true)? {
                append_xps_dash_cap(
                    &mut output,
                    point,
                    tangent,
                    true,
                    radius,
                    start_cap,
                    &mut emitted_caps,
                )?;
            }
        }
        if end_line_cap_active && !emitted_end_line_cap {
            if let Some((point, tangent)) = xps_stroke_position(&subpath, subpath.length, false)? {
                append_xps_dash_cap(
                    &mut output,
                    point,
                    tangent,
                    false,
                    radius,
                    end_cap,
                    &mut emitted_caps,
                )?;
            }
        }

        if subpath.closed {
            let start_phase = phase;
            let active_after_start = xps_dash_active_at(dash_lengths, start_phase, true);
            let active_before_end = xps_dash_active_at(dash_lengths, end_phase, false);
            if active_after_start && !active_before_end {
                if let Some((point, tangent)) = xps_stroke_position(&subpath, 0.0, true)? {
                    append_xps_dash_cap(
                        &mut output,
                        point,
                        tangent,
                        true,
                        radius,
                        dash_cap,
                        &mut emitted_caps,
                    )?;
                }
            } else if active_before_end && !active_after_start {
                if let Some((point, tangent)) =
                    xps_stroke_position(&subpath, subpath.length, false)?
                {
                    append_xps_dash_cap(
                        &mut output,
                        point,
                        tangent,
                        false,
                        radius,
                        dash_cap,
                        &mut emitted_caps,
                    )?;
                }
            }
        }
    }
    Ok(output)
}

fn xps_dash_active_at(dash_lengths: &[f64], phase: f64, after: bool) -> bool {
    let period = dash_lengths.iter().sum::<f64>();
    if !period.is_finite() || period <= 0.0 {
        return false;
    }
    let phase = phase.rem_euclid(period);
    let epsilon = period * f64::EPSILON * 64.0;
    let mut start = 0.0;
    let mut previous_positive = None;
    for (index, length) in dash_lengths.iter().copied().enumerate() {
        let end = start + length;
        if length > 0.0 {
            if phase > start + epsilon && phase < end - epsilon {
                return index % 2 == 0;
            }
            if (phase - start).abs() <= epsilon {
                if after {
                    return index % 2 == 0;
                }
                return previous_positive
                    .map(|previous: usize| previous % 2 == 0)
                    .unwrap_or_else(|| {
                        dash_lengths
                            .iter()
                            .rposition(|length| *length > 0.0)
                            .is_some_and(|previous| previous % 2 == 0)
                    });
            }
            if (phase - end).abs() <= epsilon {
                if !after {
                    return index % 2 == 0;
                }
                let next = ((index + 1)..dash_lengths.len())
                    .chain(0..index)
                    .find(|next| dash_lengths[*next] > 0.0);
                return next.is_some_and(|next| next % 2 == 0);
            }
            previous_positive = Some(index);
        }
        start = end;
    }
    false
}

fn append_xps_dash_cap(
    output: &mut String,
    point: kurbo::Point,
    tangent: (f64, f64),
    at_start: bool,
    radius: f64,
    cap: XpsLineCap,
    emitted_caps: &mut usize,
) -> Result<()> {
    if cap == XpsLineCap::Flat {
        return Ok(());
    }
    *emitted_caps += 1;
    if *emitted_caps > MAX_XPS_DASH_CAPS {
        return Err("An XPS dashed stroke has too many custom caps".into());
    }
    append_xps_stroke_cap(output, point, tangent, cap, radius, at_start)?;
    if output.len() > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS stroke cap path exceeds the geometry limit".into());
    }
    Ok(())
}

fn check_xps_stroke_point(point: kurbo::Point) -> Result<()> {
    if !point.x.is_finite()
        || !point.y.is_finite()
        || point.x.abs() > MAX_TRANSFORMED_ORIGIN_UNITS
        || point.y.abs() > MAX_TRANSFORMED_ORIGIN_UNITS
    {
        return Err("An XPS stroke path exceeds the coordinate limit".into());
    }
    Ok(())
}

fn xps_stroke_direction(from: kurbo::Point, to: kurbo::Point) -> Option<(f64, f64)> {
    let x = to.x - from.x;
    let y = to.y - from.y;
    let length = x.hypot(y);
    (length.is_finite() && length > f64::EPSILON).then_some((x / length, y / length))
}

fn append_xps_stroke_cap(
    output: &mut String,
    center: kurbo::Point,
    tangent: (f64, f64),
    cap: XpsLineCap,
    radius: f64,
    at_start: bool,
) -> Result<()> {
    if cap == XpsLineCap::Flat {
        return Ok(());
    }
    let direction = if at_start {
        (-tangent.0, -tangent.1)
    } else {
        tangent
    };
    let side = (-direction.1, direction.0);
    let bounded = |x: f64, y: f64| {
        x.is_finite()
            && y.is_finite()
            && x.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
            && y.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
    };
    match cap {
        XpsLineCap::Flat => {}
        XpsLineCap::Square | XpsLineCap::Triangle => {
            let base_a = (center.x + side.0 * radius, center.y + side.1 * radius);
            let base_b = (center.x - side.0 * radius, center.y - side.1 * radius);
            let tip = (
                center.x + direction.0 * radius,
                center.y + direction.1 * radius,
            );
            let far_a = (tip.0 + side.0 * radius, tip.1 + side.1 * radius);
            let far_b = (tip.0 - side.0 * radius, tip.1 - side.1 * radius);
            if [base_a, base_b, tip, far_a, far_b]
                .iter()
                .any(|(x, y)| !bounded(*x, *y))
            {
                return Err("An XPS stroke cap exceeds the coordinate limit".into());
            }
            if cap == XpsLineCap::Square {
                write!(
                    output,
                    "M {},{} L {},{} L {},{} L {},{} Z ",
                    base_a.0, base_a.1, far_a.0, far_a.1, far_b.0, far_b.1, base_b.0, base_b.1
                )?;
            } else {
                write!(
                    output,
                    "M {},{} L {},{} L {},{} Z ",
                    base_a.0, base_a.1, tip.0, tip.1, base_b.0, base_b.1
                )?;
            }
        }
        XpsLineCap::Round => {
            let k = radius * 0.552_284_749_830_793_6;
            let coordinates = [
                (center.x + side.0 * radius, center.y + side.1 * radius),
                (
                    center.x + direction.0 * k + side.0 * radius,
                    center.y + direction.1 * k + side.1 * radius,
                ),
                (
                    center.x + direction.0 * radius + side.0 * k,
                    center.y + direction.1 * radius + side.1 * k,
                ),
                (
                    center.x + direction.0 * radius,
                    center.y + direction.1 * radius,
                ),
                (
                    center.x + direction.0 * radius - side.0 * k,
                    center.y + direction.1 * radius - side.1 * k,
                ),
                (
                    center.x + direction.0 * k - side.0 * radius,
                    center.y + direction.1 * k - side.1 * radius,
                ),
                (center.x - side.0 * radius, center.y - side.1 * radius),
            ];
            if coordinates.iter().any(|(x, y)| !bounded(*x, *y)) {
                return Err("An XPS stroke cap exceeds the coordinate limit".into());
            }
            write!(
                output,
                "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z ",
                coordinates[0].0,
                coordinates[0].1,
                coordinates[1].0,
                coordinates[1].1,
                coordinates[2].0,
                coordinates[2].1,
                coordinates[3].0,
                coordinates[3].1,
                coordinates[4].0,
                coordinates[4].1,
                coordinates[5].0,
                coordinates[5].1,
                coordinates[6].0,
                coordinates[6].1
            )?;
        }
    }
    Ok(())
}

fn parse_xps_dash_values(value: &str, stroke_width: f32) -> Result<Vec<f64>> {
    if value.len() > 4096 {
        return Err("An XPS stroke dash array exceeds the geometry limit".into());
    }
    let mut values = Vec::new();
    for part in value.split_ascii_whitespace() {
        let multiplier = part
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite() && *number >= 0.0 && *number <= 1_000_000.0)
            .ok_or("An XPS path has an invalid stroke dash array")?;
        values.push(multiplier * f64::from(stroke_width));
        if values.len() > 128 {
            return Err("An XPS stroke dash array has too many values".into());
        }
    }
    if values.is_empty() || values.len() % 2 != 0 {
        return Err(
            "An XPS stroke dash array must contain a nonempty even number of values".into(),
        );
    }
    for value in &values {
        if !value.is_finite() || *value > f64::from(MAX_FIXED_PAGE_SIDE_UNITS) {
            return Err("An XPS stroke dash array exceeds the coordinate limit".into());
        }
    }
    Ok(values)
}

fn format_xps_dash_array(values: &[f64]) -> Result<String> {
    let mut output = String::new();
    for (index, value) in values.iter().copied().enumerate() {
        if index != 0 {
            output.push(',');
        }
        write!(output, "{value}")?;
    }
    Ok(output)
}

fn parse_xps_dash_offset(value: &str, stroke_width: f32) -> Result<f64> {
    let multiplier = value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite() && number.abs() <= 1_000_000.0)
        .ok_or("An XPS path has an invalid stroke dash offset")?;
    let offset = multiplier * f64::from(stroke_width);
    if !offset.is_finite() || offset.abs() > f64::from(MAX_FIXED_PAGE_SIDE_UNITS) {
        return Err("An XPS stroke dash offset exceeds the coordinate limit".into());
    }
    Ok(offset)
}

fn parse_xps_miter_limit(value: &str) -> Result<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|limit| limit.is_finite() && (1.0..=10_000.0).contains(limit))
        .ok_or_else(|| "An XPS path has an invalid miter limit".into())
}

fn xps_brush(
    node: Node<'_, '_>,
    property_name: &str,
    attribute_name: &str,
    page_path: &str,
    page_resources: &[String],
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
) -> Result<Option<SvgBrush>> {
    xps_brush_with_visual_fonts(
        node,
        property_name,
        attribute_name,
        page_path,
        page_resources,
        &HashMap::new(),
        brush_resource_scopes,
        brush_count,
        image_resources,
        &HashMap::new(),
        0,
    )
}

fn xps_brush_with_visual_fonts(
    node: Node<'_, '_>,
    property_name: &str,
    attribute_name: &str,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<Option<SvgBrush>> {
    let properties = node
        .children()
        .filter(|child| child.is_element() && is_fixed_node(*child, property_name))
        .collect::<Vec<_>>();
    if properties.len() > 1 {
        return Err("An XPS path repeats a brush property".into());
    }
    let property = properties.first().copied();
    let resource_key = if let Some(value) = node.attribute(attribute_name) {
        if property.is_some() {
            return Err("An XPS path specifies a brush in both attribute and property form".into());
        }
        let Some(key) = static_brush_resource_key(value) else {
            return Ok(Some(SvgBrush::Solid(SolidBrush {
                color: xps_color(value)?,
                opacity: None,
            })));
        };
        Some(key)
    } else if let Some(property) = property {
        let brushes = property
            .children()
            .filter(|child| child.is_element())
            .collect::<Vec<_>>();
        match brushes.as_slice() {
            [brush] => {
                return xps_brush_node(
                    *brush,
                    page_path,
                    page_resources,
                    remote_dictionaries,
                    brush_resource_scopes,
                    brush_count,
                    image_resources,
                    visual_fonts,
                    visual_brush_depth,
                )
                .map(Some);
            }
            [] => Some(
                static_brush_resource_key(property.text().unwrap_or_default().trim())
                    .ok_or("An XPS brush property must contain exactly one brush")?,
            ),
            _ => return Err("An XPS brush property must contain exactly one brush".into()),
        }
    } else {
        return Ok(None);
    };

    let key = resource_key.ok_or("An XPS brush property has no static resource key")?;
    resolve_xps_static_brush(
        key,
        page_path,
        page_resources,
        remote_dictionaries,
        brush_resource_scopes,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )
    .map(Some)
}

fn resolve_xps_static_brush(
    key: &str,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<SvgBrush> {
    let resource = brush_resource_scopes
        .iter()
        .rev()
        .find_map(|scope| scope.get(key))
        .cloned()
        .ok_or("An XPS static brush resource is not defined on its page")?;
    match resource {
        BrushResource::Inline(brush, _) => {
            let definition_scopes = xps_resource_definition_scopes(
                brush,
                page_path,
                remote_dictionaries,
                brush_resource_scopes,
            )?;
            xps_brush_node(
                brush,
                page_path,
                page_resources,
                remote_dictionaries,
                &definition_scopes,
                brush_count,
                image_resources,
                visual_fonts,
                visual_brush_depth,
            )
        }
        BrushResource::Remote {
            bytes,
            part_path,
            key,
            ..
        } => {
            let remote = parse_xml(&bytes)?;
            let root = remote.root_element();
            if !is_fixed_node(root, "ResourceDictionary") {
                return Err("An XPS remote brush resource is not a dictionary".into());
            }
            let brush = root
                .children()
                .filter(|node| node.is_element())
                .find(|node| {
                    node.attribute((XPS_RESOURCE_KEY_NS, "Key"))
                        .or_else(|| node.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
                        == Some(key.as_str())
                })
                .ok_or("An XPS remote brush resource disappeared")?;
            let definition_scope =
                xps_remote_resource_definition_scope(root, brush, &bytes, &part_path)?;
            xps_brush_node(
                brush,
                &part_path,
                page_resources,
                &HashMap::new(),
                &[definition_scope],
                brush_count,
                image_resources,
                visual_fonts,
                visual_brush_depth,
            )
        }
        BrushResource::Transform(_, _) => {
            Err("An XPS static resource is a transform, not a brush".into())
        }
        BrushResource::Unsupported(_) => {
            Err("An XPS static resource has an unsupported type".into())
        }
    }
}

fn xps_brush_node(
    brush: Node<'_, '_>,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<SvgBrush> {
    if is_fixed_node(brush, "SolidColorBrush") {
        let color = brush
            .attribute("Color")
            .ok_or("An XPS solid brush has no color")?;
        let opacity = brush
            .attribute("Opacity")
            .map(parse_vector_number)
            .transpose()?;
        if opacity.is_some_and(|value| !(0.0..=1.0).contains(&value)) {
            return Err("An XPS solid brush has unsupported opacity".into());
        }
        return Ok(SvgBrush::Solid(SolidBrush {
            color: xps_color(color)?,
            opacity,
        }));
    }
    if is_fixed_node(brush, "LinearGradientBrush") {
        let start = brush
            .attribute("StartPoint")
            .and_then(parse_vector_point)
            .ok_or("An XPS linear gradient has an invalid start point")?;
        let end = brush
            .attribute("EndPoint")
            .and_then(parse_vector_point)
            .ok_or("An XPS linear gradient has an invalid end point")?;
        let sc_rgb_interpolation = match brush
            .attribute("ColorInterpolationMode")
            .unwrap_or("SRgbLinearInterpolation")
        {
            "SRgbLinearInterpolation" => false,
            "ScRgbLinearInterpolation" => true,
            _ => {
                return Err(
                    "This XPS linear gradient color interpolation mode is unsupported".into(),
                );
            }
        };
        if brush.attribute("MappingMode") != Some("Absolute") {
            return Err("This XPS linear gradient mapping mode is unsupported".into());
        }
        let spread = match brush.attribute("SpreadMethod").unwrap_or("Pad") {
            "Pad" => "pad",
            "Reflect" => "reflect",
            "Repeat" => "repeat",
            _ => return Err("An XPS linear gradient has an invalid spread method".into()),
        };
        let opacity = brush
            .attribute("Opacity")
            .map(parse_vector_number)
            .transpose()?;
        if opacity.is_some_and(|value| !(0.0..=1.0).contains(&value)) {
            return Err("An XPS linear gradient has unsupported opacity".into());
        }
        let stops = xps_gradient_stops(
            brush,
            "LinearGradientBrush.GradientStops",
            "LinearGradientBrush.Transform",
            "linear",
            sc_rgb_interpolation,
        )?;
        let transform = linear_gradient_transform(brush, brush_resource_scopes)?;
        return Ok(SvgBrush::LinearGradient(LinearGradientBrush {
            start,
            end,
            spread,
            transform,
            opacity,
            stops,
        }));
    }
    if is_fixed_node(brush, "RadialGradientBrush") {
        let center = brush
            .attribute("Center")
            .and_then(parse_vector_point)
            .ok_or("An XPS radial gradient has an invalid center")?;
        let origin = brush
            .attribute("GradientOrigin")
            .and_then(parse_vector_point)
            .ok_or("An XPS radial gradient has an invalid origin")?;
        let radius_x = brush
            .attribute("RadiusX")
            .map(parse_vector_number)
            .transpose()?
            .filter(|radius| *radius > 0.0)
            .ok_or("An XPS radial gradient has an invalid horizontal radius")?;
        let radius_y = brush
            .attribute("RadiusY")
            .map(parse_vector_number)
            .transpose()?
            .filter(|radius| *radius > 0.0)
            .ok_or("An XPS radial gradient has an invalid vertical radius")?;
        let sc_rgb_interpolation = match brush
            .attribute("ColorInterpolationMode")
            .unwrap_or("SRgbLinearInterpolation")
        {
            "SRgbLinearInterpolation" => false,
            "ScRgbLinearInterpolation" => true,
            _ => {
                return Err(
                    "This XPS radial gradient color interpolation mode is unsupported".into(),
                );
            }
        };
        if brush.attribute("MappingMode") != Some("Absolute") {
            return Err("This XPS radial gradient mapping mode is unsupported".into());
        }
        let spread = match brush.attribute("SpreadMethod").unwrap_or("Pad") {
            "Pad" => "pad",
            "Reflect" => "reflect",
            "Repeat" => "repeat",
            _ => return Err("An XPS radial gradient has an invalid spread method".into()),
        };
        let opacity = brush
            .attribute("Opacity")
            .map(parse_vector_number)
            .transpose()?;
        if opacity.is_some_and(|value| !(0.0..=1.0).contains(&value)) {
            return Err("An XPS radial gradient has unsupported opacity".into());
        }
        let stops = xps_gradient_stops(
            brush,
            "RadialGradientBrush.GradientStops",
            "RadialGradientBrush.Transform",
            "radial",
            sc_rgb_interpolation,
        )?;
        let focus = [
            (origin[0] - center[0]) / f64::from(radius_x),
            (origin[1] - center[1]) / f64::from(radius_y),
        ];
        if focus
            .iter()
            .any(|value| !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
        {
            return Err(
                "An XPS radial gradient origin exceeds the supported coordinate range".into(),
            );
        }
        let transform =
            radial_gradient_transform(brush, center, radius_x, radius_y, brush_resource_scopes)?;
        return Ok(SvgBrush::RadialGradient(RadialGradientBrush {
            focus,
            transform,
            spread,
            opacity,
            stops,
        }));
    }
    if is_fixed_node(brush, "VisualBrush") {
        let nested_visual_brush_depth = visual_brush_depth
            .checked_add(1)
            .filter(|depth| *depth <= MAX_XPS_NESTED_VISUAL_BRUSH_DEPTH)
            .ok_or("Nested XPS VisualBrushes exceed their depth limit")?;
        if brush.attribute("ViewboxUnits") != Some("Absolute")
            || brush.attribute("ViewportUnits") != Some("Absolute")
            || brush
                .attribute("Stretch")
                .is_some_and(|stretch| stretch != "Fill")
        {
            return Err(
                "An XPS VisualBrush uses invalid mapping units; OpenXPS requires ViewboxUnits and ViewportUnits to be Absolute".into(),
            );
        }
        let tile_mode = match brush.attribute("TileMode").unwrap_or("None") {
            "None" => "none",
            "Tile" => "tile",
            "FlipX" => "flip-x",
            "FlipY" => "flip-y",
            "FlipXY" => "flip-xy",
            _ => return Err("This XPS VisualBrush tile mode is unsupported".into()),
        };
        let viewbox = brush
            .attribute("Viewbox")
            .and_then(parse_vector_rect)
            .ok_or("An XPS VisualBrush needs a bounded absolute viewbox")?;
        let viewport = brush
            .attribute("Viewport")
            .and_then(parse_vector_rect)
            .ok_or("An XPS VisualBrush needs a bounded absolute viewport")?;
        let properties = brush
            .children()
            .filter(|node| node.is_element() && is_fixed_node(*node, "VisualBrush.Visual"))
            .collect::<Vec<_>>();
        if properties.len() > 1 || (properties.is_empty() == brush.attribute("Visual").is_none()) {
            return Err("An XPS VisualBrush needs one visual or resource reference".into());
        }
        if brush
            .children()
            .filter(|node| node.is_element())
            .any(|node| {
                !is_fixed_node(node, "VisualBrush.Visual")
                    && !is_fixed_node(node, "VisualBrush.Transform")
            })
        {
            return Err("An XPS VisualBrush has an unsupported child property".into());
        }
        let content = if let Some(reference) = brush.attribute("Visual") {
            let key = static_brush_resource_key(reference)
                .ok_or("An XPS VisualBrush has an invalid visual resource reference")?;
            let resource = brush_resource_scopes
                .iter()
                .rev()
                .find_map(|scope| scope.get(key))
                .cloned()
                .ok_or("An XPS VisualBrush visual resource is not defined on its page")?;
            match resource {
                BrushResource::Inline(visual, _) => {
                    let definition_scopes = xps_resource_definition_scopes(
                        visual,
                        page_path,
                        remote_dictionaries,
                        brush_resource_scopes,
                    )?;
                    xps_visual_brush_content(
                        visual,
                        page_path,
                        page_resources,
                        remote_dictionaries,
                        viewbox,
                        &definition_scopes,
                        brush_count,
                        image_resources,
                        visual_fonts,
                        nested_visual_brush_depth,
                    )?
                }
                BrushResource::Remote {
                    bytes,
                    part_path,
                    key,
                    ..
                } => {
                    let remote = parse_xml(&bytes)?;
                    if !is_fixed_node(remote.root_element(), "ResourceDictionary") {
                        return Err(
                            "An XPS visual resource part is not a resource dictionary".into()
                        );
                    }
                    let visual = remote
                        .root_element()
                        .children()
                        .filter(|node| node.is_element())
                        .find(|node| {
                            node.attribute((XPS_RESOURCE_KEY_NS, "Key"))
                                .or_else(|| node.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
                                == Some(key.as_str())
                        })
                        .ok_or("An XPS remote visual resource disappeared")?;
                    let definition_scope = xps_remote_resource_definition_scope(
                        remote.root_element(),
                        visual,
                        &bytes,
                        &part_path,
                    )?;
                    xps_visual_brush_content(
                        visual,
                        &part_path,
                        page_resources,
                        &HashMap::new(),
                        viewbox,
                        &[definition_scope],
                        brush_count,
                        image_resources,
                        visual_fonts,
                        nested_visual_brush_depth,
                    )?
                }
                BrushResource::Transform(_, _) => {
                    return Err("An XPS VisualBrush visual reference names a transform".into());
                }
                BrushResource::Unsupported(_) => {
                    return Err(
                        "An XPS VisualBrush visual reference has an unsupported type".into(),
                    );
                }
            }
        } else {
            let visuals = properties[0]
                .children()
                .filter(|node| node.is_element())
                .collect::<Vec<_>>();
            if visuals.len() != 1 {
                return Err("An XPS VisualBrush needs one supported visual".into());
            }
            xps_visual_brush_content(
                visuals[0],
                page_path,
                page_resources,
                remote_dictionaries,
                viewbox,
                brush_resource_scopes,
                brush_count,
                image_resources,
                visual_fonts,
                nested_visual_brush_depth,
            )?
        };
        let [viewbox_x, viewbox_y, viewbox_width, viewbox_height] = viewbox;
        let [viewport_x, viewport_y, viewport_width, viewport_height] = viewport;
        let scale_x = viewport_width / viewbox_width;
        let scale_y = viewport_height / viewbox_height;
        let transform = [
            scale_x,
            0.0,
            0.0,
            scale_y,
            viewport_x - viewbox_x * scale_x,
            viewport_y - viewbox_y * scale_y,
        ];
        if transform
            .iter()
            .any(|value| !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
        {
            return Err("An XPS VisualBrush mapping exceeds the coordinate limit".into());
        }
        let opacity = brush
            .attribute("Opacity")
            .map(parse_vector_number)
            .transpose()?;
        if opacity.is_some_and(|value| !(0.0..=1.0).contains(&value)) {
            return Err("An XPS VisualBrush has unsupported opacity".into());
        }
        let brush_transform = matrix_transform_with_resources(
            brush,
            Some("Transform"),
            Some("VisualBrush.Transform"),
            "An XPS visual brush",
            brush_resource_scopes,
        )?;
        return Ok(SvgBrush::Visual(VisualBrush {
            content,
            viewbox,
            viewport,
            tile_mode,
            opacity,
            transform: brush_transform,
        }));
    }
    if !is_fixed_node(brush, "ImageBrush") {
        return Err("This XPS resource brush is unsupported".into());
    }
    if brush
        .attribute("Stretch")
        .is_some_and(|stretch| stretch != "Fill")
        || brush.attribute("ViewportUnits") != Some("Absolute")
    {
        return Err("This XPS ImageBrush tile, viewbox, or stretch mode is unsupported".into());
    }
    let viewbox = brush
        .attribute("Viewbox")
        .ok_or("An XPS ImageBrush needs an absolute Viewbox")
        .and_then(|value| {
            if brush.attribute("ViewboxUnits") != Some("Absolute") {
                return Err("An XPS ImageBrush ViewboxUnits value must be Absolute".into());
            }
            parse_vector_rect(value).ok_or("An XPS ImageBrush has an invalid absolute viewbox")
        })?;
    let tile_mode = match brush.attribute("TileMode").unwrap_or("None") {
        "None" => "none",
        "Tile" => "tile",
        "FlipX" => "flip-x",
        "FlipY" => "flip-y",
        "FlipXY" => "flip-xy",
        _ => return Err("This XPS ImageBrush tile mode is unsupported".into()),
    };
    let source = brush
        .attribute("ImageSource")
        .ok_or("An XPS ImageBrush has no source")?;
    let resource = resolve_target(page_path, source)?;
    if !page_resources.iter().any(|path| path == &resource) {
        return Err("An XPS ImageBrush resource is not listed for its page".into());
    }
    let viewport = brush
        .attribute("Viewport")
        .and_then(parse_vector_rect)
        .ok_or("An XPS ImageBrush needs a bounded absolute viewport")?;
    let [viewport_x, viewport_y, viewport_width, viewport_height] = viewport;
    if !(viewport_x + viewport_width).is_finite()
        || !(viewport_y + viewport_height).is_finite()
        || (viewport_x + viewport_width).abs() > MAX_FIXED_PAGE_SIDE_UNITS
        || (viewport_y + viewport_height).abs() > MAX_FIXED_PAGE_SIDE_UNITS
    {
        return Err("An XPS ImageBrush viewport exceeds the drawing limit".into());
    }
    let key = if let Some((key, _)) = image_resources.iter().find(|(_, path)| *path == &resource) {
        key.to_owned()
    } else {
        let key = format!("xps-resource-{}", image_resources.len());
        image_resources.insert(key.clone(), resource);
        key
    };
    let opacity = brush
        .attribute("Opacity")
        .map(parse_vector_number)
        .transpose()?;
    if opacity.is_some_and(|value| !(0.0..=1.0).contains(&value)) {
        return Err("An XPS ImageBrush has unsupported opacity".into());
    }
    let transform = matrix_transform_with_resources(
        brush,
        Some("Transform"),
        Some("ImageBrush.Transform"),
        "XPS image brush",
        brush_resource_scopes,
    )?;
    Ok(SvgBrush::Image(ImageBrush {
        key,
        viewbox,
        viewport,
        tile_mode,
        opacity,
        transform,
    }))
}

fn xps_visual_brush_content(
    visual_node: Node<'_, '_>,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    viewbox: [f64; 4],
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<String> {
    if !is_fixed_node(visual_node, "Path")
        && !is_fixed_node(visual_node, "Canvas")
        && !is_fixed_node(visual_node, "Glyphs")
    {
        return Err("An XPS VisualBrush visual must be a Canvas, Path or Glyphs".into());
    }
    let mut path_count = 0;
    let mut element_count = 0;
    validate_xps_visual_brush_tree(visual_node, 0, &mut path_count, &mut element_count)?;
    if path_count == 0 {
        return Err("An XPS VisualBrush has no supported Path visual".into());
    }
    let mut content = String::with_capacity(512);
    if is_fixed_node(visual_node, "Path") {
        write_vector_path(
            visual_node,
            &mut content,
            page_path,
            page_resources,
            remote_dictionaries,
            viewbox,
            brush_resource_scopes,
            brush_count,
            image_resources,
            visual_fonts,
            visual_brush_depth,
        )?;
    } else if is_fixed_node(visual_node, "Canvas") {
        write_xps_visual_brush_canvas(
            visual_node,
            &mut content,
            page_path,
            page_resources,
            remote_dictionaries,
            viewbox,
            brush_resource_scopes,
            brush_count,
            image_resources,
            visual_fonts,
            visual_brush_depth,
        )?;
    } else {
        write_xps_visual_brush_glyphs(
            visual_node,
            &mut content,
            page_path,
            page_resources,
            remote_dictionaries,
            brush_resource_scopes,
            brush_count,
            image_resources,
            visual_fonts,
            visual_brush_depth,
        )?;
    }
    if content.len() > MAX_VECTOR_SVG_BYTES {
        return Err("An XPS VisualBrush exceeds the generated visual limit".into());
    }
    Ok(content)
}

fn validate_xps_visual_brush_tree(
    node: Node<'_, '_>,
    depth: usize,
    path_count: &mut usize,
    element_count: &mut usize,
) -> Result<()> {
    if depth > MAX_XPS_VISUAL_BRUSH_DEPTH {
        return Err("An XPS VisualBrush visual exceeds its nesting limit".into());
    }
    if !is_fixed_node(node, "Canvas")
        && !is_fixed_node(node, "Path")
        && !is_fixed_node(node, "Glyphs")
    {
        return Err("An XPS VisualBrush contains an unsupported visual element".into());
    }
    *element_count = (*element_count)
        .checked_add(1)
        .ok_or("An XPS VisualBrush element count overflows")?;
    if *element_count > MAX_XPS_VISUAL_BRUSH_ELEMENTS {
        return Err("An XPS VisualBrush has too many visual elements".into());
    }
    if is_fixed_node(node, "Canvas") {
        let children = node
            .children()
            .filter(|node| node.is_element())
            .collect::<Vec<_>>();
        for property in [
            "Canvas.Resources",
            "Canvas.RenderTransform",
            "Canvas.Clip",
            "Canvas.OpacityMask",
        ] {
            if children
                .iter()
                .filter(|child| is_fixed_node(**child, property))
                .count()
                > 1
            {
                return Err("An XPS VisualBrush Canvas repeats a property".into());
            }
        }
        validate_xps_visual_brush_effects(node, "Canvas.Clip", "Canvas.OpacityMask")?;
        for resources in children
            .iter()
            .copied()
            .filter(|child| is_fixed_node(*child, "Canvas.Resources"))
            .flat_map(|property| property.children().filter(|child| child.is_element()))
        {
            if !is_fixed_node(resources, "ResourceDictionary") {
                return Err(
                    "An XPS VisualBrush Canvas has an unsupported resource dictionary".into(),
                );
            }
        }
        for child in children {
            if is_fixed_node(child, "Canvas")
                || is_fixed_node(child, "Path")
                || is_fixed_node(child, "Glyphs")
            {
                validate_xps_visual_brush_tree(child, depth + 1, path_count, element_count)?;
            } else if ![
                "Canvas.Resources",
                "Canvas.RenderTransform",
                "Canvas.Clip",
                "Canvas.OpacityMask",
            ]
            .iter()
            .any(|name| is_fixed_node(child, name))
            {
                return Err("This XPS VisualBrush Canvas has an unsupported child".into());
            }
        }
        return Ok(());
    }

    if is_fixed_node(node, "Glyphs") {
        *path_count = (*path_count)
            .checked_add(1)
            .ok_or("An XPS VisualBrush glyph count overflows")?;
        if *path_count > MAX_XPS_VISUAL_BRUSH_PATHS {
            return Err("An XPS VisualBrush has too many drawable elements".into());
        }
        validate_xps_visual_brush_glyph(node)?;
        return Ok(());
    }

    *path_count = (*path_count)
        .checked_add(1)
        .ok_or("An XPS VisualBrush path count overflows")?;
    if *path_count > MAX_XPS_VISUAL_BRUSH_PATHS {
        return Err("An XPS VisualBrush has too many drawable elements".into());
    }
    let children = node
        .children()
        .filter(|node| node.is_element())
        .collect::<Vec<_>>();
    for property in [
        "Path.Data",
        "Path.Fill",
        "Path.Stroke",
        "Path.RenderTransform",
        "Path.GeometryTransform",
        "Path.Clip",
        "Path.OpacityMask",
    ] {
        if children
            .iter()
            .filter(|child| is_fixed_node(**child, property))
            .count()
            > 1
        {
            return Err("An XPS VisualBrush Path repeats a property".into());
        }
    }
    validate_xps_visual_brush_effects(node, "Path.Clip", "Path.OpacityMask")?;
    for child in children {
        if ![
            "Path.Data",
            "Path.Fill",
            "Path.Stroke",
            "Path.RenderTransform",
            "Path.GeometryTransform",
            "Path.Clip",
            "Path.OpacityMask",
        ]
        .iter()
        .any(|name| is_fixed_node(child, name))
        {
            return Err("This XPS VisualBrush Path has an unsupported property".into());
        }
        if is_fixed_node(child, "Path.Fill") || is_fixed_node(child, "Path.Stroke") {
            let brushes = child
                .children()
                .filter(|node| node.is_element())
                .collect::<Vec<_>>();
            if brushes.len() != 1
                || ![
                    "SolidColorBrush",
                    "LinearGradientBrush",
                    "RadialGradientBrush",
                    "ImageBrush",
                    "VisualBrush",
                ]
                .iter()
                .any(|name| is_fixed_node(brushes[0], name))
                || (is_fixed_node(brushes[0], "SolidColorBrush")
                    && brushes[0].children().any(|node| node.is_element()))
            {
                return Err("This XPS VisualBrush Path uses an unsupported brush".into());
            }
        }
    }
    Ok(())
}

fn validate_xps_visual_brush_glyph(glyph: Node<'_, '_>) -> Result<()> {
    let properties = glyph
        .children()
        .filter(|child| child.is_element())
        .collect::<Vec<_>>();
    for property in ["Glyphs.Fill", "Glyphs.Clip", "Glyphs.OpacityMask"] {
        if properties
            .iter()
            .filter(|child| is_fixed_node(**child, property))
            .count()
            > 1
        {
            return Err("An XPS VisualBrush Glyphs element repeats a property".into());
        }
    }
    if properties.iter().any(|child| {
        !["Glyphs.Fill", "Glyphs.Clip", "Glyphs.OpacityMask"]
            .iter()
            .any(|name| is_fixed_node(*child, name))
    }) {
        return Err("An XPS VisualBrush Glyphs element has an unsupported child".into());
    }
    if glyph.attribute("StyleSimulations").is_some_and(|style| {
        !matches!(
            style,
            "None" | "ItalicSimulation" | "BoldSimulation" | "BoldItalicSimulation"
        )
    }) {
        return Err("This XPS VisualBrush Glyphs style is unsupported".into());
    }
    let sideways = glyph_sideways(glyph)?;
    if sideways && !glyph_bidi_level(glyph)?.is_multiple_of(2) {
        return Err("An XPS VisualBrush sideways Glyphs run cannot be right-to-left".into());
    }
    validate_xps_visual_brush_effects(glyph, "Glyphs.Clip", "Glyphs.OpacityMask")?;
    let fill_properties = properties
        .iter()
        .filter(|child| is_fixed_node(**child, "Glyphs.Fill"))
        .copied()
        .collect::<Vec<_>>();
    if glyph.attribute("Fill").is_some() && !fill_properties.is_empty() {
        return Err("An XPS VisualBrush Glyphs run specifies its fill twice".into());
    }
    if let Some(fill) = glyph
        .attribute("Fill")
        .filter(|value| static_brush_resource_key(value).is_none())
    {
        xps_color(fill)?;
    }
    if let Some(property) = fill_properties.first() {
        let brushes = property
            .children()
            .filter(|child| child.is_element())
            .collect::<Vec<_>>();
        match brushes.as_slice() {
            [] if static_brush_resource_key(property.text().unwrap_or_default().trim())
                .is_some() => {}
            [brush]
                if [
                    "SolidColorBrush",
                    "LinearGradientBrush",
                    "RadialGradientBrush",
                    "ImageBrush",
                    "VisualBrush",
                ]
                .iter()
                .any(|name| is_fixed_node(*brush, name)) => {}
            _ => {
                return Err(
                    "An XPS VisualBrush Glyphs fill must contain one supported brush".into(),
                );
            }
        }
    }
    let text = xps_unicode_string(glyph.attribute("UnicodeString").unwrap_or_default());
    if text.is_empty() || text.chars().count() > MAX_GLYPHS {
        return Err("An XPS VisualBrush Glyphs run has invalid text".into());
    }
    Ok(())
}

#[derive(Default)]
struct SvgGlyphOutline {
    data: String,
    segments: usize,
    invalid: bool,
}

impl SvgGlyphOutline {
    fn append(&mut self, command: char, values: &[f32]) {
        self.segments += 1;
        if self.segments > 8192 || self.invalid {
            self.invalid = true;
            return;
        }
        if !self.data.is_empty() {
            self.data.push(' ');
        }
        if write!(self.data, "{command}").is_err() {
            self.invalid = true;
            return;
        }
        for value in values {
            if !value.is_finite() || value.abs() > 4096.0 {
                self.invalid = true;
                return;
            }
            if write!(self.data, " {value}").is_err() {
                self.invalid = true;
                return;
            }
        }
        if self.data.len() > MAX_VECTOR_PATH_BYTES {
            self.invalid = true;
        }
    }
}

impl OutlinePen for SvgGlyphOutline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.append('M', &[x, y]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.append('L', &[x, y]);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.append('Q', &[cx, cy, x, y]);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.append('C', &[cx0, cy0, cx1, cy1, x, y]);
    }

    fn close(&mut self) {
        self.append('Z', &[]);
    }
}

fn write_xps_visual_brush_glyphs(
    glyph: Node<'_, '_>,
    svg: &mut String,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<()> {
    let uri = glyph
        .attribute("FontUri")
        .ok_or("An XPS VisualBrush Glyphs run has no font URI")?;
    let (font_path, face_index) = xps_visual_font_resource(page_path, uri)?;
    if !page_resources.iter().any(|resource| resource == &font_path) {
        return Err("An XPS visual font is not listed as a page resource".into());
    }
    let font = visual_fonts
        .get(&format!("{font_path}#{face_index}"))
        .ok_or("An XPS VisualBrush font was not loaded from the package")?;
    let face = FontRef::from_index(&font.bytes, font.face_index)
        .map_err(|_| "An XPS VisualBrush font face is invalid")?;
    let em_size = finite_attribute(glyph, "FontRenderingEmSize")
        .filter(|size| (MIN_GLYPH_SIZE_UNITS..=MAX_GLYPH_SIZE_UNITS).contains(size))
        .ok_or("An XPS VisualBrush Glyphs run has an invalid em size")?;
    let (origin_x, origin_y) = (
        finite_attribute(glyph, "OriginX")
            .ok_or("An XPS VisualBrush Glyphs run has no X origin")?,
        finite_attribute(glyph, "OriginY")
            .ok_or("An XPS VisualBrush Glyphs run has no Y origin")?,
    );
    if origin_x.abs().max(origin_y.abs()) > MAX_TRANSFORMED_ORIGIN_UNITS {
        return Err("An XPS VisualBrush Glyphs origin exceeds the coordinate limit".into());
    }
    let text = xps_unicode_string(glyph.attribute("UnicodeString").unwrap_or_default());
    if text.is_empty() || text.chars().count() > MAX_GLYPHS {
        return Err("An XPS VisualBrush Glyphs run has invalid text".into());
    }
    let sideways = glyph_sideways(glyph)?;
    let bidi_level = glyph_bidi_level(glyph)?;
    if sideways && !bidi_level.is_multiple_of(2) {
        return Err("An XPS VisualBrush sideways Glyphs run cannot be right-to-left".into());
    }
    let style = glyph.attribute("StyleSimulations").unwrap_or("None");
    let bold = matches!(style, "BoldSimulation" | "BoldItalicSimulation");
    let italic = matches!(style, "ItalicSimulation" | "BoldItalicSimulation");
    let fill = xps_brush_with_visual_fonts(
        glyph,
        "Glyphs.Fill",
        "Fill",
        page_path,
        page_resources,
        remote_dictionaries,
        brush_resource_scopes,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )?
    .unwrap_or_else(|| {
        SvgBrush::Solid(SolidBrush {
            color: "#000000".to_owned(),
            opacity: None,
        })
    });
    let metrics = face.glyph_metrics(Size::new(em_size as f32), LocationRef::default());
    let vorg = if sideways {
        match xps_table_bytes(&face, b"VORG") {
            Some(table) => Some(
                XpsVorg::parse(table).ok_or("An XPS VisualBrush font has an invalid VORG table")?,
            ),
            None => None,
        }
    } else {
        None
    };
    let indices = glyph
        .attribute("Indices")
        .map(|value| parse_xps_indices(value, text))
        .transpose()?;
    let mut runs = Vec::<XpsVisualGlyph>::new();
    if let Some(indices) = indices.filter(|indices| !indices.is_empty()) {
        for entry in indices {
            let glyph_id = GlyphId::new(u32::from(
                entry
                    .glyph
                    .ok_or("An XPS visual glyph index has no explicit font glyph")?,
            ));
            let horizontal_advance = f64::from(
                metrics
                    .advance_width(glyph_id)
                    .ok_or("An XPS visual glyph index references a missing glyph")?,
            );
            let (default_advance, sideways_origin) = if sideways {
                let (center, top, advance) = xps_sideways_font_metrics(
                    &face,
                    glyph_id,
                    em_size,
                    horizontal_advance,
                    &metrics,
                    vorg.as_ref(),
                )
                .ok_or("An XPS VisualBrush font has unusable vertical metrics")?;
                (advance, Some((center, top)))
            } else {
                (horizontal_advance, None)
            };
            let (advance, u_offset, v_offset) =
                xps_directional_glyph_metrics(&entry, default_advance, em_size, bold, bidi_level);
            runs.push(XpsVisualGlyph {
                glyph: glyph_id,
                advance,
                u_offset,
                v_offset,
                sideways_origin,
            });
        }
    } else {
        let shaping_font = harfrust::FontRef::from_index(&font.bytes, font.face_index)
            .map_err(|_| "An XPS VisualBrush shaping font is invalid")?;
        let shaping_data = harfrust::ShaperData::new(&shaping_font);
        let shaper = shaping_data.shaper(&shaping_font).build();
        let mut buffer = harfrust::UnicodeBuffer::new();
        for (byte, character) in text.char_indices() {
            buffer.add(character, byte as u32);
        }
        buffer.set_direction(if bidi_level.is_multiple_of(2) {
            harfrust::Direction::LeftToRight
        } else {
            harfrust::Direction::RightToLeft
        });
        if let Some(language) = std::iter::once(glyph)
            .chain(glyph.ancestors())
            .find_map(|node| node.attribute(("http://www.w3.org/XML/1998/namespace", "lang")))
            .and_then(|language| language.parse::<harfrust::Language>().ok())
        {
            buffer.set_language(language);
        }
        buffer.guess_segment_properties();
        let shaped = shaper.shape(buffer, harfrust::ShapeOptions::new());
        if shaped.glyph_infos().len() > MAX_GLYPHS {
            return Err("An XPS VisualBrush shaping run has too many glyphs".into());
        }
        let units_per_em = f64::from(shaper.units_per_em());
        if !(16.0..=16_384.0).contains(&units_per_em) {
            return Err("An XPS VisualBrush font has invalid units per em".into());
        }
        let scale = em_size / units_per_em;
        for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            if info.glyph_id == 0 {
                return Err("An XPS VisualBrush font has no glyph for its Unicode text".into());
            }
            let glyph_id = GlyphId::new(info.glyph_id);
            let horizontal_advance = f64::from(
                metrics
                    .advance_width(glyph_id)
                    .ok_or("An XPS VisualBrush shaper returned a missing font glyph")?,
            );
            let (advance, sideways_origin) = if sideways {
                let (center, top, advance) = xps_sideways_font_metrics(
                    &face,
                    glyph_id,
                    em_size,
                    horizontal_advance,
                    &metrics,
                    vorg.as_ref(),
                )
                .ok_or("An XPS VisualBrush font has unusable vertical metrics")?;
                (
                    advance + if bold { em_size * 0.02 } else { 0.0 },
                    Some((center, top)),
                )
            } else {
                (
                    f64::from(position.x_advance).abs() * scale
                        + if bold { em_size * 0.02 } else { 0.0 },
                    None,
                )
            };
            let u_offset = f64::from(position.x_offset) * scale;
            let v_offset = f64::from(position.y_offset) * scale;
            if [advance, u_offset, v_offset]
                .iter()
                .any(|value| !value.is_finite() || value.abs() > MAX_TRANSFORMED_ORIGIN_UNITS)
            {
                return Err("An XPS VisualBrush shaper returned invalid glyph metrics".into());
            }
            runs.push(XpsVisualGlyph {
                glyph: glyph_id,
                advance,
                u_offset,
                v_offset,
                sideways_origin,
            });
        }
    }
    if runs.len() > MAX_GLYPHS {
        return Err("An XPS VisualBrush Glyphs run has too many glyphs".into());
    }

    let clip = write_clip_definition(
        glyph,
        "Glyphs.Clip",
        brush_resource_scopes,
        page_path,
        remote_dictionaries,
        svg,
        brush_count,
    )?;
    let direction = xps_bidi_advance_direction(bidi_level);
    let run_advance = runs.iter().map(|run| run.advance).sum::<f64>() * direction;
    let mut mask_left = origin_x.min(origin_x + run_advance) - em_size;
    let mut mask_right = origin_x.max(origin_x + run_advance) + em_size;
    let mut mask_top = origin_y - em_size * 2.0;
    let mut mask_bottom = origin_y + em_size * 2.0;
    let mut mask_cursor = 0.0;
    for run in &runs {
        let (sideways_center, sideways_top) = run.sideways_origin.unwrap_or_default();
        let x = origin_x + mask_cursor + run.u_offset + sideways_top;
        let y = origin_y - run.v_offset + sideways_center;
        if !x.is_finite() || !y.is_finite() || x.abs().max(y.abs()) > MAX_TRANSFORMED_ORIGIN_UNITS {
            return Err("An XPS visual glyph mask region exceeds the coordinate limit".into());
        }
        mask_left = mask_left.min(x - em_size);
        mask_right = mask_right.max(x + em_size);
        mask_top = mask_top.min(y - em_size);
        mask_bottom = mask_bottom.max(y + em_size);
        mask_cursor += run.advance * direction;
    }
    let mask_width = mask_right - mask_left;
    let mask_height = mask_bottom - mask_top;
    let mask = write_opacity_mask_definition(
        glyph,
        "Glyphs.OpacityMask",
        page_path,
        page_resources,
        remote_dictionaries,
        brush_resource_scopes,
        [mask_left, mask_top, mask_width, mask_height],
        svg,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )?;
    let fill = write_brush_definition(
        Some(fill),
        svg,
        [mask_left, mask_top, mask_width, mask_height],
        brush_count,
    )?
    .ok_or("An XPS VisualBrush Glyphs run has no supported fill")?;
    svg.push_str("<g");
    if let Some(clip) = clip {
        write!(svg, " clip-path=\"{clip}\"")?;
    }
    if let Some(mask) = mask {
        write!(svg, " mask=\"{mask}\"")?;
    }
    if let Some(opacity) = glyph.attribute("Opacity") {
        write_svg_opacity(svg, opacity)?;
    }
    svg.push('>');

    let dir = direction;
    let mut cursor = 0.0_f64;
    let glyphs = face.outline_glyphs();
    for run in runs {
        let outline_glyph = glyphs
            .get(run.glyph)
            .ok_or("An XPS visual font is missing a glyph outline")?;
        let mut outline = SvgGlyphOutline::default();
        outline_glyph
            .draw(
                DrawSettings::unhinted(Size::new(1.0), LocationRef::default()),
                &mut outline,
            )
            .map_err(|_| "An XPS visual font glyph outline is invalid")?;
        if outline.invalid {
            return Err("An XPS visual font glyph outline exceeds its complexity limit".into());
        }
        if !outline.data.is_empty() {
            let (sideways_center, sideways_top) = run.sideways_origin.unwrap_or_default();
            let x = origin_x + cursor + run.u_offset + sideways_top;
            let y = origin_y - run.v_offset + sideways_center;
            if !x.is_finite()
                || !y.is_finite()
                || x.abs().max(y.abs()) > MAX_TRANSFORMED_ORIGIN_UNITS
            {
                return Err("An XPS visual glyph position exceeds the coordinate limit".into());
            }
            let shear = if italic {
                20.0_f64.to_radians().tan()
            } else {
                0.0
            };
            let skew = -em_size * shear;
            if sideways {
                write!(
                    svg,
                    "<path d=\"{}\" transform=\"matrix(0,-{em_size},{em_size},{},{x},{y})\" fill=\"",
                    outline.data,
                    if italic { -skew } else { 0.0 }
                )?;
            } else {
                write!(
                    svg,
                    "<path d=\"{}\" transform=\"matrix({em_size},0,{skew},-{em_size},{x},{y})\" fill=\"",
                    outline.data
                )?;
            }
            escape_svg_attribute(fill.paint(), svg);
            svg.push('"');
            if let Some(opacity) = fill.opacity() {
                write!(svg, " fill-opacity=\"{opacity}\"")?;
            }
            if bold {
                svg.push_str(" stroke=\"");
                escape_svg_attribute(fill.paint(), svg);
                svg.push_str("\" stroke-width=\"0.04\"");
                if let Some(opacity) = fill.opacity() {
                    write!(svg, " stroke-opacity=\"{opacity}\"")?;
                }
                svg.push_str(" stroke-linejoin=\"round\"");
            }
            svg.push_str("/>");
            if svg.len() > MAX_VECTOR_SVG_BYTES {
                return Err("An XPS VisualBrush Glyphs visual exceeds the SVG output limit".into());
            }
        }
        cursor += run.advance * dir;
        if !cursor.is_finite() || cursor.abs() > MAX_TRANSFORMED_ORIGIN_UNITS {
            return Err("An XPS visual glyph run exceeds the coordinate limit".into());
        }
    }
    svg.push_str("</g>");
    if svg.len() > MAX_VECTOR_SVG_BYTES {
        return Err("An XPS VisualBrush Glyphs visual exceeds the SVG output limit".into());
    }
    Ok(())
}

fn validate_xps_visual_brush_effects(
    node: Node<'_, '_>,
    clip_property: &str,
    opacity_mask_property: &str,
) -> Result<()> {
    let property = |name: &str| {
        node.children()
            .filter(|child| child.is_element() && is_fixed_node(*child, name))
            .collect::<Vec<_>>()
    };
    let clips = property(clip_property);
    let masks = property(opacity_mask_property);
    if clips.len() > 1 || masks.len() > 1 {
        return Err("An XPS VisualBrush visual repeats a clip or opacity mask".into());
    }
    if node.attribute("Clip").is_some() && !clips.is_empty() {
        return Err("An XPS VisualBrush visual specifies its clip twice".into());
    }
    if let Some(value) = node.attribute("Clip")
        && static_brush_resource_key(value).is_none()
    {
        xps_path_data(value)?;
    }
    if node.attribute("OpacityMask").is_some() && !masks.is_empty() {
        return Err("An XPS VisualBrush visual specifies its opacity mask twice".into());
    }
    if let Some(value) = node.attribute("OpacityMask") {
        if static_brush_resource_key(value).is_none() {
            xps_color(value)?;
        }
    }
    if let Some(property) = masks.first() {
        let brushes = property
            .children()
            .filter(|child| child.is_element())
            .collect::<Vec<_>>();
        let static_resource = brushes.is_empty()
            && static_brush_resource_key(property.text().unwrap_or_default().trim()).is_some();
        if !static_resource
            && (brushes.len() != 1
                || ![
                    "SolidColorBrush",
                    "LinearGradientBrush",
                    "RadialGradientBrush",
                    "ImageBrush",
                    "VisualBrush",
                ]
                .iter()
                .any(|name| is_fixed_node(brushes[0], name)))
        {
            return Err("An XPS VisualBrush opacity mask has an unsupported brush type".into());
        }
        if brushes
            .first()
            .is_some_and(|brush| is_fixed_node(*brush, "SolidColorBrush"))
        {
            if brushes[0].children().any(|child| child.is_element()) {
                return Err("An XPS VisualBrush solid opacity mask has child elements".into());
            }
            let color = brushes[0]
                .attribute("Color")
                .ok_or("An XPS VisualBrush opacity mask has no color")?;
            xps_color(color)?;
            if let Some(opacity) = brushes[0].attribute("Opacity") {
                let opacity = parse_vector_number(opacity)?;
                if !(0.0..=1.0).contains(&opacity) {
                    return Err("An XPS VisualBrush opacity mask has invalid opacity".into());
                }
            }
        }
    }
    Ok(())
}

fn write_xps_visual_brush_canvas(
    canvas: Node<'_, '_>,
    svg: &mut String,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    pattern_region: [f64; 4],
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<()> {
    let mut scopes = brush_resource_scopes.to_vec();
    let mut node_count = 0;
    scopes.push(element_brush_resources(
        canvas,
        "Canvas.Resources",
        page_path,
        remote_dictionaries,
    )?);
    let clip = write_clip_definition(
        canvas,
        "Canvas.Clip",
        &scopes,
        page_path,
        remote_dictionaries,
        svg,
        brush_count,
    )?;
    let mask = write_opacity_mask_definition(
        canvas,
        "Canvas.OpacityMask",
        page_path,
        page_resources,
        remote_dictionaries,
        &scopes,
        pattern_region,
        svg,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )?;
    svg.push_str("<g");
    if let Some(matrix) = matrix_transform_with_resources(
        canvas,
        Some("RenderTransform"),
        Some("Canvas.RenderTransform"),
        "An XPS VisualBrush Canvas",
        &scopes,
    )? {
        write_svg_transform(svg, matrix)?;
    }
    if let Some(clip) = clip {
        write!(svg, " clip-path=\"{clip}\"")?;
    }
    if let Some(mask) = mask {
        write!(svg, " mask=\"{mask}\"")?;
    }
    if let Some(opacity) = canvas.attribute("Opacity") {
        write_svg_opacity(svg, opacity)?;
    }
    svg.push('>');
    write_vector_children(
        canvas,
        svg,
        &mut node_count,
        page_path,
        page_resources,
        remote_dictionaries,
        pattern_region,
        &mut scopes,
        brush_count,
        image_resources,
        visual_fonts,
        true,
        visual_brush_depth,
    )?;
    svg.push_str("</g>");
    scopes.pop().ok_or("An XPS resource scope was lost")?;
    Ok(())
}

fn linear_gradient_transform(
    brush: Node<'_, '_>,
    resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<Option<[f64; 6]>> {
    matrix_transform_with_resources(
        brush,
        Some("Transform"),
        Some("LinearGradientBrush.Transform"),
        "XPS linear gradient",
        resource_scopes,
    )
}

fn radial_gradient_transform(
    brush: Node<'_, '_>,
    center: [f64; 2],
    radius_x: f32,
    radius_y: f32,
    resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<[f64; 6]> {
    let transform = matrix_transform_with_resources(
        brush,
        Some("Transform"),
        Some("RadialGradientBrush.Transform"),
        "XPS radial gradient",
        resource_scopes,
    )?
    .unwrap_or(IDENTITY_MATRIX);
    let ellipse = [
        f64::from(radius_x),
        0.0,
        0.0,
        f64::from(radius_y),
        center[0],
        center[1],
    ];
    let combined = compose_transform(transform, ellipse);
    if combined
        .iter()
        .any(|value| !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
    {
        return Err("An XPS radial gradient transform exceeds the coordinate limit".into());
    }
    Ok(combined)
}

fn xps_gradient_stops(
    brush: Node<'_, '_>,
    stops_property_name: &str,
    transform_property_name: &str,
    kind: &str,
    sc_rgb_interpolation: bool,
) -> Result<Vec<(f64, String)>> {
    let mut raw_stops = Vec::new();
    let mut last_offset = 0.0;
    let mut found_stops = false;
    for child in brush.children().filter(|node| node.is_element()) {
        if is_fixed_node(child, transform_property_name) {
            continue;
        }
        if !is_fixed_node(child, stops_property_name) {
            return Err(format!("An XPS {kind} gradient has an unsupported property").into());
        }
        if found_stops {
            return Err(format!("An XPS {kind} gradient has duplicate stop collections").into());
        }
        found_stops = true;
        for stop in child.children().filter(|node| node.is_element()) {
            if !is_fixed_node(stop, "GradientStop") || raw_stops.len() >= 128 {
                return Err(format!(
                    "An XPS {kind} gradient has an unsupported or oversized stop list"
                )
                .into());
            }
            let offset = stop
                .attribute("Offset")
                .and_then(|value| value.trim().parse::<f64>().ok())
                .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
                .ok_or("An XPS gradient stop has an invalid offset")?;
            if !raw_stops.is_empty() && offset < last_offset {
                return Err(format!("An XPS {kind} gradient has unordered stops").into());
            }
            let color = stop
                .attribute("Color")
                .ok_or("An XPS gradient stop has no color")?;
            raw_stops.push((offset, color.to_owned()));
            last_offset = offset;
        }
    }
    if !found_stops || raw_stops.len() < 2 {
        return Err(format!("An XPS {kind} gradient must have at least two stops").into());
    }
    if !sc_rgb_interpolation {
        return raw_stops
            .into_iter()
            .map(|(offset, color)| Ok((offset, xps_color(&color)?)))
            .collect();
    }

    let linear_stops = raw_stops
        .iter()
        .map(|(offset, color)| Ok((*offset, xps_color_to_linear(color)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut stops = vec![(
        linear_stops[0].0,
        xps_linear_color_to_srgb(linear_stops[0].1),
    )];
    for pair in linear_stops.windows(2) {
        append_scrgb_gradient_interval(pair[0].0, pair[1].0, pair[0].1, pair[1].1, 0, &mut stops)?;
    }
    Ok(stops)
}

fn xps_color_to_linear(value: &str) -> Result<[f64; 4]> {
    if let Some(sc_rgb) = value.strip_prefix("sc#") {
        return xps_scrgb_color_components(sc_rgb);
    }
    let hex = value
        .strip_prefix('#')
        .ok_or("XPS colors must use bounded hexadecimal or scRGB syntax")?;
    let (alpha, rgb) = match hex.len() {
        6 if hex.bytes().all(|byte| byte.is_ascii_hexdigit()) => (u8::MAX, hex),
        8 if hex.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            (u8::from_str_radix(&hex[..2], 16)?, &hex[2..])
        }
        _ => return Err("An XPS gradient stop color is unsupported".into()),
    };
    let to_linear = |byte| {
        let srgb = f64::from(byte) / 255.0;
        if srgb <= 0.04045 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    };
    Ok([
        to_linear(u8::from_str_radix(&rgb[..2], 16)?),
        to_linear(u8::from_str_radix(&rgb[2..4], 16)?),
        to_linear(u8::from_str_radix(&rgb[4..6], 16)?),
        f64::from(alpha) / 255.0,
    ])
}

fn xps_scrgb_color_components(value: &str) -> Result<[f64; 4]> {
    let value = value.trim();
    if value.len() > MAX_XPS_SCRGB_COLOR_BYTES {
        return Err("An XPS scRGB color exceeds its byte limit".into());
    }
    let mut values = [0.0; 4];
    let mut count = 0;
    for part in value.split(',') {
        if count == values.len() {
            return Err("An XPS scRGB color has too many components".into());
        }
        values[count] = parse_xps_color_float(part)
            .ok_or("An XPS scRGB color has an invalid numeric component")?;
        count += 1;
    }
    if count != 3 && count != 4 {
        return Err("An XPS scRGB color must have three or four components".into());
    }
    let (alpha, rgb) = if count == 3 {
        (1.0, values)
    } else {
        (
            values[0].clamp(0.0, 1.0),
            [values[1], values[2], values[3], 0.0],
        )
    };
    Ok([
        rgb[0].clamp(XPS_SCRGB_CHANNEL_MIN, XPS_SCRGB_CHANNEL_MAX),
        rgb[1].clamp(XPS_SCRGB_CHANNEL_MIN, XPS_SCRGB_CHANNEL_MAX),
        rgb[2].clamp(XPS_SCRGB_CHANNEL_MIN, XPS_SCRGB_CHANNEL_MAX),
        alpha,
    ])
}

fn parse_xps_color_float(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() || value.len() > MAX_XPS_COLOR_COMPONENT_BYTES {
        return None;
    }
    let unsigned = value
        .strip_prefix('-')
        .or_else(|| value.strip_prefix('+'))
        .unwrap_or(value);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || (unsigned.contains('.') && fraction.is_empty())
    {
        return None;
    }
    let number = value.parse::<f64>().ok()?;
    number.is_finite().then_some(number)
}

fn xps_linear_to_srgb_components(linear: [f64; 4]) -> [f64; 4] {
    let to_srgb = |channel: f64| {
        if channel <= 0.0031308 {
            channel * 12.92
        } else {
            1.055 * channel.powf(1.0 / 2.4) - 0.055
        }
    };
    [
        to_srgb(linear[0]).clamp(0.0, 1.0),
        to_srgb(linear[1]).clamp(0.0, 1.0),
        to_srgb(linear[2]).clamp(0.0, 1.0),
        linear[3].clamp(0.0, 1.0),
    ]
}

fn xps_linear_color_to_srgb(linear: [f64; 4]) -> String {
    let srgb = xps_linear_to_srgb_components(linear);
    format!(
        "rgba({},{},{},{:.6})",
        (srgb[0] * 255.0).round() as u8,
        (srgb[1] * 255.0).round() as u8,
        (srgb[2] * 255.0).round() as u8,
        srgb[3],
    )
}

fn append_scrgb_gradient_interval(
    start_offset: f64,
    end_offset: f64,
    start: [f64; 4],
    end: [f64; 4],
    depth: usize,
    output: &mut Vec<(f64, String)>,
) -> Result<()> {
    if start_offset == end_offset {
        if output.len() >= MAX_XPS_SCRGB_GRADIENT_STOPS {
            return Err("An XPS scRGB gradient exceeds its generated-stop limit".into());
        }
        output.push((end_offset, xps_linear_color_to_srgb(end)));
        return Ok(());
    }

    let start_srgb = xps_linear_to_srgb_components(start);
    let end_srgb = xps_linear_to_srgb_components(end);
    let mut max_error = 0.0f64;
    for fraction in [0.25, 0.5, 0.75] {
        let actual_linear: [f64; 4] =
            std::array::from_fn(|i| start[i] + (end[i] - start[i]) * fraction);
        let actual_srgb = xps_linear_to_srgb_components(actual_linear);
        for channel in 0..3 {
            let start_encoded = (start_srgb[channel] * 255.0).round() / 255.0 * start_srgb[3];
            let end_encoded = (end_srgb[channel] * 255.0).round() / 255.0 * end_srgb[3];
            let approximation = start_encoded + (end_encoded - start_encoded) * fraction;
            let actual_encoded = (actual_srgb[channel] * 255.0).round() / 255.0 * actual_srgb[3];
            max_error = max_error.max((actual_encoded - approximation).abs());
        }
    }

    if max_error <= 0.5 / 255.0 {
        if output.len() >= MAX_XPS_SCRGB_GRADIENT_STOPS {
            return Err("An XPS scRGB gradient exceeds its generated-stop limit".into());
        }
        output.push((end_offset, xps_linear_color_to_srgb(end)));
        return Ok(());
    }
    if depth >= 12 {
        return Err("An XPS scRGB gradient exceeds its interpolation precision limit".into());
    }

    let midpoint_offset = start_offset + (end_offset - start_offset) * 0.5;
    let midpoint = std::array::from_fn(|i| (start[i] + end[i]) * 0.5);
    append_scrgb_gradient_interval(
        start_offset,
        midpoint_offset,
        start,
        midpoint,
        depth + 1,
        output,
    )?;
    append_scrgb_gradient_interval(
        midpoint_offset,
        end_offset,
        midpoint,
        end,
        depth + 1,
        output,
    )
}

fn matrix_transform(
    node: Node<'_, '_>,
    attribute_name: Option<&str>,
    property_name: Option<&str>,
    label: &str,
) -> Result<Option<[f64; 6]>> {
    matrix_transform_with_resources(node, attribute_name, property_name, label, &[])
}

fn matrix_transform_with_resources(
    node: Node<'_, '_>,
    attribute_name: Option<&str>,
    property_name: Option<&str>,
    label: &str,
    resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<Option<[f64; 6]>> {
    let properties = property_name.map_or_else(Vec::new, |name| {
        node.children()
            .filter(|child| child.is_element() && is_fixed_node(*child, name))
            .collect::<Vec<_>>()
    });
    if properties.len() > 1 {
        return Err(format!("{label} has duplicate transform properties").into());
    }
    let property = properties.first().copied();
    let attribute = attribute_name.and_then(|name| node.attribute(name));
    if attribute.is_some() && property.is_some() {
        return Err(format!("{label} has two transform forms").into());
    }
    let matrix = if let Some(value) = attribute {
        if let Some(key) = static_brush_resource_key(value) {
            let resource = resource_scopes
                .iter()
                .rev()
                .find_map(|scope| scope.get(key))
                .ok_or_else(|| {
                    format!("{label} refers to a transform resource not defined on its page")
                })?;
            match resource {
                BrushResource::Transform(matrix, _) => Some(*matrix),
                BrushResource::Unsupported(_) => {
                    return Err(
                        format!("{label} refers to an unsupported transform resource").into(),
                    );
                }
                BrushResource::Inline(_, _) | BrushResource::Remote { .. } => {
                    return Err(format!("{label} resource is not a transform").into());
                }
            }
        } else {
            Some(parse_matrix(value).ok_or_else(|| format!("{label} has an invalid transform"))?)
        }
    } else if let Some(property) = property {
        let transforms = property
            .children()
            .filter(|child| child.is_element())
            .collect::<Vec<_>>();
        if transforms.len() != 1 {
            return Err(format!("{label} transform property must contain one transform").into());
        }
        let mut node_count = 0;
        Some(transform_node_matrix(transforms[0], 0, &mut node_count)?)
    } else {
        None
    };
    if matrix.is_some_and(|matrix| {
        matrix
            .iter()
            .any(|value| value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
    }) {
        return Err(format!("{label} transform exceeds the coordinate limit").into());
    }
    Ok(matrix)
}

fn transform_node_matrix(
    transform: Node<'_, '_>,
    depth: usize,
    node_count: &mut usize,
) -> Result<[f64; 6]> {
    *node_count += 1;
    if depth > 8 || *node_count > MAX_TRANSFORM_NODES {
        return Err("An XPS transform group exceeds its complexity limit".into());
    }
    let number = |name: &str, fallback: f64| -> Result<f64> {
        let value = transform
            .attribute(name)
            .map(|value| value.trim().parse::<f64>())
            .transpose()
            .map_err(|_| "An XPS transform has an invalid number")?
            .unwrap_or(fallback);
        if !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS {
            return Err("An XPS transform exceeds the coordinate limit".into());
        }
        Ok(value)
    };
    let centered = |linear: [f64; 4], center_x: f64, center_y: f64| {
        [
            linear[0],
            linear[1],
            linear[2],
            linear[3],
            center_x - linear[0] * center_x - linear[2] * center_y,
            center_y - linear[1] * center_x - linear[3] * center_y,
        ]
    };
    let matrix = if is_fixed_node(transform, "MatrixTransform") {
        let value = transform
            .attribute("Matrix")
            .ok_or("An XPS matrix transform has no matrix")?;
        parse_matrix(value).ok_or("An XPS matrix transform has an invalid matrix")?
    } else if is_fixed_node(transform, "TranslateTransform") {
        [1.0, 0.0, 0.0, 1.0, number("X", 0.0)?, number("Y", 0.0)?]
    } else if is_fixed_node(transform, "ScaleTransform") {
        let x = number("ScaleX", 1.0)?;
        let y = number("ScaleY", 1.0)?;
        centered(
            [x, 0.0, 0.0, y],
            number("CenterX", 0.0)?,
            number("CenterY", 0.0)?,
        )
    } else if is_fixed_node(transform, "RotateTransform") {
        let radians = number("Angle", 0.0)?.to_radians();
        let (sin, cos) = radians.sin_cos();
        centered(
            [cos, sin, -sin, cos],
            number("CenterX", 0.0)?,
            number("CenterY", 0.0)?,
        )
    } else if is_fixed_node(transform, "SkewTransform") {
        let tangent_x = number("AngleX", 0.0)?.to_radians().tan();
        let tangent_y = number("AngleY", 0.0)?.to_radians().tan();
        if !tangent_x.is_finite()
            || !tangent_y.is_finite()
            || tangent_x.abs() > MAX_FIXED_PAGE_SIDE_UNITS
            || tangent_y.abs() > MAX_FIXED_PAGE_SIDE_UNITS
        {
            return Err("An XPS skew transform exceeds the coordinate limit".into());
        }
        centered(
            [1.0, tangent_y, tangent_x, 1.0],
            number("CenterX", 0.0)?,
            number("CenterY", 0.0)?,
        )
    } else if is_fixed_node(transform, "CompositeTransform") {
        if transform.children().any(|child| child.is_element()) {
            return Err("An XPS composite transform cannot contain child transforms".into());
        }
        let center_x = number("CenterX", 0.0)?;
        let center_y = number("CenterY", 0.0)?;
        let scale = centered(
            [number("ScaleX", 1.0)?, 0.0, 0.0, number("ScaleY", 1.0)?],
            center_x,
            center_y,
        );
        let skew_x = number("SkewX", 0.0)?.to_radians().tan();
        let skew_y = number("SkewY", 0.0)?.to_radians().tan();
        if !skew_x.is_finite()
            || !skew_y.is_finite()
            || skew_x.abs() > MAX_FIXED_PAGE_SIDE_UNITS
            || skew_y.abs() > MAX_FIXED_PAGE_SIDE_UNITS
        {
            return Err("An XPS composite skew exceeds the coordinate limit".into());
        }
        let skew = centered([1.0, skew_y, skew_x, 1.0], center_x, center_y);
        let radians = number("Rotation", 0.0)?.to_radians();
        let (sin, cos) = radians.sin_cos();
        let rotate = centered([cos, sin, -sin, cos], center_x, center_y);
        let translate = [
            1.0,
            0.0,
            0.0,
            1.0,
            number("TranslateX", 0.0)?,
            number("TranslateY", 0.0)?,
        ];
        [skew, rotate, translate].into_iter().try_fold(
            scale,
            |combined, local| -> Result<[f64; 6]> {
                let next = compose_transform(local, combined);
                check_transform_matrix(next)?;
                Ok(next)
            },
        )?
    } else if is_fixed_node(transform, "TransformGroup") {
        let mut children = Vec::new();
        let mut found_collection = false;
        for child in transform.children().filter(|child| child.is_element()) {
            if is_fixed_node(child, "TransformGroup.Children") {
                if found_collection {
                    return Err("An XPS transform group repeats its children property".into());
                }
                found_collection = true;
                children.extend(child.children().filter(|nested| nested.is_element()));
            } else if is_transform_node(child) {
                children.push(child);
            } else {
                return Err("An XPS transform group contains an unsupported property".into());
            }
        }
        if children.len() > MAX_TRANSFORM_NODES {
            return Err("An XPS transform group exceeds its complexity limit".into());
        }
        let mut combined = IDENTITY_MATRIX;
        for child in children {
            let local = transform_node_matrix(child, depth + 1, node_count)?;
            combined = compose_transform(local, combined);
            check_transform_matrix(combined)?;
        }
        combined
    } else {
        return Err("An XPS transform type is unsupported".into());
    };
    check_transform_matrix(matrix)?;
    Ok(matrix)
}

fn check_transform_matrix(matrix: [f64; 6]) -> Result<()> {
    if matrix
        .iter()
        .any(|value| !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
    {
        return Err("An XPS transform exceeds the coordinate limit".into());
    }
    Ok(())
}

fn is_transform_node(node: Node<'_, '_>) -> bool {
    [
        "MatrixTransform",
        "TranslateTransform",
        "ScaleTransform",
        "RotateTransform",
        "SkewTransform",
        "CompositeTransform",
        "TransformGroup",
    ]
    .iter()
    .any(|name| is_fixed_node(node, name))
}

enum SvgBrush {
    Solid(SolidBrush),
    Image(ImageBrush),
    Visual(VisualBrush),
    LinearGradient(LinearGradientBrush),
    RadialGradient(RadialGradientBrush),
    Pattern { id: String, opacity: Option<f32> },
}

impl SvgBrush {
    fn paint(&self) -> &str {
        match self {
            Self::Solid(brush) => brush.color.as_str(),
            Self::Pattern { id, .. } => id.as_str(),
            Self::Image(_)
            | Self::Visual(_)
            | Self::LinearGradient(_)
            | Self::RadialGradient(_) => "none",
        }
    }

    fn opacity(&self) -> Option<f32> {
        match self {
            Self::Solid(brush) => brush.opacity,
            Self::Pattern { opacity, .. } => *opacity,
            Self::Image(brush) => brush.opacity,
            Self::Visual(brush) => brush.opacity,
            Self::LinearGradient(brush) => brush.opacity,
            Self::RadialGradient(brush) => brush.opacity,
        }
    }
}

fn write_brush_definition(
    brush: Option<SvgBrush>,
    svg: &mut String,
    region: [f64; 4],
    brush_count: &mut usize,
) -> Result<Option<SvgBrush>> {
    let Some(brush) = brush else {
        return Ok(None);
    };
    match brush {
        SvgBrush::LinearGradient(brush) => {
            let index = next_brush_index(brush_count)?;
            let id = format!("xps-gradient-brush-{index}");
            write!(
                svg,
                "<defs><linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" spreadMethod=\"{}\"",
                brush.start[0], brush.start[1], brush.end[0], brush.end[1], brush.spread
            )?;
            if let Some(transform) = brush.transform {
                write!(
                    svg,
                    " gradientTransform=\"matrix({},{},{},{},{},{})\"",
                    transform[0],
                    transform[1],
                    transform[2],
                    transform[3],
                    transform[4],
                    transform[5]
                )?;
            }
            svg.push('>');
            for (offset, color) in brush.stops {
                write!(svg, "<stop offset=\"{offset}\" stop-color=\"{color}\"")?;
                if let Some(opacity) = brush.opacity {
                    write!(svg, " stop-opacity=\"{opacity}\"")?;
                }
                svg.push_str("/>");
            }
            svg.push_str("</linearGradient></defs>");
            Ok(Some(SvgBrush::Pattern {
                id: format!("url(#{id})"),
                opacity: None,
            }))
        }
        SvgBrush::RadialGradient(brush) => {
            let index = next_brush_index(brush_count)?;
            let id = format!("xps-radial-gradient-brush-{index}");
            write!(
                svg,
                "<defs><radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"0\" cy=\"0\" r=\"1\" fx=\"{}\" fy=\"{}\" spreadMethod=\"{}\" gradientTransform=\"matrix({},{},{},{},{},{})\">",
                brush.focus[0],
                brush.focus[1],
                brush.spread,
                brush.transform[0],
                brush.transform[1],
                brush.transform[2],
                brush.transform[3],
                brush.transform[4],
                brush.transform[5],
            )?;
            for (offset, color) in brush.stops {
                write!(svg, "<stop offset=\"{offset}\" stop-color=\"{color}\"")?;
                if let Some(opacity) = brush.opacity {
                    write!(svg, " stop-opacity=\"{opacity}\"")?;
                }
                svg.push_str("/>");
            }
            svg.push_str("</radialGradient></defs>");
            Ok(Some(SvgBrush::Pattern {
                id: format!("url(#{id})"),
                opacity: None,
            }))
        }
        SvgBrush::Image(brush) => {
            let index = next_brush_index(brush_count)?;
            let id = format!("xps-image-brush-{index}");
            let clip_id = format!("xps-image-brush-clip-{index}");
            let [region_x, region_y, region_width, region_height] = region;
            let [image_x, image_y, image_width, image_height] = brush.viewport;
            let flip_x = matches!(brush.tile_mode, "flip-x" | "flip-xy");
            let flip_y = matches!(brush.tile_mode, "flip-y" | "flip-xy");
            let (x, y, width, height) = if brush.tile_mode == "none" {
                (region_x, region_y, region_width, region_height)
            } else {
                (
                    image_x,
                    image_y,
                    image_width * if flip_x { 2.0 } else { 1.0 },
                    image_height * if flip_y { 2.0 } else { 1.0 },
                )
            };
            if ![x, y, width, height]
                .iter()
                .all(|value| value.is_finite() && value.abs() <= MAX_FIXED_PAGE_SIDE_UNITS)
                || width <= 0.0
                || height <= 0.0
                || !(x + width).is_finite()
                || !(y + height).is_finite()
                || (x + width).abs() > MAX_FIXED_PAGE_SIDE_UNITS
                || (y + height).abs() > MAX_FIXED_PAGE_SIDE_UNITS
            {
                return Err("An XPS ImageBrush exceeds the visible-page bounds".into());
            }
            write!(
                svg,
                "<defs><pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" patternContentUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\"",
            )?;
            if let Some(transform) = brush.transform {
                write!(
                    svg,
                    " patternTransform=\"matrix({},{},{},{},{},{})\"",
                    transform[0],
                    transform[1],
                    transform[2],
                    transform[3],
                    transform[4],
                    transform[5],
                )?;
            }
            svg.push('>');
            write!(
                svg,
                "<defs><clipPath id=\"{clip_id}\" clipPathUnits=\"userSpaceOnUse\"><path d=\"M {image_x} {image_y} H {} V {} H {image_x} Z\"/></clipPath></defs>",
                image_x + image_width,
                image_y + image_height,
            )?;
            write_xps_image_brush_tile(svg, &brush, &clip_id, None)?;
            if flip_x {
                write_xps_image_brush_tile(
                    svg,
                    &brush,
                    &clip_id,
                    Some([-1.0, 0.0, 0.0, 1.0, 2.0 * (image_x + image_width), 0.0]),
                )?;
            }
            if flip_y {
                write_xps_image_brush_tile(
                    svg,
                    &brush,
                    &clip_id,
                    Some([1.0, 0.0, 0.0, -1.0, 0.0, 2.0 * (image_y + image_height)]),
                )?;
            }
            if flip_x && flip_y {
                write_xps_image_brush_tile(
                    svg,
                    &brush,
                    &clip_id,
                    Some([
                        -1.0,
                        0.0,
                        0.0,
                        -1.0,
                        2.0 * (image_x + image_width),
                        2.0 * (image_y + image_height),
                    ]),
                )?;
            }
            svg.push_str("</pattern></defs>");
            Ok(Some(SvgBrush::Pattern {
                id: format!("url(#{id})"),
                opacity: None,
            }))
        }
        SvgBrush::Visual(brush) => {
            let index = next_brush_index(brush_count)?;
            let pattern_id = format!("xps-visual-brush-{index}");
            let clip_id = format!("xps-visual-brush-clip-{index}");
            let [region_x, region_y, region_width, region_height] = region;
            let [viewbox_x, viewbox_y, viewbox_width, viewbox_height] = brush.viewbox;
            let [viewport_x, viewport_y, viewport_width, viewport_height] = brush.viewport;
            let flip_x = matches!(brush.tile_mode, "flip-x" | "flip-xy");
            let flip_y = matches!(brush.tile_mode, "flip-y" | "flip-xy");
            let (x, y, width, height) = if brush.tile_mode == "none" {
                (region_x, region_y, region_width, region_height)
            } else {
                (
                    viewport_x,
                    viewport_y,
                    viewport_width * if flip_x { 2.0 } else { 1.0 },
                    viewport_height * if flip_y { 2.0 } else { 1.0 },
                )
            };
            if ![x, y, width, height]
                .iter()
                .all(|value| value.is_finite() && value.abs() <= MAX_FIXED_PAGE_SIDE_UNITS)
                || width <= 0.0
                || height <= 0.0
            {
                return Err("An XPS VisualBrush exceeds the visible-page bounds".into());
            }
            let scale_x = viewport_width / viewbox_width;
            let scale_y = viewport_height / viewbox_height;
            let translate_x = viewport_x - viewbox_x * scale_x;
            let translate_y = viewport_y - viewbox_y * scale_y;
            if [scale_x, scale_y, translate_x, translate_y]
                .iter()
                .any(|value| !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
            {
                return Err("An XPS VisualBrush mapping exceeds the coordinate limit".into());
            }
            write!(
                svg,
                "<defs><pattern id=\"{pattern_id}\" patternUnits=\"userSpaceOnUse\" patternContentUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\""
            )?;
            if let Some(transform) = brush.transform {
                write!(
                    svg,
                    " patternTransform=\"matrix({},{},{},{},{},{})\"",
                    transform[0],
                    transform[1],
                    transform[2],
                    transform[3],
                    transform[4],
                    transform[5]
                )?;
            }
            if let Some(opacity) = brush.opacity {
                write!(svg, " opacity=\"{opacity}\"")?;
            }
            write!(
                svg,
                "><defs><clipPath id=\"{clip_id}\" clipPathUnits=\"userSpaceOnUse\"><path d=\"M {viewport_x} {viewport_y} H {} V {} H {viewport_x} Z\"/></clipPath></defs>",
                viewport_x + viewport_width,
                viewport_y + viewport_height
            )?;
            let mapping = [scale_x, 0.0, 0.0, scale_y, translate_x, translate_y];
            write_visual_brush_tile(svg, &clip_id, mapping, &brush.content, None)?;
            if flip_x {
                write_visual_brush_tile(
                    svg,
                    &clip_id,
                    mapping,
                    &brush.content,
                    Some([
                        -1.0,
                        0.0,
                        0.0,
                        1.0,
                        2.0 * (viewport_x + viewport_width),
                        0.0,
                    ]),
                )?;
            }
            if flip_y {
                write_visual_brush_tile(
                    svg,
                    &clip_id,
                    mapping,
                    &brush.content,
                    Some([
                        1.0,
                        0.0,
                        0.0,
                        -1.0,
                        0.0,
                        2.0 * (viewport_y + viewport_height),
                    ]),
                )?;
            }
            if flip_x && flip_y {
                write_visual_brush_tile(
                    svg,
                    &clip_id,
                    mapping,
                    &brush.content,
                    Some([
                        -1.0,
                        0.0,
                        0.0,
                        -1.0,
                        2.0 * (viewport_x + viewport_width),
                        2.0 * (viewport_y + viewport_height),
                    ]),
                )?;
            }
            svg.push_str("</pattern></defs>");
            Ok(Some(SvgBrush::Pattern {
                id: format!("url(#{pattern_id})"),
                opacity: None,
            }))
        }
        other => Ok(Some(other)),
    }
}

fn write_xps_image_brush_tile(
    svg: &mut String,
    brush: &ImageBrush,
    clip_id: &str,
    mirror: Option<[f64; 6]>,
) -> Result<()> {
    let [image_x, image_y, image_width, image_height] = brush.viewport;
    write!(
        svg,
        "<g clip-path=\"url(#{clip_id})\"><image href=\"{}\" x=\"{image_x}\" y=\"{image_y}\" width=\"{image_width}\" height=\"{image_height}\" preserveAspectRatio=\"none\"",
        brush.key,
    )?;
    let [x, y, width, height] = brush.viewbox;
    write!(svg, " data-xps-viewbox=\"{x},{y},{width},{height}\"")?;
    if let Some(mirror) = mirror {
        write_svg_transform(svg, mirror)?;
    }
    if let Some(opacity) = brush.opacity {
        write!(svg, " opacity=\"{opacity}\"")?;
    }
    svg.push_str("/></g>");
    Ok(())
}

fn write_visual_brush_tile(
    svg: &mut String,
    clip_id: &str,
    mapping: [f64; 6],
    content: &str,
    mirror: Option<[f64; 6]>,
) -> Result<()> {
    svg.push_str("<g");
    if let Some(mirror) = mirror {
        write_svg_transform(svg, mirror)?;
    }
    write!(
        svg,
        "><g clip-path=\"url(#{clip_id})\"><g transform=\"matrix({},{},{},{},{},{})\">",
        mapping[0], mapping[1], mapping[2], mapping[3], mapping[4], mapping[5]
    )?;
    svg.push_str(content);
    svg.push_str("</g></g></g>");
    Ok(())
}

fn next_brush_index(brush_count: &mut usize) -> Result<usize> {
    if *brush_count >= 64 {
        return Err("The XPS page has too many generated brush definitions".into());
    }
    let index = *brush_count;
    *brush_count += 1;
    Ok(index)
}

fn parse_vector_rect(value: &str) -> Option<[f64; 4]> {
    let mut parts = value
        .split(|character: char| character == ',' || character.is_ascii_whitespace())
        .filter(|part| !part.is_empty());
    let rect = [
        parts.next()?.parse::<f64>().ok()?,
        parts.next()?.parse::<f64>().ok()?,
        parts.next()?.parse::<f64>().ok()?,
        parts.next()?.parse::<f64>().ok()?,
    ];
    if parts.next().is_some() {
        return None;
    }
    let [x, y, width, height] = rect;
    [x, y, width, height]
        .iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_FIXED_PAGE_SIDE_UNITS)
        .then_some([x, y, width, height])
        .filter(|rect| rect[2] > 0.0 && rect[3] > 0.0)
}

fn xps_color(value: &str) -> Result<String> {
    if value.starts_with("sc#") {
        return Ok(xps_linear_color_to_srgb(xps_color_to_linear(value)?));
    }
    let hex = value
        .strip_prefix('#')
        .ok_or("XPS solid brush colors must use bounded hexadecimal or scRGB values")?;
    if hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(format!("#{hex}"));
    }
    if hex.len() != 8 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("An XPS solid brush color is unsupported".into());
    }
    let alpha = u8::from_str_radix(&hex[0..2], 16)?;
    let red = u8::from_str_radix(&hex[2..4], 16)?;
    let green = u8::from_str_radix(&hex[4..6], 16)?;
    let blue = u8::from_str_radix(&hex[6..8], 16)?;
    Ok(format!(
        "rgba({red},{green},{blue},{:.6})",
        f32::from(alpha) / 255.0
    ))
}

fn xps_gray_ink(value: &str) -> Option<(u8, u8)> {
    if value.starts_with("sc#") {
        let [red, green, blue, alpha] = xps_color_to_linear(value).ok()?;
        let [red, green, blue, alpha] = xps_linear_to_srgb_components([red, green, blue, alpha]);
        let red = (red * 255.0).round() as u32;
        let green = (green * 255.0).round() as u32;
        let blue = (blue * 255.0).round() as u32;
        let alpha = (alpha * 255.0).round() as u8;
        let gray = ((2126 * red + 7152 * green + 722 * blue + 5000) / 10_000) as u8;
        return Some((gray, alpha));
    }
    let hex = value.strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let (alpha, channels) = match hex.len() {
        6 => (u8::MAX, hex),
        8 => (u8::from_str_radix(&hex[..2], 16).ok()?, &hex[2..]),
        _ => return None,
    };
    let red = u32::from(u8::from_str_radix(&channels[0..2], 16).ok()?);
    let green = u32::from(u8::from_str_radix(&channels[2..4], 16).ok()?);
    let blue = u32::from(u8::from_str_radix(&channels[4..6], 16).ok()?);
    let gray = ((2126 * red + 7152 * green + 722 * blue + 5000) / 10_000) as u8;
    Some((gray, alpha))
}

fn xps_glyph_opacity(glyph: Node<'_, '_>, fill_opacity: u8, context_opacity: f32) -> Option<u8> {
    let glyph_opacity = (xps_element_opacity(glyph).ok()? * 255.0).round() as u32;
    let context_opacity = (context_opacity * 255.0).round() as u32;
    let combined = (u32::from(fill_opacity) * glyph_opacity + 127) / 255;
    Some(((combined * context_opacity + 127) / 255).min(255) as u8)
}

fn xps_element_opacity(node: Node<'_, '_>) -> Result<f32> {
    let opacity = node
        .attribute("Opacity")
        .map(parse_vector_number)
        .transpose()?
        .unwrap_or(1.0);
    if !(0.0..=1.0).contains(&opacity) {
        return Err("An XPS element has unsupported opacity".into());
    }
    Ok(opacity)
}

fn xps_glyph_render_opacities<'a, 'input>(
    glyph: Node<'a, 'input>,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
) -> Result<(f32, f32, Vec<Node<'a, 'input>>, Vec<Node<'a, 'input>>)> {
    xps_glyph_render_opacities_with_cache(
        glyph,
        page_path,
        page_resources,
        remote_dictionaries,
        &mut HashMap::new(),
    )
}

fn xps_glyph_render_opacities_with_cache<'a, 'input>(
    glyph: Node<'a, 'input>,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    mask_alpha_cache: &mut HashMap<usize, Option<f32>>,
) -> Result<(f32, f32, Vec<Node<'a, 'input>>, Vec<Node<'a, 'input>>)> {
    let lineage = glyph.ancestors().collect::<Vec<_>>();
    let glyph_opacity = xps_element_opacity(glyph)?;
    let mut context_opacity = 1.0_f32;
    let mut mask_opacity = 1.0_f32;
    let mut variable_masks = Vec::new();
    let mut clips = Vec::new();
    let mut image_resources = HashMap::new();
    for (index, node) in lineage.iter().copied().enumerate() {
        if index > 0 {
            context_opacity *= xps_element_opacity(node)?;
        }
        if xps_has_clip(node) {
            clips.push(node);
        }
        if !xps_has_opacity_mask(node) {
            continue;
        }
        let mask_key = node.range().start;
        let cached_alpha = if let Some(alpha) = mask_alpha_cache.get(&mask_key) {
            *alpha
        } else {
            let scopes = xps_brush_resource_scopes_for_node(node, page_path, remote_dictionaries)?;
            let alpha = xps_opacity_mask_alpha(
                node,
                page_path,
                page_resources,
                &scopes,
                &mut image_resources,
            )?;
            if mask_alpha_cache.len() < MAX_GLYPHS {
                mask_alpha_cache.insert(mask_key, alpha);
            }
            alpha
        };
        if let Some(mask_alpha) = cached_alpha {
            mask_opacity *= mask_alpha;
        } else {
            variable_masks.push(node);
        }
    }
    let context = (context_opacity * mask_opacity).clamp(0.0, 1.0);
    Ok((glyph_opacity * context, context, variable_masks, clips))
}

fn xps_brush_resource_scopes_for_node<'a, 'input>(
    node: Node<'a, 'input>,
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
) -> Result<Vec<XpsBrushResources<'a, 'input>>> {
    let mut lineage = node.ancestors().collect::<Vec<_>>();
    lineage.reverse();
    let mut scopes = Vec::new();
    for ancestor in lineage {
        let property = if is_fixed_node(ancestor, "FixedPage") {
            Some("FixedPage.Resources")
        } else if is_fixed_node(ancestor, "Canvas") {
            Some("Canvas.Resources")
        } else {
            None
        };
        if let Some(property) = property {
            scopes.push(element_brush_resources(
                ancestor,
                property,
                page_path,
                remote_dictionaries,
            )?);
        }
    }
    Ok(scopes)
}

fn xps_opacity_mask_alpha(
    node: Node<'_, '_>,
    page_path: &str,
    page_resources: &[String],
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    image_resources: &mut HashMap<String, String>,
) -> Result<Option<f32>> {
    let mut brush_count = 0;
    let property_name = xps_opacity_mask_property_name(node)
        .ok_or("An XPS opacity mask is attached to an unsupported element")?;
    if xps_opacity_mask_uses_visual_brush(node, property_name, brush_resource_scopes)? {
        return Ok(None);
    }
    let brush = xps_brush(
        node,
        property_name,
        "OpacityMask",
        page_path,
        page_resources,
        brush_resource_scopes,
        &mut brush_count,
        image_resources,
    )?
    .ok_or("An XPS opacity mask has no brush")?;
    let SvgBrush::Solid(brush) = brush else {
        return Ok(None);
    };
    let color_alpha = xps_css_color_alpha(&brush.color)
        .ok_or("An XPS opacity mask has an invalid solid brush alpha")?;
    Ok(Some(color_alpha * brush.opacity.unwrap_or(1.0)))
}

fn xps_opacity_mask_uses_visual_brush(
    node: Node<'_, '_>,
    property_name: &str,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<bool> {
    let properties = node
        .children()
        .filter(|child| child.is_element() && is_fixed_node(*child, property_name))
        .collect::<Vec<_>>();
    if properties.len() > 1 {
        return Err("An XPS path repeats a brush property".into());
    }
    if node.attribute("OpacityMask").is_some() && !properties.is_empty() {
        return Err("An XPS path specifies a brush in both attribute and property form".into());
    }
    if let Some(value) = node.attribute("OpacityMask") {
        let Some(key) = static_brush_resource_key(value) else {
            return Ok(false);
        };
        let Some(resource) = brush_resource_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(key))
        else {
            return Ok(false);
        };
        return xps_brush_resource_is_visual(resource);
    }
    let Some(property) = properties.first() else {
        return Ok(false);
    };
    let brushes = property
        .children()
        .filter(|child| child.is_element())
        .collect::<Vec<_>>();
    if brushes.len() == 1 {
        return Ok(is_fixed_node(brushes[0], "VisualBrush"));
    }
    if brushes.is_empty()
        && let Some(key) = static_brush_resource_key(property.text().unwrap_or_default().trim())
        && let Some(resource) = brush_resource_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(key))
    {
        return xps_brush_resource_is_visual(resource);
    }
    Ok(false)
}

fn xps_brush_resource_is_visual(resource: &BrushResource<'_, '_>) -> Result<bool> {
    match resource {
        BrushResource::Inline(node, _) => Ok(is_fixed_node(*node, "VisualBrush")),
        BrushResource::Remote { bytes, key, .. } => {
            let remote = parse_xml(bytes)?;
            let root = remote.root_element();
            if !is_fixed_node(root, "ResourceDictionary") {
                return Err("An XPS remote brush resource is not a dictionary".into());
            }
            let brush = root
                .children()
                .filter(|node| node.is_element())
                .find(|node| {
                    node.attribute((XPS_RESOURCE_KEY_NS, "Key"))
                        .or_else(|| node.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
                        == Some(key.as_str())
                })
                .ok_or("An XPS remote brush resource disappeared")?;
            Ok(is_fixed_node(brush, "VisualBrush"))
        }
        BrushResource::Transform(_, _) | BrushResource::Unsupported(_) => Ok(false),
    }
}

fn xps_css_color_alpha(color: &str) -> Option<f32> {
    if let Some(hex) = color.strip_prefix('#') {
        return match hex.len() {
            6 => Some(1.0),
            8 => Some(f32::from(u8::from_str_radix(&hex[..2], 16).ok()?) / 255.0),
            _ => None,
        };
    }
    let channels = color.strip_prefix("rgba(")?.strip_suffix(')')?;
    let mut parts = channels.split(',');
    let _red = parts.next()?.trim().parse::<f32>().ok()?;
    let _green = parts.next()?.trim().parse::<f32>().ok()?;
    let _blue = parts.next()?.trim().parse::<f32>().ok()?;
    let alpha = parts.next()?.trim().parse::<f32>().ok()?;
    (parts.next().is_none() && alpha.is_finite() && (0.0..=1.0).contains(&alpha)).then_some(alpha)
}

fn xps_opacity_mask_property_name(node: Node<'_, '_>) -> Option<&'static str> {
    match node.tag_name().name() {
        "FixedPage" => Some("FixedPage.OpacityMask"),
        "Canvas" => Some("Canvas.OpacityMask"),
        "Path" => Some("Path.OpacityMask"),
        "Glyphs" => Some("Glyphs.OpacityMask"),
        _ => None,
    }
}

fn xps_clip_property_name(node: Node<'_, '_>) -> Option<&'static str> {
    match node.tag_name().name() {
        "Canvas" => Some("Canvas.Clip"),
        "Path" => Some("Path.Clip"),
        "Glyphs" => Some("Glyphs.Clip"),
        _ => None,
    }
}

fn xps_has_clip(node: Node<'_, '_>) -> bool {
    if node.attribute("Clip").is_some() {
        return true;
    }
    xps_clip_property_name(node).is_some_and(|property| {
        node.children()
            .any(|child| child.is_element() && is_fixed_node(child, property))
    })
}

fn xps_has_opacity_mask(node: Node<'_, '_>) -> bool {
    if node.attribute("OpacityMask").is_some() {
        return true;
    }
    let property = xps_opacity_mask_property_name(node);
    property.is_some_and(|name| {
        node.children()
            .any(|child| child.is_element() && is_fixed_node(child, name))
    })
}

fn xps_is_opaque_black(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    match hex.len() {
        6 => hex.bytes().all(|byte| byte == b'0'),
        8 => hex[..2].eq_ignore_ascii_case("ff") && hex[2..].bytes().all(|byte| byte == b'0'),
        _ => false,
    }
}

fn xps_path_data(value: &str) -> Result<(&str, &'static str)> {
    let value = value.trim();
    for (prefix, fill_rule) in [("F0", "evenodd"), ("F1", "nonzero")] {
        if let Some(rest) = value.strip_prefix(prefix)
            && rest.chars().next().is_some_and(char::is_whitespace)
        {
            let data = rest.trim_start();
            if data.is_empty() {
                return Err("An XPS abbreviated path has no figures".into());
            }
            return Ok((data, fill_rule));
        }
    }
    if value.is_empty() {
        return Err("An XPS abbreviated path has no figures".into());
    }
    Ok((value, "evenodd"))
}

fn path_geometry_data(path: Node<'_, '_>) -> Result<Option<VectorGeometry>> {
    path_geometry_data_with_resource_scopes(path, &[], None)
}

fn path_geometry_data_with_resource_scopes(
    path: Node<'_, '_>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    resource_context: Option<(&str, &HashMap<String, Arc<[u8]>>)>,
) -> Result<Option<VectorGeometry>> {
    let path_transform = matrix_transform_with_resources(
        path,
        None,
        Some("Path.GeometryTransform"),
        "XPS Path geometry",
        brush_resource_scopes,
    )?;
    let properties = path
        .children()
        .filter(|child| child.is_element() && is_fixed_node(*child, "Path.Data"))
        .collect::<Vec<_>>();
    if properties.len() > 1 || (path.attribute("Data").is_some() && !properties.is_empty()) {
        return Err("An XPS Path specifies its geometry more than once".into());
    }
    if let Some(value) = path.attribute("Data") {
        if let Some(key) = static_brush_resource_key(value) {
            return path_geometry_resource_data(key, brush_resource_scopes, resource_context)
                .and_then(|geometry| apply_path_geometry_transform(geometry, path_transform))
                .map(Some);
        }
        if value.len() > MAX_VECTOR_PATH_BYTES {
            return Err("An XPS path exceeds the geometry limit".into());
        }
        let (data, fill_rule) = xps_path_data(value)?;
        return Ok(Some(VectorGeometry {
            data: data.to_owned(),
            stroke_data: data.to_owned(),
            stroke_subpath_caps: Vec::new(),
            has_segment_gaps: false,
            closed_mixed_stroke_gaps: false,
            fill_rule,
            transform: path_transform,
        }));
    }
    let Some(property) = properties.first().copied() else {
        return Ok(None);
    };
    let geometries = property
        .children()
        .filter(|child| child.is_element())
        .collect::<Vec<_>>();
    let geometry = match geometries.as_slice() {
        [geometry] if is_fixed_node(*geometry, "PathGeometry") => {
            path_geometry_node_data_with_resources(*geometry, false, brush_resource_scopes)?
        }
        [] => {
            let key = static_brush_resource_key(property.text().unwrap_or_default().trim())
                .ok_or("The XPS Path.Data geometry is unsupported")?;
            path_geometry_resource_data(key, brush_resource_scopes, resource_context)?
        }
        _ => return Err("The XPS Path.Data geometry is unsupported".into()),
    };
    apply_path_geometry_transform(geometry, path_transform).map(Some)
}

fn path_geometry_data_with_resources(
    path: Node<'_, '_>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
) -> Result<Option<VectorGeometry>> {
    path_geometry_data_with_resource_scopes(
        path,
        brush_resource_scopes,
        Some((page_path, remote_dictionaries)),
    )
}

fn path_geometry_resource_data(
    resource_key: &str,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    resource_context: Option<(&str, &HashMap<String, Arc<[u8]>>)>,
) -> Result<VectorGeometry> {
    let resource = brush_resource_scopes
        .iter()
        .rev()
        .find_map(|scope| scope.get(resource_key))
        .cloned()
        .ok_or("An XPS path geometry resource is not defined on its page")?;
    match resource {
        BrushResource::Inline(geometry, _) => {
            let definition_scopes = if let Some((page_path, remote_dictionaries)) = resource_context
            {
                xps_resource_definition_scopes(
                    geometry,
                    page_path,
                    remote_dictionaries,
                    brush_resource_scopes,
                )?
            } else {
                brush_resource_scopes.to_vec()
            };
            path_geometry_node_data_with_resources(geometry, false, &definition_scopes)
        }
        BrushResource::Remote {
            bytes,
            part_path,
            key,
            ..
        } => {
            let remote = parse_xml(&bytes)?;
            let geometry = remote
                .root_element()
                .children()
                .filter(|node| node.is_element())
                .find(|node| {
                    node.attribute((XPS_RESOURCE_KEY_NS, "Key"))
                        .or_else(|| node.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
                        == Some(key.as_str())
                })
                .ok_or("An XPS remote geometry resource disappeared")?;
            let definition_scope = if resource_context.is_some() {
                xps_remote_resource_definition_scope(
                    remote.root_element(),
                    geometry,
                    &bytes,
                    &part_path,
                )?
            } else {
                HashMap::new()
            };
            let definition_scopes = if resource_context.is_some() {
                vec![definition_scope]
            } else {
                brush_resource_scopes.to_vec()
            };
            path_geometry_node_data_with_resources(geometry, false, &definition_scopes)
        }
        BrushResource::Transform(_, _) => {
            Err("An XPS static resource is a transform, not path geometry".into())
        }
        BrushResource::Unsupported(_) => {
            Err("An XPS static resource is not a supported path geometry".into())
        }
    }
}

fn apply_path_geometry_transform(
    mut geometry: VectorGeometry,
    path_transform: Option<[f64; 6]>,
) -> Result<VectorGeometry> {
    geometry.transform = match (path_transform, geometry.transform) {
        (Some(path), Some(geometry)) => {
            let combined = compose_transform(path, geometry);
            check_transform_matrix(combined)?;
            Some(combined)
        }
        (Some(path), None) => Some(path),
        (None, geometry) => geometry,
    };
    Ok(geometry)
}

fn path_geometry_node_data(geometry: Node<'_, '_>, for_clip: bool) -> Result<VectorGeometry> {
    path_geometry_node_data_with_resources(geometry, for_clip, &[])
}

fn path_geometry_node_data_with_resources(
    geometry: Node<'_, '_>,
    for_clip: bool,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<VectorGeometry> {
    if !is_fixed_node(geometry, "PathGeometry") {
        return Err("The XPS path geometry is unsupported".into());
    }
    if geometry.range().len() > MAX_VECTOR_PATH_BYTES {
        return Err("The XPS path geometry exceeds the supported subset".into());
    }
    let transform = matrix_transform_with_resources(
        geometry,
        Some("Transform"),
        Some("PathGeometry.Transform"),
        "XPS PathGeometry",
        brush_resource_scopes,
    )?;
    let explicit_rule = geometry
        .attribute("FillRule")
        .map(parse_xps_fill_rule)
        .transpose()?;
    if let Some(figures) = geometry.attribute("Figures") {
        if geometry
            .children()
            .any(|child| child.is_element() && !is_fixed_node(child, "PathGeometry.Transform"))
        {
            return Err("An XPS PathGeometry cannot mix Figures with child figures".into());
        }
        if ["F0", "F1"].iter().any(|prefix| {
            figures.starts_with(prefix)
                && figures
                    .get(prefix.len()..)
                    .and_then(|rest| rest.chars().next())
                    .is_some_and(char::is_whitespace)
        }) {
            return Err("An XPS PathGeometry Figures value cannot set its fill rule".into());
        }
        let (data, _) = xps_path_data(figures)?;
        let fill_rule = explicit_rule.unwrap_or("evenodd");
        return Ok(VectorGeometry {
            data: data.to_owned(),
            stroke_data: data.to_owned(),
            stroke_subpath_caps: Vec::new(),
            has_segment_gaps: false,
            closed_mixed_stroke_gaps: false,
            fill_rule,
            transform,
        });
    }
    let mut data = String::new();
    let mut stroke_data = String::new();
    let mut stroke_subpath_caps = Vec::new();
    let mut has_segment_gaps = false;
    let mut closed_mixed_stroke_gaps = false;
    let mut count = 0usize;
    for figure in geometry.children().filter(|child| child.is_element()) {
        if is_fixed_node(figure, "PathGeometry.Transform") {
            continue;
        }
        if !is_fixed_node(figure, "PathFigure") {
            return Err("An XPS PathGeometry contains an unsupported element".into());
        }
        count += 1;
        if count > MAX_VECTOR_NODES {
            return Err("An XPS path has too many figures".into());
        }
        append_path_figure(
            figure,
            &mut data,
            &mut stroke_data,
            &mut stroke_subpath_caps,
            &mut has_segment_gaps,
            &mut closed_mixed_stroke_gaps,
            for_clip,
        )?;
    }
    if data.is_empty() && stroke_data.is_empty() && !for_clip {
        return Err("An XPS PathGeometry has no figures".into());
    }
    Ok(VectorGeometry {
        data,
        stroke_data,
        stroke_subpath_caps,
        has_segment_gaps,
        closed_mixed_stroke_gaps,
        fill_rule: explicit_rule.unwrap_or("evenodd"),
        transform,
    })
}

fn write_clip_definition(
    node: Node<'_, '_>,
    property_name: &str,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    svg: &mut String,
    definition_count: &mut usize,
) -> Result<Option<String>> {
    let properties = node
        .children()
        .filter(|child| child.is_element() && is_fixed_node(*child, property_name))
        .collect::<Vec<_>>();
    if properties.len() > 1 {
        return Err("An XPS element repeats its Clip property".into());
    }
    let property = properties.first().copied();
    let data = if let Some(value) = node.attribute("Clip") {
        if property.is_some() {
            return Err(
                "An XPS element specifies its clip in both attribute and property form".into(),
            );
        }
        if value.len() > MAX_VECTOR_PATH_BYTES {
            return Err("An XPS clip geometry exceeds the path limit".into());
        }
        if let Some(key) = static_brush_resource_key(value) {
            Some(clip_geometry_resource_data(
                key,
                brush_resource_scopes,
                page_path,
                remote_dictionaries,
            )?)
        } else {
            let (data, rule) = xps_path_data(value)?;
            Some(VectorGeometry {
                data: data.to_owned(),
                stroke_data: String::new(),
                stroke_subpath_caps: Vec::new(),
                has_segment_gaps: false,
                closed_mixed_stroke_gaps: false,
                fill_rule: rule,
                transform: None,
            })
        }
    } else if let Some(property) = property {
        let geometries = property
            .children()
            .filter(|child| child.is_element())
            .collect::<Vec<_>>();
        if geometries.is_empty() {
            let key = static_brush_resource_key(property.text().unwrap_or_default().trim())
                .ok_or("An XPS Clip property must contain exactly one geometry")?;
            Some(clip_geometry_resource_data(
                key,
                brush_resource_scopes,
                page_path,
                remote_dictionaries,
            )?)
        } else if geometries.len() != 1 {
            return Err("An XPS Clip property must contain exactly one geometry".into());
        } else {
            let geometry = geometries[0];
            if is_fixed_node(geometry, "GeometryGroup") {
                Some(clip_geometry_group_data(geometry, brush_resource_scopes)?)
            } else if is_fixed_node(geometry, "PathGeometry") {
                Some(path_geometry_node_data_with_resources(
                    geometry,
                    true,
                    brush_resource_scopes,
                )?)
            } else if is_fixed_node(geometry, "RectangleGeometry") {
                let transform = matrix_transform_with_resources(
                    geometry,
                    Some("Transform"),
                    Some("RectangleGeometry.Transform"),
                    "XPS rectangle clip",
                    brush_resource_scopes,
                )?;
                let rect = geometry
                    .attribute("Rect")
                    .and_then(parse_vector_rect)
                    .ok_or("An XPS rectangle clip has an invalid rectangle")?;
                let radius_x = geometry
                    .attribute("RadiusX")
                    .map(parse_vector_number)
                    .transpose()?
                    .unwrap_or(0.0);
                let radius_y = geometry
                    .attribute("RadiusY")
                    .map(parse_vector_number)
                    .transpose()?
                    .unwrap_or(0.0);
                let [x, y, width, height] = rect;
                let right = x + width;
                let bottom = y + height;
                if right.abs() > MAX_FIXED_PAGE_SIDE_UNITS
                    || bottom.abs() > MAX_FIXED_PAGE_SIDE_UNITS
                {
                    return Err("An XPS rectangle clip exceeds the coordinate limit".into());
                }
                // XPS uses the absolute radius and clamps it to half the matching
                // side. Both radii must be non-zero for a rounded corner.
                let radius_x = f64::from(radius_x.abs()).min(width / 2.0);
                let radius_y = f64::from(radius_y.abs()).min(height / 2.0);
                let data = if radius_x > 0.0 && radius_y > 0.0 {
                    format!(
                        "M {} {y} H {} A {radius_x} {radius_y} 0 0 1 {right} {} V {} A {radius_x} {radius_y} 0 0 1 {} {bottom} H {} A {radius_x} {radius_y} 0 0 1 {x} {} V {} A {radius_x} {radius_y} 0 0 1 {} {y} Z",
                        x + radius_x,
                        right - radius_x,
                        y + radius_y,
                        bottom - radius_y,
                        right - radius_x,
                        x + radius_x,
                        bottom - radius_y,
                        y + radius_y,
                        x + radius_x,
                    )
                } else {
                    format!("M {x} {y} H {right} V {bottom} H {x} Z")
                };
                Some(VectorGeometry {
                    data,
                    stroke_data: String::new(),
                    stroke_subpath_caps: Vec::new(),
                    has_segment_gaps: false,
                    closed_mixed_stroke_gaps: false,
                    fill_rule: "nonzero",
                    transform,
                })
            } else if is_fixed_node(geometry, "EllipseGeometry") {
                let transform = matrix_transform_with_resources(
                    geometry,
                    Some("Transform"),
                    Some("EllipseGeometry.Transform"),
                    "XPS ellipse clip",
                    brush_resource_scopes,
                )?;
                let center = geometry
                    .attribute("Center")
                    .and_then(parse_vector_point)
                    .ok_or("An XPS ellipse clip has an invalid center")?;
                let radius_x = geometry
                    .attribute("RadiusX")
                    .map(parse_vector_number)
                    .transpose()?
                    .filter(|radius| *radius > 0.0)
                    .ok_or("An XPS ellipse clip has an invalid horizontal radius")?;
                let radius_y = geometry
                    .attribute("RadiusY")
                    .map(parse_vector_number)
                    .transpose()?
                    .filter(|radius| *radius > 0.0)
                    .ok_or("An XPS ellipse clip has an invalid vertical radius")?;
                let left = f64::from(center[0]) - f64::from(radius_x);
                let right = f64::from(center[0]) + f64::from(radius_x);
                let top = center[1] - f64::from(radius_y);
                let bottom = center[1] + f64::from(radius_y);
                if [left, right, top, bottom]
                    .iter()
                    .any(|coordinate| coordinate.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
                {
                    return Err("An XPS ellipse clip exceeds the coordinate limit".into());
                }
                Some(VectorGeometry {
                    data: format!(
                        "M {left} {} A {radius_x} {radius_y} 0 1 0 {right} {} A {radius_x} {radius_y} 0 1 0 {left} {} Z",
                        center[1], center[1], center[1]
                    ),
                    stroke_data: String::new(),
                    stroke_subpath_caps: Vec::new(),
                    has_segment_gaps: false,
                    closed_mixed_stroke_gaps: false,
                    fill_rule: "nonzero",
                    transform,
                })
            } else {
                return Err("This XPS clip geometry is unsupported".into());
            }
        }
    } else {
        None
    };
    let Some(geometry) = data else {
        return Ok(None);
    };
    if geometry.data.len() > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS clip geometry exceeds the path limit".into());
    }
    let index = next_brush_index(definition_count)?;
    let id = format!("xps-clip-{index}");
    write!(
        svg,
        "<defs><clipPath id=\"{id}\" clipPathUnits=\"userSpaceOnUse\">"
    )?;
    if !geometry.data.is_empty() {
        svg.push_str("<path d=\"");
        escape_svg_attribute(&geometry.data, svg);
        write!(svg, "\" clip-rule=\"{}\"", geometry.fill_rule)?;
        if let Some(transform) = geometry.transform {
            write_svg_transform(svg, transform)?;
        }
        svg.push_str("/>");
    }
    svg.push_str("</clipPath></defs>");
    Ok(Some(format!("url(#{id})")))
}

fn clip_geometry_group_data(
    group: Node<'_, '_>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<VectorGeometry> {
    // A GeometryGroup flattens descendant figures, then applies its FillRule
    // to the resulting collection. Nested groups contribute figures/transforms.
    let fill_rule = group
        .attribute("FillRule")
        .map(parse_xps_fill_rule)
        .transpose()?
        .unwrap_or("evenodd");
    let mut paths = Vec::new();
    let mut total_path_bytes = 0usize;
    clip_geometry_group_paths_at_depth(
        group,
        brush_resource_scopes,
        0,
        None,
        &mut paths,
        &mut total_path_bytes,
    )?;
    if paths.is_empty() {
        return Err("An XPS GeometryGroup clip has no filled geometry".into());
    }

    let common_transform = paths[0].1;
    let share_transform = paths
        .iter()
        .all(|(_, transform)| *transform == common_transform);
    let transform = share_transform.then_some(common_transform).flatten();
    let mut data = String::new();
    for (path, path_transform) in paths {
        let path = if share_transform {
            path
        } else if let Some(path_transform) = path_transform {
            transform_clip_path_data(&path, path_transform)?
        } else {
            path
        };
        if !data.is_empty() {
            data.push(' ');
        }
        data.push_str(&path);
        if data.len() > MAX_VECTOR_PATH_BYTES {
            return Err("An XPS GeometryGroup clip exceeds the path limit".into());
        }
    }

    Ok(VectorGeometry {
        data,
        stroke_data: String::new(),
        stroke_subpath_caps: Vec::new(),
        has_segment_gaps: false,
        closed_mixed_stroke_gaps: false,
        fill_rule,
        transform,
    })
}

fn clip_geometry_group_paths_at_depth(
    group: Node<'_, '_>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    depth: usize,
    parent_transform: Option<[f64; 6]>,
    paths: &mut Vec<(String, Option<[f64; 6]>)>,
    total_path_bytes: &mut usize,
) -> Result<()> {
    if depth >= MAX_XPS_CLIP_GROUP_DEPTH {
        return Err("An XPS GeometryGroup clip exceeds its nesting limit".into());
    }
    if group.range().len() > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS GeometryGroup clip exceeds the path limit".into());
    }
    let group_transform = matrix_transform_with_resources(
        group,
        Some("Transform"),
        Some("GeometryGroup.Transform"),
        "XPS GeometryGroup clip",
        brush_resource_scopes,
    )?;
    let group_transform = match (parent_transform, group_transform) {
        (Some(parent), Some(local)) => Some(compose_transform(parent, local)),
        (Some(parent), None) => Some(parent),
        (None, local) => local,
    };
    if let Some(transform) = group_transform {
        check_transform_matrix(transform)?;
    }
    let properties = group
        .children()
        .filter(|child| child.is_element())
        .collect::<Vec<_>>();
    let collections = properties
        .iter()
        .copied()
        .filter(|child| is_fixed_node(*child, "GeometryGroup.Children"))
        .collect::<Vec<_>>();
    if collections.len() != 1
        || properties.iter().any(|child| {
            !is_fixed_node(*child, "GeometryGroup.Children")
                && !is_fixed_node(*child, "GeometryGroup.Transform")
        })
    {
        return Err("An XPS GeometryGroup clip must contain one children collection".into());
    }
    let children = collections[0]
        .children()
        .filter(|child| child.is_element())
        .collect::<Vec<_>>();
    if children.is_empty() || children.len() > MAX_XPS_CLIP_GROUP_CHILDREN {
        return Err(
            "An XPS GeometryGroup clip has an empty or oversized children collection".into(),
        );
    }
    for child in children {
        if is_fixed_node(child, "GeometryGroup") {
            clip_geometry_group_paths_at_depth(
                child,
                brush_resource_scopes,
                depth + 1,
                group_transform,
                paths,
                total_path_bytes,
            )?;
            continue;
        }
        let geometry = clip_geometry_group_child_data(child, brush_resource_scopes)?;
        if geometry.data.is_empty() {
            continue;
        }
        if paths.len() >= MAX_XPS_CLIP_GROUP_PATHS {
            return Err("An XPS GeometryGroup clip has too many path figures".into());
        }
        *total_path_bytes = total_path_bytes
            .checked_add(geometry.data.len())
            .ok_or("An XPS GeometryGroup clip exceeds the path limit")?;
        if *total_path_bytes > MAX_VECTOR_PATH_BYTES {
            return Err("An XPS GeometryGroup clip exceeds the path limit".into());
        }
        let transform = match (group_transform, geometry.transform) {
            (Some(group), Some(child)) => Some(compose_transform(group, child)),
            (Some(group), None) => Some(group),
            (None, child) => child,
        };
        if let Some(transform) = transform {
            check_transform_matrix(transform)?;
        }
        paths.push((geometry.data, transform));
    }
    Ok(())
}

fn transform_clip_path_data(data: &str, transform: [f64; 6]) -> Result<String> {
    if data.len() > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS clip path exceeds the path limit".into());
    }
    let path = BezPath::from_svg(data).map_err(|_| "An XPS clip path cannot be transformed")?;
    let transformed = Affine::new(transform) * path;
    let point_is_bounded = |point: kurbo::Point| {
        point.x.is_finite()
            && point.y.is_finite()
            && point.x.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
            && point.y.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
    };
    if transformed.elements().iter().any(|element| match element {
        PathEl::MoveTo(point) | PathEl::LineTo(point) => !point_is_bounded(*point),
        PathEl::QuadTo(first, second) => !point_is_bounded(*first) || !point_is_bounded(*second),
        PathEl::CurveTo(first, second, end) => {
            !point_is_bounded(*first) || !point_is_bounded(*second) || !point_is_bounded(*end)
        }
        PathEl::ClosePath => false,
    }) {
        return Err("An XPS clip transform exceeds the coordinate limit".into());
    }
    let output = transformed.to_svg();
    if output.len() > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS transformed clip path exceeds the path limit".into());
    }
    Ok(output)
}

fn clip_geometry_resource_data(
    key: &str,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
) -> Result<VectorGeometry> {
    let resource = brush_resource_scopes
        .iter()
        .rev()
        .find_map(|scope| scope.get(key))
        .cloned()
        .ok_or("An XPS clip geometry resource is not defined on its page")?;
    match resource {
        BrushResource::Inline(geometry, _) => {
            let definition_scopes = xps_resource_definition_scopes(
                geometry,
                page_path,
                remote_dictionaries,
                brush_resource_scopes,
            )?;
            clip_geometry_resource_node_data(geometry, &definition_scopes)
        }
        BrushResource::Remote {
            bytes,
            part_path,
            key,
            ..
        } => {
            let remote = parse_xml(&bytes)?;
            let geometry = remote
                .root_element()
                .children()
                .filter(|node| node.is_element())
                .find(|node| {
                    node.attribute((XPS_RESOURCE_KEY_NS, "Key"))
                        .or_else(|| node.attribute((OXPS_RESOURCE_KEY_NS, "Key")))
                        == Some(key.as_str())
                })
                .ok_or("An XPS remote clip geometry resource disappeared")?;
            let definition_scope = xps_remote_resource_definition_scope(
                remote.root_element(),
                geometry,
                &bytes,
                &part_path,
            )?;
            clip_geometry_resource_node_data(geometry, &[definition_scope])
        }
        BrushResource::Transform(_, _) => {
            Err("An XPS clip geometry resource is a transform, not geometry".into())
        }
        BrushResource::Unsupported(_) => {
            Err("An XPS clip geometry resource has an unsupported type".into())
        }
    }
}

fn clip_geometry_resource_node_data(
    geometry: Node<'_, '_>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<VectorGeometry> {
    if is_fixed_node(geometry, "GeometryGroup") {
        clip_geometry_group_data(geometry, brush_resource_scopes)
    } else if is_fixed_node(geometry, "PathGeometry")
        || is_fixed_node(geometry, "RectangleGeometry")
        || is_fixed_node(geometry, "EllipseGeometry")
    {
        clip_geometry_group_child_data(geometry, brush_resource_scopes)
    } else {
        Err("An XPS clip geometry resource has an unsupported shape".into())
    }
}

fn clip_geometry_group_child_data(
    child: Node<'_, '_>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
) -> Result<VectorGeometry> {
    if is_fixed_node(child, "PathGeometry") {
        return path_geometry_node_data_with_resources(child, true, brush_resource_scopes);
    }
    if is_fixed_node(child, "RectangleGeometry") {
        let transform = matrix_transform_with_resources(
            child,
            Some("Transform"),
            Some("RectangleGeometry.Transform"),
            "XPS GeometryGroup rectangle",
            brush_resource_scopes,
        )?;
        let [x, y, width, height] = child
            .attribute("Rect")
            .and_then(parse_vector_rect)
            .ok_or("An XPS GeometryGroup rectangle has invalid bounds")?;
        let right = x + width;
        let bottom = y + height;
        if right.abs() > MAX_FIXED_PAGE_SIDE_UNITS || bottom.abs() > MAX_FIXED_PAGE_SIDE_UNITS {
            return Err("An XPS GeometryGroup rectangle exceeds the coordinate limit".into());
        }
        let radius_x = f64::from(
            child
                .attribute("RadiusX")
                .map(parse_vector_number)
                .transpose()?
                .unwrap_or(0.0)
                .abs(),
        )
        .min(width / 2.0);
        let radius_y = f64::from(
            child
                .attribute("RadiusY")
                .map(parse_vector_number)
                .transpose()?
                .unwrap_or(0.0)
                .abs(),
        )
        .min(height / 2.0);
        let data = if radius_x > 0.0 && radius_y > 0.0 {
            format!(
                "M {} {y} H {} A {radius_x} {radius_y} 0 0 1 {right} {} V {} A {radius_x} {radius_y} 0 0 1 {} {bottom} H {} A {radius_x} {radius_y} 0 0 1 {x} {} V {} A {radius_x} {radius_y} 0 0 1 {} {y} Z",
                x + radius_x,
                right - radius_x,
                y + radius_y,
                bottom - radius_y,
                right - radius_x,
                x + radius_x,
                bottom - radius_y,
                y + radius_y,
                x + radius_x,
            )
        } else {
            format!("M {x} {y} H {right} V {bottom} H {x} Z")
        };
        return Ok(VectorGeometry {
            data,
            stroke_data: String::new(),
            stroke_subpath_caps: Vec::new(),
            has_segment_gaps: false,
            closed_mixed_stroke_gaps: false,
            fill_rule: "nonzero",
            transform,
        });
    }
    if is_fixed_node(child, "EllipseGeometry") {
        let transform = matrix_transform_with_resources(
            child,
            Some("Transform"),
            Some("EllipseGeometry.Transform"),
            "XPS GeometryGroup ellipse",
            brush_resource_scopes,
        )?;
        let center = child
            .attribute("Center")
            .and_then(parse_vector_point)
            .ok_or("An XPS GeometryGroup ellipse has an invalid center")?;
        let radius_x = child
            .attribute("RadiusX")
            .map(parse_vector_number)
            .transpose()?
            .filter(|radius| *radius > 0.0)
            .ok_or("An XPS GeometryGroup ellipse has an invalid horizontal radius")?;
        let radius_y = child
            .attribute("RadiusY")
            .map(parse_vector_number)
            .transpose()?
            .filter(|radius| *radius > 0.0)
            .ok_or("An XPS GeometryGroup ellipse has an invalid vertical radius")?;
        let left = f64::from(center[0]) - f64::from(radius_x);
        let right = f64::from(center[0]) + f64::from(radius_x);
        let top = center[1] - f64::from(radius_y);
        let bottom = center[1] + f64::from(radius_y);
        if [left, right, top, bottom]
            .iter()
            .any(|coordinate| coordinate.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
        {
            return Err("An XPS GeometryGroup ellipse exceeds the coordinate limit".into());
        }
        return Ok(VectorGeometry {
            data: format!(
                "M {left} {} A {radius_x} {radius_y} 0 1 0 {right} {} A {radius_x} {radius_y} 0 1 0 {left} {} Z",
                center[1], center[1], center[1]
            ),
            stroke_data: String::new(),
            stroke_subpath_caps: Vec::new(),
            has_segment_gaps: false,
            closed_mixed_stroke_gaps: false,
            fill_rule: "nonzero",
            transform,
        });
    }
    Err("An XPS GeometryGroup clip contains an unsupported child geometry".into())
}

/// Build an alpha-only mask for a vector element from the supported OpenXPS
/// brush subset. The mask is restricted to the visible page rectangle so the
/// SVG renderer's intermediate layers remain bounded by the current viewport.
fn write_opacity_mask_definition(
    node: Node<'_, '_>,
    property_name: &str,
    page_path: &str,
    page_resources: &[String],
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    brush_resource_scopes: &[XpsBrushResources<'_, '_>],
    visible_region: [f64; 4],
    svg: &mut String,
    brush_count: &mut usize,
    image_resources: &mut HashMap<String, String>,
    visual_fonts: &HashMap<String, XpsVisualFont>,
    visual_brush_depth: usize,
) -> Result<Option<String>> {
    let attribute_name = "OpacityMask";
    let brush = xps_brush_with_visual_fonts(
        node,
        property_name,
        attribute_name,
        page_path,
        page_resources,
        remote_dictionaries,
        brush_resource_scopes,
        brush_count,
        image_resources,
        visual_fonts,
        visual_brush_depth,
    )?;
    let Some(brush) = write_brush_definition(brush, svg, visible_region, brush_count)? else {
        return Ok(None);
    };
    let [x, y, width, height] = visible_region;
    if ![x, y, width, height]
        .iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_FIXED_PAGE_SIDE_UNITS)
        || width <= 0.0
        || height <= 0.0
    {
        return Err("An XPS opacity mask exceeds the visible-page bounds".into());
    }
    let index = next_brush_index(brush_count)?;
    let id = format!("xps-opacity-mask-{index}");
    write!(
        svg,
        "<defs><mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" maskContentUnits=\"userSpaceOnUse\" mask-type=\"alpha\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\"><rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"{}\"",
        brush.paint(),
    )?;
    if let Some(opacity) = brush.opacity() {
        write!(svg, " fill-opacity=\"{opacity}\"")?;
    }
    svg.push_str("/></mask></defs>");
    Ok(Some(format!("url(#{id})")))
}

fn parse_xps_fill_rule(value: &str) -> Result<&'static str> {
    match value {
        "EvenOdd" => Ok("evenodd"),
        "Nonzero" | "NonZero" => Ok("nonzero"),
        _ => Err("An XPS PathGeometry has an unsupported fill rule".into()),
    }
}

fn append_path_figure(
    figure: Node<'_, '_>,
    fill_output: &mut String,
    stroke_output: &mut String,
    stroke_subpath_caps: &mut Vec<XpsStrokeSubpathCaps>,
    has_segment_gaps: &mut bool,
    closed_mixed_stroke_gaps: &mut bool,
    for_clip: bool,
) -> Result<()> {
    let is_filled = parse_xps_bool(figure.attribute("IsFilled"), true)?;
    if for_clip && !is_filled {
        return Ok(());
    }
    let start = figure
        .attribute("StartPoint")
        .and_then(parse_vector_point)
        .ok_or("An XPS PathFigure has an invalid start point")?;
    let mut segments = Vec::new();
    for child in figure.children().filter(|child| child.is_element()) {
        if is_path_segment(child) {
            segments.push(child);
        } else if is_fixed_node(child, "PathFigure.Segments") {
            for segment in child.children().filter(|segment| segment.is_element()) {
                if !is_path_segment(segment) {
                    return Err("An XPS PathFigure contains an unsupported segment".into());
                }
                segments.push(segment);
            }
        } else {
            return Err("An XPS PathFigure contains an unsupported element".into());
        }
        if segments.len() > MAX_VECTOR_NODES {
            return Err("An XPS path has too many segments".into());
        }
    }
    if segments.is_empty() {
        return Err("An XPS PathFigure has no segments".into());
    }
    let first_segment_stroked = parse_xps_bool(segments[0].attribute("IsStroked"), true)?;
    let last_segment_stroked = parse_xps_bool(
        segments
            .last()
            .and_then(|segment| segment.attribute("IsStroked")),
        true,
    )?;
    let is_closed = parse_xps_bool(figure.attribute("IsClosed"), false)?;
    let mut current = start;
    let mut stroke_open = false;
    let mut all_stroked = true;
    let stroke_start_len = stroke_output.len();
    let stroke_subpath_start = stroke_subpath_caps.len();
    if is_filled {
        write!(fill_output, "M {} {}", start[0], start[1])?;
    }
    for (segment_index, segment) in segments.into_iter().enumerate() {
        let is_stroked = parse_xps_bool(segment.attribute("IsStroked"), true)?;
        let smooth_join = parse_xps_bool(segment.attribute("IsSmoothJoin"), false)?;
        if !for_clip && is_stroked && smooth_join {
            return Err("This XPS path segment stroke mode is unsupported".into());
        }
        if !for_clip && !is_stroked {
            *has_segment_gaps = true;
        }
        let mut command = String::new();
        append_path_segment(segment, &mut command)?;
        if is_filled {
            fill_output.push_str(&command);
        }
        if !for_clip && is_stroked {
            if !stroke_open {
                if stroke_subpath_caps.len() >= MAX_XPS_STROKE_CAP_SUBPATHS {
                    return Err("An XPS path has too many stroke subpaths".into());
                }
                write!(stroke_output, " M {} {}", current[0], current[1])?;
                stroke_subpath_caps.push(XpsStrokeSubpathCaps {
                    start_line_cap: segment_index == 0 && first_segment_stroked && !is_closed,
                    end_line_cap: false,
                });
            }
            stroke_output.push_str(&command);
            stroke_open = true;
        } else {
            stroke_open = false;
        }
        all_stroked &= is_stroked;
        current = path_segment_endpoint(segment)?;
        if fill_output.len().max(stroke_output.len()) > MAX_VECTOR_PATH_BYTES {
            return Err("An XPS path exceeds the geometry limit".into());
        }
    }
    if !for_clip && !is_closed && last_segment_stroked {
        if stroke_subpath_caps.len() > stroke_subpath_start
            && let Some(last_subpath) = stroke_subpath_caps.last_mut()
        {
            last_subpath.end_line_cap = true;
        }
    }
    if is_closed {
        if is_filled {
            fill_output.push_str(" Z");
        }
        if !for_clip && stroke_output.len() > stroke_start_len {
            if !all_stroked {
                *closed_mixed_stroke_gaps = true;
            } else {
                stroke_output.push_str(" Z");
            }
        }
    }
    if fill_output.len().max(stroke_output.len()) > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS path exceeds the geometry limit".into());
    }
    Ok(())
}

fn path_segment_endpoint(segment: Node<'_, '_>) -> Result<[f64; 2]> {
    match segment.tag_name().name() {
        "LineSegment" | "ArcSegment" => required_vector_point(segment, "Point"),
        "BezierSegment" => required_vector_point(segment, "Point3"),
        "QuadraticBezierSegment" => required_vector_point(segment, "Point2"),
        "PolyLineSegment" => {
            let points = path_number_list(segment, "Points")?;
            if points.len() < 2 || !points.len().is_multiple_of(2) {
                return Err("An XPS PolyLineSegment has invalid points".into());
            }
            Ok([points[points.len() - 2], points[points.len() - 1]])
        }
        "PolyBezierSegment" => {
            let points = path_number_list(segment, "Points")?;
            if points.len() < 6 || !points.len().is_multiple_of(6) {
                return Err("An XPS PolyBezierSegment has invalid points".into());
            }
            Ok([points[points.len() - 2], points[points.len() - 1]])
        }
        "PolyQuadraticBezierSegment" => {
            let points = path_number_list(segment, "Points")?;
            if points.len() < 4 || !points.len().is_multiple_of(4) {
                return Err("An XPS PolyQuadraticBezierSegment has invalid points".into());
            }
            Ok([points[points.len() - 2], points[points.len() - 1]])
        }
        _ => Err("An XPS path segment is unsupported".into()),
    }
}

fn is_path_segment(node: Node<'_, '_>) -> bool {
    [
        "LineSegment",
        "PolyLineSegment",
        "BezierSegment",
        "PolyBezierSegment",
        "QuadraticBezierSegment",
        "PolyQuadraticBezierSegment",
        "ArcSegment",
    ]
    .iter()
    .any(|name| is_fixed_node(node, name))
}

fn append_path_segment(segment: Node<'_, '_>, output: &mut String) -> Result<()> {
    match segment.tag_name().name() {
        "LineSegment" => {
            let [x, y] = segment
                .attribute("Point")
                .and_then(parse_vector_point)
                .ok_or("An XPS LineSegment has an invalid endpoint")?;
            write!(output, " L {x} {y}")?;
        }
        "PolyLineSegment" => {
            let values = path_number_list(segment, "Points")?;
            if values.len() < 2 || !values.len().is_multiple_of(2) {
                return Err("An XPS PolyLineSegment has invalid points".into());
            }
            for point in values.chunks_exact(2) {
                write!(output, " L {} {}", point[0], point[1])?;
            }
        }
        "BezierSegment" => {
            let [x1, y1] = required_vector_point(segment, "Point1")?;
            let [x2, y2] = required_vector_point(segment, "Point2")?;
            let [x, y] = required_vector_point(segment, "Point3")?;
            write!(output, " C {x1} {y1} {x2} {y2} {x} {y}")?;
        }
        "PolyBezierSegment" => {
            let values = path_number_list(segment, "Points")?;
            if values.len() < 6 || !values.len().is_multiple_of(6) {
                return Err("An XPS PolyBezierSegment has invalid points".into());
            }
            for points in values.chunks_exact(6) {
                write!(
                    output,
                    " C {} {} {} {} {} {}",
                    points[0], points[1], points[2], points[3], points[4], points[5]
                )?;
            }
        }
        "QuadraticBezierSegment" => {
            let [x1, y1] = required_vector_point(segment, "Point1")?;
            let [x, y] = required_vector_point(segment, "Point2")?;
            write!(output, " Q {x1} {y1} {x} {y}")?;
        }
        "PolyQuadraticBezierSegment" => {
            let values = path_number_list(segment, "Points")?;
            if values.len() < 4 || !values.len().is_multiple_of(4) {
                return Err("An XPS PolyQuadraticBezierSegment has invalid points".into());
            }
            for points in values.chunks_exact(4) {
                write!(
                    output,
                    " Q {} {} {} {}",
                    points[0], points[1], points[2], points[3]
                )?;
            }
        }
        "ArcSegment" => {
            let [x, y] = required_vector_point(segment, "Point")?;
            let [radius_x, radius_y] = required_vector_point(segment, "Size")?;
            let angle = segment
                .attribute("RotationAngle")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && value.abs() <= 360.0)
                .ok_or("An XPS ArcSegment has an invalid rotation angle")?;
            let large = parse_xps_bool(segment.attribute("IsLargeArc"), false)?;
            let sweep = match segment.attribute("SweepDirection") {
                Some("Clockwise") => 1,
                Some("Counterclockwise") => 0,
                _ => return Err("An XPS ArcSegment has an invalid sweep direction".into()),
            };
            if radius_x == 0.0 || radius_y == 0.0 {
                write!(output, " L {x} {y}")?;
                return Ok(());
            }
            write!(
                output,
                " A {radius_x} {radius_y} {angle} {} {sweep} {x} {y}",
                u8::from(large)
            )?;
        }
        _ => return Err("An XPS path segment is unsupported".into()),
    }
    Ok(())
}

fn required_vector_point(node: Node<'_, '_>, name: &str) -> Result<[f64; 2]> {
    node.attribute(name)
        .and_then(parse_vector_point)
        .ok_or_else(|| format!("An XPS path segment has an invalid {name}").into())
}

fn path_number_list(node: Node<'_, '_>, name: &str) -> Result<Vec<f64>> {
    let value = node
        .attribute(name)
        .ok_or("An XPS path segment has no points")?;
    if value.len() > MAX_VECTOR_PATH_BYTES {
        return Err("An XPS path segment exceeds the geometry limit".into());
    }
    let mut values = Vec::new();
    for part in value
        .split(|character: char| character == ',' || character.is_ascii_whitespace())
        .filter(|part| !part.is_empty())
    {
        let value = part
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && value.abs() <= MAX_FIXED_PAGE_SIDE_UNITS)
            .ok_or("An XPS path segment contains an invalid coordinate")?;
        values.push(value);
    }
    Ok(values)
}

fn parse_vector_point(value: &str) -> Option<[f64; 2]> {
    let mut parts = value
        .split(|character: char| character == ',' || character.is_ascii_whitespace())
        .filter(|part| !part.is_empty());
    let point = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
    if parts.next().is_some()
        || point
            .iter()
            .any(|value: &f64| !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
    {
        return None;
    }
    Some(point)
}

fn parse_xps_bool(value: Option<&str>, default: bool) -> Result<bool> {
    match value {
        None => Ok(default),
        Some("true" | "1") => Ok(true),
        Some("false" | "0") => Ok(false),
        _ => Err("An XPS path geometry has an invalid boolean".into()),
    }
}

fn parse_vector_number(value: &str) -> Result<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "An XPS vector value is not finite".into())
}

fn write_svg_opacity(svg: &mut String, value: &str) -> Result<()> {
    let opacity = parse_vector_number(value)?;
    if !(0.0..=1.0).contains(&opacity) {
        return Err("An XPS element has unsupported opacity".into());
    }
    write!(svg, " opacity=\"{opacity}\"")?;
    Ok(())
}

fn write_svg_transform(svg: &mut String, matrix: [f64; 6]) -> Result<()> {
    if matrix
        .iter()
        .any(|value| !value.is_finite() || value.abs() > MAX_FIXED_PAGE_SIDE_UNITS)
    {
        return Err("An XPS render transform exceeds the coordinate limit".into());
    }
    write!(
        svg,
        " transform=\"matrix({},{},{},{},{},{})\"",
        matrix[0], matrix[1], matrix[2], matrix[3], matrix[4], matrix[5]
    )?;
    Ok(())
}

fn escape_svg_attribute(value: &str, output: &mut String) {
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            character => output.push(character),
        }
    }
}

fn add_xps_package_resource(
    resources: &mut HashSet<String>,
    part_sizes: &BTreeMap<String, u64>,
    resource: &str,
) -> Result<()> {
    let size = part_sizes
        .get(resource)
        .copied()
        .ok_or("An XPS page resource is missing")?;
    if size > MAX_RESOURCE_BYTES as u64 {
        return Err("An XPS page resource exceeds the 8 MiB limit".into());
    }
    resources.insert(resource.to_owned());
    if resources.len() > MAX_PAGE_RESOURCES {
        return Err("An XPS page has too many package resources".into());
    }
    Ok(())
}

fn parse_package<R: Read + Seek>(
    mut input: R,
    len: u64,
    fallback: &str,
) -> Result<ParsedPackage<R>> {
    if len > MAX_INPUT as u64 {
        return Err("The XPS package exceeds the 32 MiB input limit".into());
    }
    let count = check_zip_directory(&mut input, len)
        .map_err(|_| "The XPS package has an invalid ZIP directory")?;
    if count > MAX_ENTRIES {
        return Err("The XPS package contains too many entries".into());
    }
    let mut zip = ZipArchive::new(input)?;
    if zip.len() != count {
        return Err("The XPS package contains duplicate entries".into());
    }
    let mut parts = BTreeMap::new();
    let mut part_sizes = BTreeMap::new();
    let mut expanded = 0_u64;
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index)?;
        let name = std::str::from_utf8(entry.name_raw())?.trim_end_matches('/');
        if name.len() > MAX_PATH_BYTES
            || !is_archive_path(name)
            || entry.enclosed_name().is_none()
            || entry.is_symlink()
            || entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err("The XPS package contains an unsafe or unsupported entry".into());
        }
        if !entry.is_dir() {
            let size = entry.size();
            expanded = expanded
                .checked_add(size)
                .ok_or("The XPS package size overflows")?;
            if expanded > MAX_EXPANDED_BYTES {
                return Err("The XPS package expands beyond the 128 MiB limit".into());
            }
            let name = name.to_owned();
            if parts.insert(name.clone(), index).is_some() {
                return Err("The XPS package contains duplicate paths".into());
            }
            part_sizes.insert(name, size);
        }
    }

    let content_types = read_xml(&mut zip, &parts, "[Content_Types].xml")?;
    let content_types = parse_xml(&content_types)?;
    if !content_types
        .root_element()
        .has_tag_name((CONTENT_TYPES_NS, "Types"))
    {
        return Err("The XPS package has malformed content types".into());
    }
    let mut obfuscated_fonts = HashSet::new();
    for item in content_types.root_element().children().filter(|node| {
        node.has_tag_name((CONTENT_TYPES_NS, "Override"))
            && node.attribute("ContentType")
                == Some("application/vnd.ms-package.obfuscated-opentype")
    }) {
        if let Some(path) = item.attribute("PartName") {
            obfuscated_fonts.insert(path.trim_start_matches('/').to_owned());
        }
    }
    for item in content_types.root_element().children().filter(|node| {
        node.has_tag_name((CONTENT_TYPES_NS, "Default"))
            && node.attribute("ContentType")
                == Some("application/vnd.ms-package.obfuscated-opentype")
    }) {
        let Some(extension) = item.attribute("Extension") else {
            continue;
        };
        let suffix = format!(".{}", extension.to_ascii_lowercase());
        obfuscated_fonts.extend(
            parts
                .keys()
                .filter(|path| path.to_ascii_lowercase().ends_with(&suffix))
                .cloned(),
        );
    }
    let root_rels = read_xml(&mut zip, &parts, "_rels/.rels")?;
    let root_rels = parse_xml(&root_rels)?;
    if !root_rels
        .root_element()
        .has_tag_name((RELS_NS, "Relationships"))
    {
        return Err("The XPS package has malformed root relationships".into());
    }
    let mut sequence_paths = root_rels
        .root_element()
        .children()
        .filter(|node| node.has_tag_name((RELS_NS, "Relationship")))
        .filter(|node| {
            node.attribute("TargetMode") != Some("External")
                && node
                    .attribute("Type")
                    .is_some_and(|kind| kind.ends_with("/fixedrepresentation"))
        })
        .filter_map(|node| node.attribute("Target"))
        .map(|target| resolve_target("", target))
        .collect::<Result<Vec<_>>>()?;
    if sequence_paths.len() != 1 {
        return Err("The XPS package must contain one fixed-document sequence".into());
    }
    let sequence_path = sequence_paths.pop().unwrap();
    let declared_sequence = content_types
        .root_element()
        .children()
        .filter(|node| node.has_tag_name((CONTENT_TYPES_NS, "Override")))
        .any(|node| {
            node.attribute("PartName")
                .is_some_and(|name| name.trim_start_matches('/') == sequence_path)
                && node
                    .attribute("ContentType")
                    .is_some_and(|kind| kind == XPS_SEQUENCE_TYPE || kind == OXPS_SEQUENCE_TYPE)
        });
    if !declared_sequence {
        return Err("The XPS package does not declare a supported fixed-document sequence".into());
    }
    let sequence_bytes = read_xml(&mut zip, &parts, &sequence_path)?;
    let sequence = parse_xml(&sequence_bytes)?;
    if !is_fixed_node(sequence.root_element(), "FixedDocumentSequence") {
        return Err("The XPS fixed-document sequence has an unsupported namespace".into());
    }

    let mut documents = Vec::new();
    for reference in sequence
        .root_element()
        .children()
        .filter(|node| is_fixed_node(*node, "DocumentReference"))
    {
        let source = reference
            .attribute("Source")
            .ok_or("An XPS document reference has no source")?;
        documents.push(resolve_target(&sequence_path, source)?);
        if documents.len() > MAX_DOCUMENTS {
            return Err("The XPS package contains too many fixed documents".into());
        }
    }
    if documents.is_empty() {
        return Err("The XPS package contains no fixed documents".into());
    }

    let mut pages = Vec::new();
    let mut outline = Vec::new();
    let mut seen_documents = HashSet::new();
    let mut seen_pages = HashSet::new();
    for document_path in documents {
        if !seen_documents.insert(document_path.clone()) {
            return Err("The XPS sequence repeats a fixed document".into());
        }
        let bytes = read_xml(&mut zip, &parts, &document_path)?;
        let document = parse_xml(&bytes)?;
        if !is_fixed_node(document.root_element(), "FixedDocument") {
            return Err("An XPS fixed document has an unsupported namespace".into());
        }
        let first_document_page = pages.len();
        for page_content in document
            .root_element()
            .children()
            .filter(|node| is_fixed_node(*node, "PageContent"))
        {
            let source = page_content
                .attribute("Source")
                .ok_or("An XPS page has no source")?;
            let path = resolve_target(&document_path, source)?;
            if !seen_pages.insert(path.clone()) {
                return Err("The XPS sequence repeats a fixed page".into());
            }
            if pages.len() >= MAX_PAGES {
                return Err("The XPS package contains too many fixed pages".into());
            }
            let bytes = read_xml(&mut zip, &parts, &path)?;
            let xml = parse_xml(&bytes)?;
            if !is_fixed_node(xml.root_element(), "FixedPage") {
                return Err("An XPS page has an unsupported namespace".into());
            }
            let (width, height) = fixed_page_size(xml.root_element())?;
            let mut resources = HashSet::new();
            let mut dictionary_paths = HashSet::new();
            let mut pending_dictionaries = Vec::new();
            for node in xml
                .root_element()
                .descendants()
                .filter(|node| node.is_element())
            {
                let reference = if is_fixed_node(node, "ResourceDictionary") {
                    if let Some(source) = node.attribute("Source") {
                        let resource = resolve_target(&path, source)?;
                        add_xps_package_resource(&mut resources, &part_sizes, &resource)?;
                        dictionary_paths.insert(resource.clone());
                        pending_dictionaries.push(resource);
                    }
                    None
                } else if is_fixed_node(node, "Glyphs") {
                    node.attribute("FontUri")
                } else if is_fixed_node(node, "ImageBrush") {
                    node.attribute("ImageSource")
                } else {
                    None
                };
                let Some(reference) = reference else {
                    continue;
                };
                let target = reference
                    .split_once('#')
                    .map_or(reference, |(path, _)| path);
                let resource = resolve_target(&path, target)?;
                add_xps_package_resource(&mut resources, &part_sizes, &resource)?;
            }
            let mut scanned_dictionaries = HashSet::new();
            let mut remote_dictionaries = HashMap::new();
            while let Some(dictionary_path) = pending_dictionaries.pop() {
                if !scanned_dictionaries.insert(dictionary_path.clone()) {
                    continue;
                }
                let bytes: Arc<[u8]> = Arc::from(read_xml(&mut zip, &parts, &dictionary_path)?);
                let dictionary = parse_xml(&bytes)?;
                if !is_fixed_node(dictionary.root_element(), "ResourceDictionary") {
                    return Err("An XPS remote resource part is not a resource dictionary".into());
                }
                for node in dictionary
                    .root_element()
                    .descendants()
                    .filter(|node| node.is_element())
                {
                    let reference = if is_fixed_node(node, "ResourceDictionary") {
                        if node.attribute("Source").is_some() {
                            return Err(
                                "An XPS remote dictionary cannot reference another remote dictionary".into(),
                            );
                        }
                        None
                    } else if is_fixed_node(node, "ImageBrush") {
                        node.attribute("ImageSource")
                    } else if is_fixed_node(node, "Glyphs") {
                        node.attribute("FontUri")
                    } else {
                        None
                    };
                    let Some(reference) = reference else {
                        continue;
                    };
                    let target = reference
                        .split_once('#')
                        .map_or(reference, |(path, _)| path);
                    let resource = resolve_target(&dictionary_path, target)?;
                    add_xps_package_resource(&mut resources, &part_sizes, &resource)?;
                }
                remote_dictionaries.insert(dictionary_path, bytes);
            }
            let mut resources = resources.into_iter().collect::<Vec<_>>();
            resources.sort();
            let mut dictionary_paths = dictionary_paths.into_iter().collect::<Vec<_>>();
            dictionary_paths.sort();
            let mut names = BTreeMap::new();
            let mut anchor_points = BTreeMap::new();
            let mut transform_cache = HashMap::new();
            for (name_index, (node, name)) in xml
                .root_element()
                .descendants()
                .filter(|node| node.is_element())
                .filter_map(|node| node.attribute("Name").map(|name| (node, name)))
                .enumerate()
            {
                if name_index >= MAX_NAMED_ELEMENTS {
                    return Err("An XPS page has too many named elements".into());
                }
                if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                    continue;
                }
                if node
                    .ancestors()
                    .any(|ancestor| is_fixed_node(ancestor, "ResourceDictionary"))
                {
                    continue;
                }
                let anchor = format!("xps-page-{}-anchor-{name_index}", pages.len() + 1);
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    names.entry(name.to_owned())
                {
                    entry.insert(anchor.clone());
                    if let Some(point) = named_element_point_with_resources(
                        node,
                        &path,
                        &remote_dictionaries,
                        &mut transform_cache,
                    ) {
                        anchor_points.insert(anchor, point);
                    }
                }
            }
            for link_target in page_content
                .children()
                .filter(|node| is_fixed_node(*node, "PageContent.LinkTargets"))
                .flat_map(|property| property.children())
                .filter(|node| is_fixed_node(*node, "LinkTarget"))
            {
                if names.len() >= MAX_NAMED_ELEMENTS {
                    break;
                }
                let Some(name) = link_target.attribute("Name") else {
                    continue;
                };
                if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                    continue;
                }
                let anchor_index = names.len();
                let anchor = format!(
                    "xps-page-{}-document-anchor-{anchor_index}",
                    pages.len() + 1
                );
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    names.entry(name.to_owned())
                {
                    entry.insert(anchor.clone());
                    // ECMA-388 M9.6: a LinkTarget with no matching named
                    // element addresses the top of its fixed page.
                    anchor_points.insert(anchor, (0.0, 0.0));
                }
            }
            let label = format!("Page {}", pages.len() + 1);
            pages.push(Page {
                path,
                document_path: document_path.clone(),
                label,
                width,
                height,
                names,
                anchor_points,
                dictionary_paths,
                resources,
            });
        }
        let structure_path = document_structure_path(
            &mut zip,
            &parts,
            content_types.root_element(),
            &document_path,
        );
        if let Some(structure_path) = structure_path
            && let Ok(bytes) = read_xml(&mut zip, &parts, &structure_path)
            && let Ok(structure) = parse_xml(&bytes)
            && is_structure_node(structure.root_element(), "DocumentStructure")
        {
            let mut document_anchors = HashMap::<String, Option<usize>>::new();
            for (page_index, page) in pages.iter().enumerate().skip(first_document_page) {
                for name in page.names.keys() {
                    document_anchors
                        .entry(name.clone())
                        .or_insert(Some(page_index));
                }
            }
            let outline_nodes = structure
                .root_element()
                .children()
                .find(|node| is_structure_node(*node, "DocumentStructure.Outline"))
                .and_then(|property| {
                    property
                        .children()
                        .find(|node| is_structure_node(*node, "DocumentOutline"))
                });
            let document_page_numbers = pages
                .iter()
                .enumerate()
                .map(|(index, page)| (page.path.clone(), index))
                .collect::<HashMap<_, _>>();
            if let Some(document_outline) = outline_nodes {
                for entry in document_outline
                    .children()
                    .filter(|node| is_structure_node(*node, "OutlineEntry"))
                {
                    if outline.len() >= crate::fixed::MAX_OUTLINE_ITEMS {
                        break;
                    }
                    let title = entry
                        .attribute("Description")
                        .map(str::trim)
                        .filter(|title| {
                            !title.is_empty()
                                && title.len() <= 4096
                                && !title.chars().any(char::is_control)
                        });
                    let Some(title) = title else {
                        continue;
                    };
                    let depth = match entry.attribute("OutlineLevel") {
                        None => 1,
                        Some(value) => match value.parse::<usize>() {
                            Ok(depth) => depth,
                            Err(_) => continue,
                        },
                    };
                    if !(1..=crate::fixed::MAX_OUTLINE_DEPTH).contains(&depth) {
                        continue;
                    }
                    let Some(target) = entry.attribute("OutlineTarget") else {
                        continue;
                    };
                    let Some((page, destination_point)) = outline_target_page(
                        target,
                        &structure_path,
                        &document_path,
                        &pages,
                        &document_page_numbers,
                        &document_anchors,
                    ) else {
                        continue;
                    };
                    outline.push(crate::fixed::PdfOutlineItem {
                        title: title.to_owned(),
                        page: Some(page),
                        depth: depth - 1,
                        destination_point: destination_point
                            .map(|(x, y)| hayro::kurbo::Point::new(x, y)),
                        destination_partial: None,
                    });
                }
            }
        }
    }
    if pages.is_empty() {
        return Err("The XPS package contains no fixed pages".into());
    }

    let page_numbers = pages
        .iter()
        .enumerate()
        .map(|(index, page)| (page.path.clone(), index))
        .collect::<HashMap<_, _>>();

    let mut title = fallback.to_owned();
    let mut author = None;
    let mut metadata = crate::publication_metadata::Metadata::default();
    if parts.contains_key("docProps/core.xml")
        && let Ok(bytes) = read_xml(&mut zip, &parts, "docProps/core.xml")
        && let Ok(core) = parse_xml(&bytes)
    {
        title = core
            .descendants()
            .find(|node| node.has_tag_name((DC_NS, "title")))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or(fallback)
            .to_owned();
        author = core
            .descendants()
            .find(|node| node.has_tag_name((DC_NS, "creator")))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        metadata.description = core
            .descendants()
            .find(|node| node.has_tag_name((DC_NS, "description")))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        metadata.language = core
            .descendants()
            .find(|node| node.has_tag_name((DC_NS, "language")))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
    }

    Ok(ParsedPackage {
        zip,
        parts,
        part_sizes,
        pages,
        page_numbers,
        title,
        author,
        metadata,
        obfuscated_fonts,
        outline,
    })
}

pub(crate) fn open(input: impl Read + Seek, len: u64, fallback: &str) -> Result<Document> {
    let ParsedPackage {
        mut zip,
        parts,
        pages,
        page_numbers,
        title,
        author,
        metadata,
        ..
    } = parse_package(input, len, fallback)?;

    let mut xhtml = String::from(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><meta charset=\"utf-8\"/><title>",
    );
    escape_into(&mut xhtml, &title);
    xhtml.push_str("</title></head><body>");
    let mut toc = Vec::with_capacity(pages.len());
    let mut glyphs = 0_usize;
    for (page_index, page) in pages.iter().enumerate() {
        let page_anchor = format!("xps-page-{}", page_index + 1);
        toc.push(TocEntry {
            label: page.label.clone(),
            depth: 0,
            destination: Some(Destination {
                path: CHAPTER_PATH.to_owned(),
                fragment: Some(page_anchor.clone()),
            }),
        });
        push_bounded(
            &mut xhtml,
            &format!(
                "<section id=\"{page_anchor}\" data-xps-width=\"{}\" data-xps-height=\"{}\"><h1>",
                page.width, page.height
            ),
        )?;
        escape_into(&mut xhtml, &page.label);
        push_bounded(&mut xhtml, "</h1>")?;
        for anchor in page.names.values() {
            push_bounded(&mut xhtml, "<span id=\"")?;
            escape_into(&mut xhtml, anchor);
            push_bounded(&mut xhtml, "\"></span>")?;
        }
        let bytes = read_xml(&mut zip, &parts, &page.path)?;
        let xml = parse_xml(&bytes)?;
        let mut glyph_nodes = Vec::new();
        for node in xml
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs") && is_xps_reading_glyph(*node))
        {
            if node
                .attribute("UnicodeString")
                .is_some_and(|text| !xps_unicode_string(text).is_empty())
            {
                if glyphs.saturating_add(glyph_nodes.len()) >= MAX_GLYPHS {
                    return Err("The XPS package contains too many text runs".into());
                }
                glyph_nodes.push(node);
            }
        }
        // Drawing order in XPS is not guaranteed to be reading order. When all
        // runs have usable canvas coordinates, put the page back into visual
        // top-to-bottom, left-to-right order before coalescing baselines. If a
        // producer omits coordinates, preserve its source order below.
        let positioned = glyph_nodes
            .iter()
            .map(|node| glyph_position(*node).map(|position| (*node, position)))
            .collect::<Option<Vec<_>>>();
        if let Some(mut positioned) = positioned {
            positioned.sort_by(|left, right| {
                let (_, (left_x, left_y)) = *left;
                let (_, (right_x, right_y)) = *right;
                left_y
                    .total_cmp(&right_y)
                    .then_with(|| left_x.total_cmp(&right_x))
            });
            glyph_nodes = positioned.into_iter().map(|(node, _)| node).collect();
        }
        let mut open_line = false;
        let mut previous_baseline = None;
        let mut start = 0;
        while start < glyph_nodes.len() {
            let baseline = glyph_baseline(glyph_nodes[start]);
            let mut end = start + 1;
            while end < glyph_nodes.len()
                && same_baseline(baseline, glyph_baseline(glyph_nodes[end]))
            {
                end += 1;
            }
            if !same_baseline(previous_baseline, baseline) {
                if open_line {
                    push_bounded(&mut xhtml, "</p>")?;
                }
                push_bounded(&mut xhtml, "<p>")?;
                open_line = true;
            }
            let line = order_glyph_line(glyph_nodes[start..end].to_vec());
            for node in line {
                let text = xps_unicode_string(node.attribute("UnicodeString").unwrap());
                glyphs += 1;
                if glyphs > MAX_GLYPHS {
                    return Err("The XPS package contains too many text runs".into());
                }
                let destination = link_target(node, &page.path, &pages, &page_numbers);
                if let Some(destination) = destination.as_deref() {
                    push_bounded(&mut xhtml, "<a href=\"")?;
                    escape_into(&mut xhtml, destination);
                    push_bounded(&mut xhtml, "\">")?;
                }
                if let Some(style) = glyph_style(node) {
                    push_bounded(&mut xhtml, "<span style=\"")?;
                    push_bounded(&mut xhtml, &style)?;
                    push_bounded(&mut xhtml, "\">")?;
                    escape_into(&mut xhtml, text);
                    push_bounded(&mut xhtml, "</span>")?;
                } else {
                    escape_into(&mut xhtml, text);
                }
                if destination.is_some() {
                    push_bounded(&mut xhtml, "</a>")?;
                }
            }
            previous_baseline = baseline;
            start = end;
        }
        if open_line {
            push_bounded(&mut xhtml, "</p>")?;
        }
        push_bounded(&mut xhtml, "</section>")?;
    }
    push_bounded(&mut xhtml, "</body></html>")?;

    let mut document = crate::loose::html_document(&xhtml, &title)?;
    document.title = title;
    document.author = author;
    document.metadata = metadata;
    document.toc = toc;
    Ok(document)
}

/// Preserve per-run text styling and use page-space baseline positions to
/// rebuild visual text order, while leaving fixed-page rendering and embedded
/// font resolution to the fixed-page provider.
fn glyph_style(glyph: Node<'_, '_>) -> Option<String> {
    let mut declarations = String::new();
    let (relative_em, bold, italic) = glyph_style_values(glyph);
    if let Some(size) = relative_em {
        declarations.push_str(&format!("font-size:{size}em;"));
    }
    if bold {
        declarations.push_str("font-weight:bold;");
    }
    if italic {
        declarations.push_str("font-style:italic;");
    }
    (!declarations.is_empty()).then_some(declarations)
}

fn glyph_style_values(glyph: Node<'_, '_>) -> (Option<f64>, bool, bool) {
    let relative_em = glyph
        .attribute("FontRenderingEmSize")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|size| {
            size.is_finite() && (MIN_GLYPH_SIZE_UNITS..=MAX_GLYPH_SIZE_UNITS).contains(size)
        })
        .map(|size| size / XPS_UNITS_PER_READER_EM);
    let (bold, italic) = match glyph.attribute("StyleSimulations") {
        Some("BoldSimulation") => (true, false),
        Some("ItalicSimulation") => (false, true),
        Some("BoldItalicSimulation") => (true, true),
        _ => (false, false),
    };
    (relative_em, bold, italic)
}

fn glyph_baseline(glyph: Node<'_, '_>) -> Option<f64> {
    glyph_position(glyph).map(|(_, y)| y)
}

const IDENTITY_MATRIX: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn glyph_transform(glyph: Node<'_, '_>) -> Option<[f64; 6]> {
    let mut matrix = IDENTITY_MATRIX;
    let mut depth = 0;
    let mut current = Some(glyph);
    while let Some(node) = current {
        depth += 1;
        if depth > 64 {
            return None;
        }
        let property = match node.tag_name().name() {
            "Canvas" => Some("Canvas.RenderTransform"),
            "Path" => Some("Path.RenderTransform"),
            "FixedPage" => Some("FixedPage.RenderTransform"),
            _ => None,
        };
        if property.is_some() {
            let local = matrix_transform(
                node,
                Some("RenderTransform"),
                property,
                "An XPS render transform",
            )
            .ok()?;
            if let Some(local) = local {
                matrix = compose_transform(local, matrix);
                if matrix
                    .iter()
                    .any(|value| !value.is_finite() || value.abs() > MAX_TRANSFORMED_ORIGIN_UNITS)
                {
                    return None;
                }
            }
        }
        current = node.parent();
    }
    Some(matrix)
}

fn glyph_transform_with_resources<'a, 'input>(
    glyph: Node<'a, 'input>,
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    transform_cache: &mut HashMap<usize, Option<[f64; 6]>>,
) -> Result<Option<[f64; 6]>> {
    let mut matrix = IDENTITY_MATRIX;
    let mut depth = 0usize;
    let mut current = Some(glyph);
    while let Some(node) = current {
        depth += 1;
        if depth > MAX_TRANSFORM_NODES {
            return Ok(None);
        }
        let (property, label) = match node.tag_name().name() {
            "Canvas" => (Some("Canvas.RenderTransform"), "An XPS Canvas"),
            "Path" => (Some("Path.RenderTransform"), "An XPS Path"),
            "FixedPage" => (Some("FixedPage.RenderTransform"), "An XPS FixedPage"),
            _ => (None, "An XPS render transform"),
        };
        if let Some(property) = property {
            let key = node.range().start;
            let local = if let Some(local) = transform_cache.get(&key) {
                *local
            } else {
                let has_transform = node.attribute("RenderTransform").is_some()
                    || node
                        .children()
                        .any(|child| child.is_element() && is_fixed_node(child, property));
                let local = if has_transform {
                    let scopes =
                        xps_brush_resource_scopes_for_node(node, page_path, remote_dictionaries)?;
                    matrix_transform_with_resources(
                        node,
                        Some("RenderTransform"),
                        Some(property),
                        label,
                        &scopes,
                    )?
                } else {
                    None
                };
                if transform_cache.len() < MAX_GLYPHS {
                    transform_cache.insert(key, local);
                }
                local
            };
            if let Some(local) = local {
                matrix = compose_transform(local, matrix);
                if matrix
                    .iter()
                    .any(|value| !value.is_finite() || value.abs() > MAX_TRANSFORMED_ORIGIN_UNITS)
                {
                    return Ok(None);
                }
            }
        }
        current = node.parent();
    }
    Ok(Some(matrix))
}

fn compose_transform(outer: [f64; 6], inner: [f64; 6]) -> [f64; 6] {
    [
        outer[0] * inner[0] + outer[2] * inner[1],
        outer[1] * inner[0] + outer[3] * inner[1],
        outer[0] * inner[2] + outer[2] * inner[3],
        outer[1] * inner[2] + outer[3] * inner[3],
        outer[0] * inner[4] + outer[2] * inner[5] + outer[4],
        outer[1] * inner[4] + outer[3] * inner[5] + outer[5],
    ]
}

fn transform_point(matrix: [f64; 6], point: (f64, f64)) -> (f64, f64) {
    (
        point.0 * matrix[0] + point.1 * matrix[2] + matrix[4],
        point.0 * matrix[1] + point.1 * matrix[3] + matrix[5],
    )
}

fn glyph_position(glyph: Node<'_, '_>) -> Option<(f64, f64)> {
    let mut x = finite_attribute(glyph, "OriginX")?;
    let mut y = finite_attribute(glyph, "OriginY")?;
    (x, y) = transform_point(glyph_transform(glyph)?, (x, y));
    (x.is_finite()
        && y.is_finite()
        && x.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
        && y.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS)
        .then_some((x, y))
}

fn named_element_point_with_resources<'a, 'input>(
    element: Node<'a, 'input>,
    page_path: &str,
    remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    transform_cache: &mut HashMap<usize, Option<[f64; 6]>>,
) -> Option<(f64, f64)> {
    let name = element.tag_name().name();
    if !matches!(name, "FixedPage" | "Canvas" | "Path" | "Glyphs") {
        return None;
    }
    let mut matrix =
        glyph_transform_with_resources(element, page_path, remote_dictionaries, transform_cache)
            .ok()??;
    if name == "Path" {
        let scopes =
            xps_brush_resource_scopes_for_node(element, page_path, remote_dictionaries).ok()?;
        if let Some(geometry) =
            path_geometry_data_with_resources(element, &scopes, page_path, remote_dictionaries)
                .ok()?
            && let Some(geometry_transform) = geometry.transform
        {
            matrix = compose_transform(matrix, geometry_transform);
        }
    }
    let local_point = if name == "Glyphs" {
        (
            finite_attribute(element, "OriginX")?,
            finite_attribute(element, "OriginY")?,
        )
    } else {
        (0.0, 0.0)
    };
    let point = transform_point(matrix, local_point);
    (point.0.is_finite()
        && point.1.is_finite()
        && point.0.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
        && point.1.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS)
        .then_some(point)
}

fn glyph_shape_transform(glyph: Node<'_, '_>, sideways: bool) -> Option<[f64; 4]> {
    let matrix = glyph_transform(glyph)?;
    let shape = if sideways {
        [-matrix[2], -matrix[3], matrix[0], matrix[1]]
    } else {
        [matrix[0], matrix[1], matrix[2], matrix[3]]
    };
    shape
        .iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS)
        .then_some(shape)
}

fn glyph_reading_shape_transform(glyph: Node<'_, '_>, sideways: bool) -> Option<[f64; 4]> {
    let mut shape = glyph_shape_transform(glyph, sideways)?;
    if italic_simulation(glyph) {
        // Match the 20-degree XPS italic shear before applying sideways
        // orientation and the run transform. Selection and fallback link
        // bounds use the same rendered glyph envelope.
        let shear = 20.0_f64.to_radians().tan();
        shape[2] += shape[0] * shear;
        shape[3] += shape[1] * shear;
    }
    Some(shape)
}

fn glyph_sideways(glyph: Node<'_, '_>) -> Result<bool> {
    parse_xps_bool(glyph.attribute("IsSideways"), false)
}

fn glyph_bidi_level(glyph: Node<'_, '_>) -> Result<u8> {
    let level = glyph
        .attribute("BidiLevel")
        .map(str::parse::<u8>)
        .transpose()?
        .unwrap_or(0);
    if level > 125 {
        return Err("An XPS glyph run has an unsupported bidi level".into());
    }
    Ok(level)
}

fn xps_bidi_advance_direction(level: u8) -> f64 {
    if level.is_multiple_of(2) { 1.0 } else { -1.0 }
}

fn italic_simulation(glyph: Node<'_, '_>) -> bool {
    matches!(
        glyph.attribute("StyleSimulations"),
        Some("ItalicSimulation" | "BoldItalicSimulation")
    )
}

fn xps_table_bytes<'a>(face: &'a FontRef<'_>, tag: &[u8; 4]) -> Option<&'a [u8]> {
    face.table_data(Tag::new(tag)).map(|table| table.as_bytes())
}

fn xps_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    Some(u16::from_be_bytes(bytes.get(offset..end)?.try_into().ok()?))
}

fn xps_i16(bytes: &[u8], offset: usize) -> Option<i16> {
    let end = offset.checked_add(2)?;
    Some(i16::from_be_bytes(bytes.get(offset..end)?.try_into().ok()?))
}

struct XpsVorg {
    default_origin: i16,
    records: Vec<(u16, i16)>,
}

impl XpsVorg {
    fn parse(table: &[u8]) -> Option<Self> {
        if xps_u16(table, 0)? != 1 || xps_u16(table, 2)? != 0 {
            return None;
        }
        let default_origin = xps_i16(table, 4)?;
        let count = usize::from(xps_u16(table, 6)?);
        let records_end = 8_usize.checked_add(count.checked_mul(4)?)?;
        if records_end != table.len() {
            return None;
        }
        let mut records = Vec::with_capacity(count);
        let mut previous = None;
        for record in table[8..records_end].chunks_exact(4) {
            let glyph_index = xps_u16(record, 0)?;
            if previous.is_some_and(|previous| glyph_index <= previous) {
                return None;
            }
            previous = Some(glyph_index);
            records.push((glyph_index, xps_i16(record, 2)?));
        }
        Some(Self {
            default_origin,
            records,
        })
    }

    fn origin(&self, glyph: u16) -> i16 {
        self.records
            .binary_search_by_key(&glyph, |(glyph_index, _)| *glyph_index)
            .map(|index| self.records[index].1)
            .unwrap_or(self.default_origin)
    }
}

fn xps_vertical_metric(vhea: &[u8], vmtx: &[u8], glyph: u16) -> Option<(u16, i16)> {
    let metric_count = usize::from(xps_u16(vhea, 34)?);
    if metric_count == 0 {
        return None;
    }
    let glyph = usize::from(glyph);
    let advance_index = glyph.min(metric_count - 1);
    let advance_offset = advance_index.checked_mul(4)?;
    let advance = xps_u16(vmtx, advance_offset)?;
    let bearing_offset = if glyph < metric_count {
        glyph.checked_mul(4)?.checked_add(2)?
    } else {
        metric_count
            .checked_mul(4)?
            .checked_add(glyph.checked_sub(metric_count)?.checked_mul(2)?)?
    };
    Some((advance, xps_i16(vmtx, bearing_offset)?))
}

fn xps_sideways_font_metrics(
    face: &FontRef<'_>,
    glyph: GlyphId,
    glyph_em_size: f64,
    horizontal_advance: f64,
    metrics: &skrifa::metrics::GlyphMetrics<'_>,
    vorg: Option<&XpsVorg>,
) -> Option<(f64, f64, f64)> {
    let head = xps_table_bytes(face, b"head")?;
    let units_per_em = f64::from(xps_u16(head, 18)?);
    if !(16.0..=16_384.0).contains(&units_per_em) {
        return None;
    }
    let scale = glyph_em_size / units_per_em;
    let vertical_metrics = match (
        xps_table_bytes(face, b"vhea"),
        xps_table_bytes(face, b"vmtx"),
    ) {
        (Some(vhea), Some(vmtx)) => Some(xps_vertical_metric(
            vhea,
            vmtx,
            u16::try_from(glyph.to_u32()).ok()?,
        )?),
        (None, None) => None,
        _ => return None,
    };
    let top_origin = if let Some(vorg) = vorg {
        f64::from(vorg.origin(u16::try_from(glyph.to_u32()).ok()?)) * scale
    } else if let Some((_, top_side_bearing)) = vertical_metrics {
        let bounds = metrics.bounds(glyph)?;
        f64::from(bounds.y_max) + f64::from(top_side_bearing) * scale
    } else {
        let os2 = xps_table_bytes(face, b"OS/2");
        let (ascender, _) = if let Some(os2) = os2.filter(|table| table.len() >= 78) {
            (xps_i16(os2, 68)?, xps_i16(os2, 70)?)
        } else {
            let hhea = xps_table_bytes(face, b"hhea")?;
            (xps_i16(hhea, 4)?, xps_i16(hhea, 6)?)
        };
        f64::from(ascender) * scale
    };
    let default_advance = if let Some((advance, _)) = vertical_metrics {
        f64::from(advance) * scale
    } else {
        let os2 = xps_table_bytes(face, b"OS/2");
        let descender = if let Some(os2) = os2.filter(|table| table.len() >= 78) {
            xps_i16(os2, 70)?.unsigned_abs()
        } else {
            xps_i16(xps_table_bytes(face, b"hhea")?, 6)?.unsigned_abs()
        };
        top_origin + f64::from(descender) * scale
    };
    (horizontal_advance.is_finite()
        && horizontal_advance >= 0.0
        && top_origin.is_finite()
        && top_origin.abs() <= MAX_TRANSFORMED_ORIGIN_UNITS
        && default_advance.is_finite()
        && default_advance > 0.0
        && default_advance <= MAX_TRANSFORMED_ORIGIN_UNITS)
        .then_some((horizontal_advance / 2.0, top_origin, default_advance))
}

fn xps_directional_glyph_metrics(
    entry: &XpsGlyphIndex,
    default_advance: f64,
    em_size: f64,
    bold: bool,
    bidi_level: u8,
) -> (f64, f64, f64) {
    let advance = entry
        .advance
        .map(|advance| advance * em_size / 100.0)
        .unwrap_or_else(|| default_advance + if bold { em_size * 0.02 } else { 0.0 });
    let direction = xps_bidi_advance_direction(bidi_level);
    let u_offset = entry.u_offset.unwrap_or(0.0) * em_size / 100.0 * direction;
    let v_offset = entry.v_offset.unwrap_or(0.0) * em_size / 100.0;
    (advance, u_offset, v_offset)
}

fn glyph_advance(character: char, em: f64) -> f64 {
    let code = character as u32;
    if matches!(code, 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0xfe00..=0xfe0f) {
        0.0
    } else if matches!(code, 0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff01..=0xffee | 0x20000..=0x2fa1f)
    {
        em
    } else if character.is_whitespace() {
        em * 0.32
    } else if character.is_ascii_punctuation() {
        em * 0.42
    } else {
        em * 0.55
    }
}

fn glyph_bounds(
    x: f64,
    baseline: f64,
    em: f64,
    text_width: f64,
    page_width: f32,
    page_height: f32,
    transform: [f64; 4],
    rtl: bool,
) -> PdfTextRect {
    let page_width = f64::from(page_width);
    let height = f64::from(page_height);
    let advance = text_width.max(em * 0.1);
    let (local_left, local_right) = if rtl { (-advance, 0.0) } else { (0.0, advance) };
    let corners = [
        (local_left, -em * 0.8),
        (local_right, -em * 0.8),
        (local_left, em * 0.2),
        (local_right, em * 0.2),
    ]
    .map(|(dx, dy)| {
        (
            x + transform[0] * dx + transform[2] * dy,
            baseline + transform[1] * dx + transform[3] * dy,
        )
    });
    let (min_x, max_x) = corners
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), corner| {
            (min.min(corner.0), max.max(corner.0))
        });
    let (min_y, max_y) = corners
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), corner| {
            (min.min(corner.1), max.max(corner.1))
        });
    let left = (min_x / page_width).clamp(0.0, 1.0);
    let right = (max_x / page_width)
        .clamp(0.0, 1.0)
        .max((left + 0.000_1).min(1.0));
    let top = (min_y / height).clamp(0.0, 1.0);
    let bottom = (max_y / height)
        .clamp(0.0, 1.0)
        .max((top + 0.000_1).min(1.0));
    PdfTextRect {
        x0: left as f32,
        y0: top as f32,
        x1: right as f32,
        y1: bottom as f32,
    }
}

fn union_text_rect(left: PdfTextRect, right: PdfTextRect) -> PdfTextRect {
    PdfTextRect {
        x0: left.x0.min(right.x0),
        y0: left.y0.min(right.y0),
        x1: left.x1.max(right.x1),
        y1: left.y1.max(right.y1),
    }
}

fn xps_page_rect(
    corners: &[(f64, f64); 4],
    page_width: f64,
    page_height: f64,
) -> Option<PdfTextRect> {
    if !page_width.is_finite()
        || !page_height.is_finite()
        || page_width <= 0.0
        || page_height <= 0.0
    {
        return None;
    }
    let (min_x, max_x, min_y, max_y) = corners.iter().try_fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(min_x, max_x, min_y, max_y), (x, y)| {
            (x.is_finite() && y.is_finite()).then_some((
                min_x.min(*x),
                max_x.max(*x),
                min_y.min(*y),
                max_y.max(*y),
            ))
        },
    )?;
    let left = (min_x / page_width).clamp(0.0, 1.0);
    let right = (max_x / page_width).clamp(0.0, 1.0);
    let top = (min_y / page_height).clamp(0.0, 1.0);
    let bottom = (max_y / page_height).clamp(0.0, 1.0);
    let (x0, x1) = if right <= left {
        ((left - 0.000_1).max(0.0), (right + 0.000_1).min(1.0))
    } else {
        (left, right)
    };
    let (y0, y1) = if bottom <= top {
        ((top - 0.000_1).max(0.0), (bottom + 0.000_1).min(1.0))
    } else {
        (top, bottom)
    };
    (x0 < x1 && y0 < y1).then_some(PdfTextRect {
        x0: x0 as f32,
        y0: y0 as f32,
        x1: x1 as f32,
        y1: y1 as f32,
    })
}

fn finite_attribute(node: Node<'_, '_>, name: &str) -> Option<f64> {
    node.attribute(name)?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn fixed_page_size(page: Node<'_, '_>) -> Result<(f64, f64)> {
    let width = finite_attribute(page, "Width").ok_or("An XPS fixed page has no finite width")?;
    let height =
        finite_attribute(page, "Height").ok_or("An XPS fixed page has no finite height")?;
    if !(0.0..=MAX_FIXED_PAGE_SIDE_UNITS).contains(&width)
        || !(0.0..=MAX_FIXED_PAGE_SIDE_UNITS).contains(&height)
        || width == 0.0
        || height == 0.0
    {
        return Err("An XPS fixed page has unsupported dimensions".into());
    }
    Ok((width, height))
}

fn parse_matrix(value: &str) -> Option<[f64; 6]> {
    let mut parts = value.split(',');
    let mut matrix = [0.0; 6];
    for value in &mut matrix {
        *value = parts.next()?.trim().parse::<f64>().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    matrix
        .iter()
        .all(|value| value.is_finite())
        .then_some(matrix)
}

fn glyph_origin_x(glyph: Node<'_, '_>) -> Option<f64> {
    glyph_position(glyph).map(|(x, _)| x)
}

fn order_glyph_line<'a, 'input>(mut line: Vec<Node<'a, 'input>>) -> Vec<Node<'a, 'input>> {
    // XPS stores drawing order, which need not match reading order. If every
    // run on this baseline has a usable horizontal origin, sort it left-to-
    // right. Keep source order when coordinates are absent or malformed.
    if line.iter().all(|node| glyph_origin_x(*node).is_some()) {
        line.sort_by(|left, right| {
            glyph_origin_x(*left)
                .unwrap()
                .total_cmp(&glyph_origin_x(*right).unwrap())
        });
    }
    line
}

fn same_baseline(previous: Option<f64>, current: Option<f64>) -> bool {
    previous
        .zip(current)
        .is_some_and(|(old_y, y)| (old_y - y).abs() <= SAME_BASELINE_TOLERANCE_UNITS)
}

fn link_target(
    glyph: Node<'_, '_>,
    page_path: &str,
    pages: &[Page],
    page_numbers: &HashMap<String, usize>,
) -> Option<String> {
    let target = glyph
        .ancestors()
        .find_map(|node| node.attribute("NavigateUri"))?;
    if target.len() > 2048 || target.chars().any(char::is_control) {
        return None;
    }
    if target.starts_with("https://")
        || target.starts_with("http://")
        || target.starts_with("mailto:")
    {
        return Some(target.to_owned());
    }
    let (target_path, fragment) = target.split_once('#').unwrap_or((target, ""));
    let fragment = if fragment.is_empty() {
        None
    } else {
        Some(decode_part_uri(fragment).ok()?)
    };
    let path = if target_path.is_empty() {
        page_path.to_owned()
    } else {
        resolve_target(page_path, target_path).ok()?
    };
    let page_index = if let Some(page_index) = page_numbers.get(&path).copied() {
        page_index
    } else {
        let fragment = fragment.as_deref()?;
        pages
            .iter()
            .position(|page| page.document_path == path && page.names.contains_key(fragment))?
    };
    let Some(fragment) = fragment else {
        return Some(format!("#xps-page-{}", page_index + 1));
    };
    let Some(anchor) = pages[page_index].names.get(&fragment) else {
        // OpenXPS M9.7 says consumers ignore an unknown fragment rather than
        // dropping a valid hyperlink to its fixed page.
        return Some(format!("#xps-page-{}", page_index + 1));
    };
    Some(format!("#{anchor}"))
}

fn page_anchor_destination(anchor: &str, pages: &[Page]) -> Option<(usize, Option<(f64, f64)>)> {
    if let Some(page) = anchor
        .strip_prefix("xps-page-")
        .and_then(|suffix| suffix.parse::<usize>().ok())
        .and_then(|page| page.checked_sub(1))
        .filter(|page| *page < pages.len())
    {
        return Some((page, Some((0.0, 0.0))));
    }
    pages.iter().enumerate().find_map(|(page, candidate)| {
        candidate
            .anchor_points
            .get(anchor)
            .copied()
            .map(|point| (page, Some(point)))
            .or_else(|| {
                candidate
                    .names
                    .values()
                    .any(|name| name == anchor)
                    .then_some((page, None))
            })
    })
}

fn is_fixed_node(node: Node<'_, '_>, name: &str) -> bool {
    node.tag_name().name() == name
        && node
            .tag_name()
            .namespace()
            .is_some_and(|namespace| namespace == XPS_NS || namespace == OXPS_NS)
}

fn resolve_target(source: &str, target: &str) -> Result<String> {
    let target = decode_part_uri(target)?;
    if target.is_empty() || target.len() > MAX_PATH_BYTES {
        return Err("The XPS package has an unsupported part URI".into());
    }
    let absolute = target.starts_with('/');
    let mut parts = if absolute {
        Vec::new()
    } else {
        source
            .rsplit_once('/')
            .map(|(parent, _)| parent.split('/').collect::<Vec<_>>())
            .unwrap_or_default()
    };
    for segment in target.trim_start_matches('/').split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err("An XPS part URI escapes the package".into());
                }
            }
            value => parts.push(value),
        }
    }
    let resolved = parts.join("/");
    if resolved.is_empty() || resolved.len() > MAX_PATH_BYTES || !is_archive_path(&resolved) {
        return Err("The XPS package has an invalid part URI".into());
    }
    Ok(resolved)
}

fn decode_part_uri(target: &str) -> Result<String> {
    if target.is_empty() || target.len() > MAX_PATH_BYTES * 3 {
        return Err("The XPS package has an unsupported part URI".into());
    }
    let bytes = target.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = if bytes[index] == b'%' {
            let high = bytes
                .get(index + 1)
                .and_then(|value| (*value as char).to_digit(16))
                .ok_or("The XPS package has a malformed part URI escape")?;
            let low = bytes
                .get(index + 2)
                .and_then(|value| (*value as char).to_digit(16))
                .ok_or("The XPS package has a malformed part URI escape")?;
            index += 3;
            let decoded = ((high << 4) | low) as u8;
            if matches!(decoded, b'/' | b'\\' | b'?' | b'#' | 0) {
                return Err("The XPS package URI encodes a path separator or delimiter".into());
            }
            decoded
        } else {
            let decoded = bytes[index];
            index += 1;
            decoded
        };
        decoded.push(byte);
    }
    let decoded = String::from_utf8(decoded)?;
    if decoded.chars().any(|character| {
        character == '\\' || character.is_control() || matches!(character, '?' | '#')
    }) {
        return Err("The XPS package has an invalid part URI".into());
    }
    Ok(decoded)
}

fn read_xml<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    path: &str,
) -> Result<Vec<u8>> {
    read_part(
        zip,
        parts,
        path,
        MAX_PART_BYTES,
        "An XPS XML part exceeds the 4 MiB limit",
    )
}

fn read_part<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    path: &str,
    maximum: usize,
    oversized: &'static str,
) -> Result<Vec<u8>> {
    let index = *parts.get(path).ok_or("An XPS package part is missing")?;
    let mut entry = zip.by_index(index)?;
    if entry.size() > maximum as u64 {
        return Err(oversized.into());
    }
    let expected = entry.size();
    let mut bytes = Vec::with_capacity(expected as usize);
    entry
        .by_ref()
        .take(maximum as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > maximum || bytes.len() as u64 != expected {
        return Err("An XPS package part is truncated or exceeds its limit".into());
    }
    Ok(bytes)
}

fn parse_xml(bytes: &[u8]) -> Result<Xml<'_>> {
    let source = std::str::from_utf8(bytes)?;
    Xml::parse_with_options(
        source,
        ParsingOptions {
            nodes_limit: MAX_XML_NODES,
            ..ParsingOptions::default()
        },
    )
    .map_err(|error| format!("The XPS XML is malformed: {error}").into())
}

fn push_bounded(out: &mut String, value: &str) -> Result<()> {
    if out
        .len()
        .checked_add(value.len())
        .is_none_or(|size| size > MAX_OUTPUT_BYTES)
    {
        return Err("The extracted XPS text exceeds the 8 MiB output limit".into());
    }
    out.push_str(value);
    Ok(())
}

fn escape_into(out: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            character => out.push(character),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zip::{ZipWriter, write::SimpleFileOptions};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn generated_reader_font_family_is_bounded_and_css_safe() {
        assert_eq!(reader_font_family(" Aptos Display "), Some("Aptos Display"));
        assert_eq!(
            reader_font_family("Noto Sans CJK SC"),
            Some("Noto Sans CJK SC")
        );
        assert_eq!(reader_font_family("思源黑体"), Some("思源黑体"));
        assert_eq!(reader_font_family("Aptos\";color:red"), None);
        assert_eq!(reader_font_family(&"A".repeat(129)), None);
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_indices_parse_metrics_clusters_and_utf16_caret_stops() {
        let glyphs = parse_xps_indices("(2:3)94;76;88;(2:1)162", "a\u{0301}bc").unwrap();
        assert_eq!(glyphs.len(), 4);
        assert_eq!(glyphs[0].glyph, Some(94));
        assert_eq!(glyphs[0].cluster_code_units, 2);
        assert_eq!(glyphs[0].cluster_glyph_count, Some(3));
        assert_eq!(glyphs[1].cluster_code_units, 0);
        assert_eq!(glyphs[2].cluster_code_units, 0);
        assert_eq!(glyphs[3].cluster_code_units, 2);

        let positioned = parse_xps_indices(",88;1,59,1,-2", "ab").unwrap();
        assert_eq!(positioned[0].glyph, None);
        assert_eq!(positioned[0].advance, Some(88.0));
        assert_eq!(positioned[1].glyph, Some(1));
        assert_eq!(positioned[1].u_offset, Some(1.0));
        assert_eq!(positioned[1].v_offset, Some(-2.0));

        let stops = parse_xps_caret_stops("fffd", "a\u{1f600}b").unwrap();
        assert_eq!(stops.len(), 5);
        assert_eq!(&stops[..4], &[true, true, true, true]);
        assert!(stops[4]);
        assert!(parse_xps_indices("(3:2)1", "ab").is_err());
        assert!(parse_xps_indices("1,-1", "a").is_err());
        assert!(parse_xps_indices("1,1,2,3,4", "a").is_err());
        assert!(parse_xps_caret_stops("z", "a").is_err());
        assert!(parse_xps_caret_stops("f", "").is_err());
        assert_eq!(xps_unicode_string("{}{literal}"), "{literal}");
        assert_eq!(xps_bidi_advance_direction(0), 1.0);
        assert_eq!(xps_bidi_advance_direction(2), 1.0);
        assert_eq!(xps_bidi_advance_direction(1), -1.0);
        assert_eq!(xps_bidi_advance_direction(3), -1.0);
        let directional = parse_xps_indices("1,100,5,2", "a").unwrap();
        assert_eq!(
            xps_directional_glyph_metrics(&directional[0], 12.0, 16.0, false, 0),
            (16.0, 0.8, 0.32)
        );
        assert_eq!(
            xps_directional_glyph_metrics(&directional[0], 12.0, 16.0, false, 1),
            (16.0, -0.8, 0.32)
        );
        assert!(xps_is_opaque_black("#000000"));
        assert!(xps_is_opaque_black("#ff000000"));
        assert!(!xps_is_opaque_black("#7f000000"));
        assert!(!xps_is_opaque_black("#00000000"));
        assert_eq!(xps_gray_ink("#FF0000"), Some((54, 255)));
        assert_eq!(xps_gray_ink("#8000FF00"), Some((182, 128)));
        assert_eq!(xps_gray_ink("sc#0.5,0.25,0.75"), Some((154, 255)));
        assert_eq!(xps_gray_ink("sc#0.5,-1,2,0"), Some((182, 128)));
        assert_eq!(xps_gray_ink("#F00"), None);
        assert_eq!(xps_gray_ink("sc#1e-3,0,0"), None);
        assert_eq!(xps_gray_ink("sc#NaN,0,0"), None);
        assert_eq!(xps_gray_ink("sc#0,0"), None);
        assert_eq!(
            xps_color("sc#0.5,0.25,0.75").unwrap(),
            "rgba(188,137,225,1.000000)"
        );
        assert_eq!(
            xps_color("sc#1.5,0.5,0.25,0.75").unwrap(),
            "rgba(188,137,225,1.000000)"
        );
        assert_eq!(
            xps_color("sc#-1,0.5,0.25,0.75").unwrap(),
            "rgba(188,137,225,0.000000)"
        );
        assert!(xps_color("sc#1e-3,0,0").is_err());
        assert!(xps_color(&format!("sc#{}", "1".repeat(MAX_XPS_SCRGB_COLOR_BYTES + 1))).is_err());
        assert!(parse_xps_color_float(&"1".repeat(MAX_XPS_COLOR_COMPONENT_BYTES + 1)).is_none());
        let opacity_xml = parse_xml(
            br#"<Glyphs xmlns="http://schemas.microsoft.com/xps/2005/06" Opacity="0.5"/>"#,
        )
        .unwrap();
        assert_eq!(
            xps_glyph_opacity(opacity_xml.root_element(), 128, 1.0),
            Some(64)
        );
        assert_eq!(
            xps_element_opacity(opacity_xml.root_element()).unwrap(),
            0.5
        );
        let invalid_opacity_xml = parse_xml(
            br#"<Glyphs xmlns="http://schemas.microsoft.com/xps/2005/06" Opacity="1.1"/>"#,
        )
        .unwrap();
        assert!(xps_element_opacity(invalid_opacity_xml.root_element()).is_err());
        let mask_xml = parse_xml(
            br##"<Glyphs xmlns="http://schemas.microsoft.com/xps/2005/06"><Glyphs.OpacityMask><SolidColorBrush Color="#80000000" Opacity="0.5"/></Glyphs.OpacityMask></Glyphs>"##,
        )
        .unwrap();
        let mut image_resources = HashMap::new();
        let opacity = xps_opacity_mask_alpha(
            mask_xml.root_element(),
            "Documents/1/Pages/1.fpage",
            &[],
            &[],
            &mut image_resources,
        )
        .unwrap()
        .unwrap();
        assert!((opacity - (128.0 / 255.0 * 0.5)).abs() < 0.000_001);

        let inherited_mask = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="fade" Color="#80808080"/></ResourceDictionary></FixedPage.Resources><Canvas Opacity="0.5" OpacityMask="{{StaticResource fade}}"><Glyphs Opacity="0.4" UnicodeString="x"/></Canvas></FixedPage>"##
        );
        let document = parse_xml(inherited_mask.as_bytes()).unwrap();
        let remote_dictionaries = HashMap::new();
        let (text_opacity, context_opacity, variable_masks, clips) = xps_glyph_render_opacities(
            document
                .root_element()
                .descendants()
                .find(|node| is_fixed_node(*node, "Glyphs"))
                .unwrap(),
            "Documents/1/Pages/1.fpage",
            &[],
            &remote_dictionaries,
        )
        .unwrap();
        assert!(variable_masks.is_empty());
        assert!(clips.is_empty());
        assert!((context_opacity - (0.5 * 128.0 / 255.0)).abs() < 0.000_001);
        assert!((text_opacity - (0.4 * 0.5 * 128.0 / 255.0)).abs() < 0.000_001);

        let variable_mask = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Glyphs UnicodeString="x"><Glyphs.OpacityMask><LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="40,0"><LinearGradientBrush.GradientStops><GradientStop Color="#FF000000" Offset="0"/><GradientStop Color="#00000000" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Glyphs.OpacityMask></Glyphs></FixedPage>"##
        );
        let document = parse_xml(variable_mask.as_bytes()).unwrap();
        let glyph = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        let (text_opacity, context_opacity, variable_masks, clips) = xps_glyph_render_opacities(
            glyph,
            "Documents/1/Pages/1.fpage",
            &[],
            &remote_dictionaries,
        )
        .unwrap();
        assert_eq!(text_opacity, 1.0);
        assert_eq!(context_opacity, 1.0);
        assert_eq!(variable_masks.len(), 1);
        assert!(clips.is_empty());
        assert!(
            xps_opacity_mask_alpha(
                variable_masks[0],
                "Documents/1/Pages/1.fpage",
                &[],
                &[],
                &mut HashMap::new(),
            )
            .unwrap()
            .is_none()
        );

        let visual_mask = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}"><FixedPage.Resources><ResourceDictionary><VisualBrush x:Key="visual-mask" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></ResourceDictionary></FixedPage.Resources><Glyphs UnicodeString="x" OpacityMask="{{StaticResource visual-mask}}"/></FixedPage>"##
        );
        let document = parse_xml(visual_mask.as_bytes()).unwrap();
        let glyph = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        let (_, _, variable_masks, clips) = xps_glyph_render_opacities(
            glyph,
            "Documents/1/Pages/1.fpage",
            &[],
            &remote_dictionaries,
        )
        .unwrap();
        assert_eq!(variable_masks.len(), 1);
        assert!(clips.is_empty());
        assert!(
            xps_opacity_mask_alpha(
                variable_masks[0],
                "Documents/1/Pages/1.fpage",
                &[],
                &xps_brush_resource_scopes_for_node(
                    variable_masks[0],
                    "Documents/1/Pages/1.fpage",
                    &remote_dictionaries,
                )
                .unwrap(),
                &mut HashMap::new(),
            )
            .unwrap()
            .is_none()
        );

        let resource_mask = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><LinearGradientBrush x:Key="fade" MappingMode="Absolute" StartPoint="0,0" EndPoint="40,0"><LinearGradientBrush.GradientStops><GradientStop Color="#FF000000" Offset="0"/><GradientStop Color="#00000000" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></ResourceDictionary></FixedPage.Resources><Canvas OpacityMask="{{StaticResource fade}}"><Glyphs UnicodeString="x"/></Canvas></FixedPage>"##
        );
        let document = parse_xml(resource_mask.as_bytes()).unwrap();
        let glyph = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        let (_, _, variable_masks, clips) = xps_glyph_render_opacities(
            glyph,
            "Documents/1/Pages/1.fpage",
            &[],
            &remote_dictionaries,
        )
        .unwrap();
        assert_eq!(variable_masks.len(), 1);
        assert!(is_fixed_node(variable_masks[0], "Canvas"));
        assert!(clips.is_empty());

        let clip_markup = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas Clip="M 0,0 L 20,0 20,40 0,40 Z"><Glyphs UnicodeString="x"/></Canvas></FixedPage>"##
        );
        let document = parse_xml(clip_markup.as_bytes()).unwrap();
        let glyph = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        let (_, _, variable_masks, clips) = xps_glyph_render_opacities(
            glyph,
            "Documents/1/Pages/1.fpage",
            &[],
            &remote_dictionaries,
        )
        .unwrap();
        assert!(variable_masks.is_empty());
        assert_eq!(clips.len(), 1);
        assert!(is_fixed_node(clips[0], "Canvas"));

        let ligature = parse_xps_indices("(2:1)1,100", "fi").unwrap();
        assert_eq!(
            xps_character_advances("fi", Some(&ligature), 16.0),
            Some(vec![8.0, 8.0])
        );
        let text = "a\u{0301}b";
        let stops = [true, true, false, true];
        assert_eq!(xps_caret_adjusted_word(text, 3..4, Some(&stops)), 1..4);
    }

    #[test]
    fn legal_caret_ranges_keep_ligature_clusters_and_unicode_scalars_whole() {
        assert_eq!(
            xps_legal_caret_ranges(
                "office",
                Some(&[true, true, false, true, true, true, true]),
                None,
            )
            .unwrap(),
            vec![0..1, 1..3, 3..4, 4..5, 5..6]
        );
        assert_eq!(
            xps_legal_caret_ranges("a😀b", Some(&[true, true, true, true, true]), None).unwrap(),
            vec![0..1, 1..5, 5..6]
        );
        let cluster = [XpsGlyphIndex {
            glyph: Some(1),
            cluster_code_units: 2,
            cluster_glyph_count: Some(1),
            advance: Some(100.0),
            u_offset: None,
            v_offset: None,
        }];
        assert_eq!(
            xps_legal_caret_ranges("ab", Some(&[true, true, true]), Some(&cluster)).unwrap(),
            vec![0..2]
        );
        assert!(xps_legal_caret_ranges("a".repeat(MAX_GLYPHS + 1).as_str(), None, None).is_none());
    }

    #[test]
    fn xps_vorg_requires_sorted_records_and_resolves_default_and_overrides() {
        let mut table = Vec::from([0, 1, 0, 0, 0x03, 0x84, 0, 2]);
        table.extend_from_slice(&[0, 2, 0x03, 0x52, 0, 9, 0x03, 0x4c]);
        let vorg = XpsVorg::parse(&table).unwrap();
        assert_eq!(vorg.origin(0), 900);
        assert_eq!(vorg.origin(2), 850);
        assert_eq!(vorg.origin(9), 844);

        let mut unordered = table.clone();
        unordered[8..12].copy_from_slice(&[0, 9, 0x03, 0x4c]);
        unordered[12..16].copy_from_slice(&[0, 2, 0x03, 0x52]);
        assert!(XpsVorg::parse(&unordered).is_none());
        assert!(XpsVorg::parse(&table[..table.len() - 1]).is_none());
    }

    #[test]
    fn xps_vertical_metrics_use_compact_tail_bearings() {
        let mut vhea = vec![0; 36];
        vhea[34..36].copy_from_slice(&2_u16.to_be_bytes());
        let vmtx = [
            0x03, 0x20, 0, 100, // glyph 0: advance 800, top bearing 100
            0x02, 0xbc, 0, 90, // glyph 1: advance 700, top bearing 90
            0, 80, // glyph 2: shares the last advance, has its own bearing
        ];
        assert_eq!(xps_vertical_metric(&vhea, &vmtx, 0), Some((800, 100)));
        assert_eq!(xps_vertical_metric(&vhea, &vmtx, 1), Some((700, 90)));
        assert_eq!(xps_vertical_metric(&vhea, &vmtx, 2), Some((700, 80)));
        assert_eq!(xps_vertical_metric(&vhea, &vmtx[..9], 2), None);
        vhea[34..36].copy_from_slice(&0_u16.to_be_bytes());
        assert_eq!(xps_vertical_metric(&vhea, &vmtx, 0), None);
    }

    #[test]
    fn xps_sideways_metrics_resolve_from_embedded_font_tables() {
        let bytes = fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
        let face = FontRef::from_index(&bytes, 0).unwrap();
        let vorg = xps_table_bytes(&face, b"VORG").map(|table| XpsVorg::parse(table).unwrap());
        let glyph = GlyphId::new(1);
        let metrics = face.glyph_metrics(Size::new(32.0), LocationRef::default());
        let horizontal_advance = f64::from(metrics.advance_width(glyph).unwrap());
        let (center_x, top_y, vertical_advance) = xps_sideways_font_metrics(
            &face,
            glyph,
            32.0,
            horizontal_advance,
            &metrics,
            vorg.as_ref(),
        )
        .unwrap();
        assert_eq!(center_x, horizontal_advance / 2.0);
        assert!(top_y.is_finite());
        assert!(vertical_advance.is_finite() && vertical_advance > 0.0);
    }

    #[test]
    fn sideways_runs_produce_transformed_per_cluster_selection_regions() {
        let scratch = Scratch::new();
        let path = scratch.sideways_package();
        let sequence = FixedSequence::open(fs::read(path).unwrap(), "Sideways sample").unwrap();
        let text = sequence.page_text(0).unwrap();

        assert_eq!(text.text, "AB");
        assert_eq!(text.character_spans.len(), 2);
        assert_eq!(text.character_spans[0].bytes, 0..1);
        assert_eq!(text.character_spans[1].bytes, 1..2);
        assert!(text.character_spans[0].bounds.x1 < text.character_spans[1].bounds.x0);
    }

    #[test]
    fn exact_embedded_glyphs_keep_variable_masks_and_clips() {
        let scratch = Scratch::new();
        let request = crate::fixed::RenderRequest {
            width: 256,
            height: 256,
            scale: 1.0,
            x: 0.0,
            y: 0.0,
            turns: 0,
        };
        let render = |path: PathBuf| {
            FixedSequence::open_with_fonts(
                fs::read(path).unwrap(),
                "Glyph effect sample",
                parley::FontContext::default(),
            )
            .unwrap()
            .render_vectors(0, request)
            .unwrap()
        };
        let darkness = |pixels: &[u8]| -> usize {
            pixels
                .iter()
                .map(|pixel| usize::from(255_u8.saturating_sub(*pixel)))
                .sum()
        };
        let baseline = render(scratch.glyph_link_package(false, false));
        let gradient_mask = r##"
            <Glyphs.OpacityMask>
                <LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="200,0">
                    <LinearGradientBrush.GradientStops>
                        <GradientStop Color="#FF000000" Offset="0"/>
                        <GradientStop Color="#00000000" Offset="1"/>
                    </LinearGradientBrush.GradientStops>
                </LinearGradientBrush>
            </Glyphs.OpacityMask>
        "##;
        let masked = render(scratch.glyph_link_package_with_effect(false, false, gradient_mask));
        let left_clip = r##"<Glyphs.Clip><RectangleGeometry Rect="100,60,8,60"/></Glyphs.Clip>"##;
        let clipped = render(scratch.glyph_link_package_with_effect(false, false, left_clip));

        let baseline_ink = darkness(&baseline);
        let masked_ink = darkness(&masked);
        let clipped_ink = darkness(&clipped);
        assert!(baseline_ink > 0);
        assert!(masked_ink > 0 && masked_ink < baseline_ink);
        assert!(clipped_ink > 0 && clipped_ink < baseline_ink);
    }

    #[test]
    fn sideways_italic_glyphs_keep_precise_per_cluster_selection_regions() {
        let mut layouts = Vec::new();
        for italic in [false, true] {
            let scratch = Scratch::new();
            let path = scratch.glyph_link_package(true, italic);
            let sequence = FixedSequence::open(fs::read(path).unwrap(), "Sideways italic").unwrap();
            let text = sequence.page_text(0).unwrap();

            assert_eq!(text.text, "AB");
            assert_eq!(text.character_spans.len(), 2);
            layouts.push(
                text.character_spans
                    .iter()
                    .map(|span| span.bounds)
                    .collect::<Vec<_>>(),
            );
        }
        assert_ne!(layouts[0], layouts[1]);
    }

    #[test]
    fn xps_hyperlink_regions_follow_embedded_glyph_bounds_in_both_orientations() {
        for sideways in [false, true] {
            let scratch = Scratch::new();
            let path = scratch.glyph_link_package(sideways, false);
            let sequence = FixedSequence::open(fs::read(path).unwrap(), "Glyph link").unwrap();
            let text = sequence.page_text(0).unwrap();
            let expected = text
                .character_spans
                .iter()
                .map(|span| span.bounds)
                .reduce(union_text_rect)
                .unwrap();
            let links = sequence.page_links(0).unwrap();

            assert_eq!(text.text, "AB");
            assert_eq!(links.len(), 1);
            assert_eq!(links[0].bounds, expected);
            assert_eq!(
                links[0].destination_point,
                Some(hayro::kurbo::Point::new(100.0, 100.0))
            );
        }
    }

    fn render_vector_fixture(xml: &str) -> Result<String> {
        render_vector_fixture_with_fonts(xml, &[], &HashMap::new())
    }

    fn render_vector_fixture_with_fonts(
        xml: &str,
        page_resources: &[String],
        visual_fonts: &HashMap<String, XpsVisualFont>,
    ) -> Result<String> {
        render_vector_fixture_with_resources(xml, page_resources, visual_fonts, &HashMap::new())
    }

    fn render_vector_fixture_with_resources(
        xml: &str,
        page_resources: &[String],
        visual_fonts: &HashMap<String, XpsVisualFont>,
        remote_dictionaries: &HashMap<String, Arc<[u8]>>,
    ) -> Result<String> {
        let document = parse_xml(xml.as_bytes())?;
        let page_path = "Documents/1/Pages/1.fpage";
        let mut brush_resource_scopes = vec![element_brush_resources(
            document.root_element(),
            "FixedPage.Resources",
            page_path,
            remote_dictionaries,
        )?];
        let mut svg = String::new();
        let mut node_count = 0;
        let mut brush_count = 0;
        let mut image_resources = HashMap::new();
        write_vector_children(
            document.root_element(),
            &mut svg,
            &mut node_count,
            page_path,
            page_resources,
            remote_dictionaries,
            [0.0, 0.0, 40.0, 40.0],
            &mut brush_resource_scopes,
            &mut brush_count,
            &mut image_resources,
            visual_fonts,
            false,
            0,
        )?;
        Ok(svg)
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn inline_visual_brush_canvas_resolves_page_part_source_dictionaries() {
        let page_path = "Documents/1/Pages/1.fpage";
        let page = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.Resources><ResourceDictionary Source="../Resources/brushes.dict"/></Canvas.Resources><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="{{StaticResource ink}}"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let source_path = resolve_target(page_path, "../Resources/brushes.dict").unwrap();
        let dictionary = format!(
            r##"<ResourceDictionary xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}"><SolidColorBrush x:Key="ink" Color="#FF000000"/></ResourceDictionary>"##
        );
        let remote = HashMap::from([(source_path, Arc::<[u8]>::from(dictionary.into_bytes()))]);

        let svg =
            render_vector_fixture_with_resources(&page, &[], &HashMap::new(), &remote).unwrap();
        assert!(svg.contains("fill=\"#000000\""));

        let missing =
            render_vector_fixture_with_resources(&page, &[], &HashMap::new(), &HashMap::new())
                .unwrap_err();
        assert!(
            missing
                .to_string()
                .contains("remote resource dictionary is not indexed")
        );
    }

    #[test]
    fn remote_visual_resource_rejects_nested_source_dictionary_references() {
        let page_path = "Documents/1/Pages/1.fpage";
        let page = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary Source="../Resources/visuals.dict"/></FixedPage.Resources><Path Data="M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Visual="{{StaticResource tile}}" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"/></Path.Fill></Path></FixedPage>"##
        );
        let visual_path = resolve_target(page_path, "../Resources/visuals.dict").unwrap();
        let visuals = format!(
            r##"<ResourceDictionary xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}"><Canvas x:Key="tile"><Canvas.Resources><ResourceDictionary Source="nested.dict"/></Canvas.Resources><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></ResourceDictionary>"##
        );
        let remote = HashMap::from([(visual_path, Arc::<[u8]>::from(visuals.into_bytes()))]);

        let error =
            render_vector_fixture_with_resources(&page, &[], &HashMap::new(), &remote).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("remote resource dictionary is not indexed")
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_glyphs_render_from_embedded_font_outlines() {
        let font_path = "Documents/1/Resources/noto.ttf";
        let font_bytes: Arc<[u8]> =
            Arc::from(include_bytes!("../tests/fixtures/fonts/NotoSans-Regular.ttf").as_slice());
        let visual_fonts = HashMap::from([(
            format!("{font_path}#0"),
            XpsVisualFont {
                bytes: font_bytes,
                face_index: 0,
            },
        )]);
        let page_resources = vec![font_path.to_owned()];
        let inline_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,20,20" ViewboxUnits="Absolute" Viewport="0,0,20,20" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="15" UnicodeString="A" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let resource_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><Glyphs x:Key="stamp" FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="15" UnicodeString="A" Fill="#FF000000"/></ResourceDictionary></FixedPage.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,20,20" ViewboxUnits="Absolute" Viewport="0,0,20,20" ViewportUnits="Absolute" Visual="{{StaticResource stamp}}"/></Path.Fill></Path></FixedPage>"##
        );
        let property_resource_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#FF000000"/></ResourceDictionary></FixedPage.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,20,20" ViewboxUnits="Absolute" Viewport="0,0,20,20" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="15" UnicodeString="A"><Glyphs.Fill>{{StaticResource ink}}</Glyphs.Fill></Glyphs></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );

        for xml in [inline_xml, resource_xml, property_resource_xml] {
            let svg =
                render_vector_fixture_with_fonts(&xml, &page_resources, &visual_fonts).unwrap();
            assert!(svg.contains("<pattern id=\"xps-visual-brush-0\""));
            assert!(svg.contains("matrix(14,0,0,-14,1,15)"));
            assert!(svg.contains("fill=\"rgba(0,0,0,1.000000)\""));
        }
    }

    #[test]
    fn visual_brush_glyphs_use_bounded_gradient_and_image_fills() {
        let font_path = "Documents/1/Resources/noto.ttf";
        let image_path = "Documents/1/Resources/pixel.ppm";
        let font_bytes: Arc<[u8]> =
            Arc::from(include_bytes!("../tests/fixtures/fonts/NotoSans-Regular.ttf").as_slice());
        let visual_fonts = HashMap::from([(
            format!("{font_path}#0"),
            XpsVisualFont {
                bytes: font_bytes,
                face_index: 0,
            },
        )]);
        let page_resources = vec![font_path.to_owned(), image_path.to_owned()];
        let resource_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><LinearGradientBrush x:Key="gradient" MappingMode="Absolute" StartPoint="0,0" EndPoint="20,20"><LinearGradientBrush.GradientStops><GradientStop Color="#FFFFFFFF" Offset="0"/><GradientStop Color="#FF000000" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush><ImageBrush x:Key="image" ImageSource="../Resources/pixel.ppm" Viewbox="0,0,1,1" ViewboxUnits="Absolute" Viewport="0,0,14,14" ViewportUnits="Absolute"/><VisualBrush x:Key="nested" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="F1 M 0,0 L 10,0 10,10 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></ResourceDictionary></FixedPage.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,20,20" ViewboxUnits="Absolute" Viewport="0,0,20,20" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="15" UnicodeString="A" Fill="{{StaticResource gradient}}"/><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="30" UnicodeString="B"><Glyphs.Fill>{{StaticResource image}}</Glyphs.Fill></Glyphs><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="38" UnicodeString="C" Fill="{{StaticResource nested}}"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let inline_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,20,20" ViewboxUnits="Absolute" Viewport="0,0,20,20" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="15" UnicodeString="A"><Glyphs.Fill><LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="20,20"><LinearGradientBrush.GradientStops><GradientStop Color="#FFFFFFFF" Offset="0"/><GradientStop Color="#FF000000" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Glyphs.Fill></Glyphs><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="30" UnicodeString="B"><Glyphs.Fill><ImageBrush ImageSource="../Resources/pixel.ppm" Viewbox="0,0,1,1" ViewboxUnits="Absolute" Viewport="0,0,14,14" ViewportUnits="Absolute"/></Glyphs.Fill></Glyphs><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="38" UnicodeString="C"><Glyphs.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="F1 M 0,0 L 10,0 10,10 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></Glyphs.Fill></Glyphs></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );

        for xml in [resource_xml, inline_xml] {
            let svg =
                render_vector_fixture_with_fonts(&xml, &page_resources, &visual_fonts).unwrap();
            assert!(svg.contains("<linearGradient id=\"xps-gradient-brush-"));
            assert!(svg.contains("fill=\"url(#xps-gradient-brush-"));
            assert!(svg.contains("<pattern id=\"xps-image-brush-"));
            assert!(svg.contains("fill=\"url(#xps-image-brush-"));
            assert!(svg.contains("href=\"xps-resource-0\""));
            assert!(svg.matches("<pattern id=\"xps-visual-brush-").count() >= 2);
            assert!(svg.contains("fill=\"url(#xps-visual-brush-"));
        }
    }

    #[test]
    fn visual_brush_glyphs_are_not_reading_text() {
        let xml = format!(
            r#"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Glyphs FontUri="font.ttf" FontRenderingEmSize="12" OriginX="1" OriginY="12" UnicodeString="Page"/><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,20,20" ViewboxUnits="Absolute" Viewport="0,0,20,20" ViewportUnits="Absolute"><VisualBrush.Visual><Glyphs FontUri="font.ttf" FontRenderingEmSize="12" OriginX="1" OriginY="12" UnicodeString="Watermark"/></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"#
        );
        let document = parse_xml(xml.as_bytes()).unwrap();
        let glyphs = document
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs"))
            .collect::<Vec<_>>();

        assert_eq!(glyphs.len(), 2);
        assert!(is_xps_reading_glyph(glyphs[0]));
        assert!(!is_xps_reading_glyph(glyphs[1]));
    }

    #[test]
    fn visual_brush_font_loading_ignores_unused_glyph_resources() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><Glyphs x:Key="used" FontUri="used.ttf" FontRenderingEmSize="12" OriginX="1" OriginY="12" UnicodeString="A"/><Glyphs x:Key="unused" FontUri="unused.ttf" FontRenderingEmSize="12" OriginX="1" OriginY="12" UnicodeString="B"/></ResourceDictionary></FixedPage.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,20,20" ViewboxUnits="Absolute" Viewport="0,0,20,20" ViewportUnits="Absolute" Visual="{{StaticResource used}}"/></Path.Fill></Path></FixedPage>"##
        );
        let document = parse_xml(xml.as_bytes()).unwrap();
        let resource_keys = xps_visual_resource_references(document.root_element());
        let glyphs = document
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs"))
            .collect::<Vec<_>>();

        assert!(xps_visual_font_is_referenced(glyphs[0], &resource_keys));
        assert!(!xps_visual_font_is_referenced(glyphs[1], &resource_keys));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_shapes_rtl_unicode_without_explicit_indices() {
        let font_path = "Documents/1/Resources/noto-arabic.ttf";
        let font_bytes: Arc<[u8]> = Arc::from(
            include_bytes!("../tests/fixtures/fonts/NotoSansArabic-Regular.ttf").as_slice(),
        );
        let visual_fonts = HashMap::from([(
            format!("{font_path}#0"),
            XpsVisualFont {
                bytes: font_bytes,
                face_index: 0,
            },
        )]);
        let page_resources = vec![font_path.to_owned()];
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,30,20" ViewboxUnits="Absolute" Viewport="0,0,30,20" ViewportUnits="Absolute"><VisualBrush.Visual><Glyphs FontUri="../Resources/noto-arabic.ttf" FontRenderingEmSize="14" OriginX="28" OriginY="16" UnicodeString="سلام" BidiLevel="1"/></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );

        let svg = render_vector_fixture_with_fonts(&xml, &page_resources, &visual_fonts).unwrap();

        assert!(svg.contains("<pattern id=\"xps-visual-brush-0\""));
        assert!(svg.contains("<path d=\""));
        assert!(svg.contains("matrix(14,0,0,-14,"));
    }

    #[test]
    fn xps_visual_brush_paints_sideways_glyphs_with_vertical_font_metrics() {
        let font_path = "Documents/1/Resources/noto.ttf";
        let font_bytes: Arc<[u8]> =
            Arc::from(include_bytes!("../tests/fixtures/fonts/NotoSans-Regular.ttf").as_slice());
        let visual_fonts = HashMap::from([(
            format!("{font_path}#0"),
            XpsVisualFont {
                bytes: font_bytes,
                face_index: 0,
            },
        )]);
        let page_resources = vec![font_path.to_owned()];
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,30,20" ViewboxUnits="Absolute" Viewport="0,0,30,20" ViewportUnits="Absolute"><VisualBrush.Visual><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="15" UnicodeString="A" IsSideways="true"/></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );

        let svg = render_vector_fixture_with_fonts(&xml, &page_resources, &visual_fonts).unwrap();

        assert!(svg.contains("<pattern id=\"xps-visual-brush-0\""));
        assert!(svg.contains("<path d=\""));
        assert!(svg.contains("matrix(0,-14,14,0,"));
    }

    #[test]
    fn xps_visual_brush_applies_italic_simulation_to_sideways_glyphs() {
        let font_path = "Documents/1/Resources/noto.ttf";
        let font_bytes: Arc<[u8]> =
            Arc::from(include_bytes!("../tests/fixtures/fonts/NotoSans-Regular.ttf").as_slice());
        let visual_fonts = HashMap::from([(
            format!("{font_path}#0"),
            XpsVisualFont {
                bytes: font_bytes,
                face_index: 0,
            },
        )]);
        let page_resources = vec![font_path.to_owned()];
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><VisualBrush Viewbox="0,0,30,20" ViewboxUnits="Absolute" Viewport="0,0,30,20" ViewportUnits="Absolute"><VisualBrush.Visual><Glyphs FontUri="../Resources/noto.ttf" FontRenderingEmSize="14" OriginX="1" OriginY="15" UnicodeString="A" IsSideways="true" StyleSimulations="ItalicSimulation"/></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );

        let svg = render_vector_fixture_with_fonts(&xml, &page_resources, &visual_fonts).unwrap();

        assert!(svg.contains("matrix(0,-14,14,5."));
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "reader-xps-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn package(&self, extension: &str) -> PathBuf {
            let path = self.0.join(format!("sample.{extension}"));
            let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let is_oxps = extension == "oxps";
            let fixed_ns = if is_oxps { OXPS_NS } else { XPS_NS };
            let sequence_type = if is_oxps {
                OXPS_SEQUENCE_TYPE
            } else {
                XPS_SEQUENCE_TYPE
            };
            let fixed_representation = if is_oxps {
                "http://schemas.openxps.org/oxps/v1.0/fixedrepresentation"
            } else {
                "http://schemas.microsoft.com/xps/2005/06/fixedrepresentation"
            };
            let content_types = format!(
                r#"<Types xmlns="{CONTENT_TYPES_NS}"><Override PartName="/FixedDocumentSequence.fdseq" ContentType="{sequence_type}"/></Types>"#
            );
            let root_rels = format!(
                r#"<Relationships xmlns="{RELS_NS}"><Relationship Id="r0" Type="{fixed_representation}" Target="/FixedDocumentSequence.fdseq"/></Relationships>"#
            );
            let sequence = format!(
                r#"<FixedDocumentSequence xmlns="{fixed_ns}"><DocumentReference Source="Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#
            );
            let fixed_document = format!(
                r#"<FixedDocument xmlns="{fixed_ns}"><PageContent Source="Pages/1.fpage"/><PageContent Source="Pages/2.fpage"><PageContent.LinkTargets><LinkTarget Name="target"/></PageContent.LinkTargets></PageContent></FixedDocument>"#
            );
            let first_page = format!(
                r##"<FixedPage xmlns="{fixed_ns}" Width="816" Height="1056"><Canvas Name="intro"><Glyphs OriginX="400" OriginY="40" UnicodeString=" tail"/><Glyphs OriginX="100" OriginY="40" UnicodeString="starts"/><Glyphs OriginX="250" OriginY="40" FontUri="../Resources/font.odttf" FontRenderingEmSize="18.5" StyleSimulations="BoldItalicSimulation" UnicodeString="Hello &amp; world."/><Path Data="F1 M 0,0 L 100,0 100,100 Z" Fill="#80402010" Stroke="#FF000000" StrokeThickness="3" RenderTransform="1,0,0,1,5,6" Opacity="0.75"/></Canvas><Canvas Name="transformed" RenderTransform="1,0,0,1,0,40"><Glyphs OriginX="500" OriginY="0" UnicodeString="different canvas"/></Canvas><Glyphs OriginX="100" OriginY="60" NavigateUri="2.fpage#target" UnicodeString="next"/></FixedPage>"##
            );
            let second_page = format!(
                r#"<FixedPage xmlns="{fixed_ns}" Width="816" Height="1056"><Canvas Name="target" RenderTransform="1,0,0,1,40,60"><Glyphs UnicodeString="Second page text"/></Canvas></FixedPage>"#
            );
            for (name, content) in [
                ("[Content_Types].xml", content_types.as_str()),
                ("_rels/.rels", root_rels.as_str()),
                ("FixedDocumentSequence.fdseq", sequence.as_str()),
                ("Documents/1/FixedDocument.fdoc", fixed_document.as_str()),
                ("Documents/1/Pages/1.fpage", first_page.as_str()),
                ("Documents/1/Pages/2.fpage", second_page.as_str()),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
            zip.start_file("Documents/1/Resources/font.odttf", options)
                .unwrap();
            zip.write_all(b"font-resource").unwrap();
            zip.finish().unwrap();
            path
        }

        fn fixed_page_effect_package(&self, page_attributes: &str, effect_markup: &str) -> PathBuf {
            let path = self.0.join("fixed-page-effect.xps");
            let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let content_types = format!(
                r#"<Types xmlns="{CONTENT_TYPES_NS}"><Override PartName="/FixedDocumentSequence.fdseq" ContentType="{XPS_SEQUENCE_TYPE}"/></Types>"#
            );
            let root_rels = format!(
                r#"<Relationships xmlns="{RELS_NS}"><Relationship Id="r0" Type="http://schemas.microsoft.com/xps/2005/06/fixedrepresentation" Target="/FixedDocumentSequence.fdseq"/></Relationships>"#
            );
            let sequence = format!(
                r#"<FixedDocumentSequence xmlns="{XPS_NS}"><DocumentReference Source="Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#
            );
            let document = format!(
                r#"<FixedDocument xmlns="{XPS_NS}"><PageContent Source="Pages/1.fpage"/></FixedDocument>"#
            );
            let page = format!(
                r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40" {page_attributes}>{effect_markup}<Path Data="F1 M 0,0 L 40,0 40,40 0,40 Z" Fill="#FF000000"/></FixedPage>"##
            );
            for (name, content) in [
                ("[Content_Types].xml", content_types.as_str()),
                ("_rels/.rels", root_rels.as_str()),
                ("FixedDocumentSequence.fdseq", sequence.as_str()),
                ("Documents/1/FixedDocument.fdoc", document.as_str()),
                ("Documents/1/Pages/1.fpage", page.as_str()),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            path
        }

        fn remote_brush_package(&self, extension: &str) -> PathBuf {
            let is_oxps = extension == "oxps";
            let fixed_ns = if is_oxps { OXPS_NS } else { XPS_NS };
            let key_ns = if is_oxps {
                OXPS_RESOURCE_KEY_NS
            } else {
                XPS_RESOURCE_KEY_NS
            };
            let sequence_type = if is_oxps {
                OXPS_SEQUENCE_TYPE
            } else {
                XPS_SEQUENCE_TYPE
            };
            let fixed_representation = if is_oxps {
                "http://schemas.openxps.org/oxps/v1.0/fixedrepresentation"
            } else {
                "http://schemas.microsoft.com/xps/2005/06/fixedrepresentation"
            };
            let path = self.0.join(format!("remote-brush.{extension}"));
            let content_types = format!(
                r#"<Types xmlns="{CONTENT_TYPES_NS}"><Override PartName="/FixedDocumentSequence.fdseq" ContentType="{sequence_type}"/></Types>"#
            );
            let root_rels = format!(
                r#"<Relationships xmlns="{RELS_NS}"><Relationship Id="r0" Type="{fixed_representation}" Target="/FixedDocumentSequence.fdseq"/></Relationships>"#
            );
            let sequence = format!(
                r#"<FixedDocumentSequence xmlns="{fixed_ns}"><DocumentReference Source="Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#
            );
            let document = format!(
                r#"<FixedDocument xmlns="{fixed_ns}"><PageContent Source="Pages/1.fpage"/></FixedDocument>"#
            );
            let page = format!(
                r##"<FixedPage xmlns="{fixed_ns}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary Source="../Resources/Brushes.dict"/></FixedPage.Resources><Canvas RenderTransform="{{StaticResource page-offset}}"><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="{{StaticResource reading-ink}}"/><Path Data="{{StaticResource reading-geometry}}" Fill="#FF000000"/><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="{{StaticResource reading-image}}"/></Canvas></FixedPage>"##
            );
            let brushes = format!(
                r##"<ResourceDictionary xmlns="{fixed_ns}" xmlns:x="{key_ns}"><MatrixTransform x:Key="page-offset" Matrix="1,0,0,1,6,7"/><SolidColorBrush x:Key="reading-ink" Color="#FF000000"/><PathGeometry x:Key="reading-geometry"><PathFigure StartPoint="0,0" IsClosed="true"><PathFigure.Segments><LineSegment Point="40,0"/><LineSegment Point="40,40"/></PathFigure.Segments></PathFigure></PathGeometry><ImageBrush x:Key="reading-image" ImageSource="pixel.ppm" Viewbox="0,0,1,1" ViewboxUnits="Absolute" Viewport="0,0,40,40" ViewportUnits="Absolute" TileMode="None"/></ResourceDictionary>"##
            );
            let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (name, contents) in [
                ("[Content_Types].xml", content_types.as_str()),
                ("_rels/.rels", root_rels.as_str()),
                ("FixedDocumentSequence.fdseq", sequence.as_str()),
                ("Documents/1/FixedDocument.fdoc", document.as_str()),
                ("Documents/1/Pages/1.fpage", page.as_str()),
                ("Documents/1/Resources/Brushes.dict", brushes.as_str()),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(contents.as_bytes()).unwrap();
            }
            zip.start_file("Documents/1/Resources/pixel.ppm", options)
                .unwrap();
            zip.write_all(b"P3\n1 1\n255\n0 0 0\n").unwrap();
            zip.finish().unwrap();
            path
        }

        fn sideways_package(&self) -> PathBuf {
            self.glyph_link_package(true, false)
        }

        fn glyph_link_package(&self, sideways: bool, italic: bool) -> PathBuf {
            self.glyph_link_package_with_effect(sideways, italic, "")
        }

        fn glyph_link_package_with_effect(
            &self,
            sideways: bool,
            italic: bool,
            effect_markup: &str,
        ) -> PathBuf {
            let file_name = if sideways {
                "sideways.xps"
            } else {
                "horizontal-links.xps"
            };
            let path = self.0.join(file_name);
            let font = fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
            let face = FontRef::from_index(&font, 0).unwrap();
            let a = face.charmap().map('A').unwrap().to_u32();
            let b = face.charmap().map('B').unwrap().to_u32();
            let content_types = format!(
                r#"<Types xmlns="{CONTENT_TYPES_NS}"><Override PartName="/FixedDocumentSequence.fdseq" ContentType="{XPS_SEQUENCE_TYPE}"/></Types>"#
            );
            let root_rels = format!(
                r#"<Relationships xmlns="{RELS_NS}"><Relationship Id="r0" Type="http://schemas.microsoft.com/xps/2005/06/fixedrepresentation" Target="/FixedDocumentSequence.fdseq"/></Relationships>"#
            );
            let sequence = format!(
                r#"<FixedDocumentSequence xmlns="{XPS_NS}"><DocumentReference Source="Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#
            );
            let document = format!(
                r#"<FixedDocument xmlns="{XPS_NS}"><PageContent Source="Pages/1.fpage"><PageContent.LinkTargets><LinkTarget Name="target"/></PageContent.LinkTargets></PageContent></FixedDocument>"#
            );
            let page = format!(
                r##"<FixedPage xmlns="{XPS_NS}" Width="816" Height="1056"><Glyphs Name="target" NavigateUri="#target" OriginX="100" OriginY="100" IsSideways="{sideways}"{italic_style} FontUri="../Resources/font.ttf" FontRenderingEmSize="32" Indices="{a};{b}" CaretStops="e" UnicodeString="AB">{effect_markup}</Glyphs></FixedPage>"##,
                italic_style = if italic {
                    " StyleSimulations=\"ItalicSimulation\""
                } else {
                    ""
                },
                effect_markup = effect_markup,
            );
            let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (name, bytes) in [
                ("[Content_Types].xml", content_types.as_bytes()),
                ("_rels/.rels", root_rels.as_bytes()),
                ("FixedDocumentSequence.fdseq", sequence.as_bytes()),
                ("Documents/1/FixedDocument.fdoc", document.as_bytes()),
                ("Documents/1/Pages/1.fpage", page.as_bytes()),
                ("Documents/1/Resources/font.ttf", font.as_slice()),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(bytes).unwrap();
            }
            zip.finish().unwrap();
            path
        }

        fn outline_package(&self, extension: &str) -> PathBuf {
            let path = self.0.join(format!("outline.{extension}"));
            let is_oxps = extension == "oxps";
            let fixed_ns = if is_oxps { OXPS_NS } else { XPS_NS };
            let key_ns = if is_oxps {
                OXPS_RESOURCE_KEY_NS
            } else {
                XPS_RESOURCE_KEY_NS
            };
            let structure_ns = if is_oxps {
                OXPS_STRUCTURE_NS
            } else {
                XPS_STRUCTURE_NS
            };
            let sequence_type = if is_oxps {
                OXPS_SEQUENCE_TYPE
            } else {
                XPS_SEQUENCE_TYPE
            };
            let fixed_representation = if is_oxps {
                "http://schemas.openxps.org/oxps/v1.0/fixedrepresentation"
            } else {
                "http://schemas.microsoft.com/xps/2005/06/fixedrepresentation"
            };
            let document_structure = if is_oxps {
                "http://schemas.openxps.org/oxps/v1.0/documentstructure"
            } else {
                "http://schemas.microsoft.com/xps/2005/06/documentstructure"
            };
            let content_types = format!(
                r#"<Types xmlns="{CONTENT_TYPES_NS}"><Override PartName="/FixedDocumentSequence.fdseq" ContentType="{sequence_type}"/><Override PartName="/Documents/1/Structure/DocStructure.struct" ContentType="application/vnd.ms-package.xps-documentstructure+xml"/></Types>"#
            );
            let root_rels = format!(
                r#"<Relationships xmlns="{RELS_NS}"><Relationship Id="r0" Type="{fixed_representation}" Target="/FixedDocumentSequence.fdseq"/></Relationships>"#
            );
            let sequence = format!(
                r#"<FixedDocumentSequence xmlns="{fixed_ns}"><DocumentReference Source="Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#
            );
            let document = format!(
                r#"<FixedDocument xmlns="{fixed_ns}"><PageContent Source="Pages/1.fpage"><PageContent.LinkTargets><LinkTarget Name="doc-intro"/></PageContent.LinkTargets></PageContent><PageContent Source="Pages/2.fpage"><PageContent.LinkTargets><LinkTarget Name="details"/></PageContent.LinkTargets></PageContent></FixedDocument>"#
            );
            let first_page = format!(
                r#"<FixedPage xmlns="{fixed_ns}" Width="816" Height="1056"><Canvas Name="intro"><Glyphs OriginX="10" OriginY="20" NavigateUri="../FixedDocument.fdoc#details" UnicodeString="Details"/><Glyphs OriginX="10" OriginY="40" NavigateUri="../Pages/2.fpage#missing" UnicodeString="Page top"/></Canvas></FixedPage>"#
            );
            let second_page = format!(
                r##"<FixedPage xmlns="{fixed_ns}" xmlns:x="{key_ns}" Width="816" Height="1056"><FixedPage.Resources><ResourceDictionary Source="../Resources/Transforms.dict"/></FixedPage.Resources><Canvas Name="details" RenderTransform="{{StaticResource details-transform}}"/></FixedPage>"##
            );
            let transforms = format!(
                r##"<ResourceDictionary xmlns="{fixed_ns}" xmlns:x="{key_ns}"><MatrixTransform x:Key="details-transform" Matrix="1,0,0,1,80,120"/></ResourceDictionary>"##
            );
            let document_rels = format!(
                r#"<Relationships xmlns="{RELS_NS}"><Relationship Id="structure" Type="{document_structure}" Target="Structure/DocStructure.struct"/></Relationships>"#
            );
            let structure = format!(
                r#"<DocumentStructure xmlns="{structure_ns}"><DocumentStructure.Outline><DocumentOutline><OutlineEntry Description="Preface" OutlineTarget="../FixedDocument.fdoc#doc-intro"/><OutlineEntry Description="Details" OutlineLevel="2" OutlineTarget="../Pages/2.fpage#details"/><OutlineEntry Description="Online help" OutlineLevel="3" OutlineTarget="https://example.com/help"/></DocumentOutline></DocumentStructure.Outline></DocumentStructure>"#
            );
            let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (name, content) in [
                ("[Content_Types].xml", content_types.as_str()),
                ("_rels/.rels", root_rels.as_str()),
                ("FixedDocumentSequence.fdseq", sequence.as_str()),
                ("Documents/1/FixedDocument.fdoc", document.as_str()),
                (
                    "Documents/1/_rels/FixedDocument.fdoc.rels",
                    document_rels.as_str(),
                ),
                (
                    "Documents/1/Structure/DocStructure.struct",
                    structure.as_str(),
                ),
                ("Documents/1/Pages/1.fpage", first_page.as_str()),
                ("Documents/1/Pages/2.fpage", second_page.as_str()),
                ("Documents/1/Resources/Transforms.dict", transforms.as_str()),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn xps_text_opacity_mask_rasterizes_variable_alpha_brushes() {
        let page_path = "Documents/1/Pages/1.fpage";
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Glyphs UnicodeString="mask"><Glyphs.OpacityMask><LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="40,0"><LinearGradientBrush.GradientStops><GradientStop Color="#FF000000" Offset="0"/><GradientStop Color="#00000000" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Glyphs.OpacityMask></Glyphs></FixedPage>"##
        );
        let document = parse_xml(xml.as_bytes()).unwrap();
        let glyph = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        let remote_dictionaries = HashMap::new();
        let scopes =
            xps_brush_resource_scopes_for_node(glyph, page_path, &remote_dictionaries).unwrap();
        let mut svg = String::from(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" viewBox=\"0 0 40 40\">",
        );
        let mut brush_count = 0;
        let mut image_resources = HashMap::new();
        let mask = write_opacity_mask_definition(
            glyph,
            "Glyphs.OpacityMask",
            page_path,
            &[],
            &remote_dictionaries,
            &scopes,
            [0.0, 0.0, 40.0, 40.0],
            &mut svg,
            &mut brush_count,
            &mut image_resources,
            &HashMap::new(),
            0,
        )
        .unwrap()
        .unwrap();
        svg.push_str(&format!(
            "<rect x=\"0\" y=\"0\" width=\"40\" height=\"40\" fill=\"black\" mask=\"{mask}\"/></svg>"
        ));
        let image =
            crate::svg_image::rasterize(svg.as_bytes(), 40, 40, crate::svg_image::MAX_SVG_PIXELS)
                .unwrap();
        assert!(image.get_pixel(3, 20).0[0] < 32);
        assert!(image.get_pixel(37, 20).0[0] > 223);
    }

    #[test]
    fn xps_glyph_clip_rasterizes_the_supported_geometry_subset() {
        let page_path = "Documents/1/Pages/1.fpage";
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Glyphs UnicodeString="clip"><Glyphs.Clip><PathGeometry FillRule="NonZero"><PathFigure StartPoint="0,0" IsClosed="true"><PolyLineSegment Points="20,0 20,40 0,40"/></PathFigure></PathGeometry></Glyphs.Clip></Glyphs></FixedPage>"##
        );
        let document = parse_xml(xml.as_bytes()).unwrap();
        let glyph = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        let scopes = xps_brush_resource_scopes_for_node(glyph, page_path, &HashMap::new()).unwrap();
        let mut svg = String::from(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" viewBox=\"0 0 40 40\">",
        );
        let mut definition_count = 0;
        let clip = write_clip_definition(
            glyph,
            "Glyphs.Clip",
            &scopes,
            page_path,
            &HashMap::new(),
            &mut svg,
            &mut definition_count,
        )
        .unwrap()
        .unwrap();
        svg.push_str(&format!(
            "<rect x=\"0\" y=\"0\" width=\"40\" height=\"40\" fill=\"black\" clip-path=\"{clip}\"/></svg>"
        ));
        let image =
            crate::svg_image::rasterize(svg.as_bytes(), 40, 40, crate::svg_image::MAX_SVG_PIXELS)
                .unwrap();
        assert!(image.get_pixel(10, 20).0[0] < 32);
        assert!(image.get_pixel(30, 20).0[0] > 223);

        let clip_property = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas Clip="M 0,0 L 30,0 30,40 0,40 Z"><Glyphs UnicodeString="clip"><Glyphs.Clip><RectangleGeometry Rect="0,0,20,40"/></Glyphs.Clip></Glyphs></Canvas></FixedPage>"##
        );
        let document = parse_xml(clip_property.as_bytes()).unwrap();
        let glyph = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        assert!(xps_has_clip(glyph));
        let (_, _, _, clips) =
            xps_glyph_render_opacities(glyph, page_path, &[], &HashMap::new()).unwrap();
        assert_eq!(clips.len(), 2);
        assert!(is_fixed_node(clips[0], "Glyphs"));
        assert!(is_fixed_node(clips[1], "Canvas"));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_and_oxps_follow_fixed_page_order_and_keep_safe_navigation() {
        for extension in ["xps", "oxps"] {
            let scratch = Scratch::new();
            let path = scratch.package(extension);
            let format = crate::loose::Format::for_path(&path).unwrap();
            assert_eq!(format, crate::loose::Format::Xps);
            assert_eq!(
                crate::library::DocumentFormat::for_path(&path),
                Some(crate::library::DocumentFormat::Xps)
            );
            let document = open(
                fs::File::open(path).unwrap(),
                fs::metadata(scratch.0.join(format!("sample.{extension}")))
                    .unwrap()
                    .len(),
                "Sample XPS",
            )
            .unwrap();
            assert_eq!(document.toc.len(), 2);
            assert!(document.xhtml.contains("Hello &amp; world."));
            assert!(document.xhtml.contains(
                "<p>starts<span style=\"font-size:1.15625em;font-weight:bold;font-style:italic;\">Hello &amp; world.</span> taildifferent canvas</p>"
            ));
            assert!(document.xhtml.contains("<p>next</p>"));
            assert_eq!(document.xhtml.matches("<p>").count(), 3);
            assert!(document.xhtml.contains("Second page text"));
            assert!(document.xhtml.contains("href=\"#xps-page-2-anchor-0\""));
            assert!(document.xhtml.contains("id=\"xps-page-1\""));
        }
    }

    #[test]
    fn xps_and_oxps_document_structure_outlines_resolve_bounded_page_targets() {
        for extension in ["xps", "oxps"] {
            let scratch = Scratch::new();
            let path = scratch.outline_package(extension);
            let sequence = FixedSequence::open(fs::read(path).unwrap(), "Outline sample").unwrap();
            let outline = sequence.outline();

            assert_eq!(outline.len(), 2);
            assert_eq!(outline[0].title, "Preface");
            assert_eq!(outline[0].page, Some(0));
            assert_eq!(outline[0].depth, 0);
            assert_eq!(
                outline[0].destination_point,
                Some(hayro::kurbo::Point::new(0.0, 0.0))
            );
            assert_eq!(outline[1].title, "Details");
            assert_eq!(outline[1].page, Some(1));
            assert_eq!(outline[1].depth, 1);
            assert_eq!(
                outline[1].destination_point,
                Some(hayro::kurbo::Point::new(80.0, 120.0))
            );
            let links = sequence.page_links(0).unwrap();
            assert_eq!(links.len(), 2);
            assert_eq!(links[0].target, PdfLinkTarget::Page(1));
            assert_eq!(
                links[0].destination_point,
                Some(hayro::kurbo::Point::new(80.0, 120.0))
            );
            assert_eq!(links[1].target, PdfLinkTarget::Page(1));
            assert_eq!(
                links[1].destination_point,
                Some(hayro::kurbo::Point::new(0.0, 0.0))
            );
        }
    }

    #[test]
    fn fixed_sequence_retains_order_geometry_and_bounded_package_parts() {
        let scratch = Scratch::new();
        let path = scratch.package("xps");
        let bytes = fs::read(&path).unwrap();
        let sequence = FixedSequence::open(bytes, "Sample XPS").unwrap();

        assert_eq!(sequence.page_count(), 2);
        assert_eq!(sequence.page_size(0).unwrap(), (816.0, 1056.0));
        assert_eq!(sequence.page_size(1).unwrap(), (816.0, 1056.0));
        assert_eq!(sequence.page_label(0), Some("Page 1"));
        assert_eq!(sequence.page_label(1), Some("Page 2"));
        assert_eq!(sequence.resource_count(0), 1);
        assert_eq!(sequence.resource_size(0, 0), Some(13));
        assert_eq!(
            sequence.resource_bytes(0, 0).unwrap(),
            b"font-resource".to_vec()
        );
        assert_eq!(sequence.resource_count(1), 0);
        assert!(sequence.resource_bytes(0, 1).is_err());
        let runs = sequence.text_runs(0).unwrap();
        assert_eq!(
            runs.iter().map(|run| run.text.as_str()).collect::<Vec<_>>(),
            [
                "starts",
                "Hello & world.",
                " tail",
                "different canvas",
                "next"
            ]
        );
        assert_eq!(runs[1].relative_em, Some(1.15625));
        assert!(runs[1].bold && runs[1].italic);
        assert_eq!(runs[4].link.as_deref(), Some("#xps-page-2-anchor-0"));
        let text = sequence.page_text(0).unwrap();
        assert!(text.text.contains("Hello & world."));
        assert!(!text.lines.is_empty() && !text.words.is_empty());
        assert!(text.words.iter().all(|word| {
            word.bounds.x0 >= 0.0
                && word.bounds.y0 >= 0.0
                && word.bounds.x1 <= 1.0
                && word.bounds.y1 <= 1.0
                && word.bounds.x0 < word.bounds.x1
                && word.bounds.y0 < word.bounds.y1
        }));
        let links = sequence.page_links(0).unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, PdfLinkTarget::Page(1));
        assert_eq!(
            links[0].destination_point,
            Some(hayro::kurbo::Point::new(40.0, 60.0))
        );
        let unpositioned = sequence.text_runs(1).unwrap();
        assert_eq!(unpositioned[0].text, "Second page text");
        assert_eq!(unpositioned[0].origin, None);
        let first = String::from_utf8(sequence.page_xml(0).unwrap()).unwrap();
        let second = String::from_utf8(sequence.page_xml(1).unwrap()).unwrap();
        assert!(first.contains("Hello &amp; world."));
        assert!(second.contains("Second page text"));
        assert!(sequence.page_size(2).is_err());
        assert!(sequence.page_xml(2).is_err());

        let resource = sequence.pages[0].resources[0].clone();
        let mut sequence = sequence;
        sequence
            .part_sizes
            .insert(resource, MAX_RESOURCE_BYTES as u64 + 1);
        assert!(sequence.resource_bytes(0, 0).is_err());
    }

    #[test]
    fn fixed_vector_subset_emits_bounded_paths_and_composes_canvas_transforms() {
        let scratch = Scratch::new();
        let path = scratch.package("xps");
        let sequence = FixedSequence::open(fs::read(path).unwrap(), "Sample XPS").unwrap();
        let svg = sequence
            .vector_svg(
                0,
                crate::fixed::RenderRequest {
                    width: 816,
                    height: 1056,
                    scale: 1.0,
                    x: 0.0,
                    y: 0.0,
                    turns: 0,
                },
            )
            .unwrap();

        assert!(svg.contains("<g>"));
        assert!(svg.contains("<path d=\"M 0,0 L 100,0 100,100 Z\""));
        assert!(svg.contains("fill-rule=\"nonzero\""));
        assert!(svg.contains("fill=\"rgba(64,32,16,0.501961)\""));
        assert!(svg.contains("stroke-width=\"3\""));
        assert!(svg.contains("transform=\"matrix(1,0,0,1,5,6)\""));
        assert!(svg.contains("opacity=\"0.75\""));

        let rotated = sequence
            .vector_svg(
                0,
                crate::fixed::RenderRequest {
                    width: 1056,
                    height: 816,
                    scale: 1.0,
                    x: 0.0,
                    y: 0.0,
                    turns: 1,
                },
            )
            .unwrap();
        assert!(rotated.contains("<g transform=\"matrix(0,1,-1,0,1056,0)\">"));
        assert!(rotated.ends_with("</g></svg>"));
    }

    #[test]
    fn fixed_page_opacity_and_mask_apply_to_the_page_contents() {
        let scratch = Scratch::new();
        let request = crate::fixed::RenderRequest {
            width: 40,
            height: 40,
            scale: 1.0,
            x: 0.0,
            y: 0.0,
            turns: 0,
        };
        let render = |path: PathBuf| {
            FixedSequence::open(fs::read(path).unwrap(), "FixedPage effect")
                .unwrap()
                .render_vectors(0, request)
                .unwrap()
        };
        let darkness = |pixels: &[u8]| -> usize {
            pixels
                .iter()
                .map(|pixel| usize::from(255_u8.saturating_sub(*pixel)))
                .sum()
        };
        let baseline = render(scratch.fixed_page_effect_package("", ""));
        let translucent = render(scratch.fixed_page_effect_package("Opacity=\"0.5\"", ""));
        let gradient_mask = r##"
            <FixedPage.OpacityMask>
                <LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="40,0">
                    <LinearGradientBrush.GradientStops>
                        <GradientStop Color="#FF000000" Offset="0"/>
                        <GradientStop Color="#00000000" Offset="1"/>
                    </LinearGradientBrush.GradientStops>
                </LinearGradientBrush>
            </FixedPage.OpacityMask>
        "##;
        let masked = render(scratch.fixed_page_effect_package("", gradient_mask));

        let baseline_ink = darkness(&baseline);
        assert!(baseline_ink > 0);
        assert!(darkness(&translucent) > 0 && darkness(&translucent) < baseline_ink);
        assert!(darkness(&masked) > 0 && darkness(&masked) < baseline_ink);
    }

    #[test]
    fn fixed_vector_strokes_map_joins_caps_and_scaled_dashes() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 20,0" Stroke="#FF0000" StrokeThickness="2" StrokeLineJoin="Round" StrokeStartLineCap="Square" StrokeEndLineCap="Square" StrokeDashCap="Square" StrokeDashArray="3 1" StrokeDashOffset="0.5"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert!(svg.contains("stroke-width=\"2\""));
        assert!(svg.contains("stroke-linejoin=\"round\""));
        assert!(svg.contains("stroke-linecap=\"butt\""));
        assert!(svg.contains("stroke-miterlimit=\"10\""));
        assert!(svg.contains("stroke-dasharray=\"6,2\""));
        assert!(svg.contains("stroke-dashoffset=\"1\""));
        assert!(svg.contains("<path d=\"M 0,-1 L -1,-1 L -1,1 L 0,1 Z"));

        let zero_dash = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 20,0" Stroke="#FF0000" StrokeThickness="2" StrokeDashArray="0 1"/></FixedPage>"##
        );
        assert!(
            render_vector_fixture(&zero_dash)
                .unwrap()
                .contains("stroke-dasharray=\"0,2\"")
        );

        let joined = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 20,0" Stroke="#FF0000" StrokeLineJoin="Bevel" StrokeMiterLimit="5"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&joined).unwrap();
        assert!(svg.contains("stroke-linejoin=\"bevel\""));
        assert!(svg.contains("stroke-miterlimit=\"5\""));
    }

    #[test]
    fn fixed_vector_strokes_allow_independent_dash_and_endpoint_caps() {
        for (attributes, marker) in [
            (
                r#"StrokeStartLineCap="Square" StrokeEndLineCap="Round" StrokeDashCap="Flat" StrokeDashArray="2 1""#,
                "M 0,-1 L -1,-1 L -1,1 L 0,1 Z",
            ),
            (
                r#"StrokeStartLineCap="Flat" StrokeEndLineCap="Flat" StrokeDashCap="Round" StrokeDashArray="2 1""#,
                " C ",
            ),
        ] {
            let xml = format!(
                r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 20,0" Stroke="#FF0000" StrokeThickness="2" {attributes}/></FixedPage>"##
            );
            let svg = render_vector_fixture(&xml).unwrap();
            assert!(svg.contains("stroke-linecap=\"butt\""));
            assert!(
                svg.contains(marker),
                "missing cap geometry for {attributes}"
            );
        }

        let inset_caps = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 20,0" Stroke="#FF0000" StrokeThickness="2" StrokeStartLineCap="Square" StrokeEndLineCap="Round" StrokeDashCap="Flat" StrokeDashArray="1 2" StrokeDashOffset="-0.5"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&inset_caps).unwrap();
        assert!(!svg.contains("M 1,-1 L 0,-1 L 0,1 L 1,1 Z"));
        assert!(svg.contains("M 20,1 C "));

        for attributes in [r#"StrokeDashArray="2 1 3""#, r#"StrokeMiterLimit="0.5""#] {
            let xml = format!(
                r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 20,0" Stroke="#FF0000" StrokeThickness="2" {attributes}/></FixedPage>"##
            );
            assert!(
                render_vector_fixture(&xml).is_err(),
                "accepted {attributes}"
            );
        }
    }

    #[test]
    fn fixed_vector_dashes_restart_after_unstroked_segments() {
        let cap_data = xps_dash_cap_path_data(
            "M 0,0 L 2.5,0 M 10,0 L 12.5,0",
            2.0,
            &[2.0, 2.0],
            0.0,
            XpsLineCap::Square,
            XpsLineCap::Flat,
            XpsLineCap::Flat,
            &[
                XpsStrokeSubpathCaps {
                    start_line_cap: false,
                    end_line_cap: false,
                },
                XpsStrokeSubpathCaps {
                    start_line_cap: false,
                    end_line_cap: false,
                },
            ],
        )
        .unwrap();
        assert!(cap_data.contains("M 10,-1 L 9,-1 L 9,1 L 10,1 Z"));
    }

    #[test]
    fn fixed_vector_strokes_render_triangle_dash_caps_and_open_endpoint_caps() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,10 L 20,10" Stroke="#FF0000" StrokeThickness="2" StrokeStartLineCap="Triangle" StrokeEndLineCap="Triangle" StrokeDashCap="Triangle" StrokeDashArray="2 1" StrokeDashOffset="0.5"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert!(svg.contains("stroke-linecap=\"butt\""));
        assert!(svg.contains("stroke-dasharray=\"4,2\""));
        assert!(svg.contains("stroke-dashoffset=\"1\""));
        assert_eq!(svg.matches("<path d=\"").count(), 2);
        assert_eq!(svg.matches(" Z").count(), 8);
        assert!(svg.contains("M 0,9 L -1,10 L 0,11 Z"));
        assert!(svg.contains("M 5,9 L 4,10 L 5,11 Z"));
        assert!(svg.contains("M 20,11 L 21,10 L 20,9 Z"));
    }

    #[test]
    fn fixed_vector_zero_length_triangle_dashes_render_as_diamonds() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,10 L 20,10" Stroke="#FF0000" StrokeThickness="2" StrokeStartLineCap="Triangle" StrokeEndLineCap="Triangle" StrokeDashCap="Triangle" StrokeDashArray="0 1"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert_eq!(svg.matches(" Z").count(), 22);
        assert!(svg.contains("M 0,9 L -1,10 L 0,11 Z M 0,11 L 1,10 L 0,9 Z"));
    }

    #[test]
    fn fixed_vector_triangle_dash_caps_follow_curves_and_respect_the_cap_limit() {
        let curved = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,10 C 0,0 20,0 20,10" Stroke="#FF0000" StrokeThickness="2" StrokeStartLineCap="Triangle" StrokeEndLineCap="Triangle" StrokeDashCap="Triangle" StrokeDashArray="2 1"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&curved).unwrap();
        assert!(svg.matches(" Z").count() > 4);

        let excessive = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,10 L 20,10" Stroke="#FF0000" StrokeThickness="2" StrokeStartLineCap="Triangle" StrokeEndLineCap="Triangle" StrokeDashCap="Triangle" StrokeDashArray="0.001 0.001"/></FixedPage>"##
        );
        assert!(render_vector_fixture(&excessive).is_err());
    }

    #[test]
    fn fixed_vector_closed_triangle_dashes_join_across_the_subpath_seam() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 2,2 L 20,2 L 20,20 L 2,20 Z" Stroke="#FF0000" StrokeThickness="2" StrokeStartLineCap="Triangle" StrokeEndLineCap="Triangle" StrokeDashCap="Triangle" StrokeDashArray="100 5"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert_eq!(svg.matches("<path d=\"").count(), 1);
    }

    #[test]
    fn fixed_vector_strokes_render_independent_triangle_and_round_caps() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,10 L 20,10" Stroke="#FF0000" StrokeThickness="4" StrokeStartLineCap="Triangle" StrokeEndLineCap="Round"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert!(svg.contains("stroke-linecap=\"butt\""));
        assert_eq!(svg.matches("<path d=\"").count(), 2);
        assert!(svg.contains("fill=\"#FF0000\" stroke=\"none\""));
        assert!(svg.contains("M 0,8 L -2,10 L 0,12 Z M 20,12 C "));
    }

    #[test]
    fn fixed_vector_strokes_do_not_draw_line_caps_for_closed_paths() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 2,2 L 20,2 L 20,20 Z" Stroke="#FF0000" StrokeThickness="4" StrokeStartLineCap="Triangle" StrokeEndLineCap="Round"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert_eq!(svg.matches("<path d=\"").count(), 1);
        assert!(!svg.contains("fill=\"#FF0000\""));
    }

    #[test]
    fn fixed_vector_renders_bounded_linear_gradients() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z"><Path.Fill><LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="40,40" SpreadMethod="Reflect" Opacity="0.5"><LinearGradientBrush.Transform><MatrixTransform Matrix="1,0,0,1,4,5"/></LinearGradientBrush.Transform><LinearGradientBrush.GradientStops><GradientStop Color="#FFFF0000" Offset="0"/><GradientStop Color="#000000FF" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert!(svg.contains("gradientUnits=\"userSpaceOnUse\""));
        assert!(svg.contains("x1=\"0\" y1=\"0\" x2=\"40\" y2=\"40\""));
        assert!(svg.contains("spreadMethod=\"reflect\""));
        assert!(svg.contains("gradientTransform=\"matrix(1,0,0,1,4,5)\""));
        assert!(svg.contains("fill=\"url(#xps-gradient-brush-0)\""));
        assert!(svg.contains("stop-color=\"rgba(255,0,0,1.000000)\" stop-opacity=\"0.5\""));
        assert!(svg.contains("stop-color=\"rgba(0,0,255,0.000000)\" stop-opacity=\"0.5\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_vector_renders_scrgb_linear_interpolation_as_bounded_adaptive_stops() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 L 40,40 L 0,40 Z"><Path.Fill><LinearGradientBrush MappingMode="Absolute" ColorInterpolationMode="ScRgbLinearInterpolation" StartPoint="0,0" EndPoint="40,0"><LinearGradientBrush.GradientStops><GradientStop Color="#FFFF0000" Offset="0"/><GradientStop Color="#FF0000FF" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Path.Fill></Path></FixedPage>"##
        );
        let fragment = render_vector_fixture(&xml).unwrap();
        assert!(fragment.matches("<stop offset=").count() > 2);

        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" viewBox=\"0 0 40 40\">{fragment}</svg>"
        );
        let image =
            crate::svg_image::rasterize(svg.as_bytes(), 40, 40, crate::svg_image::MAX_SVG_PIXELS)
                .unwrap();
        // At the midpoint, linear-light red/blue is brighter than direct
        // sRGB interpolation. Reader then converts the rendered color to gray.
        assert!((76..=81).contains(&image.get_pixel(20, 20).0[0]));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_vector_renders_sc_rgb_solid_and_gradient_colors() {
        let solid = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 L 40,40 L 0,40 Z" Fill="sc#0.5,0.25,0.75"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&solid).unwrap();
        assert!(svg.contains("fill=\"rgba(188,137,225,1.000000)\""));

        let gradient = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 L 40,40 L 0,40 Z"><Path.Fill><LinearGradientBrush MappingMode="Absolute" ColorInterpolationMode="ScRgbLinearInterpolation" StartPoint="0,0" EndPoint="40,0"><LinearGradientBrush.GradientStops><GradientStop Color="sc#1,1,0,0" Offset="0"/><GradientStop Color="sc#1,0,0,1" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&gradient).unwrap();
        assert!(svg.matches("<stop offset=").count() > 2);
        assert!(svg.contains("stop-color=\"rgba(255,0,0,1.000000)\""));
        assert!(svg.contains("stop-color=\"rgba(0,0,255,1.000000)\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_vector_renders_alpha_opacity_masks_for_paths_and_canvases() {
        let path = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="#FF000000"><Path.OpacityMask><SolidColorBrush Color="#80000000"/></Path.OpacityMask></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&path).unwrap();
        assert!(svg.contains("mask-type=\"alpha\""));
        assert!(svg.contains("fill=\"rgba(0,0,0,0.501961)\""));
        assert!(svg.contains("mask=\"url(#xps-opacity-mask-0)\""));
        let complete_svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" viewBox=\"0 0 40 40\">{svg}</svg>"
        );
        let image = crate::svg_image::rasterize(
            complete_svg.as_bytes(),
            40,
            40,
            crate::svg_image::MAX_SVG_PIXELS,
        )
        .unwrap();
        assert!((126..=128).contains(&image.get_pixel(20, 20).0[0]));

        let canvas = format!(
            r##"<FixedPage xmlns="{OXPS_NS}" xmlns:x="{OXPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><LinearGradientBrush x:Key="fade" MappingMode="Absolute" StartPoint="0,0" EndPoint="40,0"><LinearGradientBrush.GradientStops><GradientStop Color="#FF000000" Offset="0"/><GradientStop Color="#00000000" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></ResourceDictionary></FixedPage.Resources><Canvas OpacityMask="{{StaticResource fade}}"><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&canvas).unwrap();
        assert!(svg.contains("<linearGradient id=\"xps-gradient-brush-0\""));
        assert!(svg.contains("<mask id=\"xps-opacity-mask-1\""));
        assert!(svg.contains("mask=\"url(#xps-opacity-mask-1)\""));

        let conflict = path.replace(
            "Fill=\"#FF000000\"",
            "Fill=\"#FF000000\" OpacityMask=\"#FF000000\"",
        );
        assert!(render_vector_fixture(&conflict).is_err());
    }

    #[test]
    fn fixed_vector_composes_nested_canvas_path_clips_with_alpha_masks() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas Clip="M 0,0 L 24,0 24,40 0,40 Z"><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="#FF000000"><Path.Clip><RectangleGeometry Rect="12,0,28,40"/></Path.Clip><Path.OpacityMask><SolidColorBrush Color="#80000000"/></Path.OpacityMask></Path></Canvas></FixedPage>"##
        );
        let fragment = render_vector_fixture(&xml).unwrap();
        assert!(fragment.contains("clip-path=\"url(#xps-clip-0)\""));
        assert!(fragment.contains("clip-path=\"url(#xps-clip-1)\""));
        assert!(fragment.contains("mask=\"url(#xps-opacity-mask-2)\""));
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" viewBox=\"0 0 40 40\">{fragment}</svg>"
        );
        let image =
            crate::svg_image::rasterize(svg.as_bytes(), 40, 40, crate::svg_image::MAX_SVG_PIXELS)
                .unwrap();
        assert!((127..=128).contains(&image.get_pixel(18, 10).0[0]));
        assert_eq!(image.get_pixel(28, 10).0[0], 255);
        assert_eq!(image.get_pixel(4, 10).0[0], 255);
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_vector_renders_bounded_elliptical_radial_gradients() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z"><Path.Fill><RadialGradientBrush MappingMode="Absolute" ColorInterpolationMode="ScRgbLinearInterpolation" Center="20,10" GradientOrigin="15,10" RadiusX="10" RadiusY="5" SpreadMethod="Reflect" Opacity="0.75"><RadialGradientBrush.Transform><MatrixTransform Matrix="1,0,0,1,2,3"/></RadialGradientBrush.Transform><RadialGradientBrush.GradientStops><GradientStop Color="#FFFF0000" Offset="0"/><GradientStop Color="#FF0000FF" Offset="1"/></RadialGradientBrush.GradientStops></RadialGradientBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert!(svg.contains("<radialGradient id=\"xps-radial-gradient-brush-0\""));
        assert!(svg.contains("cx=\"0\" cy=\"0\" r=\"1\" fx=\"-0.5\" fy=\"0\""));
        assert!(
            svg.contains("spreadMethod=\"reflect\" gradientTransform=\"matrix(10,0,0,5,22,13)\"")
        );
        assert!(svg.contains("fill=\"url(#xps-radial-gradient-brush-0)\""));

        let invalid_mapping = xml.replace(
            "MappingMode=\"Absolute\"",
            "MappingMode=\"RelativeToBoundingBox\"",
        );
        assert!(render_vector_fixture(&invalid_mapping).is_err());
        let zero_radius = xml.replace("RadiusX=\"10\"", "RadiusX=\"0\"");
        assert!(render_vector_fixture(&zero_radius).is_err());
    }

    #[test]
    fn fixed_vector_linear_gradients_reject_unsupported_modes_and_stops() {
        for (mapping, interpolation) in [
            ("Absolute", "UnknownInterpolation"),
            ("RelativeToBoundingBox", "SRgbLinearInterpolation"),
        ] {
            let xml = format!(
                r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z"><Path.Fill><LinearGradientBrush MappingMode="{mapping}" ColorInterpolationMode="{interpolation}" StartPoint="0,0" EndPoint="40,40"><LinearGradientBrush.GradientStops><GradientStop Color="#FFFF0000" Offset="0"/><GradientStop Color="#FF0000FF" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Path.Fill></Path></FixedPage>"##
            );
            assert!(
                render_vector_fixture(&xml).is_err(),
                "accepted {mapping}/{interpolation}"
            );
        }

        let unordered = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z"><Path.Fill><LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="40,40"><LinearGradientBrush.GradientStops><GradientStop Color="#FFFF0000" Offset="1"/><GradientStop Color="#FF0000FF" Offset="0"/></LinearGradientBrush.GradientStops></LinearGradientBrush></Path.Fill></Path></FixedPage>"##
        );
        assert!(render_vector_fixture(&unordered).is_err());
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_vector_renders_bounded_canvas_and_path_clips() {
        let canvas = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas Clip="M 0,0 L 20,0 20,20 Z"><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&canvas).unwrap();
        assert!(svg.contains("<clipPath id=\"xps-clip-0\" clipPathUnits=\"userSpaceOnUse\">"));
        assert!(svg.contains("clip-path=\"url(#xps-clip-0)\""));
        assert!(svg.contains("d=\"M 0,0 L 20,0 20,20 Z\" clip-rule=\"evenodd\""));

        let path = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"><Path.Clip><RectangleGeometry Rect="1,2,30,20"/></Path.Clip></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&path).unwrap();
        assert!(svg.contains("d=\"M 1 2 H 31 V 22 H 1 Z\" clip-rule=\"nonzero\""));
        assert!(svg.contains("clip-path=\"url(#xps-clip-0)\""));

        let ellipse = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><EllipseGeometry Center="20,20" RadiusX="10" RadiusY="12"/></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&ellipse).unwrap();
        assert!(svg.contains("A 10 12 0 1 0 30 20 A 10 12 0 1 0 10 20 Z"));

        let path_geometry = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><PathGeometry FillRule="NonZero"><PathFigure StartPoint="1,1" IsClosed="true"><PathFigure.Segments><LineSegment Point="31,1" IsStroked="false"/><LineSegment Point="31,31" IsStroked="false"/></PathFigure.Segments></PathFigure><PathFigure StartPoint="0,0" IsFilled="false"><PathFigure.Segments><LineSegment Point="39,39" IsStroked="false"/></PathFigure.Segments></PathFigure></PathGeometry></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&path_geometry).unwrap();
        assert!(svg.contains("d=\"M 1 1 L 31 1 L 31 31 Z\" clip-rule=\"nonzero\""));

        let geometry_group = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup FillRule="Nonzero" Transform="1,0,0,1,2,3"><GeometryGroup.Children><PathGeometry Figures="M 0,0 L 10,0 10,10 Z"/><PathGeometry Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&geometry_group).unwrap();
        assert!(
            svg.contains(
                "d=\"M 0,0 L 10,0 10,10 Z M 20,20 L 30,20 30,30 Z\" clip-rule=\"nonzero\""
            )
        );
        assert!(svg.contains("transform=\"matrix(1,0,0,1,2,3)\""));

        let nested_geometry_group = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup FillRule="EvenOdd" Transform="1,0,0,1,2,3"><GeometryGroup.Children><GeometryGroup FillRule="Nonzero" Transform="1,0,0,1,1,0"><GeometryGroup.Children><PathGeometry Figures="M 0,0 L 10,0 10,10 Z"/><PathGeometry Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&nested_geometry_group).unwrap();
        assert!(svg.contains("clip-rule=\"evenodd\""));
        assert!(svg.contains("transform=\"matrix(1,0,0,1,3,3)\""));

        let nested_geometry_group_with_sibling = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup FillRule="EvenOdd"><GeometryGroup.Children><GeometryGroup FillRule="EvenOdd"><GeometryGroup.Children><PathGeometry Figures="M 0,0 L 10,0 10,10 Z"/><PathGeometry Figures="M 12,12 L 18,12 18,18 Z"/></GeometryGroup.Children></GeometryGroup><PathGeometry Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&nested_geometry_group_with_sibling).unwrap();
        assert!(svg.contains(
            "d=\"M 0,0 L 10,0 10,10 Z M 12,12 L 18,12 18,18 Z M 20,20 L 30,20 30,30 Z\" clip-rule=\"evenodd\""
        ));

        let nested_nonzero_group_with_sibling = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup FillRule="Nonzero"><GeometryGroup.Children><GeometryGroup FillRule="Nonzero"><GeometryGroup.Children><PathGeometry Figures="M 0,0 L 10,0 10,10 Z"/><PathGeometry Figures="M 12,12 L 18,12 18,18 Z"/></GeometryGroup.Children></GeometryGroup><PathGeometry Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&nested_nonzero_group_with_sibling).unwrap();
        assert!(svg.contains(
            "d=\"M 0,0 L 10,0 10,10 Z M 12,12 L 18,12 18,18 Z M 20,20 L 30,20 30,30 Z\" clip-rule=\"nonzero\""
        ));

        let mixed_nested_group_with_sibling = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup FillRule="Nonzero"><GeometryGroup.Children><GeometryGroup FillRule="EvenOdd"><GeometryGroup.Children><PathGeometry Figures="M 0,0 L 10,0 10,10 Z"/></GeometryGroup.Children></GeometryGroup><PathGeometry Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&mixed_nested_group_with_sibling).unwrap();
        assert!(
            svg.contains(
                "d=\"M 0,0 L 10,0 10,10 Z M 20,20 L 30,20 30,30 Z\" clip-rule=\"nonzero\""
            )
        );

        let mixed_group_transforms = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="80" Height="80"><Canvas><Canvas.Clip><GeometryGroup FillRule="Nonzero" Transform="1,0,0,1,2,3"><GeometryGroup.Children><GeometryGroup FillRule="EvenOdd" Transform="2,0,0,2,1,0"><GeometryGroup.Children><PathGeometry Figures="M 0,0 L 10,0 10,10 Z"/></GeometryGroup.Children></GeometryGroup><PathGeometry Transform="1,0,0,1,30,0" Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 80,0 80,80 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&mixed_group_transforms).unwrap();
        assert!(svg.contains("clip-rule=\"nonzero\""));
        assert!(svg.contains("M3,3 L23,3 L23,23 Z"));
        assert!(svg.contains("M52,23 L62,23 L62,33 Z"));
        assert!(!svg.contains("transform=\"matrix(1,0,0,1,2,3)\""));

        let nested_group_fixture = |depth: usize| {
            let mut geometry = "<PathGeometry Figures=\"M 0,0 L 10,0 10,10 Z\"/>".to_owned();
            for _ in 0..depth {
                geometry = format!(
                    "<GeometryGroup><GeometryGroup.Children>{geometry}</GeometryGroup.Children></GeometryGroup>"
                );
            }
            format!(
                r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip>{geometry}</Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
            )
        };
        assert!(render_vector_fixture(&nested_group_fixture(MAX_XPS_CLIP_GROUP_DEPTH)).is_ok());
        assert!(
            render_vector_fixture(&nested_group_fixture(MAX_XPS_CLIP_GROUP_DEPTH + 1)).is_err()
        );

        let static_geometry_group = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><GeometryGroup x:Key="reading-clip" FillRule="Nonzero"><GeometryGroup.Children><PathGeometry Figures="M 1,1 L 11,1 11,11 Z"/><PathGeometry Figures="M 21,21 L 31,21 31,31 Z"/></GeometryGroup.Children></GeometryGroup></ResourceDictionary></FixedPage.Resources><Canvas Clip="{{StaticResource reading-clip}}"><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&static_geometry_group).unwrap();
        assert!(
            svg.contains(
                "d=\"M 1,1 L 11,1 11,11 Z M 21,21 L 31,21 31,31 Z\" clip-rule=\"nonzero\""
            )
        );
        let static_property_geometry_group = static_geometry_group.replace(
            r##"<Canvas Clip="{StaticResource reading-clip}">"##,
            r##"<Canvas><Canvas.Clip>{StaticResource reading-clip}</Canvas.Clip>"##,
        );
        let svg = render_vector_fixture(&static_property_geometry_group).unwrap();
        assert!(
            svg.contains(
                "d=\"M 1,1 L 11,1 11,11 Z M 21,21 L 31,21 31,31 Z\" clip-rule=\"nonzero\""
            )
        );

        let static_primitive_geometry = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><RectangleGeometry x:Key="clip-rectangle" Rect="2,3,12,9"/><EllipseGeometry x:Key="clip-ellipse" Center="25,25" RadiusX="6" RadiusY="4"/></ResourceDictionary></FixedPage.Resources><Canvas Clip="{{StaticResource clip-rectangle}}"><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&static_primitive_geometry).unwrap();
        assert!(svg.contains("d=\"M 2 3 H 14 V 12 H 2 Z\" clip-rule=\"nonzero\""));
        let static_ellipse = static_primitive_geometry.replace("clip-rectangle}", "clip-ellipse}");
        let svg = render_vector_fixture(&static_ellipse).unwrap();
        assert!(svg.contains("M 19 25 A 6 4 0 1 0 31 25 A 6 4 0 1 0 19 25 Z"));

        let remote_dictionary = format!(
            r##"<ResourceDictionary xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}"><GeometryGroup x:Key="reading-clip" FillRule="Nonzero"><GeometryGroup.Children><PathGeometry Figures="M 1,1 L 11,1 11,11 Z"/><PathGeometry Figures="M 21,21 L 31,21 31,31 Z"/></GeometryGroup.Children></GeometryGroup></ResourceDictionary>"##
        );
        let remote_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary Source="../Resources/clip.xaml"/></FixedPage.Resources><Canvas><Canvas.Clip>{{StaticResource reading-clip}}</Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let remote_document = parse_xml(remote_xml.as_bytes()).unwrap();
        let remote_bytes: Arc<[u8]> = Arc::from(remote_dictionary.into_bytes());
        let remote_dictionaries =
            HashMap::from([("Documents/1/Resources/clip.xaml".to_owned(), remote_bytes)]);
        let page_path = "Documents/1/Pages/1.fpage";
        let resources = element_brush_resources(
            remote_document.root_element(),
            "FixedPage.Resources",
            page_path,
            &remote_dictionaries,
        )
        .unwrap();
        let canvas = remote_document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Canvas"))
            .unwrap();
        let mut remote_svg = String::new();
        let mut remote_definition_count = 0;
        write_clip_definition(
            canvas,
            "Canvas.Clip",
            &[resources],
            page_path,
            &remote_dictionaries,
            &mut remote_svg,
            &mut remote_definition_count,
        )
        .unwrap();
        assert!(
            remote_svg.contains(
                "d=\"M 1,1 L 11,1 11,11 Z M 21,21 L 31,21 31,31 Z\" clip-rule=\"nonzero\""
            )
        );

        let wrong_static_clip_type = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="reading-clip" Color="#FF000000"/></ResourceDictionary></FixedPage.Resources><Canvas Clip="{{StaticResource reading-clip}}"><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        assert!(render_vector_fixture(&wrong_static_clip_type).is_err());
        let wrong_static_property_clip = wrong_static_clip_type.replace(
            r##"<Canvas Clip="{StaticResource reading-clip}">"##,
            r##"<Canvas><Canvas.Clip>{StaticResource reading-clip}</Canvas.Clip>"##,
        );
        assert!(render_vector_fixture(&wrong_static_property_clip).is_err());

        let mixed_geometry_group = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup><GeometryGroup.Children><RectangleGeometry Rect="1,2,10,8"/><EllipseGeometry Center="25,25" RadiusX="5" RadiusY="7"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&mixed_geometry_group).unwrap();
        assert!(
            svg.contains(
                "d=\"M 1 2 H 11 V 10 H 1 Z M 20 25 A 5 7 0 1 0 30 25 A 5 7 0 1 0 20 25 Z\""
            )
        );

        let shared_group_child_transform = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup Transform="1,0,0,1,2,3"><GeometryGroup.Children><PathGeometry Transform="1,0,0,1,1,0" Figures="M 0,0 L 10,0 10,10 Z"/><PathGeometry Transform="1,0,0,1,1,0" Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&shared_group_child_transform).unwrap();
        assert!(svg.contains("transform=\"matrix(1,0,0,1,3,3)\""));

        let mixed_group_child_transforms = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><GeometryGroup><GeometryGroup.Children><PathGeometry Transform="1,0,0,1,1,0" Figures="M 0,0 L 10,0 10,10 Z"/><PathGeometry Transform="1,0,0,1,2,0" Figures="M 20,20 L 30,20 30,30 Z"/></GeometryGroup.Children></GeometryGroup></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        assert!(render_vector_fixture(&mixed_group_child_transforms).is_err());

        let rounded = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"><Path.Clip><RectangleGeometry Rect="1,2,30,20" RadiusX="6" RadiusY="4"/></Path.Clip></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&rounded).unwrap();
        assert!(svg.contains(
            "d=\"M 7 2 H 25 A 6 4 0 0 1 31 6 V 18 A 6 4 0 0 1 25 22 H 7 A 6 4 0 0 1 1 18 V 6 A 6 4 0 0 1 7 2 Z\""
        ));

        let clamped = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><RectangleGeometry Rect="0,0,20,10" RadiusX="50" RadiusY="-50"/></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&clamped).unwrap();
        assert!(svg.contains("A 10 5 0 0 1 20 5"));

        let square_if_either_radius_is_zero = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><RectangleGeometry Rect="1,2,30,20" RadiusX="0" RadiusY="4"/></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&square_if_either_radius_is_zero).unwrap();
        assert!(svg.contains("d=\"M 1 2 H 31 V 22 H 1 Z\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_vector_clips_apply_matrix_geometry_transforms() {
        let transformed_rectangle = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><RectangleGeometry Rect="1,2,30,20" Transform="1,0,0,1,4,5"/></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&transformed_rectangle).unwrap();
        assert!(svg.contains("transform=\"matrix(1,0,0,1,4,5)\""));

        let unsupported = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas><Canvas.Clip><RectangleGeometry Rect="1,2,30,20"><RectangleGeometry.Transform><RotateTransform Angle="45"/></RectangleGeometry.Transform></RectangleGeometry></Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        assert!(render_vector_fixture(&unsupported).is_err());
    }

    #[test]
    fn fixed_image_brush_resolves_only_listed_package_parts() {
        let xml = format!(
            r#"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><MatrixTransform x:Key="image-transform" Matrix="1,0,0,1,2,3"/></ResourceDictionary></FixedPage.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z"><Path.Fill><ImageBrush ImageSource="../Resources/image.png" Viewbox="0,0,40,40" ViewboxUnits="Absolute" Viewport="0,0,40,40" ViewportUnits="Absolute" TileMode="None" Transform="{{StaticResource image-transform}}"/></Path.Fill></Path></FixedPage>"#
        );
        let document = parse_xml(xml.as_bytes()).unwrap();
        let mut svg = String::new();
        let mut nodes = 0;
        let mut brushes = 0;
        let mut image_resources = HashMap::new();
        let page_path = "Documents/1/Pages/1.fpage";
        let remote_dictionaries = HashMap::new();
        let mut brush_resource_scopes = vec![
            element_brush_resources(
                document.root_element(),
                "FixedPage.Resources",
                page_path,
                &remote_dictionaries,
            )
            .unwrap(),
        ];
        write_vector_children(
            document.root_element(),
            &mut svg,
            &mut nodes,
            page_path,
            &["Documents/1/Resources/image.png".to_owned()],
            &remote_dictionaries,
            [0.0, 0.0, 40.0, 40.0],
            &mut brush_resource_scopes,
            &mut brushes,
            &mut image_resources,
            &HashMap::new(),
            false,
            0,
        )
        .unwrap();
        assert!(svg.contains("<pattern id=\"xps-image-brush-0\""));
        assert!(svg.contains("patternTransform=\"matrix(1,0,0,1,2,3)\""));
        assert!(svg.contains("clipPath id=\"xps-image-brush-clip-0\""));
        assert!(svg.contains("clip-path=\"url(#xps-image-brush-clip-0)\""));
        assert!(svg.contains("href=\"xps-resource-0\""));
        assert!(svg.contains("fill=\"url(#xps-image-brush-0)\""));
        assert_eq!(
            image_resources.get("xps-resource-0").map(String::as_str),
            Some("Documents/1/Resources/image.png")
        );
        assert!(svg.contains("data-xps-viewbox=\"0,0,40,40\""));

        let mut unlisted = HashMap::new();
        let mut brush_count = 0;
        let error = xps_brush(
            document
                .root_element()
                .descendants()
                .find(|node| is_fixed_node(*node, "Path"))
                .unwrap(),
            "Path.Fill",
            "Fill",
            "Documents/1/Pages/1.fpage",
            &[],
            &brush_resource_scopes,
            &mut brush_count,
            &mut unlisted,
        )
        .err()
        .unwrap();
        assert!(error.to_string().contains("not listed"));

        for invalid in [
            xml.replace("Viewbox=\"0,0,40,40\" ViewboxUnits=\"Absolute\" ", ""),
            xml.replace(
                "ViewboxUnits=\"Absolute\"",
                "ViewboxUnits=\"RelativeToBoundingBox\"",
            ),
        ] {
            let error = render_vector_fixture_with_fonts(
                &invalid,
                &["Documents/1/Resources/image.png".to_owned()],
                &HashMap::new(),
            )
            .unwrap_err();
            assert!(error.to_string().contains("Viewbox"));
        }
    }

    #[test]
    fn image_brush_tiles_and_mirrors_bounded_package_images() {
        let image_path = "Documents/1/Resources/tile.png";
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="M 0,0 L 40,0 40,40 Z"><Path.Fill><ImageBrush ImageSource="../Resources/tile.png" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="Tile"/></Path.Fill></Path></FixedPage>"##
        );
        for (mode, width, height, image_count, transform) in [
            ("Tile", "10", "10", 1, None),
            ("FlipX", "20", "10", 2, Some("matrix(-1,0,0,1,20,0)")),
            ("FlipY", "10", "20", 2, Some("matrix(1,0,0,-1,0,20)")),
            ("FlipXY", "20", "20", 4, Some("matrix(-1,0,0,-1,20,20)")),
        ] {
            let markup = xml.replace("TileMode=\"Tile\"", &format!("TileMode=\"{mode}\""));
            let svg = render_vector_fixture_with_fonts(
                &markup,
                &[image_path.to_owned()],
                &HashMap::new(),
            )
            .unwrap();
            assert!(svg.contains(&format!(
                "pattern id=\"xps-image-brush-0\" patternUnits=\"userSpaceOnUse\" patternContentUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\""
            )));
            assert_eq!(svg.matches("<image ").count(), image_count);
            if let Some(transform) = transform {
                assert!(svg.contains(&format!("transform=\"{transform}\"")));
            }
        }

        let invalid = xml.replace("TileMode=\"Tile\"", "TileMode=\"Repeating\"");
        let error =
            render_vector_fixture_with_fonts(&invalid, &[image_path.to_owned()], &HashMap::new())
                .unwrap_err();
        assert!(error.to_string().contains("ImageBrush tile mode"));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_visuals_keep_bounded_clips_and_solid_masks() {
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><RectangleGeometry x:Key="visual-clip" Rect="1,1,8,8"/></ResourceDictionary></FixedPage.Resources><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas Clip="{{StaticResource visual-clip}}"><Canvas.OpacityMask><SolidColorBrush Color="#80000000"/></Canvas.OpacityMask><Path Data="M 0,0 L 10,0 10,10 Z" Fill="#FF000000" Clip="M 0,0 L 9,0 9,9 Z"><Path.OpacityMask><SolidColorBrush Color="#40FFFFFF"/></Path.OpacityMask></Path></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert!(svg.contains("clipPath id=\"xps-clip-0\""));
        assert!(svg.contains("clipPath id=\"xps-clip-1\""));
        assert!(svg.contains("mask id=\"xps-opacity-mask-0\""));
        assert!(svg.contains("mask id=\"xps-opacity-mask-1\""));
        assert!(svg.contains("mask=\"url(#xps-opacity-mask-0)\""));
        assert!(svg.contains("mask=\"url(#xps-opacity-mask-1)\""));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_applies_variable_and_nested_visual_masks() {
        let gradient = r##"<LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="10,0"><LinearGradientBrush.GradientStops><GradientStop Offset="0" Color="#FF000000"/><GradientStop Offset="1" Color="#00000000"/></LinearGradientBrush.GradientStops></LinearGradientBrush>"##;
        let inline = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.OpacityMask>{gradient}</Canvas.OpacityMask><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let resource = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><LinearGradientBrush x:Key="fade" MappingMode="Absolute" StartPoint="0,0" EndPoint="10,0"><LinearGradientBrush.GradientStops><GradientStop Offset="0" Color="#FF000000"/><GradientStop Offset="1" Color="#00000000"/></LinearGradientBrush.GradientStops></LinearGradientBrush></ResourceDictionary></FixedPage.Resources><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas OpacityMask="{{StaticResource fade}}"><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );

        for xml in [inline, resource] {
            let svg = render_vector_fixture(&xml).unwrap();
            assert!(svg.contains("linearGradient id=\"xps-gradient-brush-"));
            assert!(svg.contains("mask-type=\"alpha\""));
            assert!(svg.contains("mask=\"url(#xps-opacity-mask-"));
        }

        let image_path = "Documents/1/Resources/mask.png";
        let image = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.OpacityMask><ImageBrush ImageSource="../Resources/mask.png" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="None"/></Canvas.OpacityMask><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg =
            render_vector_fixture_with_fonts(&image, &[image_path.to_owned()], &HashMap::new())
                .unwrap();
        assert!(svg.contains("xps-image-brush-"));
        assert!(svg.contains("mask-type=\"alpha\""));
        assert!(svg.contains("href=\"xps-resource-0\""));

        let inline_visual_mask = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.OpacityMask><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></Canvas.OpacityMask><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&inline_visual_mask).unwrap();
        assert!(svg.contains("xps-visual-brush-"));
        assert!(svg.contains("mask-type=\"alpha\""));

        let resource_mask = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><VisualBrush x:Key="nested-mask" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></ResourceDictionary></FixedPage.Resources><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.OpacityMask>{{StaticResource nested-mask}}</Canvas.OpacityMask><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&resource_mask).unwrap();
        assert!(svg.contains("xps-visual-brush-"));
        assert!(svg.contains("mask-type=\"alpha\""));

        let recursive_mask = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><VisualBrush x:Key="cycle" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas OpacityMask="{{StaticResource cycle}}"><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></ResourceDictionary></FixedPage.Resources><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas OpacityMask="{{StaticResource cycle}}"><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let error = render_vector_fixture(&recursive_mask).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Nested XPS VisualBrushes exceed their depth limit")
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_paths_use_listed_package_image_paints() {
        let image_path = "Documents/1/Resources/tile.png";
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Path Data="M 0,0 L 10,0 10,10 0,10 Z"><Path.Fill><ImageBrush ImageSource="../Resources/tile.png" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="None"/></Path.Fill></Path></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );

        let svg = render_vector_fixture_with_fonts(&xml, &[image_path.to_owned()], &HashMap::new())
            .unwrap();

        assert!(svg.contains("pattern id=\"xps-image-brush-0\""));
        assert!(svg.contains("href=\"xps-resource-0\""));
        assert!(svg.contains("fill=\"url(#xps-image-brush-0)\""));

        let resource_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.Resources><ResourceDictionary><ImageBrush x:Key="tile" ImageSource="../Resources/tile.png" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="None"/></ResourceDictionary></Canvas.Resources><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="{{StaticResource tile}}"/></Canvas.Visual></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture_with_fonts(
            &resource_xml,
            &[image_path.to_owned()],
            &HashMap::new(),
        )
        .unwrap();
        assert!(svg.contains("pattern id=\"xps-image-brush-0\""));
        assert!(svg.contains("fill=\"url(#xps-image-brush-0)\""));

        let nested_visual = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z"><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></Path.Fill></Path></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&nested_visual).unwrap();
        assert!(svg.contains("id=\"xps-visual-brush-0\""));
        assert!(svg.contains("id=\"xps-visual-brush-1\""));

        let resource_visual = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.Resources><ResourceDictionary><VisualBrush x:Key="nested" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></ResourceDictionary></Canvas.Resources><Path Data="M 0,0 L 10,0 10,10 0,10 Z"><Path.Fill>{{StaticResource nested}}</Path.Fill></Path></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&resource_visual).unwrap();
        assert!(svg.contains("id=\"xps-visual-brush-0\""));
        assert!(svg.contains("id=\"xps-visual-brush-1\""));

        let mut nested_visual_content =
            r##"<Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="#FF000000"/>"##.to_owned();
        for _ in 1..MAX_XPS_NESTED_VISUAL_BRUSH_DEPTH {
            nested_visual_content = format!(
                r##"<Path Data="M 0,0 L 10,0 10,10 0,10 Z"><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual>{nested_visual_content}</VisualBrush.Visual></VisualBrush></Path.Fill></Path>"##
            );
        }
        let nested_visual_at_limit = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual>{nested_visual_content}</VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let svg = render_vector_fixture(&nested_visual_at_limit).unwrap();
        assert!(svg.contains("id=\"xps-visual-brush-7\""));

        let recursive_paint = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Canvas><Canvas.Resources><ResourceDictionary><VisualBrush x:Key="cycle" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="{{StaticResource cycle}}"/></VisualBrush.Visual></VisualBrush></ResourceDictionary></Canvas.Resources><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="{{StaticResource cycle}}"/></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let error = render_vector_fixture(&recursive_paint).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Nested XPS VisualBrushes exceed their depth limit")
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_renders_bounded_tiles_and_mirrored_tiles() {
        let page_path = "Documents/1/Pages/1.fpage";
        let xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="Tile"><VisualBrush.Visual><Path Data="M 0,0 L 5,0 5,5 0,5 Z" Fill="#FF000000"/></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let render_with_remote =
            |markup: &str, remote_dictionaries: &HashMap<String, Arc<[u8]>>| {
                let document = parse_xml(markup.as_bytes()).unwrap();
                let outer_path = document
                    .root_element()
                    .descendants()
                    .find(|node| {
                        is_fixed_node(*node, "Path")
                            && node
                                .children()
                                .any(|child| is_fixed_node(child, "Path.Fill"))
                    })
                    .unwrap();
                let scopes =
                    xps_brush_resource_scopes_for_node(outer_path, page_path, remote_dictionaries)
                        .unwrap();
                let mut brush_count = 0;
                let mut image_resources = HashMap::new();
                let brush = xps_brush(
                    outer_path,
                    "Path.Fill",
                    "Fill",
                    page_path,
                    &[],
                    &scopes,
                    &mut brush_count,
                    &mut image_resources,
                )
                .unwrap()
                .unwrap();
                let mut svg = String::from(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" viewBox=\"0 0 40 40\">",
                );
                let brush = write_brush_definition(
                    Some(brush),
                    &mut svg,
                    [0.0, 0.0, 40.0, 40.0],
                    &mut brush_count,
                )
                .unwrap()
                .unwrap();
                svg.push_str("<rect width=\"40\" height=\"40\" fill=\"");
                escape_svg_attribute(brush.paint(), &mut svg);
                svg.push_str("\"/></svg>");
                crate::svg_image::rasterize(
                    svg.as_bytes(),
                    40,
                    40,
                    crate::svg_image::MAX_SVG_PIXELS,
                )
                .unwrap()
            };
        let render = |markup: &str| render_with_remote(markup, &HashMap::new());
        let image = render(&xml);
        assert!(image.get_pixel(2, 2).0[0] < 32);
        assert!(image.get_pixel(7, 2).0[0] > 223);
        assert!(image.get_pixel(2, 7).0[0] > 223);
        assert!(image.get_pixel(12, 2).0[0] < 32);
        assert!(image.get_pixel(12, 7).0[0] > 223);
        let single_tile = render(&xml.replace("TileMode=\"Tile\"", "TileMode=\"None\""));
        assert!(single_tile.get_pixel(2, 2).0[0] < 32);
        assert!(single_tile.get_pixel(12, 2).0[0] > 223);
        let flip_x = render(&xml.replace("TileMode=\"Tile\"", "TileMode=\"FlipX\""));
        assert!(flip_x.get_pixel(12, 2).0[0] < 32);
        assert!(flip_x.get_pixel(17, 2).0[0] > 223);
        let flip_y = render(&xml.replace("TileMode=\"Tile\"", "TileMode=\"FlipY\""));
        assert!(flip_y.get_pixel(2, 12).0[0] < 32);
        assert!(flip_y.get_pixel(2, 17).0[0] > 223);
        let flip_xy = render(&xml.replace("TileMode=\"Tile\"", "TileMode=\"FlipXY\""));
        assert!(flip_xy.get_pixel(12, 12).0[0] < 32);
        assert!(flip_xy.get_pixel(17, 12).0[0] > 223);
        let canvas_xml = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path><Path.Fill><VisualBrush Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="Tile"><VisualBrush.Visual><Canvas><Path Data="M 0,0 L 5,0 5,10 0,10 Z" Fill="#FF000000"/><Canvas Opacity="0.5"><Path Data="M 5,0 L 10,0 10,5 5,5 Z" Fill="#FF000000"/></Canvas></Canvas></VisualBrush.Visual></VisualBrush></Path.Fill></Path></FixedPage>"##
        );
        let canvas_image = render(&canvas_xml);
        assert!(canvas_image.get_pixel(2, 7).0[0] < 32);
        assert!((96..160).contains(&canvas_image.get_pixel(7, 2).0[0]));
        assert!(canvas_image.get_pixel(7, 7).0[0] > 223);

        for invalid in [
            xml.replace(
                "ViewportUnits=\"Absolute\"",
                "ViewportUnits=\"RelativeToBoundingBox\"",
            ),
            xml.replace(
                "ViewboxUnits=\"Absolute\"",
                "ViewboxUnits=\"RelativeToBoundingBox\"",
            ),
            xml.replace(" ViewboxUnits=\"Absolute\"", "")
                .replace(" ViewportUnits=\"Absolute\"", ""),
        ] {
            let document = parse_xml(invalid.as_bytes()).unwrap();
            let path = document
                .root_element()
                .descendants()
                .find(|node| is_fixed_node(*node, "Path"))
                .unwrap();
            let scopes =
                xps_brush_resource_scopes_for_node(path, page_path, &HashMap::new()).unwrap();
            let mut brush_count = 0;
            let mut image_resources = HashMap::new();
            let error = xps_brush(
                path,
                "Path.Fill",
                "Fill",
                page_path,
                &[],
                &scopes,
                &mut brush_count,
                &mut image_resources,
            )
            .err()
            .unwrap();
            assert!(error.to_string().contains("OpenXPS requires ViewboxUnits"));
        }
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_resolves_references_in_its_definition_scope() {
        let inline = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#FFFF0000"/><VisualBrush x:Key="tile" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="{{StaticResource ink}}"/></VisualBrush.Visual></VisualBrush></ResourceDictionary></FixedPage.Resources><Canvas><Canvas.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#FF00FF00"/></ResourceDictionary></Canvas.Resources><Path Data="M 0,0 L 40,0 40,40 0,40 Z"><Path.Fill>{{StaticResource tile}}</Path.Fill></Path></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&inline).unwrap();
        assert!(svg.contains("fill=\"#FF0000\""));
        assert!(!svg.contains("fill=\"#00FF00\""));

        let remote = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary Source="../Resources/brushes.dict"/></FixedPage.Resources><Canvas><Canvas.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#FF00FF00"/></ResourceDictionary></Canvas.Resources><Path Data="M 0,0 L 40,0 40,40 0,40 Z"><Path.Fill>{{StaticResource tile}}</Path.Fill></Path></Canvas></FixedPage>"##
        );
        let dictionary = format!(
            r##"<ResourceDictionary xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}"><SolidColorBrush x:Key="ink" Color="#FFFF0000"/><VisualBrush x:Key="tile" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="{{StaticResource ink}}"/></VisualBrush.Visual></VisualBrush></ResourceDictionary>"##
        );
        let resources = HashMap::from([(
            "Documents/1/Resources/brushes.dict".to_owned(),
            Arc::<[u8]>::from(dictionary.into_bytes()),
        )]);
        let svg = render_vector_fixture_with_resources(&remote, &[], &HashMap::new(), &resources)
            .unwrap();
        assert!(svg.contains("fill=\"#FF0000\""));
        assert!(!svg.contains("fill=\"#00FF00\""));
    }

    #[test]
    fn xps_geometry_resources_resolve_transforms_in_their_definition_scope() {
        let path_geometry = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><MatrixTransform x:Key="offset" Matrix="1,0,0,1,4,5"/><PathGeometry x:Key="geometry" Transform="{{StaticResource offset}}" Figures="M 0,0 L 10,0 10,10 Z"/></ResourceDictionary></FixedPage.Resources><Canvas><Canvas.Resources><ResourceDictionary><MatrixTransform x:Key="offset" Matrix="1,0,0,1,40,50"/></ResourceDictionary></Canvas.Resources><Path Data="{{StaticResource geometry}}" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&path_geometry).unwrap();
        assert!(svg.contains("transform=\"matrix(1,0,0,1,4,5)\""));
        assert!(!svg.contains("matrix(1,0,0,1,40,50)"));

        let clip_geometry = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><MatrixTransform x:Key="offset" Matrix="1,0,0,1,4,5"/><PathGeometry x:Key="clip" Transform="{{StaticResource offset}}" Figures="M 0,0 L 10,0 10,10 Z"/></ResourceDictionary></FixedPage.Resources><Canvas><Canvas.Resources><ResourceDictionary><MatrixTransform x:Key="offset" Matrix="1,0,0,1,40,50"/></ResourceDictionary></Canvas.Resources><Canvas.Clip>{{StaticResource clip}}</Canvas.Clip><Path Data="M 0,0 L 40,0 40,40 Z" Fill="#FF000000"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&clip_geometry).unwrap();
        assert!(svg.contains("transform=\"matrix(1,0,0,1,4,5)\""));
        assert!(!svg.contains("matrix(1,0,0,1,40,50)"));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_visual_brush_resolves_path_and_canvas_visual_resources() {
        let page_path = "Documents/1/Pages/1.fpage";
        let render = |markup: &str, remote_dictionaries: &HashMap<String, Arc<[u8]>>| {
            let document = parse_xml(markup.as_bytes()).unwrap();
            let outer_path = document
                .root_element()
                .descendants()
                .find(|node| {
                    is_fixed_node(*node, "Path")
                        && node
                            .children()
                            .any(|child| is_fixed_node(child, "Path.Fill"))
                })
                .unwrap();
            let scopes =
                xps_brush_resource_scopes_for_node(outer_path, page_path, remote_dictionaries)
                    .unwrap();
            let mut brush_count = 0;
            let mut image_resources = HashMap::new();
            let brush = xps_brush(
                outer_path,
                "Path.Fill",
                "Fill",
                page_path,
                &[],
                &scopes,
                &mut brush_count,
                &mut image_resources,
            )
            .unwrap()
            .unwrap();
            let mut svg = String::from(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\" viewBox=\"0 0 40 40\">",
            );
            let brush = write_brush_definition(
                Some(brush),
                &mut svg,
                [0.0, 0.0, 40.0, 40.0],
                &mut brush_count,
            )
            .unwrap()
            .unwrap();
            svg.push_str("<rect width=\"40\" height=\"40\" fill=\"");
            escape_svg_attribute(brush.paint(), &mut svg);
            svg.push_str("\"/></svg>");
            crate::svg_image::rasterize(svg.as_bytes(), 40, 40, crate::svg_image::MAX_SVG_PIXELS)
                .unwrap()
        };
        let visuals = [
            r##"<Path x:Key="tile" Data="M 0,0 L 5,0 5,5 0,5 Z" Fill="#FF000000"/>"##,
            r##"<Canvas x:Key="tile"><Path Data="M 0,0 L 5,0 5,5 0,5 Z" Fill="#FF000000"/></Canvas>"##,
        ];
        for visual in visuals {
            let xml = format!(
                r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary>{visual}</ResourceDictionary></FixedPage.Resources><Path><Path.Fill><VisualBrush Visual="{{StaticResource tile}}" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="Tile"/></Path.Fill></Path></FixedPage>"##
            );
            let image = render(&xml, &HashMap::new());
            assert!(image.get_pixel(2, 2).0[0] < 32);
            assert!(image.get_pixel(7, 2).0[0] > 223);
            assert!(image.get_pixel(12, 2).0[0] < 32);
            assert!(image.get_pixel(12, 7).0[0] > 223);
        }

        let remote_page = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary Source="../Resources/visuals.dict"/></FixedPage.Resources><Path><Path.Fill><VisualBrush Visual="{{StaticResource tile}}" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute" TileMode="Tile"/></Path.Fill></Path></FixedPage>"##
        );
        let remote_dictionary = format!(
            r##"<ResourceDictionary xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}"><Canvas x:Key="tile"><Path Data="M 0,0 L 5,0 5,5 0,5 Z" Fill="{{StaticResource nested}}"/></Canvas><VisualBrush x:Key="nested" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"><VisualBrush.Visual><Path Data="M 0,0 L 10,0 10,10 0,10 Z" Fill="{{StaticResource ink}}"/></VisualBrush.Visual></VisualBrush><SolidColorBrush x:Key="ink" Color="#FF000000"/></ResourceDictionary>"##
        );
        let remote_path = resolve_target(page_path, "../Resources/visuals.dict").unwrap();
        let remote_dictionaries =
            HashMap::from([(remote_path, Arc::<[u8]>::from(remote_dictionary.as_bytes()))]);
        let remote_image = render(&remote_page, &remote_dictionaries);
        assert!(remote_image.get_pixel(2, 2).0[0] < 32);
        assert!(remote_image.get_pixel(7, 2).0[0] > 223);
        assert!(remote_image.get_pixel(12, 2).0[0] < 32);
        assert!(remote_image.get_pixel(12, 7).0[0] > 223);
    }

    #[test]
    fn xps_visual_brush_rejects_missing_and_wrong_type_visual_resources() {
        let page_path = "Documents/1/Pages/1.fpage";
        for (resources, key) in [
            ("", "missing"),
            (
                r##"<SolidColorBrush x:Key="not-visual" Color="#FF000000"/>"##,
                "not-visual",
            ),
        ] {
            let xml = format!(
                r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary>{resources}</ResourceDictionary></FixedPage.Resources><Path><Path.Fill><VisualBrush Visual="{{StaticResource {key}}}" Viewbox="0,0,10,10" ViewboxUnits="Absolute" Viewport="0,0,10,10" ViewportUnits="Absolute"/></Path.Fill></Path></FixedPage>"##
            );
            let document = parse_xml(xml.as_bytes()).unwrap();
            let path = document
                .root_element()
                .descendants()
                .find(|node| {
                    is_fixed_node(*node, "Path")
                        && node
                            .children()
                            .any(|child| is_fixed_node(child, "Path.Fill"))
                })
                .unwrap();
            let scopes =
                xps_brush_resource_scopes_for_node(path, page_path, &HashMap::new()).unwrap();
            let mut brush_count = 0;
            let mut image_resources = HashMap::new();
            assert!(
                xps_brush(
                    path,
                    "Path.Fill",
                    "Fill",
                    page_path,
                    &[],
                    &scopes,
                    &mut brush_count,
                    &mut image_resources,
                )
                .is_err()
            );
        }
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn fixed_page_static_brush_resources_resolve_bounded_inline_brushes() {
        for (fixed_ns, key_ns) in [
            (XPS_NS, XPS_RESOURCE_KEY_NS),
            (OXPS_NS, OXPS_RESOURCE_KEY_NS),
        ] {
            let xml = format!(
                r##"<FixedPage xmlns="{fixed_ns}" xmlns:x="{key_ns}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="reading-ink" Color="#FF000000" Opacity="0.5"/></ResourceDictionary></FixedPage.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="{{StaticResource reading-ink}}"/></FixedPage>"##
            );
            let svg = render_vector_fixture(&xml).unwrap();
            assert!(svg.contains("fill=\"rgba(0,0,0,1.000000)\""));
            assert!(svg.contains("transform=\"matrix(1,0,0,1,6,7)\""));
            assert!(svg.contains("fill-opacity=\"0.5\""));
        }

        let missing = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="{{StaticResource missing}}"/></FixedPage>"##
        );
        assert!(render_vector_fixture(&missing).is_err());

        let scoped = format!(
            r##"<FixedPage xmlns="{OXPS_NS}" xmlns:x="{OXPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#FFFFFF"/></ResourceDictionary></FixedPage.Resources><Canvas><Canvas.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#000000"/></ResourceDictionary></Canvas.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="{{StaticResource ink}}"/></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&scoped).unwrap();
        assert!(svg.contains("fill=\"#000000\""));

        let geometry = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><PathGeometry x:Key="reading-geometry"><PathFigure StartPoint="0,0" IsClosed="true"><PathFigure.Segments><LineSegment Point="40,0"/><LineSegment Point="40,40"/></PathFigure.Segments></PathFigure></PathGeometry></ResourceDictionary></FixedPage.Resources><Path Data="{{StaticResource reading-geometry}}" Fill="#FF000000"/></FixedPage>"##
        );
        let svg = render_vector_fixture(&geometry).unwrap();
        assert!(svg.contains("d=\"M 0 0 L 40 0 L 40 40 Z\""));
        let geometry_property = geometry.replace(
            r##"<Path Data="{StaticResource reading-geometry}" Fill="#FF000000"/>"##,
            r##"<Path Fill="#FF000000"><Path.Data>{StaticResource reading-geometry}</Path.Data></Path>"##,
        );
        let svg = render_vector_fixture(&geometry_property).unwrap();
        assert!(svg.contains("d=\"M 0 0 L 40 0 L 40 40 Z\""));

        let missing_property = geometry_property.replace(
            "reading-geometry}</Path.Data>",
            "missing-geometry}</Path.Data>",
        );
        assert!(render_vector_fixture(&missing_property).is_err());

        let shadowed_by_other_type = format!(
            r##"<FixedPage xmlns="{OXPS_NS}" xmlns:x="{OXPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#FFFFFF"/></ResourceDictionary></FixedPage.Resources><Canvas><Canvas.Resources><ResourceDictionary><MatrixTransform x:Key="ink" Matrix="1,0,0,1,0,0"/></ResourceDictionary></Canvas.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="{{StaticResource ink}}"/></Canvas></FixedPage>"##
        );
        assert!(render_vector_fixture(&shadowed_by_other_type).is_err());

        let duplicate_key = format!(
            r##"<FixedPage xmlns="{XPS_NS}" xmlns:x="{XPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><SolidColorBrush x:Key="ink" Color="#FFFFFF"/><SolidColorBrush x:Key="ink" Color="#000000"/></ResourceDictionary></FixedPage.Resources><Path Data="F1 M 0,0 L 40,0 40,40 Z" Fill="{{StaticResource ink}}"/></FixedPage>"##
        );
        assert!(render_vector_fixture(&duplicate_key).is_err());
    }

    #[test]
    fn fixed_page_static_transform_resources_apply_to_vectors_and_brushes() {
        let xml = format!(
            r##"<FixedPage xmlns="{OXPS_NS}" xmlns:x="{OXPS_RESOURCE_KEY_NS}" Width="40" Height="40"><FixedPage.Resources><ResourceDictionary><MatrixTransform x:Key="offset" Matrix="1,0,0,1,4,5"/><LinearGradientBrush x:Key="fade" MappingMode="Absolute" StartPoint="0,0" EndPoint="40,0" Transform="{{StaticResource offset}}"><LinearGradientBrush.GradientStops><GradientStop Color="#FF000000" Offset="0"/><GradientStop Color="#FFFFFFFF" Offset="1"/></LinearGradientBrush.GradientStops></LinearGradientBrush></ResourceDictionary></FixedPage.Resources><Canvas RenderTransform="{{StaticResource offset}}"><Path Fill="{{StaticResource fade}}"><Path.Data><PathGeometry FillRule="NonZero" Transform="{{StaticResource offset}}" Figures="M 0,0 L 40,0 40,40 Z"/></Path.Data></Path></Canvas></FixedPage>"##
        );
        let svg = render_vector_fixture(&xml).unwrap();
        assert!(svg.contains("<g transform=\"matrix(1,0,0,1,4,5)\">"));
        assert!(svg.contains("gradientTransform=\"matrix(1,0,0,1,4,5)\""));
        assert!(svg.contains("transform=\"matrix(1,0,0,1,4,5)\""));
    }

    #[test]
    fn fixed_page_static_brush_resources_resolve_bounded_remote_dictionaries() {
        for extension in ["xps", "oxps"] {
            let scratch = Scratch::new();
            let path = scratch.remote_brush_package(extension);
            let sequence = FixedSequence::open(fs::read(path).unwrap(), "Remote brush").unwrap();

            assert_eq!(sequence.pages[0].dictionary_paths.len(), 1);
            assert_eq!(sequence.resource_count(0), 2);
            let (svg, images) = sequence
                .vector_svg_with_resources(
                    0,
                    crate::fixed::RenderRequest {
                        width: 40,
                        height: 40,
                        scale: 1.0,
                        x: 0.0,
                        y: 0.0,
                        turns: 0,
                    },
                )
                .unwrap();
            assert!(svg.contains("fill=\"rgba(0,0,0,1.000000)\""));
            assert!(svg.contains("d=\"M 0 0 L 40 0 L 40 40 Z\""));
            assert_eq!(images.len(), 1);
            assert_eq!(
                images.get("xps-resource-0").map(String::as_str),
                Some("Documents/1/Resources/pixel.ppm")
            );
        }
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn abbreviated_xps_path_flags_choose_the_specified_fill_rule() {
        assert_eq!(
            xps_path_data("F0 M 0,0 L 2,2").unwrap(),
            ("M 0,0 L 2,2", "evenodd")
        );
        assert_eq!(xps_path_data("F1 M 0,0 Z").unwrap(), ("M 0,0 Z", "nonzero"));
        assert_eq!(xps_path_data("M 0,0 Z").unwrap(), ("M 0,0 Z", "evenodd"));
        assert!(xps_path_data("F1").is_err());
    }

    #[test]
    fn verbose_xps_path_geometry_emits_bounded_line_curve_and_arc_segments() {
        let xml = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.Data><PathGeometry FillRule="NonZero"><PathFigure StartPoint="0,0" IsClosed="true"><LineSegment Point="10,0"/><PolyLineSegment Points="10,10 0,10"/><BezierSegment Point1="2,2" Point2="4,2" Point3="6,4"/><PolyBezierSegment Points="7,5 8,6 9,7"/><QuadraticBezierSegment Point1="8,8" Point2="6,9"/><PolyQuadraticBezierSegment Points="4,8 2,9"/><ArcSegment Point="0,0" Size="5,6" RotationAngle="30" IsLargeArc="true" SweepDirection="Clockwise"/></PathFigure></PathGeometry></Path.Data></Path>"#
        );
        let document = parse_xml(xml.as_bytes()).unwrap();
        let geometry = path_geometry_data(document.root_element())
            .unwrap()
            .unwrap();
        assert_eq!(geometry.fill_rule, "nonzero");
        for segment in [
            "L 10 0",
            "C 2 2 4 2 6 4",
            "Q 8 8 6 9",
            "A 5 6 30 1 1 0 0",
            "Z",
        ] {
            assert!(
                geometry.data.contains(segment),
                "missing {segment} from {}",
                geometry.data
            );
        }
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_path_geometry_transforms_are_retained_in_nested_svg_coordinates() {
        let attribute_transform = format!(
            r#"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Canvas RenderTransform="0,1,-1,0,40,0"><Path RenderTransform="1,0,0,1,2,3"><Path.Data><PathGeometry Transform="2,0,0,3,4,5" Figures="M 0,0 L 10,0 10,10 Z"/></Path.Data></Path></Canvas></FixedPage>"#
        );
        let svg = render_vector_fixture(&attribute_transform).unwrap();
        assert!(svg.contains("<g transform=\"matrix(0,1,-1,0,40,0)\">"));
        assert!(svg.contains("<g transform=\"matrix(1,0,0,1,2,3)\">"));
        assert!(svg.contains("transform=\"matrix(2,0,0,3,4,5)\""));

        let element_transform = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.Data><PathGeometry><PathGeometry.Transform><MatrixTransform Matrix="1,0,0,1,7,9"/></PathGeometry.Transform><PathFigure StartPoint="0,0"><LineSegment Point="10,10"/></PathFigure></PathGeometry></Path.Data></Path>"#
        );
        let document = parse_xml(element_transform.as_bytes()).unwrap();
        let geometry = path_geometry_data(document.root_element())
            .unwrap()
            .unwrap();
        assert_eq!(geometry.transform, Some([1.0, 0.0, 0.0, 1.0, 7.0, 9.0]));
    }

    #[test]
    fn xps_path_geometry_transforms_reject_ambiguous_or_unbounded_matrices() {
        for xml in [
            format!(
                r#"<Path xmlns="{XPS_NS}"><Path.Data><PathGeometry Transform="1,0,0,1,0,0"><PathGeometry.Transform><MatrixTransform Matrix="1,0,0,1,0,0"/></PathGeometry.Transform><PathFigure StartPoint="0,0"><LineSegment Point="1,1"/></PathFigure></PathGeometry></Path.Data></Path>"#
            ),
            format!(
                r#"<Path xmlns="{XPS_NS}"><Path.Data><PathGeometry Transform="1,0,0,1,1000001,0"><PathFigure StartPoint="0,0"><LineSegment Point="1,1"/></PathFigure></PathGeometry></Path.Data></Path>"#
            ),
        ] {
            let document = parse_xml(xml.as_bytes()).unwrap();
            assert!(path_geometry_data(document.root_element()).is_err());
        }
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_path_geometry_and_render_transform_groups_compose_in_document_order() {
        let page = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><FixedPage.RenderTransform><TranslateTransform X="1"/></FixedPage.RenderTransform><Canvas><Canvas.RenderTransform><TransformGroup><TransformGroup.Children><TranslateTransform X="5" Y="7"/><ScaleTransform ScaleX="2" ScaleY="3"/></TransformGroup.Children></TransformGroup></Canvas.RenderTransform><Path><Path.RenderTransform><TranslateTransform X="9"/></Path.RenderTransform><Path.GeometryTransform><TransformGroup><TransformGroup.Children><RotateTransform Angle="90" CenterX="1" CenterY="1"/></TransformGroup.Children></TransformGroup></Path.GeometryTransform><Path.Data><PathGeometry Transform="1,0,0,1,3,4" Figures="M 0,0 L 10,0 10,10 Z"/></Path.Data><Path.Fill><SolidColorBrush Color="#FF000000"/></Path.Fill></Path></Canvas></FixedPage>"##
        );
        let document = parse_xml(page.as_bytes()).unwrap();
        let path = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Path"))
            .unwrap();
        let geometry = path_geometry_data(path).unwrap().unwrap();
        let transform = geometry.transform.unwrap();
        for (actual, expected) in transform.iter().zip([0.0, 1.0, -1.0, 0.0, -2.0, 3.0]) {
            assert!((actual - expected).abs() < 1e-9);
        }

        let canvas = document
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Canvas"))
            .unwrap();
        let canvas_transform = matrix_transform(
            canvas,
            Some("RenderTransform"),
            Some("Canvas.RenderTransform"),
            "XPS test canvas",
        )
        .unwrap()
        .unwrap();
        assert_eq!(canvas_transform, [2.0, 0.0, 0.0, 3.0, 10.0, 21.0]);
        let svg = render_vector_fixture(&page).unwrap();
        assert!(svg.contains("transform=\"matrix(2,0,0,3,10,21)\""));
        assert!(svg.contains("transform=\"matrix(1,0,0,1,1,0)\""));
        assert!(svg.contains("transform=\"matrix(1,0,0,1,9,0)\""));
        assert!(svg.contains("transform=\"matrix(0,1,-1,0,-2,3)\""));
    }

    #[test]
    fn xps_transform_groups_reject_invalid_and_excessively_complex_transforms() {
        let invalid = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.GeometryTransform><TransformGroup><ScaleTransform ScaleX="NaN"/></TransformGroup></Path.GeometryTransform><Path.Data>M 0,0 L 1,1</Path.Data></Path>"#
        );
        let document = parse_xml(invalid.as_bytes()).unwrap();
        assert!(path_geometry_data(document.root_element()).is_err());

        let children =
            std::iter::repeat_n("<TranslateTransform X=\"1\"/>", MAX_TRANSFORM_NODES + 1)
                .collect::<String>();
        let complex = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.GeometryTransform><TransformGroup>{children}</TransformGroup></Path.GeometryTransform><Path.Data>M 0,0 L 1,1</Path.Data></Path>"#
        );
        let document = parse_xml(complex.as_bytes()).unwrap();
        assert!(path_geometry_data(document.root_element()).is_err());
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn xps_composite_transform_matches_ordered_transform_group() {
        let composite = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.GeometryTransform><CompositeTransform CenterX="3" CenterY="4" ScaleX="2" ScaleY="3" SkewX="5" SkewY="7" Rotation="90" TranslateX="11" TranslateY="13"/></Path.GeometryTransform><Path.Data>M 0,0 L 1,1</Path.Data></Path>"#
        );
        let group = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.GeometryTransform><TransformGroup><TransformGroup.Children><ScaleTransform CenterX="3" CenterY="4" ScaleX="2" ScaleY="3"/><SkewTransform CenterX="3" CenterY="4" AngleX="5" AngleY="7"/><RotateTransform CenterX="3" CenterY="4" Angle="90"/><TranslateTransform X="11" Y="13"/></TransformGroup.Children></TransformGroup></Path.GeometryTransform><Path.Data>M 0,0 L 1,1</Path.Data></Path>"#
        );
        let composite = parse_xml(composite.as_bytes()).unwrap();
        let group = parse_xml(group.as_bytes()).unwrap();
        let composite = path_geometry_data(composite.root_element())
            .unwrap()
            .unwrap()
            .transform
            .unwrap();
        let group = path_geometry_data(group.root_element())
            .unwrap()
            .unwrap()
            .transform
            .unwrap();
        for (actual, expected) in composite.into_iter().zip(group) {
            assert!((actual - expected).abs() < 1e-9);
        }
        let malformed = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.GeometryTransform><CompositeTransform><ScaleTransform/></CompositeTransform></Path.GeometryTransform><Path.Data>M 0,0 L 1,1</Path.Data></Path>"#
        );
        let malformed = parse_xml(malformed.as_bytes()).unwrap();
        assert!(path_geometry_data(malformed.root_element()).is_err());
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn verbose_xps_path_geometry_separates_fill_and_stroke_segments() {
        let page = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="40" Height="40"><Path Fill="#FFFF0000" Stroke="#FF000000"><Path.Data><PathGeometry><PathFigure StartPoint="0,0" IsFilled="false"><LineSegment Point="10,0"/></PathFigure><PathFigure StartPoint="0,10"><LineSegment Point="10,10"/><LineSegment Point="20,10" IsStroked="false"/><LineSegment Point="30,10"/></PathFigure></PathGeometry></Path.Data></Path></FixedPage>"##
        );
        let path = parse_xml(page.as_bytes()).unwrap();
        let path = path
            .root_element()
            .children()
            .find(|node| is_fixed_node(*node, "Path"))
            .unwrap();
        let geometry = path_geometry_data(path).unwrap().unwrap();
        assert_eq!(geometry.data, "M 0 10 L 10 10 L 20 10 L 30 10");
        assert_eq!(
            geometry.stroke_data,
            " M 0 0 L 10 0 M 0 10 L 10 10 M 20 10 L 30 10"
        );
        assert_eq!(
            geometry.stroke_subpath_caps,
            vec![
                XpsStrokeSubpathCaps {
                    start_line_cap: true,
                    end_line_cap: true,
                },
                XpsStrokeSubpathCaps {
                    start_line_cap: true,
                    end_line_cap: false,
                },
                XpsStrokeSubpathCaps {
                    start_line_cap: false,
                    end_line_cap: true,
                },
            ]
        );

        let svg = render_vector_fixture(&page).unwrap();
        assert!(svg.contains("d=\"M 0 10 L 10 10 L 20 10 L 30 10\""));
        assert!(svg.contains("d=\" M 0 0 L 10 0 M 0 10 L 10 10 M 20 10 L 30 10\""));

        let endpoint_caps = page.replace(
            "Stroke=\"#FF000000\"",
            "Stroke=\"#FF000000\" StrokeStartLineCap=\"Round\" StrokeEndLineCap=\"Round\" StrokeDashCap=\"Square\"",
        );
        let svg = render_vector_fixture(&endpoint_caps).unwrap();
        assert!(svg.contains("stroke-linecap=\"butt\""));
        assert!(svg.contains("M 0,-1 C "));
        assert!(svg.contains(" Z"));

        let dashed_caps = endpoint_caps.replace(
            "StrokeEndLineCap=\"Round\" StrokeDashCap=\"Square\"",
            "StrokeEndLineCap=\"Triangle\" StrokeDashCap=\"Square\" StrokeDashArray=\"3 1\"",
        );
        let svg = render_vector_fixture(&dashed_caps).unwrap();
        assert!(svg.contains("stroke-dasharray=\"3,1\""));
        assert!(svg.contains("stroke-linecap=\"butt\""));
        assert!(svg.contains(" C "));
        assert!(svg.contains(" Z"));
    }

    #[test]
    fn verbose_xps_path_geometry_rejects_closed_mixed_stroke_gaps() {
        let geometry = r#"<Path.Data><PathGeometry><PathFigure StartPoint="0,0" IsClosed="true"><LineSegment Point="10,0"/><LineSegment Point="10,10" IsStroked="false"/><LineSegment Point="0,10"/></PathFigure></PathGeometry></Path.Data>"#;
        let fill_only = format!(
            r##"<FixedPage xmlns="{XPS_NS}" Width="20" Height="20"><Path Fill="#FF000000">{geometry}</Path></FixedPage>"##
        );
        assert!(render_vector_fixture(&fill_only).is_ok());

        let stroked = fill_only.replace(
            "Fill=\"#FF000000\"",
            "Fill=\"#FF000000\" Stroke=\"#FF000000\"",
        );
        assert!(render_vector_fixture(&stroked).is_err());

        let malformed = format!(
            r#"<Path xmlns="{XPS_NS}"><Path.Data><PathGeometry Figures="M 0,0 L 1,1"><PathFigure StartPoint="0,0"><LineSegment Point="1,1"/></PathFigure></PathGeometry></Path.Data></Path>"#
        );
        let document = parse_xml(malformed.as_bytes()).unwrap();
        assert!(path_geometry_data(document.root_element()).is_err());
    }

    #[test]
    fn obfuscated_openxps_font_is_decoded_only_in_memory_from_its_guid_name() {
        let path = "Resources/01234567-89ab-cdef-0123-456789abcdef.odttf";
        let key = [
            0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 0x01, 0xef, 0xcd, 0xab, 0x89, 0x67, 0x45,
            0x23, 0x01,
        ];
        let mut bytes = (0_u8..32)
            .map(|value| value ^ key[usize::from(value) % key.len()])
            .collect::<Vec<_>>();

        deobfuscate_font(path, &mut bytes).unwrap();
        assert_eq!(bytes, (0_u8..32).collect::<Vec<_>>());
        assert!(deobfuscate_font("Resources/not-a-guid.odttf", &mut [0_u8; 32]).is_err());
        assert!(deobfuscate_font(path, &mut [0_u8; 31]).is_err());
    }

    #[test]
    fn xps_glyph_styles_keep_only_bounded_size_and_known_simulations() {
        let xml = parse_xml(
            br#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06"><Glyphs FontRenderingEmSize="0.5" StyleSimulations="ItalicSimulation"/><Glyphs FontRenderingEmSize="9999" StyleSimulations="BoldSimulation"/><Glyphs FontRenderingEmSize="NaN" StyleSimulations="BoldSimulation;fill:red"/><Glyphs FontRenderingEmSize="24" StyleSimulations="BoldItalicSimulation"/></FixedPage>"#,
        )
        .unwrap();
        let styles = xml
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs"))
            .map(glyph_style)
            .collect::<Vec<_>>();
        assert_eq!(styles[0].as_deref(), Some("font-style:italic;"));
        assert_eq!(styles[1].as_deref(), Some("font-weight:bold;"));
        assert_eq!(styles[2], None);
        assert_eq!(
            styles[3].as_deref(),
            Some("font-size:1.5em;font-weight:bold;font-style:italic;")
        );
    }

    #[test]
    fn xps_line_runs_use_horizontal_origins_when_the_complete_line_has_them() {
        let xml = parse_xml(
            br#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06"><Glyphs OriginX="30" OriginY="40" UnicodeString="right"/><Glyphs OriginX="10" OriginY="40" UnicodeString="left"/><Glyphs OriginY="60" UnicodeString="next line"/></FixedPage>"#,
        )
        .unwrap();
        let line = xml
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs"))
            .take(2)
            .collect::<Vec<_>>();
        assert!(line.iter().all(|node| glyph_origin_x(*node).is_some()));
        let ordered = order_glyph_line(line.clone());
        assert_eq!(ordered[0].attribute("UnicodeString"), Some("left"));
        assert_eq!(ordered[1].attribute("UnicodeString"), Some("right"));

        let partial = xml
            .root_element()
            .descendants()
            .filter(|node| is_fixed_node(*node, "Glyphs"))
            .skip(1)
            .take(2)
            .collect::<Vec<_>>();
        let partial_ordered = order_glyph_line(partial.clone());
        assert_eq!(partial_ordered, partial);
    }

    #[test]
    fn xps_text_positions_apply_nested_explicit_render_transforms() {
        let xml = parse_xml(
            br#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06"><Canvas RenderTransform="1,0,0,1,100,200"><Canvas RenderTransform="2,0,0,3,4,5"><Glyphs OriginX="10" OriginY="20" UnicodeString="positioned"/></Canvas></Canvas></FixedPage>"#,
        )
        .unwrap();
        let glyph = xml
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        assert_eq!(glyph_position(glyph), Some((124.0, 265.0)));
        assert_eq!(glyph_baseline(glyph), Some(265.0));
    }

    #[test]
    fn xps_glyph_shapes_compose_page_transforms_and_sideways_rotation() {
        let xml = parse_xml(
            br#"<FixedPage xmlns="http://schemas.microsoft.com/xps/2005/06"><Canvas RenderTransform="2,0,0,3,4,5"><Glyphs OriginX="10" OriginY="20" IsSideways="true" UnicodeString="A"/></Canvas></FixedPage>"#,
        )
        .unwrap();
        let glyph = xml
            .root_element()
            .descendants()
            .find(|node| is_fixed_node(*node, "Glyphs"))
            .unwrap();
        assert_eq!(glyph_position(glyph), Some((24.0, 65.0)));
        assert_eq!(
            glyph_shape_transform(glyph, true),
            Some([0.0, -3.0, 2.0, 0.0])
        );
        assert_eq!(glyph_bidi_level(glyph).unwrap(), 0);
        assert!(glyph_sideways(glyph).unwrap());
    }

    #[test]
    fn xps_text_positions_reject_unresolved_or_non_finite_transforms() {
        for transform in ["{StaticResource PageTransform}", "1,0,0,1,NaN,0"] {
            let xml = format!(
                r#"<FixedPage xmlns="{XPS_NS}"><Canvas RenderTransform="{transform}"><Glyphs OriginX="1" OriginY="2"/></Canvas></FixedPage>"#
            );
            let xml = parse_xml(xml.as_bytes()).unwrap();
            let glyph = xml
                .root_element()
                .descendants()
                .find(|node| is_fixed_node(*node, "Glyphs"))
                .unwrap();
            assert_eq!(glyph_position(glyph), None);
        }
    }

    #[test]
    fn xps_part_resolution_rejects_package_escape_and_encoded_separators() {
        assert!(
            resolve_target("Documents/1/FixedDocument.fdoc", "../../../../escape.fpage").is_err()
        );
        assert!(resolve_target("", "Documents%2fSecret.fpage").is_err());
        assert_eq!(
            resolve_target("Documents/1/FixedDocument.fdoc", "Pages/1.fpage").unwrap(),
            "Documents/1/Pages/1.fpage"
        );
        assert_eq!(
            resolve_target("", "Documents/My%20File.fpage").unwrap(),
            "Documents/My File.fpage"
        );
    }
}
