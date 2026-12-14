//! Import a normalized CREngine EPUB bookmark from the publication's own XHTML.

use roxmltree::{Document, Node, ParsingOptions};

use crate::epub::{Book, EpubPosition};
use crate::source::Source;
use crate::{Anchor, Result};

const XHTML: &str = "http://www.w3.org/1999/xhtml";
const MAX_STEPS: usize = 64;
const TEXT_SPLIT_SIZE: usize = 8192;
const MARKER_ID: &str = "reader-cre-position-probe";
pub(crate) const DOM_VERSION: u32 = 20240114;
const LEGACY_DOM_VERSION: u32 = 20210904;
const NORMALIZED_DOM_VERSIONS: [u32; 4] = [20200223, 20200824, 20210904, DOM_VERSION];

struct Step<'a> {
    name: &'a str,
    ordinal: Option<usize>,
}

impl<'a> Step<'a> {
    fn parse(raw: &'a str) -> Result<Self> {
        let (name, ordinal) = if let Some((name, index)) = raw.split_once('[') {
            let index = number(
                index
                    .strip_suffix(']')
                    .ok_or("Unclosed KOReader node index")?,
            )?;
            if index == 0 {
                return Err("KOReader node indices start at one".into());
            }
            (name, Some(index))
        } else {
            (raw, None)
        };
        if name != "text()"
            && (name.len() > 64
                || !name.starts_with(|c: char| c.is_ascii_alphabetic())
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        {
            return Err("This KOReader node selector is unsupported".into());
        }
        Ok(Self { name, ordinal })
    }
}

fn number(raw: &str) -> Result<usize> {
    if raw.is_empty()
        || raw.len() > 9
        || !raw.bytes().all(|b| b.is_ascii_digit())
        || (raw.len() > 1 && raw.starts_with('0'))
    {
        return Err("Invalid KOReader position index".into());
    }
    Ok(raw.parse()?)
}

struct Pointer<'a> {
    fragment: Step<'a>,
    steps: Vec<Step<'a>>,
    offset: usize,
}

impl<'a> Pointer<'a> {
    fn parse(raw: &'a str) -> Result<Self> {
        if raw.len() > 8192 {
            return Err("KOReader position exceeds the import limit".into());
        }
        let (path, offset) = match raw.rsplit_once('.') {
            Some((path, offset)) => (path, number(offset)?),
            None => (raw, 0),
        };
        let mut parts = path
            .strip_prefix("/body/")
            .ok_or("Expected a normalized KOReader DocFragment position")?
            .split('/');
        let fragment = Step::parse(parts.next().unwrap_or_default())?;
        if fragment.name != "DocFragment" || parts.next() != Some("body") {
            return Err("Expected a KOReader DocFragment reading body".into());
        }
        let mut steps = Vec::new();
        for part in parts {
            if steps.len() == MAX_STEPS {
                return Err("KOReader position exceeds the nesting limit".into());
            }
            steps.push(Step::parse(part)?);
        }
        Ok(Self {
            fragment,
            steps,
            offset,
        })
    }
}

fn xml_options<'a>() -> ParsingOptions<'a> {
    ParsingOptions {
        nodes_limit: 100_000,
        ..ParsingOptions::default()
    }
}

fn structural_styles(body: Node<'_, '_>) -> bool {
    body.document().descendants().any(|node| {
        node.has_tag_name("style")
            || node.has_tag_name("link")
                && node.attribute("rel").is_some_and(|r| {
                    r.split_ascii_whitespace()
                        .any(|v| v.eq_ignore_ascii_case("stylesheet"))
                })
            || node.attribute(("http://www.w3.org/XML/1998/namespace", "space")) == Some("preserve")
            || node.attribute("style").is_some_and(|s| {
                may_preserve_spaces(s) || s.to_ascii_lowercase().contains("display")
            })
    })
}

/// Structural selectors can change which text node is addressed. Inside an already
/// resolved node, only a rule that changes whitespace processing can change its offset.
fn may_preserve_spaces(css: &str) -> bool {
    // Escaped identifiers and imports need a full cascade. Unknown rules keep the
    // existing conservative import behavior; ordinary font or color rules do not.
    css.contains('\\')
        || css
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .any(|word| {
                [
                    "white-space",
                    "white-space-collapse",
                    "white-space-trim",
                    "all",
                    "import",
                ]
                .iter()
                .any(|w| word.eq_ignore_ascii_case(w))
            })
}

fn uncertain_text_spacing(
    target: Node<'_, '_>,
    linked: &mut impl FnMut(&str) -> Option<String>,
) -> bool {
    if target.ancestors().any(|n| {
        n.attribute(("http://www.w3.org/XML/1998/namespace", "space")) == Some("preserve")
            || n.attribute("style").is_some_and(may_preserve_spaces)
    }) {
        return true;
    }
    target.document().descendants().any(|node| {
        if node.has_tag_name("style") {
            return node
                .children()
                .filter_map(|n| n.text())
                .any(may_preserve_spaces);
        }
        let sheet = node.has_tag_name("link")
            && node.attribute("rel").is_some_and(|r| {
                r.split_ascii_whitespace()
                    .any(|word| word.eq_ignore_ascii_case("stylesheet"))
            });
        sheet
            && node
                .attribute("href")
                .and_then(&mut *linked)
                .is_none_or(|css| may_preserve_spaces(&css))
    })
}

fn omitted_initial_space(parent: Node<'_, '_>, child: Node<'_, '_>) -> bool {
    let previous = child
        .prev_siblings()
        .skip(1)
        .any(|node| node.is_element() || node.is_text());
    !previous
        && child
            .text()
            .is_some_and(|s| !s.is_empty() && s.chars().all(xml_space))
        && matches!(
            parent.tag_name().name(),
            "body"
                | "div"
                | "p"
                | "section"
                | "header"
                | "article"
                | "aside"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "blockquote"
                | "li"
                | "table"
                | "td"
                | "th"
        )
}

