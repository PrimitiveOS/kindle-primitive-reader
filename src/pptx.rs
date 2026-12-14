//! Bounded, read-only presentation-text import for Reader.
//!
//! Slide order follows the PresentationML relationship list. Text, supported
//! embedded raster images, and safe slide/web links are exposed as reflowable
//! reading content; Reader does not execute macros, evaluate embedded objects,
//! or render the original canvas.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek};

use roxmltree::{Document as Xml, Node, ParsingOptions};
use zip::{CompressionMethod, ZipArchive};

use crate::Result;
use crate::epub::{Destination, TocEntry, check_zip_directory, is_archive_path};
use crate::loose::{CHAPTER_PATH, Document};

mod fixed;

pub(crate) const MAX_INPUT: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 1024;
const MAX_EXPANDED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_XML_BYTES: usize = 2 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_SLIDES: usize = 512;
const MAX_PARAGRAPHS: usize = 10_000;
const MAX_RELATIONSHIPS: usize = 16_384;
const MAX_IMAGES: usize = 128;
const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_TOTAL_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_PATH_BYTES: usize = 512;
const MAX_XML_NODES: u32 = 200_000;

const PRESENTATION_NS: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const STRICT_PRESENTATION_NS: &str = "http://purl.oclc.org/ooxml/presentationml/main";
const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const STRICT_DRAWING_NS: &str = "http://purl.oclc.org/ooxml/drawingml/main";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const STRICT_OFFICE_REL: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/";
const CORE_NS: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const MAIN_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";

#[derive(Clone)]
struct Relationship {
    kind: String,
    target: String,
    external: bool,
}

struct Slide {
    path: String,
    hidden: bool,
}

struct Package<R> {
    zip: ZipArchive<R>,
    parts: BTreeMap<String, usize>,
}

impl<R: Read + Seek> Package<R> {
    fn open(mut input: R, len: u64) -> Result<Self> {
        if len > MAX_INPUT as u64 {
            return Err("The PowerPoint file exceeds the 16 MiB input limit".into());
        }
        let count = check_zip_directory(&mut input, len)
            .map_err(|_| "The PowerPoint file has an invalid ZIP directory")?;
        if count > MAX_ENTRIES {
            return Err("The PowerPoint package contains too many entries".into());
        }
        let mut zip = ZipArchive::new(input)?;
        if zip.len() != count {
            return Err("The PowerPoint package contains duplicate entries".into());
        }

        let mut parts = BTreeMap::new();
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
                return Err(
                    "The PowerPoint package contains an unsafe or unsupported entry".into(),
                );
            }
            if !entry.is_dir() {
                expanded = expanded
                    .checked_add(entry.size())
                    .ok_or("The PowerPoint package size overflows")?;
                if expanded > MAX_EXPANDED_BYTES {
                    return Err("The PowerPoint package expands beyond the 64 MiB limit".into());
                }
                if parts.insert(name.to_owned(), index).is_some() {
                    return Err("The PowerPoint package contains duplicate paths".into());
                }
            }
        }
        Ok(Self { zip, parts })
    }
}

