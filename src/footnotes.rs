//! Recognize publication notes before opening a reflowable internal link.
//! The note gets a separate short-lived layout; saved book anchors stay in the original chapter.
use std::collections::HashMap;

use crate::book_style::CrFootnoteHint;
#[cfg(feature = "kindle")]
use crate::{book_style::Style, source::Source};
use roxmltree::{Document, Node, ParsingOptions};

pub(crate) mod cross_part;
pub(crate) mod font_size;
pub(crate) mod in_page;
mod layout_roots;
pub(crate) use layout_roots::LayoutRoots;

const EPUB: &str = "http://www.idpf.org/2007/ops";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const MAX_CHARS: usize = 10_000;
const MAX_MARKUP: usize = 96 * 1024;
const MAX_LEGACY_BACKLINKS: usize = 128;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reference {
    Explicit,
    Ordinary,
    Raised,
    #[default]
    Unknown,
}

impl Reference {
    pub fn from_node(link: Node<'_, '_>) -> Self {
        let marked = |node| has_type(node, &["noteref"], &["doc-noteref"]);
        let excluded = |node| has_type(node, &["link", "backlink"], &["doc-link", "doc-backlink"]);
        for item in std::iter::once(link).chain(link.children().filter(Node::is_element)) {
            if marked(item) {
                return Self::Explicit;
            }
            if excluded(item) {
                return Self::Ordinary;
            }
        }
        let raised = |n: Node<'_, '_>| {
            n.has_tag_name("sup")
                || n.has_tag_name("sub")
                || n.attribute("style").is_some_and(|css| {
                    css.split(';').any(|decl| {
                        decl.split_once(':').is_some_and(|(key, value)| {
                            key.trim().eq_ignore_ascii_case("vertical-align")
                                && matches!(value.trim(), "super" | "sub" | "top" | "bottom")
                        })
                    })
                })
        };
        let mut saw_text = false;
        let all_text_raised = link
            .descendants()
            .filter(Node::is_text)
            .filter(|n| n.text().is_some_and(|t| !t.trim().is_empty()))
            .all(|n| {
                saw_text = true;
                n.ancestors().take_while(|n| *n != link).any(raised)
            });
        if link
            .ancestors()
            .take_while(|n| !n.has_tag_name("body"))
            .any(raised)
            || saw_text && all_text_raised
        {
            Self::Raised
        } else {
            Self::Unknown
        }
    }
}

pub(crate) struct ReferenceContext {
    pub kind: Reference,
    pub label: String,
    pub in_prose: bool,
    /// The linked text is the complete canonical text of its source block.
    /// KOReader treats this as a likely inline-TOC title, not an inferred note.
    pub source_is_whole_block: bool,
    pub source_block: usize,
}

/// Apply the computed source hints and text-alignment cues CREngine uses for
/// popup classification. Keep the result on link metadata used by tap handling.
#[cfg(feature = "kindle")]
pub(crate) fn apply_css_reference_hints(source: &mut Source, styles: &[Style]) {
    let elements = &source.elements;
    for block in &mut source.blocks {
        for index in 0..block.links.len() {
            let link = &block.links[index];
            let hint = styles
                .get(link.element)
                .and_then(|style| style.cr_footnote_hint);
            let reference = match hint {
                Some(CrFootnoteHint::Noteref) => Some(Reference::Explicit),
                Some(CrFootnoteHint::NoterefIgnore) => Some(Reference::Ordinary),
                _ if link.note_reference == Reference::Unknown
                    && link_has_computed_vertical_alignment(
                        elements,
                        block,
                        link.element,
                        &link.bytes,
                        styles,
                    ) =>
                {
                    Some(Reference::Raised)
                }
                _ => None,
            };
            if let Some(reference) = reference {
                block.links[index].note_reference = reference;
            }
        }
        for image in &mut block.images {
            let hint = image
                .link_element
                .and_then(|element| styles.get(element))
                .and_then(|style| style.cr_footnote_hint);
            match hint {
                Some(CrFootnoteHint::Noteref) => image.note_reference = Reference::Explicit,
                Some(CrFootnoteHint::NoterefIgnore) => image.note_reference = Reference::Ordinary,
                _ => {}
            }
        }
    }
}