fn xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn child<'a, 'input>(
    parent: Node<'a, 'input>,
    step: &Step<'_>,
    xhtml: &str,
    styled: bool,
    namespace: Option<&str>,
) -> Result<Node<'a, 'input>> {
    let mut count = 0;
    let mut found = None;
    for node in parent.children() {
        if step.name == "text()" {
            if !node.is_text() {
                continue;
            }
            if omitted_initial_space(parent, node) {
                if styled {
                    return Err(
                        "A styled leading space makes this KOReader text index ambiguous".into(),
                    );
                }
                continue;
            }
            let raw = &xhtml[node.range()];
            if raw.chars().take(TEXT_SPLIT_SIZE).count() >= TEXT_SPLIT_SIZE
                || raw.starts_with("<![CDATA[")
            {
                return Err("This text index depends on CREngine text splitting".into());
            }
        } else if node.tag_name().namespace() != namespace || node.tag_name().name() != step.name {
            continue;
        }
        count += 1;
        if step.ordinal == Some(count) {
            return Ok(node);
        }
        if step.ordinal.is_none() && found.replace(node).is_some() {
            return Err("The KOReader node selector is ambiguous".into());
        }
    }
    found.ok_or_else(|| "The saved KOReader node is absent from this chapter".into())
}

/// CREngine counts Unicode scalar values in preprocessed text. XML references emit
/// one character directly. Normal runs of ASCII whitespace emit one space.
fn text_boundary(raw: &str, requested: usize, styled: bool) -> Result<usize> {
    let mut cursor = 0;
    let mut count = 0;
    let mut space = false;
    while cursor < raw.len() {
        if count == requested {
            if space {
                while cursor < raw.len() && raw[cursor..].starts_with(xml_space) {
                    if styled {
                        return Err(
                            "Whitespace in this styled KOReader text offset is ambiguous".into(),
                        );
                    }
                    cursor += 1; // XML whitespace is ASCII.
                }
            }
            return Ok(cursor);
        }
        let c = raw[cursor..].chars().next().unwrap();
        if c == '&' {
            let end = raw[cursor..]
                .find(';')
                .ok_or("Invalid XML text reference")?;
            cursor += end + 1;
            count += 1;
            space = false;
        } else {
            cursor += c.len_utf8();
            if xml_space(c) {
                if styled && (c != ' ' || space) {
                    return Err(
                        "Whitespace in this styled KOReader text offset is ambiguous".into(),
                    );
                }
                if !space {
                    count += 1;
                }
                space = true;
            } else {
                count += 1;
                space = false;
            }
        }
    }
    if count == requested {
        Ok(cursor)
    } else {
        Err("KOReader text offset is outside this node".into())
    }
}

fn anchor_at(xhtml: &str, byte: usize, marker_id: &str) -> Result<(u64, usize, usize)> {
    anchor_at_with_source(xhtml, byte, marker_id, Source::parse)
}

fn anchor_at_partitioned(xhtml: &str, byte: usize, marker_id: &str) -> Result<(u64, usize, usize)> {
    anchor_at_with_source(xhtml, byte, marker_id, partitioned_source)
}

fn partitioned_source(xhtml: &str) -> Result<Source> {
    Source::parse_odt_with_typography(xhtml, None, true, &Default::default())
}

fn anchor_at_with_source(
    xhtml: &str,
    byte: usize,
    marker_id: &str,
    parse: fn(&str) -> Result<Source>,
) -> Result<(u64, usize, usize)> {
    // Let the same parser used for ordinary fragment links map the boundary,
    // including whitespace folding, inline runs and empty anchor elements.
    // The marker exists only during import and never supplies revision or block keys.
    let original = parse(xhtml)?;
    let marker = format!("<span id=\"{marker_id}\"/>");
    let mut marked = String::with_capacity(xhtml.len() + marker.len());
    marked.push_str(&xhtml[..byte]);
    marked.push_str(&marker);
    marked.push_str(&xhtml[byte..]);
    let located = parse(&marked)?;
    let &(key, offset) = located
        .fragments
        .get(marker_id)
        .ok_or("The position has no readable source anchor")?;
    if original.blocks.len() != located.blocks.len()
        || !original.blocks.iter().zip(&located.blocks).all(|(a, b)| {
            (a.key == b.key || a.key + marker.len() == b.key)
                && a.text == b.text
                && a.images
                    .iter()
                    .map(|i| i.offset)
                    .eq(b.images.iter().map(|i| i.offset))
        })
    {
        return Err("The position cannot be projected onto the original reading blocks".into());
    }
    let index = located
        .blocks
        .binary_search_by_key(&key, |b| b.key)
        .map_err(|_| "The original reading block is missing")?;
    let block = &original.blocks[index];
    if block.text.is_empty() || !block.text.is_char_boundary(offset) {
        return Err("The position is outside the original reading block".into());
    }
    Ok((original.revision, block.key, offset))
}