pub(crate) fn open(input: impl Read + Seek, len: u64, fallback: &str) -> Result<Document> {
    let Package { mut zip, parts } = Package::open(input, len)?;

    let root_rels = read_part(&mut zip, &parts, "_rels/.rels", MAX_XML_BYTES)?;
    let root_rels = relationships(&root_rels, "")?;
    let mut presentation_targets = root_rels
        .values()
        .filter(|relation| relation.kind.ends_with("/officeDocument") && !relation.external)
        .map(|relation| relation.target.clone());
    let presentation_path = presentation_targets
        .next()
        .ok_or("The PowerPoint package has no presentation relationship")?;
    if presentation_targets.next().is_some() {
        return Err("The PowerPoint package has multiple presentation relationships".into());
    }

    let types_xml = read_part(&mut zip, &parts, "[Content_Types].xml", MAX_XML_BYTES)?;
    let content_types = parse_xml(&types_xml)?;
    let has_presentation_type = content_types
        .root_element()
        .children()
        .filter(|node| node.has_tag_name((TYPES_NS, "Override")))
        .any(|node| {
            node.attribute("PartName")
                .is_some_and(|name| name.trim_start_matches('/') == presentation_path)
                && node.attribute("ContentType") == Some(MAIN_TYPE)
        });
    if !has_presentation_type {
        return Err("The package does not declare a macro-free PresentationML document".into());
    }

    let presentation_bytes = read_part(&mut zip, &parts, &presentation_path, MAX_XML_BYTES)?;
    let presentation = parse_xml(&presentation_bytes)?;
    if !is_presentation_node(presentation.root_element(), "presentation") {
        return Err("The PowerPoint presentation has an unsupported XML namespace".into());
    }
    let presentation_rels_path = relationships_name(&presentation_path);
    let presentation_rels_xml =
        read_part(&mut zip, &parts, &presentation_rels_path, MAX_XML_BYTES)?;
    let presentation_rels = relationships(&presentation_rels_xml, &presentation_path)?;
    let slide_list = presentation
        .root_element()
        .children()
        .find(|node| is_presentation_node(*node, "sldIdLst"))
        .ok_or("The PowerPoint presentation has no slide list")?;
    let mut slides = Vec::new();
    let mut slide_paths = HashSet::new();
    let mut relation_ids = HashSet::new();
    for node in slide_list
        .children()
        .filter(|node| is_presentation_node(*node, "sldId"))
    {
        let id = node
            .attribute((OFFICE_REL, "id"))
            .or_else(|| node.attribute((STRICT_OFFICE_REL, "id")))
            .ok_or("A PowerPoint slide has no relationship ID")?;
        if !relation_ids.insert(id.to_owned()) {
            return Err("The PowerPoint presentation repeats a slide relationship".into());
        }
        let relation = presentation_rels
            .get(id)
            .filter(|relation| relation.kind.ends_with("/slide") && !relation.external)
            .ok_or("A PowerPoint slide relationship is missing or unsupported")?;
        if !parts.contains_key(&relation.target) || !slide_paths.insert(relation.target.clone()) {
            return Err("A PowerPoint slide path is missing or duplicated".into());
        }
        slides.push(Slide {
            path: relation.target.clone(),
            hidden: node
                .attribute("show")
                .is_some_and(|value| matches!(value, "0" | "false")),
        });
        if slides.len() > MAX_SLIDES {
            return Err("The PowerPoint presentation contains too many slides".into());
        }
    }
    if slides.is_empty() {
        return Err("The PowerPoint presentation contains no slides".into());
    }
    let slide_numbers: HashMap<_, _> = slides
        .iter()
        .enumerate()
        .map(|(index, slide)| (slide.path.clone(), index + 1))
        .collect();

    let (title, author, metadata) = read_metadata(&mut zip, &parts, fallback)?;
    let mut xhtml = String::from(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><meta charset=\"utf-8\"/><title>",
    );
    escape_into(&mut xhtml, &title);
    xhtml.push_str("</title></head><body>");
    let mut toc = Vec::with_capacity(slides.len());
    let mut paragraphs = 0_usize;
    let mut images = BTreeMap::new();
    let mut image_paths: HashMap<String, String> = HashMap::new();
    let mut image_bytes = 0_usize;

    for (index, slide) in slides.iter().enumerate() {
        let ordinal = index + 1;
        let anchor = format!("slide-{ordinal}");
        let label = if slide.hidden {
            format!("Slide {ordinal} (hidden)")
        } else {
            format!("Slide {ordinal}")
        };
        toc.push(TocEntry {
            label: label.clone(),
            depth: 0,
            destination: Some(Destination {
                path: CHAPTER_PATH.to_owned(),
                fragment: Some(anchor.clone()),
            }),
        });
        push_bounded(&mut xhtml, &format!("<section id=\"{anchor}\"><h1>"))?;
        escape_into(&mut xhtml, &label);
        xhtml.push_str("</h1>");

        let slide_bytes = read_part(&mut zip, &parts, &slide.path, MAX_XML_BYTES)?;
        let slide_xml = parse_xml(&slide_bytes)?;
        if !is_presentation_node(slide_xml.root_element(), "sld") {
            return Err("A PowerPoint slide has an unsupported XML namespace".into());
        }
        let relations_path = relationships_name(&slide.path);
        let slide_rels = if parts.contains_key(&relations_path) {
            let xml = read_part(&mut zip, &parts, &relations_path, MAX_XML_BYTES)?;
            relationships(&xml, &slide.path)?
        } else {
            BTreeMap::new()
        };
        let links = link_targets(&slide_rels, &slide_numbers);
        for node in slide_xml.root_element().descendants() {
            if is_drawing_node(node, "p") {
                if !node.descendants().any(|child| {
                    is_drawing_node(child, "t") && child.text().is_some_and(|text| !text.is_empty())
                }) {
                    continue;
                }
                paragraphs += 1;
                if paragraphs > MAX_PARAGRAPHS {
                    return Err("The PowerPoint presentation has too many text paragraphs".into());
                }
                push_bounded(&mut xhtml, "<p>")?;
                let paragraph_style = paragraph_default_style(node);
                for child in node.children() {
                    if is_drawing_node(child, "r") || is_drawing_node(child, "fld") {
                        let text = visible_text(child);
                        if text.is_empty() {
                            continue;
                        }
                        let destination = child
                            .descendants()
                            .find(|node| is_drawing_node(*node, "hlinkClick"))
                            .and_then(|node| {
                                node.attribute((OFFICE_REL, "id"))
                                    .or_else(|| node.attribute((STRICT_OFFICE_REL, "id")))
                            })
                            .and_then(|id| links.get(id));
                        append_run_open(&mut xhtml, paragraph_style, child, destination)?;
                        escape_into(&mut xhtml, &text);
                        append_run_close(&mut xhtml, paragraph_style, child, destination)?;
                    } else if is_drawing_node(child, "br") {
                        push_bounded(&mut xhtml, "<br/>")?;
                    }
                }
                push_bounded(&mut xhtml, "</p>")?;
            } else if is_presentation_node(node, "pic") {
                let Some(relation_id) = node
                    .descendants()
                    .find(|child| is_drawing_node(*child, "blip"))
                    .and_then(|child| {
                        child
                            .attribute((OFFICE_REL, "embed"))
                            .or_else(|| child.attribute((STRICT_OFFICE_REL, "embed")))
                    })
                else {
                    continue;
                };
                let Some(relation) = slide_rels
                    .get(relation_id)
                    .filter(|relation| relation.kind.ends_with("/image") && !relation.external)
                else {
                    continue;
                };
                let path = if let Some(path) = image_paths.get(&relation.target) {
                    path.clone()
                } else {
                    if images.len() >= MAX_IMAGES {
                        continue;
                    }
                    let Some(index) = parts.get(&relation.target).copied() else {
                        continue;
                    };
                    let Ok(bytes) = read_index(&mut zip, index, MAX_IMAGE_BYTES) else {
                        continue;
                    };
                    let Some(extension) = raster_image_extension(&bytes) else {
                        continue;
                    };
                    let Some(total) = image_bytes.checked_add(bytes.len()) else {
                        continue;
                    };
                    if total > MAX_TOTAL_IMAGE_BYTES {
                        continue;
                    }
                    let path = format!("pptx-images/image-{}.{}", images.len() + 1, extension);
                    image_bytes = total;
                    images.insert(path.clone(), bytes);
                    image_paths.insert(relation.target.clone(), path.clone());
                    path
                };
                let alt = node
                    .descendants()
                    .find(|child| is_presentation_node(*child, "cNvPr"))
                    .and_then(|child| child.attribute("descr"))
                    .filter(|description| !description.trim().is_empty())
                    .unwrap_or("Slide image");
                push_bounded(&mut xhtml, "<p><img src=\"")?;
                escape_into(&mut xhtml, &path);
                push_bounded(&mut xhtml, "\" alt=\"")?;
                escape_into(&mut xhtml, alt);
                push_bounded(&mut xhtml, "\"/></p>")?;
            }
        }
        push_bounded(&mut xhtml, "</section>")?;
    }
    push_bounded(&mut xhtml, "</body></html>")?;

    let mut document = crate::loose::html_document(&xhtml, &title)?;
    document.title = title;
    document.author = author;
    document.metadata = metadata;
    document.toc = toc;
    document.resources = images;
    Ok(document)
}