#[cfg(feature = "kindle")]
pub(crate) fn image_reference_context(
    source: &Source,
    key: usize,
    ordinal: usize,
    href: &str,
) -> Option<ReferenceContext> {
    let block = source.blocks.iter().find(|block| block.key == key)?;
    let image = block
        .images
        .get(ordinal)
        .filter(|image| image.link.as_deref() == Some(href))
        .or_else(|| {
            let mut candidates = block
                .images
                .iter()
                .filter(|image| image.link.as_deref() == Some(href));
            let image = candidates.next()?;
            candidates.next().is_none().then_some(image)
        })?;
    let text_link = image.link_element.and_then(|element| {
        block
            .links
            .iter()
            .find(|link| link.element == element && link.href == href)
    });
    let (label, in_prose, source_is_whole_block) = if let Some(link) = text_link {
        let linked = block.text.get(link.bytes.clone())?;
        let label = linked.trim();
        let in_prose = block
            .text
            .get(..link.bytes.start)?
            .chars()
            .chain(block.text.get(link.bytes.end..)?.chars())
            .any(char::is_alphanumeric);
        (
            label.chars().take(64).collect(),
            in_prose,
            block.text == linked,
        )
    } else {
        (
            String::new(),
            block.text.chars().any(char::is_alphanumeric),
            block.text.is_empty()
                && block
                    .images
                    .iter()
                    .all(|candidate| candidate.link_element == image.link_element),
        )
    };
    Some(ReferenceContext {
        kind: image.note_reference,
        label,
        in_prose,
        source_is_whole_block,
        source_block: key,
    })
}

#[cfg(feature = "kindle")]
fn link_has_computed_vertical_alignment(
    elements: &[crate::source::Element],
    block: &crate::source::Block,
    link_element: usize,
    link_bytes: &std::ops::Range<usize>,
    styles: &[Style],
) -> bool {
    let mut saw_text = false;
    for run in &block.styled_text {
        let start = run.bytes.start.max(link_bytes.start);
        let end = run.bytes.end.min(link_bytes.end);
        if start >= end || block.text[start..end].trim().is_empty() {
            continue;
        }
        saw_text = true;

        let mut element = Some(run.element);
        let mut reached_link = false;
        let mut shifted = false;
        while let Some(index) = element {
            let Some(style) = styles.get(index) else {
                break;
            };
            if style.image_align != parley::VerticalAlign::BASELINE {
                shifted = true;
            }
            if index == link_element {
                reached_link = true;
                break;
            }
            element = elements.get(index).and_then(|element| element.parent);
        }
        if !reached_link || !shifted {
            return false;
        }
    }
    saw_text
}

fn has_type(node: Node<'_, '_>, epub: &[&str], roles: &[&str]) -> bool {
    [
        (
            node.attribute((EPUB, "type"))
                .or_else(|| node.attribute("type")),
            epub,
        ),
        (node.attribute("role"), roles),
    ]
    .into_iter()
    .any(|(value, allowed)| {
        value.is_some_and(|value| {
            value
                .split_ascii_whitespace()
                .any(|word| allowed.iter().any(|token| token.eq_ignore_ascii_case(word)))
        })
    })
}

fn heading(node: Node<'_, '_>) -> bool {
    matches!(
        node.tag_name().name(),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
    )
}
fn note_container(node: Node<'_, '_>) -> bool {
    has_type(
        node,
        &["note", "footnote", "rearnote", "endnote"],
        &["doc-note", "doc-footnote", "doc-rearnote", "doc-endnote"],
    )
}
fn block(node: Node<'_, '_>) -> bool {
    matches!(
        node.tag_name().name(),
        "p" | "li" | "dd" | "dt" | "aside" | "div" | "section" | "blockquote" | "article"
    )
}