/// Resolve normalized pointers from known CREngine DOM versions.
pub fn resolve(book: &mut Book, value: &str, version: Option<u32>) -> Result<EpubPosition> {
    let version =
        version.ok_or("This KOReader DOM version is unsupported for EPUB position import")?;
    if !NORMALIZED_DOM_VERSIONS.contains(&version) {
        return Err("This KOReader DOM version is unsupported for EPUB position import".into());
    }
    if !book.is_reflowable_epub() {
        return Err("A CREngine EPUB position requires a reflowable book".into());
    }
    let ptr = Pointer::parse(value)?;
    let index = if version == DOM_VERSION {
        current_fragment_index(book, ptr.fragment.ordinal)?
    } else {
        legacy_xhtml_fragment_index(book, ptr.fragment.ordinal)?
    };
    let chapter = book
        .chapters
        .get(index)
        .ok_or("The saved KOReader chapter is unavailable")?;
    let path = chapter.href.clone();
    if book.recovered_placeholder(chapter)
        || book.is_manifest_fallback(chapter)
        || book.chapters.iter().filter(|ch| ch.href == path).count() != 1
    {
        return Err("The saved KOReader chapter is missing or ambiguous".into());
    }
    let xhtml = book.chapter(index)?;
    let mut remaining = 512 * 1024;
    let mut sheets = 0;
    let (revision, block, offset) = locate_in_chapter(&xhtml, &ptr.steps, ptr.offset, |href| {
        if sheets == 16 || remaining == 0 {
            return None;
        }
        sheets += 1;
        let name = Book::resolve(&path, href).ok()?;
        let bytes = book.resource_limited(&name, remaining).ok()?;
        remaining -= bytes.len();
        String::from_utf8(bytes).ok()
    })?;
    Ok(EpubPosition {
        chapter: index,
        anchor: Anchor {
            raw_caret: None,
            illustration: None,
            side_bias: None,
            book: book.revision(),
            chapter: path,
            revision,
            block,
            offset,
        },
    })
}

/// Local `?pos=` links do not carry the KOReader DOM version. CHM topics,
/// partitioned loose reflow documents, and single-chapter loose documents use
/// bounded fragment maps. EPUB links try the current and legacy spine ordinal
/// models and accept a target only when both resolve to the same source
/// position or exactly one model can resolve it.
/// A valid EPUB pointer that lands in different chapters under the two models
/// is ambiguous and must not silently open the wrong passage.
pub(crate) fn resolve_link_position(book: &mut Book, value: &str) -> Result<EpubPosition> {
    if book.is_chm_document() {
        return resolve_chm_link_position(book, value);
    }
    if book.has_partitioned_sections() {
        return resolve_partitioned_link_position(book, value);
    }
    if book.is_single_html_document() {
        return resolve_single_document_link_position(book, value, "HTML", true);
    }
    if book.is_single_text_document() {
        return resolve_single_document_link_position(book, value, "text", true);
    }
    if book.is_single_loose_document() {
        return resolve_single_document_link_position(book, value, "local reading", true);
    }
    let current = resolve(book, value, Some(DOM_VERSION));
    let legacy = resolve(book, value, Some(LEGACY_DOM_VERSION));
    match (current, legacy) {
        (Ok(current), Ok(legacy)) if current == legacy => Ok(current),
        (Ok(_), Ok(_)) => {
            Err("The linked KOReader position is ambiguous without its DOM version".into())
        }
        (Ok(position), Err(_)) | (Err(_), Ok(position)) => Ok(position),
        (Err(current), Err(_)) => Err(current),
    }
}

fn resolve_partitioned_link_position(book: &mut Book, value: &str) -> Result<EpubPosition> {
    let pointer = Pointer::parse(value)?;
    if pointer.fragment.ordinal.is_some_and(|ordinal| ordinal != 1) {
        return Err("The linked document position addresses an unavailable source".into());
    }
    let (path, xhtml) = book
        .partitioned_link_source()?
        .ok_or("The linked document has no verified partition source")?;
    let mut remaining = 512 * 1024;
    let mut sheets = 0;
    let (revision, block, offset) =
        locate_in_partitioned_html_chapter(&xhtml, &pointer.steps, pointer.offset, |href| {
            if sheets == 16 || remaining == 0 {
                return None;
            }
            sheets += 1;
            let name = Book::resolve(&path, href).ok()?;
            let bytes = book.resource_limited(&name, remaining).ok()?;
            remaining -= bytes.len();
            String::from_utf8(bytes).ok()
        })?;
    let anchor = Anchor {
        raw_caret: None,
        illustration: None,
        side_bias: None,
        book: book.revision(),
        chapter: path,
        revision,
        block,
        offset,
    };
    let (chapter, anchor) = book
        .migrate_partitioned_anchor(&anchor, false)?
        .ok_or("The linked position could not be mapped to a reading section")?;
    Ok(EpubPosition { chapter, anchor })
}

fn resolve_chm_link_position(book: &mut Book, value: &str) -> Result<EpubPosition> {
    let pointer = Pointer::parse(value)?;
    let index = book.chm_fragment_chapter_index(pointer.fragment.ordinal)?;
    let chapter = book
        .chapters
        .get(index)
        .ok_or("The linked CHM topic is unavailable")?;
    if chapter.unsupported {
        return Err("The linked CHM topic is unavailable".into());
    }
    let path = chapter.href.clone();
    let xhtml = book.chapter(index)?;
    let mut remaining = 512 * 1024;
    let mut stylesheets = 0;
    let (revision, block, offset) =
        locate_in_chapter(&xhtml, &pointer.steps, pointer.offset, |href| {
            if stylesheets == 16 || remaining == 0 {
                return None;
            }
            stylesheets += 1;
            let name = Book::resolve(&path, href).ok()?;
            let bytes = book.resource_limited(&name, remaining).ok()?;
            remaining -= bytes.len();
            String::from_utf8(bytes).ok()
        })?;
    Ok(EpubPosition {
        chapter: index,
        anchor: Anchor {
            raw_caret: None,
            illustration: None,
            side_bias: None,
            book: book.revision(),
            chapter: path,
            revision,
            block,
            offset,
        },
    })
}