pub(crate) fn open_fixed(input: impl Read + Seek, len: u64, fallback: &str) -> Result<Vec<u8>> {
    fixed::open(input, len, fallback)
}

fn raster_image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

fn relationships(xml: &[u8], source_path: &str) -> Result<BTreeMap<String, Relationship>> {
    let source = parse_xml(xml)?;
    if !source
        .root_element()
        .has_tag_name((RELS_NS, "Relationships"))
    {
        return Err("The PowerPoint package has malformed relationships".into());
    }
    let mut relations = BTreeMap::new();
    for node in source
        .root_element()
        .children()
        .filter(|node| node.has_tag_name((RELS_NS, "Relationship")))
    {
        let id = node
            .attribute("Id")
            .filter(|id| !id.is_empty())
            .ok_or("A PowerPoint relationship has no ID")?;
        let kind = node.attribute("Type").unwrap_or_default();
        let target = node
            .attribute("Target")
            .filter(|target| !target.is_empty())
            .ok_or("A PowerPoint relationship has no target")?;
        let external = node.attribute("TargetMode") == Some("External");
        let target = if external {
            target.to_owned()
        } else {
            resolve_target(source_path, target)?
        };
        if relations
            .insert(
                id.to_owned(),
                Relationship {
                    kind: kind.to_owned(),
                    target,
                    external,
                },
            )
            .is_some()
        {
            return Err("The PowerPoint package repeats a relationship ID".into());
        }
        if relations.len() > MAX_RELATIONSHIPS {
            return Err("The PowerPoint package contains too many relationships".into());
        }
    }
    Ok(relations)
}