pub(crate) fn looks_like_marker(text: &str) -> bool {
    // CRE ignores word separators before counting characters, so punctuation
    // and whitespace can appear between the marker characters.
    let text: Vec<char> = text.chars().filter(|c| c.is_alphanumeric()).collect();
    if text.is_empty() {
        return false;
    }
    let digits = text.iter().filter(|c| c.is_ascii_digit()).count();
    let letters = text.iter().filter(|c| c.is_ascii_alphabetic()).count();
    if digits + letters != text.len() {
        return false;
    }
    let roman_letters = text
        .iter()
        .filter(|c| {
            matches!(
                c.to_ascii_lowercase(),
                'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm'
            )
        })
        .count();
    (letters == 0 && (1..=3).contains(&digits))
        || ((1..=2).contains(&letters) && digits <= 2)
        || (digits == 0 && letters <= 10 && letters > 0 && roman_letters == letters)
}

fn visible_text(node: Node<'_, '_>) -> bool {
    node.descendants()
        .any(|n| n.is_text() && n.text().is_some_and(|t| !t.trim().is_empty()))
}

fn text_container<'a, 'i>(target: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    // Note semantics decide whether a link is a note, not which ancestor to
    // export. In particular, a target paragraph inside an inline-hidden aside
    // must not acquire that ancestor's display:none in its separate popup.
    if !visible_text(target) && !target.has_tag_name("img") {
        // Anchor-only elements are commonly placed between adjacent paragraphs.
        // An otherwise empty paragraph may wrap the anchor. Stop walking outward
        // once the current element shares a paragraph with actual note text.
        for position in target
            .ancestors()
            .take_while(|node| node.is_element() && !visible_text(*node))
        {
            if let Some(next) = position.next_siblings().skip(1).find(Node::is_element)
                && block(next)
                && visible_text(next)
            {
                return Some(next);
            }
        }
    }
    target
        .ancestors()
        .find(|node| block(*node) && visible_text(*node))
}

fn attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
pub(crate) fn extract(
    xhtml: &str,
    fragment: &str,
    context: &ReferenceContext,
    chapter_order: std::cmp::Ordering,
    toc_target: bool,
    prefer: bool,
) -> Option<String> {
    extract_inner(
        xhtml,
        fragment,
        context,
        chapter_order,
        toc_target,
        prefer,
        None,
    )
}

pub(crate) fn extract_with_layout(
    xhtml: &str,
    fragment: &str,
    context: &ReferenceContext,
    chapter_order: std::cmp::Ordering,
    toc_target: bool,
    prefer: bool,
    roots: &LayoutRoots<'_>,
) -> Option<String> {
    if !roots.matches(xhtml) {
        return None;
    }
    extract_inner(
        xhtml,
        fragment,
        context,
        chapter_order,
        toc_target,
        prefer,
        Some(roots),
    )
}

fn is_within_element(source: &Source, mut element: usize, ancestor: usize) -> bool {
    let mut remaining = source.elements.len();
    loop {
        if element == ancestor {
            return true;
        }
        if remaining == 0 {
            return false;
        }
        remaining -= 1;
        let Some(parent) = source.elements.get(element).and_then(|node| node.parent) else {
            return false;
        };
        element = parent;
    }
}

fn backlink_matches_reference(
    source: &Source,
    id: &str,
    mapped_position: Option<(usize, usize)>,
    reference: (usize, usize),
) -> bool {
    if mapped_position == Some(reference) {
        return true;
    }
    if mapped_position.is_none() {
        return false;
    }
    let Some(owner) = source.fragment_owner(id) else {
        return false;
    };
    source
        .blocks
        .iter()
        .find(|block| block.key == reference.0)
        .is_some_and(|block| {
            block.links.iter().any(|link| {
                link.bytes.contains(&reference.1) && is_within_element(source, owner, link.element)
            })
        })
}