fn resolve_single_document_link_position(
    book: &mut Book,
    value: &str,
    label: &str,
    allow_unqualified_html: bool,
) -> Result<EpubPosition> {
    let pointer = Pointer::parse(value)?;
    if pointer.fragment.ordinal.is_some_and(|ordinal| ordinal != 1) {
        return Err(
            format!("The linked {label} position addresses an unavailable document").into(),
        );
    }
    let chapter = book
        .chapters
        .first()
        .ok_or_else(|| format!("The linked {label} document has no readable chapter"))?;
    if chapter.unsupported {
        return Err(format!("The linked {label} document is unavailable").into());
    }
    let path = chapter.href.clone();
    let xhtml = book.chapter(0)?;
    let mut remaining = 512 * 1024;
    let mut sheets = 0;
    let (revision, block, offset) = locate_in_html_chapter(
        &xhtml,
        &pointer.steps,
        pointer.offset,
        |href| {
            if sheets == 16 || remaining == 0 {
                return None;
            }
            sheets += 1;
            let name = Book::resolve(&path, href).ok()?;
            let bytes = book.resource_limited(&name, remaining).ok()?;
            remaining -= bytes.len();
            String::from_utf8(bytes).ok()
        },
        allow_unqualified_html,
    )?;
    Ok(EpubPosition {
        chapter: 0,
        anchor: Anchor {
            raw_caret: None,
            illustration: None,
            side_bias: None,
            book: book.revision(),
            chapter: path,
            revision,
            block,
            offset,
        },
    })
}

/// The current CREngine DOM includes every openable spine member and omits
/// absent streams. Reconstruct that merged-document sequence from the OPF.
fn current_fragment_index(book: &mut Book, ordinal: Option<usize>) -> Result<usize> {
    let spine_chapters = book.spine_chapter_indices(false)?;
    let mut available = 0usize;
    let mut sole = None;
    for index in spine_chapters {
        if !book.cre_spine_stream_available(index)? {
            continue;
        }
        available += 1;
        sole = Some(index);
        if ordinal == Some(available) {
            return Ok(index);
        }
    }
    match (ordinal, available, sole) {
        (None, 1, Some(index)) => Ok(index),
        (None, _, _) => Err("The KOReader chapter selector is ambiguous".into()),
        (Some(_), _, _) => Err("The saved KOReader chapter is unavailable".into()),
    }
}

/// Before DOM_VERSION, CREngine omitted non-XHTML spine items from the merged
/// document. Reconstruct those fragment ordinals from the EPUB package, while
/// failing closed if an earlier XHTML fragment cannot be established.
fn legacy_xhtml_fragment_index(book: &mut Book, ordinal: Option<usize>) -> Result<usize> {
    let xhtml_chapters = book.spine_chapter_indices(true)?;
    let mut available = 0usize;
    let mut sole = None;
    for index in xhtml_chapters {
        let chapter = book
            .chapters
            .get(index)
            .ok_or("The saved KOReader chapter is unavailable")?;
        if chapter.unsupported || book.is_manifest_fallback(chapter) {
            return Err("The saved KOReader XHTML fragment is ambiguous".into());
        }
        // A missing XHTML stream has no fragment and does not consume an ordinal.
        if !book.cre_spine_stream_available(index)? {
            continue;
        }
        let xhtml = book.source_xhtml_chapter(index)?;
        validate_legacy_xhtml_fragment(&xhtml)?;
        available += 1;
        sole = Some(index);
        if ordinal == Some(available) {
            return Ok(index);
        }
    }
    match (ordinal, available, sole) {
        (None, 1, Some(index)) => Ok(index),
        (None, _, _) => Err("The KOReader chapter selector is ambiguous".into()),
        (Some(_), _, _) => Err("The saved KOReader chapter is unavailable".into()),
    }
}

fn validate_legacy_xhtml_fragment(xhtml: &str) -> Result<()> {
    let xml = crate::epub_xml::without_plain_doctype(xhtml);
    let document = Document::parse_with_options(&xml, xml_options())?;
    let root = document.root_element();
    if !root.has_tag_name((XHTML, "html"))
        || root
            .children()
            .filter(|node| node.has_tag_name((XHTML, "body")))
            .count()
            != 1
    {
        return Err("A preceding KOReader XHTML fragment cannot be verified".into());
    }
    Ok(())
}