fn resolve_target(source: &str, target: &str) -> Result<String> {
    if target.is_empty()
        || target
            .chars()
            .any(|character| matches!(character, '\\' | '?' | '#' | '%' | ':'))
        || target.starts_with("//")
    {
        return Err("The PowerPoint package has an unsafe internal relationship".into());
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
                    return Err("The PowerPoint relationship escapes the package".into());
                }
            }
            value => parts.push(value),
        }
    }
    let resolved = parts.join("/");
    if resolved.is_empty() || resolved.len() > MAX_PATH_BYTES || !is_archive_path(&resolved) {
        return Err("The PowerPoint package has an invalid relationship path".into());
    }
    Ok(resolved)
}

fn link_targets(
    relations: &BTreeMap<String, Relationship>,
    slide_numbers: &HashMap<String, usize>,
) -> HashMap<String, String> {
    relations
        .iter()
        .filter_map(|(id, relation)| {
            if relation.external {
                let href = relation.target.as_str();
                (relation.kind.ends_with("/hyperlink")
                    && href.len() <= 2048
                    && !href.chars().any(char::is_control)
                    && (href.starts_with("https://")
                        || href.starts_with("http://")
                        || href.starts_with("mailto:")))
                .then(|| (id.clone(), href.to_owned()))
            } else {
                let number = slide_numbers.get(relation.target.as_str())?;
                relation
                    .kind
                    .ends_with("/slide")
                    .then(|| (id.clone(), format!("#slide-{number}")))
            }
        })
        .collect()
}

fn read_metadata<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    fallback: &str,
) -> Result<(
    String,
    Option<String>,
    crate::publication_metadata::Metadata,
)> {
    let mut title = None;
    let mut author = None;
    let mut metadata = crate::publication_metadata::Metadata::default();
    if let Some(index) = parts.get("docProps/core.xml").copied() {
        let xml = read_index(zip, index, MAX_XML_BYTES)?;
        let core = parse_xml(&xml)?;
        title = core
            .descendants()
            .find(|node| node.has_tag_name((DC_NS, "title")))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        author = core
            .descendants()
            .find(|node| node.has_tag_name((DC_NS, "creator")))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        metadata.description = core
            .descendants()
            .find(|node| node.has_tag_name((DC_NS, "description")))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        metadata.keywords = core
            .descendants()
            .find(|node| node.has_tag_name((CORE_NS, "keywords")))
            .and_then(|node| node.text())
            .into_iter()
            .flat_map(|value| value.split([';', ',']))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .take(64)
            .collect();
    }
    Ok((
        title.unwrap_or_else(|| fallback.to_owned()),
        author,
        metadata,
    ))
}

fn visible_text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|child| is_drawing_node(*child, "t"))
        .filter_map(|child| child.text())
        .collect()
}

#[derive(Clone, Copy, Default)]
struct RunStyle {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
}

impl RunStyle {
    fn overlay(self, override_style: Self) -> Self {
        Self {
            bold: override_style.bold.or(self.bold),
            italic: override_style.italic.or(self.italic),
            underline: override_style.underline.or(self.underline),
            strike: override_style.strike.or(self.strike),
        }
    }