/// Require a unique note target and either explicit target semantics or a
/// backlink to the exact source anchor before treating an EPUB 2 link as a
/// detached footnote. Ambiguous or unparseable documents do not qualify.
pub(crate) fn detached_legacy_evidence(
    xhtml: &str,
    fragment: &str,
    note_path: &str,
    reference: &crate::Anchor,
    host: &crate::source::Source,
    host_xhtml: &str,
    roots: &LayoutRoots<'_>,
) -> bool {
    if !roots.matches(xhtml) || reference.revision != host.revision {
        return false;
    }
    let stripped;
    let xml = if xhtml.contains("<!DOCTYPE html>") {
        stripped = xhtml.replacen("<!DOCTYPE html>", "               ", 1);
        stripped.as_str()
    } else {
        xhtml
    };
    let Ok(document) = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: 100_000,
            ..Default::default()
        },
    ) else {
        return false;
    };
    let mut targets = document.descendants().filter(|node| {
        node.is_element()
            && (node.attribute("id") == Some(fragment)
                || node.attribute((XML, "id")) == Some(fragment)
                || node.has_tag_name("a") && node.attribute("name") == Some(fragment))
    });
    let Some(target) = targets.next() else {
        return false;
    };
    if targets.next().is_some() {
        return false;
    }
    let Some(container) = roots.root(target, fragment) else {
        return false;
    };
    if target.ancestors().any(note_container) {
        return true;
    }
    let host_stripped;
    let host_xml = if host_xhtml.contains("<!DOCTYPE html>") {
        host_stripped = host_xhtml.replacen("<!DOCTYPE html>", "               ", 1);
        host_stripped.as_str()
    } else {
        host_xhtml
    };
    let Ok(host_document) = Document::parse_with_options(
        host_xml,
        ParsingOptions {
            nodes_limit: 100_000,
            ..Default::default()
        },
    ) else {
        return false;
    };
    // Resolve anchor uniqueness in one bounded document walk. Rechecking the
    // entire host DOM for each note backlink made the legacy fallback
    // quadratic in the chapter size.
    let mut host_anchors: HashMap<&str, Option<(usize, usize)>> = HashMap::new();
    for node in host_document.descendants().filter(Node::is_element) {
        let names = [
            node.attribute("id"),
            node.attribute((XML, "id")),
            node.has_tag_name("a")
                .then(|| node.attribute("name"))
                .flatten(),
        ];
        for (index, name) in names.iter().enumerate() {
            let Some(name) = name else {
                continue;
            };
            if names[..index].iter().flatten().any(|prior| *prior == *name) {
                continue;
            }
            let position = host.fragments.get(*name).copied();
            match host_anchors.entry(*name) {
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(position);
                }
                std::collections::hash_map::Entry::Occupied(mut entry) => {
                    entry.insert(None);
                }
            }
        }
    }
    container
        .descendants()
        .filter(|node| node.has_tag_name("a"))
        .filter_map(|node| node.attribute("href"))
        .take(MAX_LEGACY_BACKLINKS)
        .filter_map(|href| crate::epub::Book::resolve_link(note_path, href).ok())
        .any(|target| {
            let Some(id) = target.fragment.as_deref() else {
                return false;
            };
            target.path == reference.chapter
                && backlink_matches_reference(
                    host,
                    id,
                    host_anchors.get(id).copied().flatten(),
                    (reference.block, reference.offset),
                )
        })
}