/// Encode a canonical source point only when both position models agree.
#[cfg(feature = "kindle")]
pub(crate) fn encode(book: &mut Book, anchor: &Anchor, end: bool) -> Result<String> {
    use std::fmt::Write;

    if !book.is_reflowable_epub() || anchor.illustration.is_some() || anchor.book != book.revision()
    {
        return Err("The mark does not address this reflowable EPUB".into());
    }
    let chapter = book
        .chapter_index(&anchor.chapter)
        .ok_or("The chapter has changed")?;
    if book.is_manifest_fallback(&book.chapters[chapter]) {
        return Err("A manifest fallback has no verified KOReader position".into());
    }
    let xhtml = book.chapter(chapter)?;
    let source = Source::parse(&xhtml)?;
    if anchor.revision != source.revision {
        return Err("The chapter text has changed".into());
    }
    let xml = crate::epub_xml::without_plain_doctype(&xhtml);
    let document = Document::parse_with_options(&xml, xml_options())?;
    let byte = source
        .publisher_text_boundary(&document, &xhtml, anchor.block, anchor.offset, end)
        .ok_or("The EPUB mark has no exact publisher text boundary")?;
    let node = document
        .descendants()
        .find(|node| {
            let range = node.range();
            node.is_text() && (range.contains(&byte) || byte == range.end)
        })
        .ok_or("The EPUB mark does not address a stock text node")?;
    let raw = &xml[node.range()];
    let distance = byte - node.range().start;
    let offset = text_offset(raw, distance).ok_or("The EPUB text boundary is ambiguous")?;

    let ancestors: Vec<_> = node.ancestors().take(MAX_STEPS + 4).collect();
    let body = ancestors
        .iter()
        .position(|node| node.has_tag_name((XHTML, "body")))
        .ok_or("The mark is outside the XHTML reading body")?;
    if body > MAX_STEPS {
        return Err("The EPUB mark exceeds the KOReader nesting limit".into());
    }
    let mut pointer = format!("/body/DocFragment[{}]/body", chapter + 1);
    for node in ancestors[..body].iter().rev().copied() {
        let parent = node.parent().ok_or("Missing KOReader parent node")?;
        let name = if node.is_text() {
            "text()"
        } else {
            node.tag_name().name()
        };
        let mut siblings = parent.children().filter(|sibling| {
            if node.is_text() {
                sibling.is_text() && !omitted_initial_space(parent, *sibling)
            } else {
                sibling.has_tag_name((XHTML, name))
            }
        });
        let ordinal = siblings
            .position(|sibling| sibling == node)
            .ok_or("The EPUB mark has no KOReader node selector")?
            + 1;
        write!(&mut pointer, "/{name}")?;
        if ordinal > 1 || siblings.next().is_some() {
            write!(&mut pointer, "[{ordinal}]")?;
        }
    }
    write!(&mut pointer, ".{offset}")?;
    if resolve(book, &pointer, Some(DOM_VERSION))?.anchor != *anchor {
        return Err("The KOReader mark cannot recover the exact source point".into());
    }
    Ok(pointer)
}

#[cfg(feature = "kindle")]
fn text_offset(raw: &str, end: usize) -> Option<usize> {
    let mut offset = 0;
    let mut chars = raw.get(..end)?.chars();
    let mut space = false;
    while let Some(ch) = chars.next() {
        if ch == '&' {
            loop {
                if chars.next()? == ';' {
                    break;
                }
            }
        } else if xml_space(ch) && space {
            continue;
        }
        offset += 1;
        space = xml_space(ch);
    }
    Some(offset)
}

/// A CRE element point is an index between children of its actual DOM node.
/// Infer it from publisher markup only for an inline tree whose child list is
/// unaffected by CSS, HTML repair, hidden nodes, or engine text splitting.
fn plain_inline_element_boundary(
    target: Node<'_, '_>,
    offset: usize,
    xml: &str,
    styled: bool,
    namespace: Option<&str>,
) -> Result<usize> {
    fn inline(name: &str) -> bool {
        matches!(
            name,
            "p" | "span" | "b" | "i" | "em" | "strong" | "a" | "code" | "small" | "s"
        )
    }
    if styled || !target.is_element() || !inline(target.tag_name().name()) {
        return Err("This KOReader element point needs its rendered child tree".into());
    }
    for node in target.descendants() {
        if node.is_element() {
            if node.tag_name().namespace() != namespace
                || !inline(node.tag_name().name())
                || node.has_attribute("hidden")
                || node.has_attribute("style")
            {
                return Err("This KOReader element point has an ambiguous child".into());
            }
        } else if node.is_text() {
            let raw = &xml[node.range()];
            if raw.starts_with("<![CDATA[")
                || raw.chars().take(TEXT_SPLIT_SIZE).count() >= TEXT_SPLIT_SIZE
                || raw.chars().all(xml_space)
            {
                return Err("This KOReader element point has ambiguous text nodes".into());
            }
        } else {
            return Err("This KOReader element point has an unsupported child node".into());
        }
    }
    let children: Vec<_> = target.children().collect();
    if offset > children.len() {
        return Err("The KOReader element point is outside this node".into());
    }
    if let Some(next) = children.get(offset) {
        Ok(next.range().start)
    } else {
        children
            .last()
            .map(|last| last.range().end)
            .ok_or_else(|| "The KOReader element point has no readable child".into())
    }
}