    fn enabled(self) -> [bool; 4] {
        [
            self.bold.unwrap_or(false),
            self.italic.unwrap_or(false),
            self.underline.unwrap_or(false),
            self.strike.unwrap_or(false),
        ]
    }
}

fn paragraph_default_style(paragraph: Node<'_, '_>) -> RunStyle {
    paragraph
        .children()
        .find(|node| is_drawing_node(*node, "pPr"))
        .and_then(|properties| {
            properties
                .children()
                .find(|node| is_drawing_node(*node, "defRPr"))
        })
        .map_or(RunStyle::default(), properties_style)
}

fn run_style(run: Node<'_, '_>) -> RunStyle {
    run.children()
        .find(|node| is_drawing_node(*node, "rPr"))
        .map_or(RunStyle::default(), properties_style)
}

fn properties_style(properties: Node<'_, '_>) -> RunStyle {
    RunStyle {
        bold: properties.attribute("b").map(on_off),
        italic: properties.attribute("i").map(on_off),
        underline: properties
            .attribute("u")
            .map(|value| !matches!(value, "none" | "0" | "false" | "off")),
        strike: properties
            .attribute("strike")
            .map(|value| !matches!(value, "noStrike" | "none" | "0" | "false")),
    }
}

fn on_off(value: &str) -> bool {
    !matches!(value, "0" | "false" | "off")
}

fn append_run_open(
    output: &mut String,
    paragraph: RunStyle,
    run: Node<'_, '_>,
    destination: Option<&String>,
) -> Result<()> {
    if let Some(destination) = destination {
        push_bounded(output, "<a href=\"")?;
        escape_into(output, destination);
        push_bounded(output, "\">")?;
    }
    let style = paragraph.overlay(run_style(run)).enabled();
    for (enabled, tag) in style.into_iter().zip(["strong", "em", "u", "s"]) {
        if enabled {
            push_bounded(output, &format!("<{tag}>"))?;
        }
    }
    Ok(())
}

fn append_run_close(
    output: &mut String,
    paragraph: RunStyle,
    run: Node<'_, '_>,
    destination: Option<&String>,
) -> Result<()> {
    let style = paragraph.overlay(run_style(run)).enabled();
    for (enabled, tag) in style
        .into_iter()
        .rev()
        .zip(["strong", "em", "u", "s"].into_iter().rev())
    {
        if enabled {
            push_bounded(output, &format!("</{tag}>"))?;
        }
    }
    if destination.is_some() {
        push_bounded(output, "</a>")?;
    }
    Ok(())
}

fn read_part<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &BTreeMap<String, usize>,
    path: &str,
    limit: usize,
) -> Result<Vec<u8>> {
    let index = *parts
        .get(path)
        .ok_or("A required PowerPoint part is missing")?;
    read_index(zip, index, limit)
}

fn read_index<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    index: usize,
    limit: usize,
) -> Result<Vec<u8>> {
    let mut entry = zip.by_index(index)?;
    if entry.size() > limit as u64 {
        return Err("A PowerPoint XML part exceeds its size limit".into());
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .by_ref()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit || bytes.len() as u64 != entry.size() {
        return Err("A PowerPoint part is truncated or exceeds its size limit".into());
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
    .map_err(|error| format!("The PowerPoint XML is malformed: {error}").into())
}

fn relationships_name(source: &str) -> String {
    source.rsplit_once('/').map_or_else(
        || format!("_rels/{source}.rels"),
        |(parent, filename)| format!("{parent}/_rels/{filename}.rels"),
    )
}

fn is_presentation_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((PRESENTATION_NS, local))
        || node.has_tag_name((STRICT_PRESENTATION_NS, local))
}

fn is_drawing_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((DRAWING_NS, local)) || node.has_tag_name((STRICT_DRAWING_NS, local))
}

fn escape_into(output: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&apos;"),
            _ => output.push(character),
        }
    }
}

fn push_bounded(output: &mut String, text: &str) -> Result<()> {
    if output.len().saturating_add(text.len()) > MAX_OUTPUT_BYTES {
        return Err("The PowerPoint reading view exceeds the 2 MiB output limit".into());
    }
    output.push_str(text);
    Ok(())
}