fn extract_inner(
    xhtml: &str,
    fragment: &str,
    context: &ReferenceContext,
    chapter_order: std::cmp::Ordering,
    toc_target: bool,
    prefer: bool,
    roots: Option<&LayoutRoots<'_>>,
) -> Option<String> {
    if context.kind == Reference::Ordinary || fragment.is_empty() {
        return None;
    }
    let stripped;
    let mut xml = xhtml;
    let options = || ParsingOptions {
        nodes_limit: 100_000,
        ..Default::default()
    };
    let doc = match Document::parse_with_options(xml, options()) {
        Err(roxmltree::Error::DtdDetected) if xml.contains("<!DOCTYPE html>") => {
            stripped = xml.replacen("<!DOCTYPE html>", "               ", 1);
            xml = &stripped;
            Document::parse_with_options(xml, options()).ok()?
        }
        other => other.ok()?,
    };
    let target = doc.descendants().find(|n| {
        n.attribute("id") == Some(fragment)
            || n.attribute((XML, "id")) == Some(fragment)
            || n.has_tag_name("a") && n.attribute("name") == Some(fragment)
    })?;
    let container = match roots {
        Some(roots) => roots.root(target, fragment)?,
        None => text_container(target)?,
    };
    let extension = match roots {
        Some(roots) => roots.extend_after(target, fragment)?,
        None => Vec::new(),
    };
    let hint = roots.and_then(|roots| roots.footnote_hint(fragment));
    if hint == Some(CrFootnoteHint::FootnoteIgnore) {
        return None;
    }
    let explicit = hint == Some(CrFootnoteHint::Footnote)
        || context.kind == Reference::Explicit
        || target.ancestors().any(note_container);
    if !explicit {
        let after = match chapter_order {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Equal => target.range().start > context.source_block,
            std::cmp::Ordering::Greater => false,
        };
        if context.source_is_whole_block
            || !context.in_prose
            || toc_target
            || (!prefer && !after)
            || target.ancestors().any(heading)
            || container.descendants().any(heading)
            || !(prefer || context.kind == Reference::Raised || looks_like_marker(&context.label))
        {
            return None;
        }
    }
    let body = popup_body(xml, container, &extension)?;
    let contents = std::iter::once(container).chain(extension.iter().copied());
    if body.len() > MAX_MARKUP || !contents.clone().any(visible_text) {
        return None;
    }
    let container_range = container.range();
    let body_end = extension
        .last()
        .map_or(container_range.end, |node| node.range().end);
    let length = doc
        .descendants()
        .filter(Node::is_text)
        .filter(|node| {
            let range = node.range();
            range.start >= container_range.start && range.end <= body_end
        })
        .filter_map(|node| node.text())
        .flat_map(str::chars)
        .take(MAX_CHARS + 1)
        .count();
    if length > MAX_CHARS {
        return None;
    }
    let mut result = String::from("<html");
    for ns in container.namespaces() {
        match ns.name() {
            Some("xml") => {}
            Some(prefix) => result.push_str(&format!(" xmlns:{prefix}=\"{}\"", attr(ns.uri()))),
            None => result.push_str(&format!(" xmlns=\"{}\"", attr(ns.uri()))),
        }
    }
    for (key, value) in [
        (
            "xml:lang",
            container
                .ancestors()
                .find_map(|n| n.attribute((XML, "lang")).or_else(|| n.attribute("lang"))),
        ),
        (
            "dir",
            container.ancestors().find_map(|n| n.attribute("dir")),
        ),
    ] {
        if let Some(value) = value {
            result.push_str(&format!(" {key}=\"{}\"", attr(value)));
        }
    }
    result.push_str("><head><title>Footnote</title></head><body>");
    result.push_str(&body);
    result.push_str("</body></html>");
    Some(result)
}