fn locate_in_chapter(
    xhtml: &str,
    steps: &[Step<'_>],
    offset: usize,
    linked: impl FnMut(&str) -> Option<String>,
) -> Result<(u64, usize, usize)> {
    locate_in_html_chapter(xhtml, steps, offset, linked, false)
}

fn locate_in_html_chapter(
    xhtml: &str,
    steps: &[Step<'_>],
    offset: usize,
    linked: impl FnMut(&str) -> Option<String>,
    allow_unqualified_html: bool,
) -> Result<(u64, usize, usize)> {
    locate_in_html_chapter_with_anchor(
        xhtml,
        steps,
        offset,
        linked,
        allow_unqualified_html,
        anchor_at,
    )
}

fn locate_in_partitioned_html_chapter(
    xhtml: &str,
    steps: &[Step<'_>],
    offset: usize,
    linked: impl FnMut(&str) -> Option<String>,
) -> Result<(u64, usize, usize)> {
    locate_in_html_chapter_with_anchor(xhtml, steps, offset, linked, true, anchor_at_partitioned)
}

fn locate_in_html_chapter_with_anchor(
    xhtml: &str,
    steps: &[Step<'_>],
    offset: usize,
    mut linked: impl FnMut(&str) -> Option<String>,
    allow_unqualified_html: bool,
    anchor: fn(&str, usize, &str) -> Result<(u64, usize, usize)>,
) -> Result<(u64, usize, usize)> {
    let xml = crate::epub_xml::without_plain_doctype(xhtml);
    let document = Document::parse_with_options(&xml, xml_options())?;
    let root = document.root_element();
    let namespace = root.tag_name().namespace();
    if root.tag_name().name() != "html"
        || (namespace != Some(XHTML) && !(allow_unqualified_html && namespace.is_none()))
    {
        return Err("Expected an authored XHTML chapter".into());
    }
    let body = child(
        root,
        &Step {
            name: "body",
            ordinal: None,
        },
        &xml,
        false,
        namespace,
    )?;
    let styled = structural_styles(body);
    let mut target = body;
    for step in steps {
        if !target.is_element() {
            return Err("A KOReader text node cannot have children".into());
        }
        target = child(target, step, &xml, styled, namespace)?;
    }
    if target.ancestors().any(|n| {
        n.is_element()
            && (n.tag_name().namespace() != namespace
                || n.has_attribute("hidden")
                || matches!(
                    n.tag_name().name(),
                    "pre" | "textarea" | "ruby" | "script" | "style" | "noscript" | "template"
                ))
    }) {
        return Err("The KOReader position addresses unsupported or hidden content".into());
    }
    let byte = if target.is_text() {
        let raw = &xml[target.range()];
        // Reading the linked stylesheets is only necessary for an ambiguous whitespace run.
        let byte = match text_boundary(raw, offset, styled) {
            Ok(byte) => byte,
            Err(_) if styled && !uncertain_text_spacing(target, &mut linked) => {
                text_boundary(raw, offset, false)?
            }
            Err(err) => return Err(err),
        };
        target.range().start + byte
    } else if offset == 0 && target != body {
        target.range().start
    } else if offset == 0 {
        body.first_child()
            .ok_or("The EPUB body is empty")?
            .range()
            .start
    } else {
        plain_inline_element_boundary(target, offset, &xml, styled, namespace)?
    };
    // A publication may itself use the preferred marker as an ID.
    let marker = if document
        .descendants()
        .any(|n| n.attribute("id") == Some(MARKER_ID))
    {
        let ids: std::collections::HashSet<_> = document
            .descendants()
            .filter_map(|n| n.attribute("id"))
            .collect();
        (1..=ids.len() + 1)
            .map(|i| format!("{MARKER_ID}-{i}"))
            .find(|id| !ids.contains(id.as_str()))
            .unwrap()
    } else {
        MARKER_ID.to_owned()
    };
    drop(document);
    drop(xml);
    anchor(xhtml, byte, &marker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::File,
        io::Write,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    fn single_loose_book(format: crate::loose::Format) -> Book {
        Book::from_loose(
            crate::loose::Document {
                metadata: Default::default(),
                title: "Local reading target".into(),
                author: None,
                cover: None,
                chapter_path: crate::loose::CHAPTER_PATH.into(),
                xhtml: "<html><body><p>First paragraph.</p><p>Second paragraph.</p></body></html>"
                    .into(),
                toc: Vec::new(),
                resources: Default::default(),
                generated_list_markers: Vec::new(),
                generated_paragraph_styles: Vec::new(),
                fb2_note_sections: Default::default(),
                text_layout_detected: false,
                text_paragraph_start_breaks: Default::default(),
                auto_text_xhtml: None,
            },
            format,
        )
    }

    struct MixedSpineFixture(PathBuf);

    impl MixedSpineFixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "reader-cre-link-ordinals-{}-{}.epub",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let file = File::create(&path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = || {
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
            };
            let package = br#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
              <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Ordinal test</dc:title></metadata>
              <manifest>
                <item id="one" href="one.xhtml" media-type="application/xhtml+xml"/>
                <item id="art" href="art.svg" media-type="image/svg+xml"/>
                <item id="two" href="two.xhtml" media-type="application/xhtml+xml"/>
                <item id="three" href="three.xhtml" media-type="application/xhtml+xml"/>
              </manifest>
              <spine><itemref idref="one"/><itemref idref="art"/><itemref idref="two"/><itemref idref="three"/></spine>
            </package>"#;
            let entries: [(&str, &[u8]); 7] = [
                ("mimetype", b"application/epub+zip"),
                (
                    "META-INF/container.xml",
                    br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                ("EPUB/package.opf", package),
                (
                    "EPUB/one.xhtml",
                    br#"<html xmlns="http://www.w3.org/1999/xhtml"><head/><body><p>First chapter.</p></body></html>"#,
                ),
                (
                    "EPUB/art.svg",
                    br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40"/></svg>"#,
                ),
                (
                    "EPUB/two.xhtml",
                    br#"<html xmlns="http://www.w3.org/1999/xhtml"><head/><body><p>Second chapter.</p></body></html>"#,
                ),
                (
                    "EPUB/three.xhtml",
                    br#"<html xmlns="http://www.w3.org/1999/xhtml"><head/><body><p>Third chapter.</p></body></html>"#,
                ),
            ];
            for (name, bytes) in entries {
                zip.start_file(name, options()).unwrap();
                zip.write_all(bytes).unwrap();
            }
            zip.finish().unwrap();
            Self(path)
        }
    }

    impl Drop for MixedSpineFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    struct SingleTextFixture(PathBuf);

    impl SingleTextFixture {
        fn new(text: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "reader-cre-link-text-{}-{}.txt",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&path, text).unwrap();
            Self(path)
        }
    }

    impl Drop for SingleTextFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn location(markup: &str, suffix: &str) -> Result<(String, usize)> {
        let xhtml = format!("<html xmlns='{XHTML}'><head/><body>{markup}</body></html>");
        let raw = format!("/body/DocFragment[1]/body{suffix}");
        let pointer = Pointer::parse(&raw)?;
        let (revision, key, offset) =
            locate_in_chapter(&xhtml, &pointer.steps, pointer.offset, |_| None)?;
        let original = Source::parse(&xhtml)?;
        assert_eq!(revision, original.revision);
        Ok((
            original
                .blocks
                .into_iter()
                .find(|b| b.key == key)
                .unwrap()
                .text,
            offset,
        ))
    }

    #[test]
    fn maps_scalar_offsets_and_the_initial_block_space_to_the_original_source() {
        let xml = "\n <b>Beacon</b><br/>\n<br/>Count   😀 &amp; bright.";
        let (text, at) = location(xml, "/text()[2].7").unwrap();
        assert_eq!(&text[..at], "Beacon\n\nCount 😀");
        assert_eq!(&text[at..], " & bright.");
        let (text, at) = location(xml, "/text()[2].9").unwrap();
        assert_eq!(&text[at..], " bright.");
        assert!(location(xml, "/text()[1].4").is_err());
    }

    #[test]
    fn empty_nodes_and_inline_runs_preserve_the_original_reading_order() {
        let xml =
            "<h1><span/>Tide pools</h1><p><a/></p><div/>Look at the <b>north</b> inlet.<p>End.</p>";
        for (suffix, expected) in [
            ("/h1/span.0", "Tide pools"),
            ("/p[1].0", "Look at the north inlet."),
            ("/div.0", "Look at the north inlet."),
        ] {
            let (text, at) = location(xml, suffix).unwrap();
            assert_eq!(&text[at..], expected);
        }
        let (text, at) = location(xml, "/b/text().2").unwrap();
        assert_eq!(&text[at..], "rth inlet.");
        let (a, i) = location("<p>North.</p><a/>", "/a.0").unwrap();
        assert_eq!(i, a.len());
    }

    #[test]
    fn ordinary_linked_typography_keeps_a_normalized_text_offset_unambiguous() {
        let xhtml = format!(
            r#"<html xmlns='{XHTML}'><head><link rel="stylesheet" href="book.css"/></head><body><p>A   B C</p></body></html>"#
        );
        let pointer = Pointer::parse("/body/DocFragment[1]/body/p/text().2").unwrap();
        let regular = locate_in_chapter(&xhtml, &pointer.steps, 2, |_| {
            Some("p { display: block; font-family: serif; }".into())
        })
        .unwrap();
        assert_eq!(regular.2, 2);
        for css in [
            None,
            Some("p { white-space: pre-wrap }"),
            Some("@import url(other.css)"),
            Some("p { all: revert }"),
        ] {
            assert!(
                locate_in_chapter(&xhtml, &pointer.steps, 2, |_| css.map(str::to_owned)).is_err()
            );
        }
    }

    #[test]
    fn element_points_recover_simple_inline_child_boundaries() {
        let markup = "<p>Alpha <em>βeta</em> gamma <strong>delta</strong> end.</p>";
        for (suffix, expected) in [
            ("/p.1", "βeta gamma delta end."),
            ("/p.2", " gamma delta end."),
            ("/p.3", "delta end."),
            ("/p.4", " end."),
        ] {
            let (text, at) = location(markup, suffix).unwrap();
            assert_eq!(&text[at..], expected, "{suffix}");
        }
        let (text, at) = location("<p>α&amp;β<strong>more</strong></p>", "/p.1").unwrap();
        assert_eq!(&text[at..], "more");
        let (text, at) = location("<p>Hello <b>world</b></p>", "/p.2").unwrap();
        assert_eq!(at, text.len());
    }

    #[test]
    fn element_points_do_not_guess_publisher_or_engine_tree_changes() {
        for markup in [
            "<p>first<!-- hidden by parser -->second</p>",
            "<p>first <span hidden='hidden'>hidden</span> second</p>",
            "<p>first <span style='display:none'>hidden</span> second</p>",
            "<p>first <img src='a.png'/> second</p>",
            "<p><em>first</em> <strong>second</strong></p>",
            "<p><![CDATA[first]]><b>second</b></p>",
        ] {
            assert!(location(markup, "/p.1").is_err(), "{markup}");
        }
        assert!(location("<p>first<b>second</b></p>", "/p.3").is_err());
        assert!(location("<div><p>first</p><p>second</p></div>", "/div.1").is_err());
    }

    #[test]
    fn rejects_ambiguous_unsupported_and_out_of_range_locations() {
        let xml = "<p>Here</p><p>There</p><p hidden='hidden'>Secret</p>";
        for path in [
            "/p/text().0",
            "/p[3]/text().1",
            "/p[2]/text().88",
            "/p[0].0",
            "/p[01].0",
            "/p[2]/text()[4].0",
            "/p[2]/text()/span.0",
        ] {
            assert!(location(xml, path).is_err(), "{path}");
        }
        // The indexed first paragraph is unambiguous, so its character offset is valid.
        assert!(location(xml, "/p[1].1").is_ok());
        let mixed = "<p style='white-space:pre'>A  B</p>";
        assert!(location(mixed, "/p/text().3").is_err());
        assert!(
            location(
                &format!("<p>{}</p>", "a".repeat(TEXT_SPLIT_SIZE)),
                "/p/text().3"
            )
            .is_err()
        );
        assert!(location("<p><![CDATA[one]]></p>", "/p/text().1").is_err());
        assert!(location("<pre>hello</pre>", "/pre/text().2").is_err());
        assert!(
            Pointer::parse(&format!("/body/DocFragment[1]/body{}", "/div".repeat(65))).is_err()
        );
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        for (path, version) in [
            ("/body/DocFragment/body/p[2].0", Some(20240114)),
            ("/body/DocFragment[99]/body/p[2].0", Some(20240114)),
            ("/body/DocFragment[1]/body/p[2].0", Some(20191231)),
            ("/body/DocFragment[1]/body/p[2].0", None),
        ] {
            assert!(resolve(&mut book, path, version).is_err());
        }
    }

    #[test]
    fn versionless_link_positions_accept_unambiguous_legacy_and_reject_divergent_ordinals() {
        let fixture = MixedSpineFixture::new();
        let mut book = Book::open(&fixture.0).unwrap();

        let first =
            resolve_link_position(&mut book, "/body/DocFragment[1]/body/p[1]/text().1").unwrap();
        assert_eq!(first.chapter, 0);

        // The legacy merged DOM omits the SVG spine entry. The current model
        // sees it, but this pointer cannot resolve inside that image document.
        let legacy =
            resolve_link_position(&mut book, "/body/DocFragment[2]/body/p[1]/text().1").unwrap();
        assert_eq!(legacy.chapter, 2);
        assert_eq!(legacy.anchor.chapter, "EPUB/two.xhtml");

        // This ordinal addresses a valid XHTML document in both models, but
        // they select different chapters. A versionless URL cannot tell us
        // which one the owner intended, so the link must fail closed.
        let ambiguous = resolve_link_position(&mut book, "/body/DocFragment[3]/body/p[1]/text().1")
            .unwrap_err();
        assert!(ambiguous.to_string().contains("ambiguous"));
    }

    #[test]
    fn versionless_local_text_positions_resolve_only_inside_the_single_imported_document() {
        let fixture = SingleTextFixture::new("First paragraph.\n\nSecond paragraph.");
        let mut book = Book::open(&fixture.0).unwrap();
        let target =
            resolve_link_position(&mut book, "/body/DocFragment[1]/body/p[2]/text().7").unwrap();
        let source = Source::parse(&book.chapter(target.chapter).unwrap()).unwrap();
        let block = source
            .blocks
            .iter()
            .find(|block| block.key == target.anchor.block)
            .unwrap();
        assert_eq!(block.text, "Second paragraph.");
        assert_eq!(target.anchor.offset, 7);
        assert!(
            resolve_link_position(&mut book, "/body/DocFragment[2]/body/p[2]/text().7").is_err()
        );
    }

    #[test]
    fn versionless_local_text_positions_map_through_reader_partitioned_sections() {
        let text = (1..=700)
            .map(|index| {
                format!(
                    "Paragraph {index:04} opens. {}",
                    "The quiet harbor water returns with the evening tide. ".repeat(16)
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let fixture = SingleTextFixture::new(&text);
        let mut book = Book::open(&fixture.0).unwrap();
        assert!(book.has_split_odt());

        let (_, original_xhtml) = book.partitioned_link_source().unwrap().unwrap();
        let document = Document::parse(&original_xhtml).unwrap();
        let target_paragraph = document
            .descendants()
            .filter(|node| node.has_tag_name("p"))
            .enumerate()
            .find_map(|(index, node)| {
                let text = node
                    .descendants()
                    .filter_map(|child| child.text())
                    .collect::<String>();
                text.starts_with("Paragraph 0650").then_some(index + 1)
            })
            .unwrap();
        let pointer = format!("/body/DocFragment[1]/body/p[{target_paragraph}]/text().7");
        let target = resolve_link_position(&mut book, &pointer).unwrap();
        assert!(target.chapter > 0);
        assert_eq!(target.anchor.offset, 7);
        let chapter = book.chapter(target.chapter).unwrap();
        let source =
            Source::parse_odt_with_typography(&chapter, None, true, &Default::default()).unwrap();
        let block = source
            .blocks
            .iter()
            .find(|block| block.key == target.anchor.block)
            .unwrap();
        assert!(block.text.starts_with("Paragraph 0650"));
        let wrong_fragment = pointer.replacen("DocFragment[1]", "DocFragment[2]", 1);
        assert!(resolve_link_position(&mut book, &wrong_fragment).is_err());
    }

    #[test]
    fn versionless_local_positions_resolve_in_single_chapter_loose_formats() {
        for format in [
            crate::loose::Format::Fb2,
            crate::loose::Format::Fb3,
            crate::loose::Format::Mobi,
            crate::loose::Format::Rtf,
        ] {
            let mut book = single_loose_book(format);
            let target =
                resolve_link_position(&mut book, "/body/DocFragment[1]/body/p[2]/text().7")
                    .unwrap();
            let source = Source::parse(&book.chapter(target.chapter).unwrap()).unwrap();
            let block = source
                .blocks
                .iter()
                .find(|block| block.key == target.anchor.block)
                .unwrap();
            assert_eq!(block.text, "Second paragraph.");
            assert_eq!(target.anchor.offset, 7);
            assert!(
                resolve_link_position(&mut book, "/body/DocFragment[2]/body/p[2]/text().7")
                    .is_err()
            );
        }
    }

    #[cfg(feature = "kindle")]
    #[test]
    fn two_supported_saved_locations_must_agree() {
        use crate::koreader_sidecar::SidecarProgress;
        let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let mut sidecar = SidecarProgress {
            last_xpointer: Some("/body/DocFragment[1]/body/p[9]/text().4".into()),
            last_epubcfi: Some("epubcfi(/6/2!/4/20[tide-b]/1:4)".into()),
            cre_dom_version: Some(20240114),
            ..Default::default()
        };
        let verified = sidecar.reflow_position(&mut book).unwrap();
        assert_eq!(verified.anchor.offset, 4);
        let source = Source::parse(&book.chapter(0).unwrap()).unwrap();
        assert_eq!(source.fragments["tide-b"].0, verified.anchor.block);
        assert_ne!(source.fragments["tide-a"].0, verified.anchor.block);
        sidecar.last_epubcfi = Some("epubcfi(/6/2!/4/20[tide-b]/1:6)".into());
        assert!(sidecar.reflow_position(&mut book).is_err());
        sidecar.last_epubcfi = Some("unsupported".into());
        assert_eq!(sidecar.reflow_position(&mut book).unwrap(), verified);
    }
}