fn popup_body<'d, 'i>(
    xml: &str,
    container: Node<'d, 'i>,
    extension: &[Node<'d, 'i>],
) -> Option<String> {
    let range = container.range();
    let last = extension.last().copied().unwrap_or(container);
    let last_end = last.range().end;
    let mut body = xml.get(range.start..last_end)?.to_owned();
    if extension.is_empty() {
        return Some(body);
    }

    let common = container
        .ancestors()
        .find(|ancestor| *ancestor == last || last.ancestors().any(|node| node == *ancestor))?;
    let mut current = last.parent_element();
    while let Some(ancestor) = current {
        if ancestor.range().start >= range.start {
            let end = ancestor.range().end;
            let close_start = xml.get(..end)?.rfind('<')?;
            let closing_tag = xml.get(close_start..end)?;
            if !closing_tag.starts_with("</") || !closing_tag.ends_with('>') {
                return None;
            }
            if body.len().saturating_add(closing_tag.len()) > MAX_MARKUP {
                return None;
            }
            body.push_str(closing_tag);
        }
        if ancestor == common {
            return Some(body);
        }
        current = ancestor.parent_element();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn legacy_backlinks_match_selected_markers_after_collapsed_link_whitespace() {
        for host_xhtml in [
            r#"<html><body><p>Before<a id="ref" href="notes.xhtml#n"> 1</a></p></body></html>"#,
            r#"<html><body><p>Before<a href="notes.xhtml#n"><span id="ref"> 1</span></a></p></body></html>"#,
        ] {
            let source = Source::parse(host_xhtml).unwrap();
            let block = source
                .blocks
                .iter()
                .find(|block| block.text.contains('1'))
                .unwrap();
            let offset = block.text.find('1').unwrap();
            let mapped = source.fragments.get("ref").copied().unwrap();
            assert_ne!(mapped, (block.key, offset));
            assert!(backlink_matches_reference(
                &source,
                "ref",
                Some(mapped),
                (block.key, offset),
            ));
        }

        let unrelated = Source::parse(
            r#"<html><body><p>Before<span id="ref"> 1</span> <a href="notes.xhtml#n">other</a></p></body></html>"#,
        )
        .unwrap();
        let block = &unrelated.blocks[0];
        let mapped = unrelated.fragments.get("ref").copied().unwrap();
        assert!(!backlink_matches_reference(
            &unrelated,
            "ref",
            Some(mapped),
            (block.key, block.text.find('1').unwrap()),
        ));
    }

    fn context(kind: Reference, label: &str) -> ReferenceContext {
        ReferenceContext {
            kind,
            label: label.into(),
            in_prose: true,
            source_is_whole_block: false,
            source_block: 0,
        }
    }

    #[test]
    fn semantic_footnote_keeps_target_paragraph_and_inherits_language_and_direction() {
        let xml = r##"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="ar"><body dir="rtl"><p>First paragraph</p><aside epub:type="footnote"><p><span id="n"/>A <em>marked</em> phrase.</p><p><a href="#r" role="doc-backlink">Return</a></p></aside><p>Later paragraph</p></body></html>"##;
        let excerpt = extract(
            xml,
            "n",
            &context(Reference::Unknown, "anything"),
            Ordering::Greater,
            false,
            false,
        )
        .unwrap();
        let doc = Document::parse(&excerpt).unwrap();
        assert_eq!(doc.root_element().attribute((XML, "lang")), Some("ar"));
        assert_eq!(doc.root_element().attribute("dir"), Some("rtl"));
        assert!(excerpt.contains("<em>marked</em>"));
        assert!(!excerpt.contains("<aside") && !excerpt.contains("doc-backlink"));
        assert!(!excerpt.contains("First paragraph") && !excerpt.contains("Later paragraph"));
        assert!(
            extract(
                xml,
                "n",
                &context(Reference::Ordinary, "1"),
                Ordering::Less,
                false,
                true
            )
            .is_none()
        );
    }

    /// Four authored inputs independently exercised through stock KOReader's
    /// onTap -> isLinkToFootnote -> getHTMLFromXPointer -> FootnoteWidget path.
    #[test]
    fn export_root_preserves_target_inline_css_without_widening_to_semantic_ancestor() {
        for inline_hidden in [true, false] {
            for id_on_aside in [true, false] {
                let style = if inline_hidden {
                    "style=\"display:none\""
                } else {
                    "class=\"note\""
                };
                let (aside_id, paragraph_id) = if id_on_aside {
                    ("id=\"n\"", "")
                } else {
                    ("", "id=\"n\"")
                };
                let xml = format!(
                    r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><head><link rel="stylesheet" href="notes.css"/></head><body><p>Source</p><aside {aside_id} epub:type="footnote" {style}><p {paragraph_id}>Actual note</p><p>Other paragraph</p></aside><p>Following prose</p></body></html>"#
                );
                for kind in [Reference::Explicit, Reference::Unknown] {
                    let excerpt =
                        extract(&xml, "n", &context(kind, "1"), Ordering::Less, false, false)
                            .unwrap();
                    let doc = Document::parse(&excerpt).unwrap();
                    let body = doc.descendants().find(|n| n.has_tag_name("body")).unwrap();
                    let exported = body.children().find(Node::is_element).unwrap();
                    assert_eq!(
                        exported.tag_name().name(),
                        if id_on_aside { "aside" } else { "p" }
                    );
                    assert_eq!(exported.attribute("id"), Some("n"));
                    assert_eq!(
                        extracted_text(body).contains("Other paragraph"),
                        id_on_aside
                    );
                    assert_eq!(
                        excerpt.contains("display:none"),
                        id_on_aside && inline_hidden
                    );
                    assert_eq!(
                        excerpt.contains("class=\"note\""),
                        id_on_aside && !inline_hidden
                    );
                    assert!(!excerpt.contains("notes.css") && !excerpt.contains("Following prose"));
                }
            }
        }
    }

    fn extracted_text(node: Node<'_, '_>) -> String {
        node.descendants()
            .filter(Node::is_text)
            .filter_map(|n| n.text())
            .collect()
    }

    #[test]
    fn ordinary_navigation_and_missing_or_oversized_notes_keep_their_full_page_jump() {
        let xml = r#"<html><body><p><a name="n"/></p><p>Actual note.</p><h2 id="section">Heading</h2><p>Next paragraph.</p></body></html>"#;
        let ctx = context(Reference::Unknown, "[2]");
        assert!(
            extract(xml, "n", &ctx, Ordering::Less, false, false)
                .unwrap()
                .contains("<p>Actual note.</p>")
        );
        assert!(extract(xml, "n", &ctx, Ordering::Greater, false, false).is_none());
        assert!(extract(xml, "n", &ctx, Ordering::Greater, false, true).is_some());
        assert!(extract(xml, "n", &ctx, Ordering::Less, true, true).is_none());
        assert!(extract(xml, "section", &ctx, Ordering::Less, false, true).is_none());
        assert!(extract(xml, "absent", &ctx, Ordering::Less, false, true).is_none());
        assert!(extract(xml, "", &ctx, Ordering::Less, false, true).is_none());
        assert!(
            extract(
                xml,
                "n",
                &context(Reference::Unknown, "next chapter"),
                Ordering::Less,
                false,
                false
            )
            .is_none()
        );
        assert!(
            extract(
                xml,
                "n",
                &ReferenceContext {
                    in_prose: false,
                    ..ctx
                },
                Ordering::Less,
                false,
                false
            )
            .is_none()
        );
        let long = format!(
            "<html><body><aside id='big' role='doc-endnote'>{}</aside></body></html>",
            "a".repeat(MAX_CHARS + 1)
        );
        assert!(
            extract(
                &long,
                "big",
                &context(Reference::Explicit, "1"),
                Ordering::Less,
                false,
                true
            )
            .is_none()
        );
    }

    #[test]
    fn reference_uses_publisher_semantics_before_marker_appearance() {
        let xml = r#"<p xmlns:epub="http://www.idpf.org/2007/ops"><a epub:type="noteref">a</a><a role="doc-backlink"><sup>b</sup></a><sup><a>c</a></sup><a><span style="vertical-align: super">d</span></a><a>Ordinary</a><a type="NOTEREF">e</a></p>"#;
        let doc = Document::parse(xml).unwrap();
        let kinds: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("a"))
            .map(Reference::from_node)
            .collect();
        assert_eq!(
            kinds,
            vec![
                Reference::Explicit,
                Reference::Ordinary,
                Reference::Raised,
                Reference::Raised,
                Reference::Unknown,
                Reference::Explicit
            ]
        );
    }
}
