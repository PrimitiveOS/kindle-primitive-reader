use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use parley::{BaseDirection, Language};
use roxmltree::{Document, Node, NodeId, ParsingOptions};

use crate::Result;

pub(crate) const SOURCE_ATTRIBUTE: &str = "data-primos-source";
const PRESERVED_EMPTY_BLOCK_CLASS: &str = "reader-fb2-empty-line";
#[cfg(test)]
mod flow_metadata_tests;
mod numeric_references;
pub(crate) mod pre_line_projection;
pub(crate) mod raw_whitespace;
#[cfg(feature = "kindle")]
mod selection_html;

const RUBY_TEXT_MODEL: u64 = 0xe026_92a4_3415_b12f;
const RUBY_INLINE_TEXT_MODEL: u64 = 0x81ea_6207_dcf3_476a;
const MAX_RUBY_GROUPS: usize = 1_024;
const MAX_RUBY_ANNOTATION_BYTES: usize = 192;
const MAX_SELECTOR_ATTRIBUTE_BYTES: usize = 64 * 1024;
const MAX_SELECTOR_ATTRIBUTE_ENTRIES: usize = 8_192;
const MAX_SELECTOR_ATTRIBUTES_PER_ELEMENT: usize = 32;
pub(crate) const MAX_LANGUAGE_BYTES: usize = 128;
const MAX_INLINE_WHITESPACE_OWNERS: usize = 64;
const MAX_INLINE_WHITESPACE_SCAN_NODES: usize = 4_096;
const MAX_INLINE_WHITESPACE_SCAN_DEPTH: usize = 128;
const MAX_SOURCE_NESTING_DEPTH: usize = 256;
const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[cfg(test)]
pub(crate) struct Emphasis {
    pub bold: bool,
    pub italic: bool,
}

pub(crate) struct Block {
    pub table_cell: Option<crate::table_layout::Cell>,
    pub key: usize,
    pub text: String,
    pub element: usize,
    pub styled_text: Vec<StyledText>,
    /// Canonical ranges emitted from each source DOM text node, in source order.
    /// Layout-only typography passes use these to retain node boundaries even
    /// when adjacent nodes have identical computed styles.
    pub(crate) text_node_ranges: Vec<Range<usize>>,
    /// Optional raw provenance is layout metadata; canonical bytes are unchanged.
    #[allow(dead_code)]
    pub(crate) raw_whitespace: Option<raw_whitespace::Snapshot>,
    /// Layout-only origins. These never participate in canonical text or revisions.
    pub flow_origins: crate::flow_projection::Origins,
    /// Collapsible source whitespace after this block, retained for computed
    /// block-to-inline composition without changing canonical text offsets.
    pub(crate) inline_whitespace_after: Box<[usize]>,
    pub(crate) inline_whitespace_after_complete: bool,
    pub(crate) pseudo_edges: Box<[crate::book_style::pseudo::Edge]>,
    pub list_item: Option<crate::list_marker::ListItem>,
    #[cfg(test)]
    pub emphasis: Vec<(Range<usize>, Emphasis)>,
    pub links: Vec<InlineLink>,
    pub direction: BaseDirection,
    pub language: Option<Language>,
    pub images: Vec<EmbeddedImage>,
    pub ruby: Vec<Ruby>,
    legacy: Option<LegacyOffsets>,
    origin: usize,
}

pub(crate) struct EmbeddedImage {
    pub href: String,
    pub inline_svg: Option<String>,
    /// Presentation MathML is retained until the layout stage, where its size
    /// can follow the active book typography.
    pub mathml: Option<String>,
    pub display_block: bool,
    pub offset: usize,
    pub space_after: bool,
    pub element: usize,
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// An SVG-wrapped image whose viewport is the whole page (`width` and
    /// `height` of 100% or absent, as cover pages use): it fits the page.
    pub fit_page: bool,
    /// An SVG-wrapped image whose viewport is a share of the page (`width`
    /// and `height` in per cent, such as 100% by 30%): the image fits that box
    /// of the text width and height, as CREngine sizes the viewport.
    pub page_fraction: Option<(f32, f32)>,
    pub link: Option<String>,
    pub label: String,
    #[cfg(feature = "kindle")]
    pub note_reference: crate::footnotes::Reference,
    #[cfg(feature = "kindle")]
    pub link_element: Option<usize>,
}

pub(crate) struct Ruby {
    pub bytes: Range<usize>,
    pub annotation: String,
    pub language: Option<Language>,
    /// Annotation paint can differ from the base text's inherited visibility.
    pub element: usize,
}

#[derive(Clone, Default)]
struct LegacyOffsets {
    len: usize,
    runs: Vec<OffsetRun>,
}

#[derive(Clone)]
struct OffsetRun {
    old: Range<usize>,
    current: Range<usize>,
}

impl LegacyOffsets {
    fn record(&mut self, old: Range<usize>, current: usize) {
        let end = current + old.len();
        self.record_span(old, current..end);
    }

    fn record_span(&mut self, old: Range<usize>, current: Range<usize>) {
        if let Some(last) = self.runs.last_mut()
            && last.old.len() == last.current.len()
            && old.len() == current.len()
            && last.old.end == old.start
            && last.current.end == current.start
        {
            last.old.end = old.end;
            last.current.end = current.end;
            return;
        }
        self.runs.push(OffsetRun { old, current });
    }

    fn project(&self, offset: usize, length: usize) -> Option<usize> {
        if offset >= self.len {
            return (offset == self.len).then_some(length);
        }
        let index = self.runs.partition_point(|run| run.old.end <= offset);
        if let Some(run) = self.runs.get(index)
            && run.old.contains(&offset)
        {
            return Some(run.current.start + offset - run.old.start);
        }
        // Previously inline pronunciation and fallback punctuation occupy one caret boundary.
        Some(
            index
                .checked_sub(1)
                .map_or(0, |index| self.runs[index].current.end),
        )
    }

    fn unproject(&self, offset: usize, length: usize) -> Option<usize> {
        if offset >= length {
            return (offset == length).then_some(self.len);
        }
        let index = self.runs.partition_point(|run| run.current.end <= offset);
        if let Some(run) = self.runs.get(index)
            && run.current.contains(&offset)
        {
            return Some(run.old.start + offset - run.current.start);
        }
        Some(
            index
                .checked_sub(1)
                .map_or(0, |index| self.runs[index].old.end),
        )
    }

    fn reversed(&self, old_len: usize) -> Self {
        Self {
            len: old_len,
            runs: self
                .runs
                .iter()
                .map(|run| OffsetRun {
                    old: run.current.clone(),
                    current: run.old.clone(),
                })
                .collect(),
        }
    }
}

#[derive(Clone)]
struct Extraction {
    ruby: bool,
    origins: bool,
    ignore_embedded_language: bool,
    preserve_odt_whitespace: bool,
    soften_hard_breaks: bool,
    preserve_hard_breaks: BTreeSet<usize>,
    txt_auto_layout: bool,
}

impl Default for Extraction {
    fn default() -> Self {
        Self {
            ruby: true,
            origins: false,
            ignore_embedded_language: false,
            preserve_odt_whitespace: false,
            soften_hard_breaks: false,
            preserve_hard_breaks: BTreeSet::new(),
            txt_auto_layout: false,
        }
    }
}

pub(crate) struct Element {
    pub tag: String,
    /// Original XHTML byte range for source-verified layout export decisions.
    pub(crate) raw_range: Range<usize>,
    pub classes: String,
    pub(crate) selector_class_attribute: Option<String>,
    pub has_href: bool,
    pub(crate) selector_href_attribute: Option<String>,
    pub(crate) selector_id_attribute: Option<String>,
    pub(crate) selector_ambiguous: u8,
    /// Boolean HTML `[hidden]` presence survives selector inventory limits.
    pub(crate) has_hidden: bool,
    pub(crate) selector_other_attributes: Box<[(String, String)]>,
    pub(crate) selector_other_complete: bool,
    /// Pinned CRE selectors identify attributes by local name, ignoring prefixes.
    pub type_attribute: Option<String>,
    pub list_kind: Option<crate::list_marker::MarkerKind>,
    /// True for a source-address-preserving generated list item in a loose doc.
    pub(crate) generated_list_item: bool,
    pub id: Option<String>,
    pub inline_style: Option<String>,
    pub(crate) pseudo_attributes: Box<[(String, String)]>,
    pub(crate) quote_language: Option<Box<str>>,
    /// Outer option records an explicit attribute, including invalid/empty tags.
    pub(crate) hyphenation_language: Option<Option<crate::TypographyLocale>>,
    pub(crate) resolved_hyphenation_language: Option<crate::TypographyLocale>,
    /// This element's own HTML direction hint, independent of inherited style.
    pub(crate) direction_hint: Option<BaseDirection>,
    /// Nearest explicit HTML dir attribute, for CRE's :dir() selector.
    /// Invalid/automatic values stop inheritance without matching either direction.
    pub(crate) selector_direction: Option<BaseDirection>,
    /// Publisher DOM has no direct element or nonempty text children.
    pub(crate) selector_empty: bool,
    /// CRE applies :root to the chapter body below html/DocFragment.
    pub(crate) selector_root: bool,
    pub(crate) table_hints: Option<crate::book_style::table_hints::TableHints>,
    pub(crate) font_hints: Option<crate::book_style::font_hints::FontHints>,
    /// Raw HTML table-cell spans retained for computed CSS table-cell roles.
    pub(crate) table_column_span: usize,
    /// Native HTML `<col>` and `<colgroup>` span, independent of selector metadata limits.
    pub(crate) table_track_span: usize,
    /// Zero means extend through the end of the containing row group.
    pub(crate) table_row_span: usize,
    /// Direct parent in the normalized markup, including transparent layout wrappers.
    /// `parent` omits those wrappers so CSS ancestry stays tied to publisher markup.
    pub(crate) tree_parent: Option<usize>,
    pub parent: Option<usize>,
    pub previous_sibling: Option<usize>,
    pub odd_sibling: bool,
    pub odd_sibling_from_end: bool,
    pub sibling_index: usize,
    pub sibling_index_from_end: usize,
    pub last_child: bool,
    pub first_of_type: bool,
    pub last_of_type: bool,
    pub previous_of_type: Option<usize>,
    pub type_index: usize,
    pub type_index_from_end: usize,
    pub selector_only: bool,
    pub anonymous: bool,
}

impl Element {
    pub(crate) fn is_reader_fb2_empty_line(&self) -> bool {
        self.classes
            .split_ascii_whitespace()
            .any(|class| class == PRESERVED_EMPTY_BLOCK_CLASS)
    }
}

#[derive(Clone)]
pub(crate) struct StyledText {
    pub bytes: Range<usize>,
    pub element: usize,
    pub language: Option<Language>,
    pub(crate) hyphenation_language: Option<crate::TypographyLocale>,
    pub(crate) preserve_whitespace: bool,
}

pub(crate) enum Stylesheet {
    Linked(String),
    Inline(String),
    /// Reader-authored defaults for CRE's TXT Auto-detect presentation.
    ReaderTxtAutoLayout,
}

pub(crate) struct InlineLink {
    #[cfg(feature = "kindle")]
    pub note_reference: crate::footnotes::Reference,
    /// DOM element that supplied the link and its computed private CSS hints.
    pub element: usize,
    pub bytes: Range<usize>,
    pub href: String,
}

pub(crate) struct Source {
    pub revision: u64,
    /// Raw publication identity is independent of Ruby/numeric text-model
    /// revisions. Internal parse stages are unbound until the outer entry sets it.
    original_input_sha256: Option<[u8; 32]>,
    legacy_revision: Option<u64>,
    previous_mobi: BTreeMap<u64, BTreeMap<usize, usize>>,
    numeric_history: Vec<numeric_references::History>,
    /// Text-offset mappings to the alternate inline or annotated ruby model.
    ruby_history: BTreeMap<u64, BTreeMap<usize, LegacyOffsets>>,
    origins: Vec<usize>,
    // Only populated by the existing numeric-history parse, where normalized
    // XHTML can have different anonymous wrappers. Not a canonical text model.
    element_origins: Vec<Option<usize>>,
    pub blocks: Vec<Block>,
    /// Separate, unrendered candidates; canonical block order is unchanged.
    pub(crate) raw_only_blocks: Vec<Block>,
    pub fragments: BTreeMap<String, (usize, usize)>,
    fragment_owners: BTreeMap<String, usize>,
    pub list_counters: Vec<crate::list_marker::CounterGroup>,
    pub stylesheets: Vec<Stylesheet>,
    /// Complete chapter-wide proof for the conservative default-tab path.
    pub(crate) no_publisher_styles: bool,
    // Parallel to stylesheets; unknown or oversized attributes remain absent
    // so consumers without a media context retain the previous behavior.
    pub(crate) stylesheet_media: Vec<Option<String>>,
    pub elements: Vec<Element>,
    pub table_cells: Vec<(usize, crate::table_layout::Cell)>,
    insertions: Vec<(usize, usize)>,
    normalized_xhtml: Option<String>,
    ruby_exclusions: Vec<Range<usize>>,
    head_end: usize,
}

#[derive(Default)]
struct LegacyExtraction {
    text: String,
    spaces: bool,
    offsets: LegacyOffsets,
}

impl LegacyExtraction {
    fn push(&mut self, content: &str) {
        for c in content.chars() {
            emit(&mut self.text, &mut self.spaces, c);
        }
    }
}

fn emit(text: &mut String, spaces: &mut bool, c: char) -> Option<Range<usize>> {
    if matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{c}') {
        *spaces = true;
        return None;
    }
    let start = text.len();
    if *spaces && !text.is_empty() && !text.ends_with('\n') {
        text.push(' ');
    }
    text.push(c);
    *spaces = false;
    Some(start..text.len())
}

fn emit_preserved(text: &mut String, spaces: &mut bool, c: char) -> Option<Range<usize>> {
    let start = text.len();
    if *spaces && !text.is_empty() && !text.ends_with('\n') {
        text.push(' ');
    }
    *spaces = false;
    text.push(c);
    Some(start..text.len())
}

struct RubyDraft {
    source: Range<usize>,
    annotation: String,
    annotation_node: NodeId,
    bytes: Option<Range<usize>>,
}

fn ruby_markup(block: Node<'_, '_>, available: &mut usize) -> (Vec<RubyDraft>, Vec<Range<usize>>) {
    let mut drafts = Vec::new();
    let mut exclusions = Vec::new();
    for ruby in block.descendants().filter(|node| {
        node.has_tag_name("ruby")
            && !hidden(*node)
            && !node
                .ancestors()
                .skip(1)
                .any(|parent| parent.has_tag_name("ruby"))
    }) {
        let Some((groups, ranges)) = simple_ruby(ruby, *available) else {
            continue;
        };
        *available -= groups.len();
        drafts.extend(groups);
        exclusions.extend(ranges);
    }
    (drafts, exclusions)
}

fn simple_ruby(node: Node<'_, '_>, limit: usize) -> Option<(Vec<RubyDraft>, Vec<Range<usize>>)> {
    if limit == 0
        || node
            .descendants()
            .skip(1)
            .filter(|child| !hidden(*child))
            .any(|child| {
                is_block(child)
                    || matches!(
                        child.tag_name().name(),
                        "ruby" | "rtc" | "rbc" | "br" | "img"
                    )
                    || (matches!(child.tag_name().name(), "rt" | "rp")
                        && child.parent() != Some(node))
            })
    {
        return None;
    }
    let mut drafts = Vec::new();
    let mut exclusions = Vec::new();
    let mut base = None;
    for child in node.children().filter(|child| !hidden(*child)) {
        if child.has_tag_name("rt") || child.has_tag_name("rp") {
            if child.children().any(|part| part.is_element()) {
                return None;
            }
            exclusions.push(child.range());
            if child.has_tag_name("rt") {
                let start = base.take()?;
                let mut annotation = String::new();
                let mut spaces = false;
                for part in child.children().filter(|part| part.is_text()) {
                    for c in part.text()?.chars() {
                        emit(&mut annotation, &mut spaces, c);
                        if annotation.len() > MAX_RUBY_ANNOTATION_BYTES {
                            return None;
                        }
                    }
                }
                if annotation.is_empty()
                    || annotation.len() > MAX_RUBY_ANNOTATION_BYTES
                    || drafts.len() == limit
                {
                    return None;
                }
                drafts.push(RubyDraft {
                    source: start..child.range().start,
                    annotation,
                    annotation_node: child.id(),
                    bytes: None,
                });
            }
        } else if base.is_none()
            && child.descendants().any(|part| {
                part.is_text()
                    && !hidden(part)
                    && part.text().is_some_and(|text| !text.trim().is_empty())
            })
        {
            base = Some(child.range().start);
        }
    }
    (!drafts.is_empty()).then_some((drafts, exclusions))
}

fn fragment_ids<'a>(
    node: Node<'a, '_>,
    navigation: &'a HashMap<NodeId, String>,
    legacy_names: &'a HashMap<NodeId, String>,
    xml_ids: &'a HashMap<NodeId, String>,
) -> impl Iterator<Item = &'a str> {
    node.attribute("id")
        .into_iter()
        .chain(navigation.get(&node.id()).map(String::as_str))
        .chain(legacy_names.get(&node.id()).map(String::as_str))
        .chain(xml_ids.get(&node.id()).map(String::as_str))
}

impl Source {
    /// The publisher render modes measure empty boxes in their own empty-break
    /// pass, so they drop the empty styled boxes kept for Reader's layout. A
    /// fragment that named a dropped box lands on the next block, as before.
    pub(crate) fn drop_styled_empty_boxes(&mut self) {
        let elements = &self.elements;
        let dropped: Vec<usize> = self
            .blocks
            .iter()
            .filter(|block| {
                let element = &elements[block.element];
                block.text.is_empty()
                    && block.images.is_empty()
                    && matches!(element.tag.as_str(), "div" | "p")
                    && !element.is_reader_fb2_empty_line()
                    && (!element.classes.trim().is_empty()
                        || element
                            .inline_style
                            .as_deref()
                            .is_some_and(|style| !style.trim().is_empty()))
            })
            .map(|block| block.key)
            .collect();
        if dropped.is_empty() {
            return;
        }
        self.blocks.retain(|block| !dropped.contains(&block.key));
        let next_key = |key: usize| {
            self.blocks
                .iter()
                .map(|block| block.key)
                .find(|&candidate| candidate > key)
        };
        let targets: Vec<(String, Option<usize>)> = self
            .fragments
            .iter()
            .filter(|(_, (key, _))| dropped.contains(key))
            .map(|(id, (key, _))| (id.clone(), next_key(*key)))
            .collect();
        for (id, next) in targets {
            match next {
                Some(key) => {
                    self.fragments.insert(id, (key, 0));
                }
                None => {
                    self.fragments.remove(&id);
                }
            }
        }
    }

    /// Project bounded Word paragraph properties onto parsed elements without
    /// changing generated XHTML bytes, revisions, or saved source positions.
    pub(crate) fn apply_generated_paragraph_styles(
        &mut self,
        styles: &[crate::word_paragraph::GeneratedStyle],
    ) -> crate::Result<()> {
        if styles.is_empty() {
            return Ok(());
        }
        const MAX_STYLES: usize = 80_000;
        const MAX_INLINE_STYLE_BYTES: usize = 4_096;
        if styles.len() > MAX_STYLES {
            return Err("Generated Word paragraph styles exceed the safety limit".into());
        }
        let paragraphs: Vec<_> = self
            .elements
            .iter()
            .enumerate()
            .filter_map(|(index, element)| {
                matches!(
                    element.tag.as_str(),
                    "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                )
                .then_some(index)
            })
            .collect();
        let mut seen = BTreeSet::new();
        let mut generated = Vec::with_capacity(styles.len());
        for style in styles {
            if !seen.insert(style.paragraph) {
                return Err("Generated Word paragraph styles repeat a paragraph".into());
            }
            let element = *paragraphs
                .get(style.paragraph)
                .ok_or("Generated Word paragraph styles refer to a missing paragraph")?;
            let css = style.properties.css();
            if css.is_empty() || css.len() > MAX_INLINE_STYLE_BYTES {
                return Err("Generated Word paragraph style is invalid".into());
            }
            let combined = self.elements[element]
                .inline_style
                .as_ref()
                .map_or(css.len(), |existing| {
                    existing.len().saturating_add(css.len() + 1)
                });
            if combined > MAX_INLINE_STYLE_BYTES {
                return Err("Generated Word paragraph style exceeds the size limit".into());
            }
            generated.push((element, css));
        }
        for (element, css) in generated {
            let inline_style = &mut self.elements[element].inline_style;
            if let Some(existing) = inline_style {
                existing.push(';');
                existing.push_str(&css);
            } else {
                *inline_style = Some(css);
            }
        }
        Ok(())
    }

    /// Apply generated Word list metadata without inserting marker text or
    /// changing the XHTML offsets used by saved positions and annotations.
    pub(crate) fn apply_generated_list_markers(
        &mut self,
        markers: &[crate::list_marker::GeneratedMarker],
    ) -> crate::Result<()> {
        if markers.is_empty() {
            return Ok(());
        }
        let paragraphs: Vec<_> = self
            .elements
            .iter()
            .enumerate()
            .filter_map(|(index, element)| {
                matches!(
                    element.tag.as_str(),
                    "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                )
                .then_some(index)
            })
            .collect();
        let mut group_info = BTreeMap::<usize, (Option<usize>, usize, i32, usize)>::new();
        let mut group_children = BTreeMap::<usize, Vec<crate::list_marker::CounterChild>>::new();
        let mut seen_paragraphs = BTreeSet::new();
        let mut marker_elements = Vec::with_capacity(markers.len());
        for marker in markers {
            if marker.depth == 0 || marker.depth > 9 || !seen_paragraphs.insert(marker.paragraph) {
                return Err("Generated Word list metadata is invalid".into());
            }
            let element = *paragraphs
                .get(marker.paragraph)
                .ok_or("Generated Word list metadata refers to a missing paragraph")?;
            marker_elements.push(element);
        }
        let marker_element_set: HashSet<_> = marker_elements.iter().copied().collect();
        let mut blocks_by_element = HashMap::<usize, Vec<usize>>::with_capacity(markers.len());
        for (index, block) in self.blocks.iter().enumerate() {
            if marker_element_set.contains(&block.element) {
                blocks_by_element
                    .entry(block.element)
                    .or_default()
                    .push(index);
            }
        }
        for (marker, &element) in markers.iter().zip(&marker_elements) {
            match group_info.get(&marker.group) {
                Some((parent, depth, start, _))
                    if *parent != marker.parent_group
                        || *depth != marker.depth
                        || *start != marker.start =>
                {
                    return Err("Generated Word list groups are inconsistent".into());
                }
                Some(_) => {}
                None => {
                    group_info.insert(
                        marker.group,
                        (marker.parent_group, marker.depth, marker.start, element),
                    );
                }
            }
            if marker.parent_group == Some(marker.group) {
                return Err("Generated Word list group cannot parent itself".into());
            }
            self.elements[element].list_kind = Some(marker.marker);
            self.elements[element].generated_list_item = true;
            group_children.entry(marker.group).or_default().push(
                crate::list_marker::CounterChild {
                    element,
                    value: None,
                },
            );
            if let Some(blocks) = blocks_by_element.get(&element) {
                for (position, &block) in blocks.iter().enumerate() {
                    self.blocks[block].list_item = Some(crate::list_marker::ListItem {
                        group: marker.group,
                        parent_group: marker.parent_group,
                        element,
                        depth: marker.depth,
                        ordinal: marker.ordinal,
                        first: position == 0,
                    });
                }
            }
        }
        let group_elements: BTreeMap<_, _> = group_info
            .iter()
            .map(|(&group, &(_, _, _, element))| (group, element))
            .collect();
        for (&group, &(parent, _, start, element)) in &group_info {
            if parent.is_some_and(|parent| !group_elements.contains_key(&parent)) {
                return Err("Generated Word list refers to a missing parent group".into());
            }
            let children = group_children
                .remove(&group)
                .ok_or("Generated Word list group has no items")?;
            self.list_counters.push(crate::list_marker::CounterGroup {
                element,
                start: Some(start),
                reversed: false,
                children,
            });
        }
        for block in &mut self.blocks {
            if let Some(item) = block.list_item.as_mut()
                && let Some(&(parent, depth, _, _)) = group_info.get(&item.group)
            {
                item.group = group_elements[&item.group];
                item.parent_group = parent.and_then(|parent| group_elements.get(&parent).copied());
                item.depth = depth;
            }
        }
        Ok(())
    }

    /// Project verified MOBI shadow links without changing canonical XHTML,
    /// revisions, keys, styles or the saved anchor model.
    pub(crate) fn apply_mobi_shadow(
        &mut self,
        shadow: &Source,
        ids: &BTreeSet<String>,
    ) -> BTreeSet<String> {
        if self.blocks.len() != shadow.blocks.len()
            || self.blocks.iter().zip(&shadow.blocks).any(|(a, b)| {
                a.text != b.text
                    || !a
                        .images
                        .iter()
                        .map(|im| (&im.href, im.offset))
                        .eq(b.images.iter().map(|im| (&im.href, im.offset)))
            })
        {
            return BTreeSet::new();
        }
        let mut mapped = vec![None; shadow.elements.len()];
        let mut next = 0usize;
        for (index, element) in shadow.elements.iter().enumerate() {
            if element.tag == "span" && element.id.as_ref().is_some_and(|id| ids.contains(id)) {
                continue;
            }
            let Some(original) = self.elements.get(next) else {
                return BTreeSet::new();
            };
            let parent = element
                .parent
                .and_then(|parent| mapped.get(parent).copied().flatten());
            if element.tag != original.tag
                || element.classes != original.classes
                || element.id != original.id
                || element.inline_style != original.inline_style
                || element.direction_hint != original.direction_hint
                || element.anonymous != original.anonymous
                || element.selector_only != original.selector_only
                || parent != original.parent
            {
                return BTreeSet::new();
            }
            mapped[index] = Some(next);
            next += 1;
        }
        if next != self.elements.len() {
            return BTreeSet::new();
        }
        let block_indices: BTreeMap<_, _> = shadow
            .blocks
            .iter()
            .enumerate()
            .map(|(index, block)| (block.key, index))
            .collect();
        let mut resolved = BTreeSet::new();
        for id in ids {
            let Some(&(shadow_key, offset)) = shadow.fragments.get(id) else {
                continue;
            };
            let Some(&index) = block_indices.get(&shadow_key) else {
                continue;
            };
            let Some(&owner) = shadow.fragment_owners.get(id) else {
                continue;
            };
            let Some(element) = shadow.elements.get(owner) else {
                continue;
            };
            let Some(parent) = element
                .parent
                .and_then(|parent| mapped.get(parent).copied().flatten())
            else {
                continue;
            };
            let block = &self.blocks[index];
            if offset > block.text.len()
                || !block.text.is_char_boundary(offset)
                || self.fragments.contains_key(id)
            {
                continue;
            }
            self.fragments.insert(id.clone(), (block.key, offset));
            self.fragment_owners.insert(id.clone(), parent);
            resolved.insert(id.clone());
        }
        for (actual, other) in self.blocks.iter_mut().zip(&shadow.blocks) {
            for link in &other.links {
                let Some(element) = mapped.get(link.element).copied().flatten() else {
                    continue;
                };
                let Some(id) = link.href.strip_prefix('#') else {
                    continue;
                };
                if !resolved.contains(id)
                    || link.bytes.start >= link.bytes.end
                    || link.bytes.end > actual.text.len()
                    || !actual.text.is_char_boundary(link.bytes.start)
                    || !actual.text.is_char_boundary(link.bytes.end)
                    || actual.links.iter().any(|previous| {
                        previous.bytes.start < link.bytes.end
                            && previous.bytes.end > link.bytes.start
                    })
                {
                    continue;
                }
                actual.links.push(InlineLink {
                    #[cfg(feature = "kindle")]
                    note_reference: link.note_reference,
                    element,
                    bytes: link.bytes.clone(),
                    href: link.href.clone(),
                });
            }
        }
        resolved
    }
    /// Apply the selected typography locale without changing canonical text or
    /// shaping language. Embedded invalid tags explicitly clear it; empty tags
    /// are ignored, as in CREngine.
    pub(crate) fn resolve_hyphenation_languages(
        &mut self,
        main: Option<crate::TypographyLocale>,
        respect_embedded: bool,
    ) {
        let mut locales = Vec::with_capacity(self.elements.len());
        for element in &self.elements {
            let inherited = match element.parent {
                Some(id) => locales.get(id).copied().flatten(),
                None => main,
            };
            let locale = if respect_embedded {
                element.hyphenation_language.unwrap_or(inherited)
            } else {
                main
            };
            locales.push(locale);
        }
        for (element, locale) in self.elements.iter_mut().zip(&locales) {
            element.resolved_hyphenation_language = *locale;
        }
        for block in &mut self.blocks {
            for run in &mut block.styled_text {
                run.hyphenation_language = locales.get(run.element).copied().flatten();
            }
        }
    }

    pub fn parse(xhtml: &str) -> Result<Self> {
        Self::parse_with_language(xhtml, None)
    }

    pub(crate) fn parse_with_language(
        xhtml: &str,
        publication_language: Option<Language>,
    ) -> Result<Self> {
        Self::parse_with_kindle_elements(xhtml, publication_language, &BTreeSet::new())
    }

    pub(crate) fn parse_with_kindle_elements(
        xhtml: &str,
        publication_language: Option<Language>,
        kindle_elements: &BTreeSet<usize>,
    ) -> Result<Self> {
        Self::parse_with_typography(xhtml, publication_language, true, kindle_elements)
    }

    pub(crate) fn parse_with_typography(
        xhtml: &str,
        publication_language: Option<Language>,
        respect_embedded: bool,
        kindle_elements: &BTreeSet<usize>,
    ) -> Result<Self> {
        Self::parse_with_typography_and_ruby(
            xhtml,
            publication_language,
            respect_embedded,
            kindle_elements,
            true,
        )
    }

    pub(crate) fn parse_with_typography_and_ruby(
        xhtml: &str,
        publication_language: Option<Language>,
        respect_embedded: bool,
        kindle_elements: &BTreeSet<usize>,
        ruby: bool,
    ) -> Result<Self> {
        Self::parse_with_typography_flags(
            xhtml,
            publication_language,
            respect_embedded,
            kindle_elements,
            false,
            ruby,
            false,
            BTreeSet::new(),
            false,
        )
    }

    pub(crate) fn parse_with_typography_and_ruby_and_soft_breaks(
        xhtml: &str,
        publication_language: Option<Language>,
        respect_embedded: bool,
        kindle_elements: &BTreeSet<usize>,
        ruby: bool,
        soften_hard_breaks: bool,
    ) -> Result<Self> {
        Self::parse_with_typography_flags(
            xhtml,
            publication_language,
            respect_embedded,
            kindle_elements,
            false,
            ruby,
            soften_hard_breaks,
            BTreeSet::new(),
            false,
        )
    }

    pub(crate) fn parse_with_typography_and_ruby_and_text_layout(
        xhtml: &str,
        publication_language: Option<Language>,
        respect_embedded: bool,
        kindle_elements: &BTreeSet<usize>,
        ruby: bool,
        soften_hard_breaks: bool,
        preserve_hard_breaks: &BTreeSet<usize>,
    ) -> Result<Self> {
        Self::parse_with_typography_flags(
            xhtml,
            publication_language,
            respect_embedded,
            kindle_elements,
            false,
            ruby,
            soften_hard_breaks,
            preserve_hard_breaks.clone(),
            true,
        )
    }

    pub(crate) fn parse_odt_with_typography(
        xhtml: &str,
        publication_language: Option<Language>,
        respect_embedded: bool,
        kindle_elements: &BTreeSet<usize>,
    ) -> Result<Self> {
        Self::parse_odt_with_typography_and_ruby(
            xhtml,
            publication_language,
            respect_embedded,
            kindle_elements,
            true,
        )
    }

    pub(crate) fn parse_odt_with_typography_and_ruby(
        xhtml: &str,
        publication_language: Option<Language>,
        respect_embedded: bool,
        kindle_elements: &BTreeSet<usize>,
        ruby: bool,
    ) -> Result<Self> {
        Self::parse_with_typography_flags(
            xhtml,
            publication_language,
            respect_embedded,
            kindle_elements,
            true,
            ruby,
            false,
            BTreeSet::new(),
            false,
        )
    }

    fn parse_with_typography_flags(
        xhtml: &str,
        publication_language: Option<Language>,
        respect_embedded: bool,
        kindle_elements: &BTreeSet<usize>,
        preserve_odt_whitespace: bool,
        ruby: bool,
        soften_hard_breaks: bool,
        preserve_hard_breaks: BTreeSet<usize>,
        txt_auto_layout: bool,
    ) -> Result<Self> {
        let input = ring::digest::digest(&ring::digest::SHA256, xhtml.as_bytes());
        let mut fingerprint = [0; 32];
        fingerprint.copy_from_slice(input.as_ref());
        let normalized = numeric_references::normalize(xhtml);
        let parse_model = |ruby| {
            if let Some(normalized) = &normalized {
                numeric_references::parse(
                    xhtml,
                    normalized.clone(),
                    publication_language,
                    respect_embedded,
                    kindle_elements,
                    preserve_odt_whitespace,
                    ruby,
                    soften_hard_breaks,
                    preserve_hard_breaks.clone(),
                    txt_auto_layout,
                )
            } else {
                Self::parse_document(
                    xhtml,
                    crate::revision(xhtml),
                    None,
                    publication_language,
                    kindle_elements,
                    Extraction {
                        ruby,
                        ignore_embedded_language: !respect_embedded,
                        preserve_odt_whitespace,
                        soften_hard_breaks,
                        preserve_hard_breaks: preserve_hard_breaks.clone(),
                        txt_auto_layout,
                        ..Extraction::default()
                    },
                )
            }
        };
        let mut parsed = parse_model(ruby)?;
        let has_ruby = if ruby {
            parsed.legacy_revision.is_some()
        } else {
            xhtml.contains("<ruby") || xhtml.contains(":ruby")
        };
        if ruby && has_ruby {
            parsed.attach_inline_ruby_history();
        } else if !ruby && has_ruby {
            let alternate = parse_model(!ruby)?;
            parsed.attach_ruby_history(&alternate);
        }
        // Bind the original bytes after all numeric/anonymous transformations;
        // their canonical and historical revisions retain their existing values.
        parsed.original_input_sha256 = Some(fingerprint);
        Ok(parsed)
    }

    fn attach_inline_ruby_history(&mut self) {
        let Some(inline_revision) = self
            .legacy_revision
            .map(|revision| revision ^ RUBY_INLINE_TEXT_MODEL)
        else {
            return;
        };
        let offsets: BTreeMap<_, _> = self
            .blocks
            .iter()
            .map(|block| {
                (
                    block.key,
                    block
                        .legacy
                        .clone()
                        .unwrap_or_else(|| identity_offsets(block.text.len())),
                )
            })
            .collect();
        self.ruby_history.insert(inline_revision, offsets);
    }

    fn attach_ruby_history(&mut self, alternate: &Self) {
        let alternate_blocks: BTreeMap<_, _> = alternate
            .blocks
            .iter()
            .map(|block| (block.key, block))
            .collect();
        let mut offsets = BTreeMap::new();
        for current in &self.blocks {
            let Some(other) = alternate_blocks.get(&current.key) else {
                continue;
            };
            let projection = other
                .legacy
                .as_ref()
                .map(|projection| projection.reversed(other.text.len()))
                .or_else(|| {
                    (current.text == other.text).then(|| identity_offsets(current.text.len()))
                });
            if let Some(projection) = projection {
                offsets.insert(current.key, projection);
            }
        }
        if !offsets.is_empty() {
            self.revision ^= RUBY_INLINE_TEXT_MODEL;
            self.ruby_history.insert(alternate.revision, offsets);
        }
    }

    fn parse_document(
        xhtml: &str,
        original_revision: u64,
        anonymous_boxes: Option<&[usize]>,
        publication_language: Option<Language>,
        kindle_elements: &BTreeSet<usize>,
        extraction: Extraction,
    ) -> Result<Self> {
        let options = || ParsingOptions {
            nodes_limit: 100_000,
            ..ParsingOptions::default()
        };
        let mut without_doctype;
        let html = match Document::parse_with_options(xhtml, options()) {
            Err(roxmltree::Error::DtdDetected) => {
                const PLAIN_DOCTYPE: &str = "<!DOCTYPE html>";
                let start = xhtml
                    .find(PLAIN_DOCTYPE)
                    .ok_or(roxmltree::Error::DtdDetected)?;
                without_doctype = xhtml.to_owned();
                without_doctype.replace_range(
                    start..start + PLAIN_DOCTYPE.len(),
                    &" ".repeat(PLAIN_DOCTYPE.len()),
                );
                Document::parse_with_options(&without_doctype, options())?
            }
            outcome => outcome?,
        };
        let root = html.root_element();
        // Keep this stricter than the supported stylesheet collector: an
        // ignored or hidden author style is still evidence that the source is
        // not unstyled. This never changes the canonical text or identities.
        let no_publisher_styles = !html.descendants().any(|node| {
            node.pi()
                .is_some_and(|pi| pi.target.eq_ignore_ascii_case("xml-stylesheet"))
                || (node.is_element()
                    && (node.tag_name().name().eq_ignore_ascii_case("style")
                        || node.tag_name().name().eq_ignore_ascii_case("link")
                        || node
                            .attributes()
                            .any(|attr| attr.name().eq_ignore_ascii_case("style"))))
        });
        let mut origins = Vec::new();
        let mut node_origins = HashMap::new();
        if extraction.origins {
            for node in root.descendants().filter(|node| {
                !anonymous_boxes
                    .is_some_and(|starts| starts.binary_search(&node.range().start).is_ok())
            }) {
                node_origins.insert(node.id(), origins.len());
                origins.push(node.range().start);
            }
        }
        if root.descendants().any(|node| {
            node.attributes()
                .any(|attr| attr.name().eq_ignore_ascii_case(SOURCE_ATTRIBUTE))
        }) {
            return Err("The chapter uses a reserved source attribute".into());
        }
        let head = root.children().find(|node| node.has_tag_name("head"));
        let mut stylesheets = Vec::new();
        let mut stylesheet_media = Vec::new();
        if let Some(head) = head {
            for node in head.children() {
                if node
                    .attribute("media")
                    .is_some_and(crate::book_style::stylesheet_known_nonmatching)
                {
                    continue;
                }
                if node.has_tag_name("style")
                    && let Some(css) = node.text()
                {
                    stylesheets.push(Stylesheet::Inline(css.to_owned()));
                    stylesheet_media.push(
                        node.attribute("media")
                            .filter(|value| !value.is_empty() && value.len() <= 1024)
                            .map(str::to_owned),
                    );
                }
                if node.has_tag_name("link")
                    && node.attribute("rel").is_some_and(|rel| {
                        rel.split_ascii_whitespace()
                            .any(|name| name.eq_ignore_ascii_case("stylesheet"))
                    })
                    && let Some(href) = node.attribute("href")
                {
                    stylesheets.push(Stylesheet::Linked(href.to_owned()));
                    stylesheet_media.push(
                        node.attribute("media")
                            .filter(|value| !value.is_empty() && value.len() <= 1024)
                            .map(str::to_owned),
                    );
                }
            }
        }
        if extraction.txt_auto_layout {
            stylesheets.push(Stylesheet::ReaderTxtAutoLayout);
            stylesheet_media.push(None);
        }
        let body = root
            .children()
            .find(|node| node.has_tag_name("body"))
            .ok_or("The chapter has no body")?;
        if body.descendants().any(|node| {
            node.ancestors().take(MAX_SOURCE_NESTING_DEPTH + 1).count() > MAX_SOURCE_NESTING_DEPTH
        }) {
            return Err("The chapter exceeds the nesting limit".into());
        }
        let mut navigation_ids = HashMap::new();
        if !kindle_elements.is_empty() {
            for (i, node) in root
                .descendants()
                .filter(crate::kf8::publisher_contents::html_node)
                .filter(|node| {
                    !anonymous_boxes
                        .is_some_and(|starts| starts.binary_search(&node.range().start).is_ok())
                })
                .enumerate()
            {
                if kindle_elements.contains(&i) {
                    navigation_ids
                        .insert(node.id(), crate::kf8::publisher_contents::element_name(i));
                }
            }
        }
        // HTML's legacy <a name> shares the destination namespace with IDs.
        // Keep all existing ID/Kindle mappings authoritative, and decline
        // duplicate names rather than inventing an ambiguous destination.
        let mut existing_ids = HashSet::new();
        let mut name_counts: HashMap<&str, usize> = HashMap::new();
        let mut legacy_names = HashMap::new();
        let mut budget = 0usize;
        let mut complete = true;
        let has_legacy_names = body
            .descendants()
            .any(|node| node.has_tag_name("a") && node.has_attribute("name"));
        let has_xml_ids = root
            .descendants()
            .filter(Node::is_element)
            .any(|node| node.attribute((XML_NAMESPACE, "id")).is_some());
        if has_legacy_names || has_xml_ids {
            for id in root
                .descendants()
                .filter(Node::is_element)
                .filter_map(|node| node.attribute("id"))
                .chain(navigation_ids.values().map(String::as_str))
            {
                budget = budget.saturating_add(id.len());
                if budget > 128 * 1024 || existing_ids.len() >= 8_192 {
                    complete = false;
                    break;
                }
                existing_ids.insert(id);
            }
            for name in body
                .descendants()
                .filter(|node| node.has_tag_name("a"))
                .filter_map(|node| node.attribute("name"))
            {
                budget = budget.saturating_add(name.len());
                if budget > 128 * 1024 || name_counts.len() >= 8_192 {
                    complete = false;
                    break;
                }
                *name_counts.entry(name).or_default() += 1;
            }
        }
        let mut legacy_bytes = 0usize;
        for node in body
            .descendants()
            .filter(|node| complete && node.has_tag_name("a"))
        {
            let Some(name) = node.attribute("name") else {
                continue;
            };
            if name.is_empty()
                || name.len() > 512
                || name.chars().any(char::is_control)
                // MOBI's separate shadow projection may add these later.
                // Do not displace a previously resolvable synthetic target.
                || name.starts_with("mobi-shadow-text-")
                || existing_ids.contains(name)
                || name_counts.get(name) != Some(&1)
            {
                continue;
            }
            if legacy_names.len() == 8_192 || legacy_bytes.saturating_add(name.len()) > 128 * 1024 {
                break;
            }
            legacy_bytes += name.len();
            legacy_names.insert(node.id(), name.to_owned());
        }
        // Existing unqualified IDs, legacy named anchors and Kindle targets
        // remain authoritative. Only unique, bounded xml:id values become
        // additional destinations; neither source text nor block keys change.
        let mut xml_ids = HashMap::new();
        if has_xml_ids && complete {
            let accepted_names: HashSet<&str> = legacy_names.values().map(String::as_str).collect();
            let mut counts: HashMap<&str, usize> = HashMap::new();
            let mut xml_budget = 0usize;
            let mut xml_complete = true;
            for id in root
                .descendants()
                .filter(Node::is_element)
                .filter_map(|node| node.attribute((XML_NAMESPACE, "id")))
            {
                xml_budget = xml_budget.saturating_add(id.len());
                if xml_budget > 128 * 1024 || counts.len() >= 8_192 {
                    xml_complete = false;
                    break;
                }
                *counts.entry(id).or_default() += 1;
            }
            if xml_complete {
                for node in root.descendants().filter(Node::is_element) {
                    let Some(id) = node.attribute((XML_NAMESPACE, "id")) else {
                        continue;
                    };
                    if id.is_empty()
                        || id.len() > 512
                        || id.chars().any(char::is_control)
                        || id.starts_with("mobi-shadow-text-")
                        || existing_ids.contains(id)
                        || accepted_names.contains(id)
                        || counts.get(id) != Some(&1)
                    {
                        continue;
                    }
                    xml_ids.insert(node.id(), id.to_owned());
                }
            }
        }
        let mut elements: Vec<Element> = Vec::new();
        let mut element_ids = HashMap::new();
        let mut element_origins = Vec::new();
        let mut languages = Vec::new();
        let mut selector_only_nodes = Vec::new();
        let mut seen_types = HashSet::new();
        let mut last_types = HashMap::new();
        let mut last_children = HashMap::new();
        let mut pseudo_attribute_bytes = crate::book_style::pseudo::MAX_ATTRIBUTE_BYTES;
        let mut selector_attribute_bytes = MAX_SELECTOR_ATTRIBUTE_BYTES;
        let mut selector_attribute_entries = MAX_SELECTOR_ATTRIBUTE_ENTRIES;
        for node in root.descendants().filter(Node::is_element) {
            let parent: Option<usize> = node
                .parent()
                .and_then(|p| element_ids.get(&p.id()).copied());
            if node != root && parent.is_none_or(|index| elements[index].selector_only) {
                continue;
            }
            let tree_parent = parent;
            let anonymous = anonymous_boxes
                .is_some_and(|starts| starts.binary_search(&node.range().start).is_ok());
            // A layout box generated for a loose inline run has no counterpart in
            // the publisher's DOM. Its children keep their original CSS relationships.
            let parent = parent.and_then(|i| {
                if elements[i].anonymous {
                    elements[i].parent
                } else {
                    Some(i)
                }
            });
            // Hidden elements still participate in sibling selectors. Retain their
            // identity but never expose their text, IDs, list items or cells to Reader.
            let selector_only = (parent == Some(0) && node != body) || hidden_element(node);
            if selector_only {
                selector_only_nodes.push(node.id());
            }
            // User-origin CSS can be enabled later, even when the publisher
            // supplies no sheet or publisher CSS is disabled. Keep real sibling
            // metadata independently of stylesheet presence. Anonymous layout
            // wrappers still do not acquire publisher DOM relationships.
            let structural_element = !anonymous;
            let previous_sibling = if structural_element {
                parent.and_then(|i| last_children.insert(i, elements.len()))
            } else {
                None
            };
            if let Some(previous) = previous_sibling {
                elements[previous].last_child = false;
            }
            let tag = node.tag_name();
            let first_of_type =
                structural_element && seen_types.insert((parent, tag.namespace(), tag.name()));
            let previous_of_type = if structural_element {
                last_types.insert((parent, tag.namespace(), tag.name()), elements.len())
            } else {
                None
            };
            if let Some(previous) = previous_of_type {
                elements[previous].last_of_type = false;
            }
            let type_index =
                previous_of_type.map_or(1, |i| elements[i].type_index.saturating_add(1));
            // CRE inserts an implicit tbody for consecutive direct table rows.
            let direct_row =
                tag.name() == "tr" && parent.is_some_and(|i| elements[i].tag == "table");
            let odd_sibling = previous_sibling
                .filter(|&i| !direct_row || elements[i].tag == "tr")
                .is_none_or(|i| !elements[i].odd_sibling);
            let sibling_index = previous_sibling
                .filter(|&i| !direct_row || elements[i].tag == "tr")
                .map_or(1, |i| elements[i].sibling_index.saturating_add(1));
            element_ids.insert(node.id(), elements.len());
            if extraction.origins {
                element_origins.push(node_origins.get(&node.id()).copied());
            }
            let inherited = if node == root {
                publication_language
            } else {
                parent.and_then(|id| languages[id])
            };
            languages.push(if extraction.ignore_embedded_language {
                publication_language
            } else {
                content_language(node, inherited)
            });
            // New value selectors follow CRE's local-name matching only when
            // that local name is unambiguous. Existing class/id/href behavior
            // keeps its original attribute lookup.
            let selector_attribute = |name: &str| {
                let mut matches = node
                    .attributes()
                    .filter(|attribute| attribute.name() == name);
                let Some(attribute) = matches.next() else {
                    return (None, false);
                };
                let value = attribute.value().to_owned();
                if matches.next().is_some() {
                    (None, true)
                } else {
                    (Some(value), false)
                }
            };
            let (selector_class_attribute, ambiguous_class) = selector_attribute("class");
            let (selector_id_attribute, ambiguous_id) = selector_attribute("id");
            let (selector_href_attribute, ambiguous_href) = selector_attribute("href");
            let table_span_attribute = |name: &str| {
                node.attribute(name)
                    .and_then(|value| value.trim().parse::<usize>().ok())
            };
            let mut selector_other_attributes = Vec::new();
            let mut selector_other_complete = true;
            if !anonymous {
                for attribute in node.attributes() {
                    let name = attribute.name();
                    if matches!(name, "class" | "id" | "href" | "type") {
                        continue;
                    }
                    let value = attribute.value();
                    let cost = name
                        .len()
                        .saturating_add(value.len())
                        .saturating_add(std::mem::size_of::<(String, String)>());
                    if name.len() > 128
                        || value.len() > 4 * 1024
                        || selector_other_attributes.len() >= MAX_SELECTOR_ATTRIBUTES_PER_ELEMENT
                        || selector_attribute_entries == 0
                        || cost > selector_attribute_bytes
                    {
                        selector_other_complete = false;
                        break;
                    }
                    selector_attribute_bytes -= cost;
                    selector_attribute_entries -= 1;
                    selector_other_attributes.push((name.to_owned(), value.to_owned()));
                }
            }
            elements.push(Element {
                tag: node.tag_name().name().to_owned(),
                raw_range: node.range(),
                list_kind: crate::list_marker::MarkerKind::html(node),
                generated_list_item: false,
                has_href: node.has_attribute("href"),
                selector_href_attribute,
                selector_id_attribute,
                selector_ambiguous: u8::from(ambiguous_class)
                    | (u8::from(ambiguous_id) << 1)
                    | (u8::from(ambiguous_href) << 2),
                has_hidden: node.has_attribute("hidden"),
                selector_other_attributes: selector_other_attributes.into_boxed_slice(),
                selector_other_complete,
                type_attribute: node
                    .attributes()
                    .find(|a| a.name() == "type")
                    .map(|a| a.value().to_owned()),
                classes: node.attribute("class").unwrap_or_default().to_owned(),
                selector_class_attribute,
                id: node.attribute("id").map(str::to_owned),
                inline_style: if selector_only {
                    None
                } else {
                    node.attribute("style").map(str::to_owned)
                },
                pseudo_attributes: if selector_only {
                    Default::default()
                } else {
                    crate::book_style::pseudo::read_attributes(node, &mut pseudo_attribute_bytes)
                },
                quote_language: language_attribute(node)
                    .filter(|tag| !tag.is_empty() && tag.len() <= MAX_LANGUAGE_BYTES)
                    .map(Box::from),
                hyphenation_language: language_attribute(node).map(|tag| {
                    (tag.len() <= MAX_LANGUAGE_BYTES)
                        .then(|| crate::TypographyLocale::parse(tag))
                        .flatten()
                }),
                resolved_hyphenation_language: None,
                direction_hint: node.attribute("dir").and_then(parse_direction),
                selector_direction: match node.attribute("dir") {
                    Some(value) => {
                        match parse_direction(value.trim_matches(|c: char| c.is_ascii_whitespace()))
                        {
                            Some(BaseDirection::Ltr) => Some(BaseDirection::Ltr),
                            Some(BaseDirection::Rtl) => Some(BaseDirection::Rtl),
                            _ => None,
                        }
                    }
                    None => parent.and_then(|i| elements[i].selector_direction),
                },
                selector_empty: !node.children().any(|child| {
                    child.is_element()
                        || child.is_text() && child.text().is_some_and(|text| !text.is_empty())
                }),
                selector_root: node == body
                    && matches!(root.tag_name().name(), "html" | "DocFragment"),
                table_hints: if selector_only {
                    None
                } else {
                    crate::book_style::table_hints::TableHints::read(node)
                },
                font_hints: if selector_only {
                    None
                } else {
                    crate::book_style::font_hints::FontHints::read(node)
                },
                table_column_span: table_span_attribute("colspan")
                    .filter(|span| *span > 0)
                    .unwrap_or(1),
                table_track_span: table_span_attribute("span")
                    .filter(|span| *span > 0)
                    .unwrap_or(1),
                table_row_span: table_span_attribute("rowspan").unwrap_or(1),
                tree_parent,
                parent,
                previous_sibling,
                odd_sibling,
                odd_sibling_from_end: true,
                sibling_index,
                sibling_index_from_end: 1,
                last_child: structural_element,
                first_of_type,
                last_of_type: structural_element,
                previous_of_type,
                type_index,
                type_index_from_end: 1,
                selector_only,
                anonymous,
            });
        }
        // Walk each real sibling chain once from its final child. Anonymous
        // wrappers have no structural sibling link and cannot match selectors.
        for &last in last_children.values() {
            let mut current = Some(last);
            let mut next: Option<usize> = None;
            while let Some(index) = current {
                let direct_row = elements[index].tag == "tr"
                    && elements[index]
                        .parent
                        .is_some_and(|parent| elements[parent].tag == "table");
                let odd_from_end = next
                    .filter(|&i| !direct_row || elements[i].tag == "tr")
                    .is_none_or(|i| !elements[i].odd_sibling_from_end);
                let index_from_end = next
                    .filter(|&i| !direct_row || elements[i].tag == "tr")
                    .map_or(1, |i| elements[i].sibling_index_from_end.saturating_add(1));
                elements[index].odd_sibling_from_end = odd_from_end;
                elements[index].sibling_index_from_end = index_from_end;
                next = Some(index);
                current = elements[index].previous_sibling;
            }
        }
        // Each namespace-qualified type chain is disjoint, so this is linear
        // in the number of real elements, including retained hidden siblings.
        for &last in last_types.values() {
            let mut current = Some(last);
            let mut index = 1usize;
            while let Some(element) = current {
                elements[element].type_index_from_end = index;
                index = index.saturating_add(1);
                current = elements[element].previous_of_type;
            }
        }
        drop(seen_types);
        drop(last_types);
        drop(last_children);
        for id in selector_only_nodes {
            element_ids.remove(&id);
        }
        let paragraph_indent_host = extraction.txt_auto_layout.then(|| element_ids[&body.id()]);
        let mut list_items = crate::list_marker::Items::read(body, &element_ids);
        let tables = crate::table_layout::TableCells::read(body, &element_ids);
        let mut blocks = Vec::new();
        let mut raw_only_blocks = Vec::new();
        let mut pseudo_edges_remaining = 32 * 1024;
        let mut fragments = BTreeMap::new();
        let mut fragment_owners = BTreeMap::new();
        let mut insertions = Vec::new();
        let mut ruby_exclusions = Vec::new();
        let mut available_ruby = MAX_RUBY_GROUPS;
        let mut flow_budget = crate::flow_projection::Budget::new();
        let mut raw_whitespace_budget = raw_whitespace::Budget::new();
        let mut raw_only_budget = raw_whitespace::Budget::new();
        let mut hard_break_index = 0usize;
        for node in body.descendants().filter(Node::is_element) {
            if !is_block(node)
                || hidden(node)
                || node
                    .descendants()
                    .skip(1)
                    .any(|child| is_block(child) && !hidden(child))
            {
                continue;
            }
            let key = node.range().start;
            let mut text = String::new();
            let mut styled_text: Vec<StyledText> = Vec::new();
            let mut text_node_ranges: Vec<Range<usize>> = Vec::new();
            let mut flow_origins = crate::flow_projection::Origins::new(&flow_budget);
            let mut pseudo_edges = crate::book_style::pseudo::Edges::default();
            #[cfg(test)]
            let mut emphasis: Vec<(Range<usize>, Emphasis)> = Vec::new();
            let mut links: Vec<InlineLink> = Vec::new();
            let mut last_link = None;
            let mut spaces = false;
            let mut images: Vec<EmbeddedImage> = Vec::new();
            let mut image_after_space: Option<usize> = None;
            let mut ids = Vec::new();
            let (mut ruby, exclusions) = if extraction.ruby {
                ruby_markup(node, &mut available_ruby)
            } else {
                (Vec::new(), Vec::new())
            };
            let mut legacy = (!ruby.is_empty()).then(LegacyExtraction::default);
            let mut flow_stack = Vec::new();
            let mut flow_path = Vec::new();
            for descendant in node.descendants().filter(|d| !hidden(*d)) {
                let math_root = is_mathml_root(descendant);
                if !math_root && descendant.ancestors().any(is_mathml_root) {
                    // Math token text is represented by the formula illustration below. Keeping
                    // it in the prose stream as well would print the unformatted source twice.
                    continue;
                }
                let raw = descendant.range();
                let excluded = exclusions.partition_point(|span| span.end <= raw.start);
                if exclusions
                    .get(excluded)
                    .is_some_and(|span| span.contains(&raw.start))
                {
                    if let Some(legacy) = &mut legacy
                        && let Some(content) = descendant.text().filter(|_| descendant.is_text())
                    {
                        legacy.push(content);
                    }
                    continue;
                }
                // Preserve the element-tree path in layout metadata. Canonical
                // text remains byte-for-byte unchanged; computed styles may
                // later use these edges to promote an inline run to a block.
                flow_path.clear();
                let mut current = if descendant.is_element() {
                    Some(descendant)
                } else {
                    descendant.parent()
                };
                while let Some(element) = current {
                    if let Some(&id) = element_ids.get(&element.id()) {
                        flow_path.push(id);
                    }
                    if element == node {
                        break;
                    }
                    current = element.parent();
                }
                flow_path.reverse();
                if flow_path.first() != element_ids.get(&node.id()) {
                    return Err("The chapter's flow boundary has no block root".into());
                }
                let shared = flow_stack
                    .iter()
                    .zip(&flow_path)
                    .take_while(|(left, right)| left == right)
                    .count();
                while flow_stack.len() > shared {
                    let element = flow_stack.pop().unwrap();
                    flow_origins.boundary(text.len(), element, false, &mut flow_budget);
                }
                for &element in &flow_path[shared..] {
                    flow_origins.boundary(text.len(), element, true, &mut flow_budget);
                    flow_stack.push(element);
                }
                if pseudo_edges_remaining > 0 {
                    pseudo_edges.close_before(raw.start, text.len());
                    if descendant != node
                        && descendant.is_element()
                        && !matches!(descendant.tag_name().name(), "br" | "img")
                        && let Some(&host) = element_ids.get(&descendant.id())
                        && !elements[host].anonymous
                    {
                        let at = text.len()
                            + usize::from(spaces && !text.is_empty() && !text.ends_with('\n'));
                        pseudo_edges.open(raw.end, at, host);
                    }
                }
                for id in fragment_ids(descendant, &navigation_ids, &legacy_names, &xml_ids) {
                    ids.push((
                        id,
                        text.len()
                            + usize::from(spaces && !text.is_empty() && !text.ends_with('\n')),
                        element_ids[&descendant.id()],
                    ));
                }
                if descendant.has_tag_name("br") {
                    let break_index = hard_break_index;
                    hard_break_index = hard_break_index.saturating_add(1);
                    image_after_space = None;
                    let at = text.len();
                    let element = element_ids[&descendant.id()];
                    if extraction.soften_hard_breaks
                        && !extraction.preserve_hard_breaks.contains(&break_index)
                    {
                        if !text.is_empty() && !text.ends_with(' ') {
                            text.push(' ');
                        }
                        let after = text.len();
                        flow_origins.character('\n', element, at, after, &mut flow_budget);
                        if let Some(legacy) = &mut legacy {
                            if !legacy.text.is_empty() && !legacy.text.ends_with(' ') {
                                legacy.text.push(' ');
                            }
                            legacy.spaces = false;
                            legacy.offsets.record(at..after, text.len());
                        }
                    } else {
                        if let Some(legacy) = &mut legacy {
                            let legacy_at = legacy.text.len();
                            legacy.text.push('\n');
                            legacy.spaces = false;
                            legacy.offsets.record(legacy_at..legacy_at + 1, at);
                        }
                        text.push('\n');
                        flow_origins.hard_break(at, element, &mut flow_budget);
                    }
                    if extraction.preserve_hard_breaks.contains(&break_index)
                        && let Some(host) = paragraph_indent_host
                    {
                        pseudo_edges.before(text.len(), host);
                    }
                    spaces = false;
                }
                let external = illustration_href(descendant);
                let inline_svg = (external.is_none()
                    && descendant.has_tag_name(("http://www.w3.org/2000/svg", "svg")))
                .then(|| crate::svg_image::inline_source(descendant, xhtml))
                .flatten();
                let mathml = math_root
                    .then(|| xhtml.get(descendant.range()).map(str::to_owned))
                    .flatten();
                if external.is_some() || inline_svg.is_some() || mathml.is_some() {
                    let link_anchor = descendant
                        .ancestors()
                        .find(|ancestor| ancestor.has_tag_name("a"));
                    let pixels = |name| {
                        descendant.attribute(name).and_then(|v| {
                            v.trim()
                                .parse::<f32>()
                                .ok()
                                .filter(|v| v.is_finite() && *v > 0.0)
                        })
                    };
                    // An image is content on its line, so a space after it
                    // counts even at the start of a block (a bullet picture
                    // before the item text), as in CREngine.
                    image_after_space = Some(images.len());
                    flow_origins.image(
                        images.len(),
                        element_ids[&descendant.id()],
                        &mut flow_budget,
                    );
                    images.push(EmbeddedImage {
                        href: external.map(str::to_owned).unwrap_or_else(|| {
                            if mathml.is_some() {
                                format!("reader-mathml:{}", descendant.range().start)
                            } else {
                                format!("reader-inline-svg:{}", descendant.range().start)
                            }
                        }),
                        inline_svg,
                        mathml,
                        display_block: math_root
                            && descendant
                                .attribute("display")
                                .is_some_and(|display| display.eq_ignore_ascii_case("block")),
                        space_after: false,
                        offset: text.len()
                            + usize::from(spaces && !text.is_empty() && !text.ends_with('\n')),
                        element: element_ids[&descendant.id()],
                        width: pixels("width"),
                        height: pixels("height"),
                        fit_page: external.is_some()
                            && descendant.has_tag_name(("http://www.w3.org/2000/svg", "svg"))
                            && ["width", "height"].iter().all(|name| {
                                descendant
                                    .attribute(*name)
                                    .is_none_or(|value| value.trim() == "100%")
                            }),
                        page_fraction: (external.is_some()
                            && descendant.has_tag_name(("http://www.w3.org/2000/svg", "svg")))
                        .then(|| {
                            let share = |name: &str| match descendant.attribute(name) {
                                None => Some(1.0),
                                Some(value) => value
                                    .trim()
                                    .strip_suffix('%')
                                    .and_then(|number| number.trim().parse::<f32>().ok())
                                    .filter(|percent| percent.is_finite() && *percent > 0.0)
                                    .map(|percent| (percent / 100.0).min(1.0)),
                            };
                            Some((share("width")?, share("height")?))
                        })
                        .flatten()
                        .filter(|fraction| *fraction != (1.0, 1.0)),
                        link: link_anchor
                            .and_then(|anchor| anchor.attribute("href"))
                            .map(str::to_owned),
                        label: if math_root {
                            crate::mathml::text_alternative(descendant)
                        } else {
                            descendant
                                .attribute("alt")
                                .map(str::trim)
                                .filter(|label| !label.is_empty())
                                .unwrap_or("Illustration")
                                .chars()
                                .take(128)
                                .collect()
                        },
                        #[cfg(feature = "kindle")]
                        note_reference: link_anchor
                            .map(crate::footnotes::Reference::from_node)
                            .unwrap_or_default(),
                        #[cfg(feature = "kindle")]
                        link_element: link_anchor.map(|anchor| element_ids[&anchor.id()]),
                    });
                }
                let Some(content) = descendant.text().filter(|_| descendant.is_text()) else {
                    continue;
                };
                if let Some(index) = image_after_space.take() {
                    // Extracted text collapses whitespace across an illustration.
                    // The picture still separates the two rendered word spaces.
                    images[index].space_after = content.starts_with(char::is_whitespace);
                }
                let start = text.len();
                // A collapsed space is written before the next visible character,
                // so it can land at the start of this node although an earlier
                // node held it. CREngine keeps it in the node that held it: a link
                // after "the " does not take the space into its underline.
                let held_space = spaces && !text.is_empty() && !text.ends_with('\n');
                // Only the ODT adapter can opt into this private marker. Other
                // XHTML and EPUB documents retain their established collapsing.
                let preserve_whitespace = extraction.preserve_odt_whitespace
                    && descendant.parent().is_some_and(|parent| {
                        parent.has_tag_name("span")
                            && parent.attribute("data-primitive-odt-space") == Some("1")
                    });
                let flow_element = descendant
                    .parent()
                    .and_then(|parent| element_ids.get(&parent.id()).copied())
                    .ok_or("The chapter's text has no style element")?;
                flow_origins.text_node(
                    content.starts_with(char::is_whitespace),
                    flow_element,
                    &mut flow_budget,
                );
                if let Some(legacy) = &mut legacy {
                    for c in content.chars() {
                        let old = emit(&mut legacy.text, &mut legacy.spaces, c);
                        let before = text.len();
                        let current = if preserve_whitespace {
                            emit_preserved(&mut text, &mut spaces, c)
                        } else {
                            emit(&mut text, &mut spaces, c)
                        };
                        if preserve_whitespace {
                            flow_origins.literal_character(
                                c,
                                flow_element,
                                text.len(),
                                &mut flow_budget,
                            );
                        } else {
                            flow_origins.character(
                                c,
                                flow_element,
                                before,
                                text.len(),
                                &mut flow_budget,
                            );
                        }
                        if let (Some(old), Some(current)) = (old, current) {
                            let length = old.len().min(current.len());
                            legacy
                                .offsets
                                .record(old.end - length..old.end, current.end - length);
                        }
                    }
                    let group = ruby.partition_point(|draft| draft.source.end <= raw.start);
                    if let Some(draft) = ruby.get_mut(group)
                        && draft.source.contains(&raw.start)
                        && let Some(first) = text[start..].find(|c| c != ' ')
                    {
                        let range = draft.bytes.get_or_insert_with(|| start + first..text.len());
                        range.end = text.len();
                    }
                } else {
                    content.chars().for_each(|c| {
                        let before = text.len();
                        if preserve_whitespace {
                            emit_preserved(&mut text, &mut spaces, c);
                            flow_origins.literal_character(
                                c,
                                flow_element,
                                text.len(),
                                &mut flow_budget,
                            );
                        } else {
                            emit(&mut text, &mut spaces, c);
                            flow_origins.character(
                                c,
                                flow_element,
                                before,
                                text.len(),
                                &mut flow_budget,
                            );
                        }
                    });
                }
                let start = if held_space
                    && text.as_bytes().get(start) == Some(&b' ')
                    && start + 1 < text.len()
                    && styled_text
                        .last()
                        .is_some_and(|previous| previous.bytes.end == start)
                    && text_node_ranges
                        .last()
                        .is_some_and(|range| range.end == start)
                {
                    styled_text.last_mut().unwrap().bytes.end += 1;
                    text_node_ranges.last_mut().unwrap().end += 1;
                    if last_link.is_some()
                        && let Some(link) = links.last_mut()
                        && link.bytes.end == start
                    {
                        link.bytes.end += 1;
                    }
                    start + 1
                } else {
                    start
                };
                if start < text.len() {
                    text_node_ranges.push(start..text.len());
                    let element = descendant
                        .parent()
                        .and_then(|parent| element_ids.get(&parent.id()).copied())
                        .ok_or("The chapter's text has no style element")?;
                    if let Some(previous) = styled_text.last_mut()
                        && previous.element == element
                        && previous.preserve_whitespace == preserve_whitespace
                        && previous.bytes.end == start
                    {
                        previous.bytes.end = text.len();
                    } else {
                        styled_text.push(StyledText {
                            bytes: start..text.len(),
                            element,
                            language: languages[element],
                            hyphenation_language: languages[element]
                                .map(crate::TypographyLocale::publication),
                            preserve_whitespace,
                        });
                    }
                    #[cfg(test)]
                    emphasis.push((
                        start..text.len(),
                        Emphasis {
                            bold: descendant
                                .ancestors()
                                .any(|a| a.has_tag_name("strong") || a.has_tag_name("b")),
                            italic: descendant
                                .ancestors()
                                .any(|a| a.has_tag_name("em") || a.has_tag_name("i")),
                        },
                    ));
                    if let Some(anchor) = descendant
                        .ancestors()
                        .take_while(|a| *a != node)
                        .find(|a| a.has_tag_name("a") && a.attribute("href").is_some())
                    {
                        if last_link == Some(anchor.id()) {
                            links.last_mut().unwrap().bytes.end = text.len();
                        } else {
                            links.push(InlineLink {
                                #[cfg(feature = "kindle")]
                                note_reference: crate::footnotes::Reference::from_node(anchor),
                                element: element_ids[&anchor.id()],
                                bytes: start..text.len(),
                                href: anchor.attribute("href").unwrap().to_owned(),
                            });
                            last_link = Some(anchor.id());
                        }
                    } else {
                        last_link = None;
                    }
                }
            }
            while let Some(element) = flow_stack.pop() {
                flow_origins.boundary(text.len(), element, false, &mut flow_budget);
            }
            if text.is_empty() && images.is_empty() {
                // Keep whitespace-only preformatted candidates out of the
                // canonical source vector and navigation/legacy maps.
                if crate::parley_layout::RAW_LAYOUT_ENABLED
                    && raw_whitespace::is_native_preformatted(node.tag_name().name())
                    && let Some(raw_whitespace) =
                        raw_whitespace::capture(node, &text, &mut raw_only_budget, &element_ids)
                {
                    raw_only_blocks.push(Block {
                        table_cell: None,
                        key,
                        origin: 0,
                        text,
                        element: element_ids[&node.id()],
                        styled_text,
                        text_node_ranges: text_node_ranges.clone(),
                        raw_whitespace: Some(raw_whitespace),
                        flow_origins,
                        inline_whitespace_after: Box::default(),
                        inline_whitespace_after_complete: true,
                        pseudo_edges: Box::default(),
                        list_item: None,
                        #[cfg(test)]
                        emphasis,
                        links,
                        images,
                        direction: base_direction(node),
                        language: languages[element_ids[&node.id()]],
                        ruby: Vec::new(),
                        legacy: None,
                    });
                    continue;
                }
                // A rule has no text but paints a separator, often a scene break.
                // A styled empty box (a class or inline style on an empty div
                // or paragraph: a scene-break rule drawn as a border, a spacer
                // with a height) keeps its block so its box can be drawn, as in
                // CREngine; layout draws it only when its style gives it a box.
                let styled_empty_box = matches!(
                    node.tag_name().name().to_ascii_lowercase().as_str(),
                    "div" | "p"
                ) && (node.attribute("class").is_some_and(|class| !class.trim().is_empty())
                    || node.attribute("style").is_some_and(|style| !style.trim().is_empty()))
                    && !node.children().any(|child| child.is_element());
                let preserve_empty_block = elements[element_ids[&node.id()]]
                    .is_reader_fb2_empty_line()
                    || node.tag_name().name().eq_ignore_ascii_case("hr")
                    || styled_empty_box;
                if !preserve_empty_block {
                    continue;
                }
            }
            // A space between text and a picture that ends the paragraph
            // ("menclose: <math/>") was held for following text that never
            // came; write it out so the picture keeps its distance, as in
            // CREngine. It belongs to the last text run.
            if !text.is_empty()
                && !text.ends_with([' ', '\n'])
                && images.iter().any(|image| image.offset > text.len())
                && legacy.is_none()
            {
                let end = text.len();
                if let Some(run) = styled_text.last_mut().filter(|run| run.bytes.end == end)
                    && let Some(range) = text_node_ranges.last_mut().filter(|range| range.end == end)
                {
                    text.push(' ');
                    run.bytes.end += 1;
                    range.end += 1;
                }
            }
            for image in &mut images {
                image.offset = image.offset.min(text.len());
            }
            for (id, offset, owner) in ids {
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    fragments.entry(id.to_owned())
                {
                    fragment_owners.insert(id.to_owned(), owner);
                    entry.insert((key, offset.min(text.len())));
                }
            }
            if !text.is_empty() || !images.is_empty() {
                for parent in node.ancestors().skip(1) {
                    for id in fragment_ids(parent, &navigation_ids, &legacy_names, &xml_ids) {
                        if let std::collections::btree_map::Entry::Vacant(entry) =
                            fragments.entry(id.to_owned())
                        {
                            fragment_owners.insert(id.to_owned(), element_ids[&parent.id()]);
                            entry.insert((key, 0));
                        }
                    }
                }
            }
            let tag_end = xhtml[key..]
                .find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
                .ok_or("The chapter has an incomplete tag")?;
            insertions.push((key + tag_end, key));
            ruby_exclusions.extend(exclusions);
            let pseudo_edges = pseudo_edges.finish(text.len(), &mut pseudo_edges_remaining);
            let raw_whitespace =
                raw_whitespace::capture(node, &text, &mut raw_whitespace_budget, &element_ids);
            let (inline_whitespace_after, inline_whitespace_after_complete) =
                collapsible_whitespace_before_next_block(node, &element_ids);
            blocks.push(Block {
                table_cell: tables.containing(node),
                key,
                origin: if extraction.origins {
                    node.descendants()
                        .find_map(|part| node_origins.get(&part.id()).copied())
                        .ok_or("A chapter block has no publisher origin")?
                } else {
                    0
                },
                text,
                element: element_ids[&node.id()],
                styled_text,
                text_node_ranges,
                raw_whitespace,
                inline_whitespace_after: inline_whitespace_after.into_boxed_slice(),
                inline_whitespace_after_complete,
                flow_origins,
                pseudo_edges,
                list_item: list_items.block(node),
                #[cfg(test)]
                emphasis,
                links,
                images,
                direction: base_direction(node),
                language: languages[element_ids[&node.id()]],
                ruby: ruby
                    .into_iter()
                    .filter_map(|draft| {
                        Some(Ruby {
                            bytes: draft.bytes?,
                            annotation: draft.annotation,
                            language: languages[element_ids[&draft.annotation_node]],
                            element: element_ids[&draft.annotation_node],
                        })
                    })
                    .collect(),
                legacy: legacy.map(|mut legacy| {
                    legacy.offsets.len = legacy.text.len();
                    legacy.offsets
                }),
            });
        }
        let selected = blocks
            .iter()
            .map(|block| block.key)
            .collect::<BTreeSet<_>>();
        if body.descendants().any(|node| {
            let visible = may_be_illustration(node)
                || (node.is_text() && node.text().is_some_and(|text| !text.trim().is_empty()));
            visible
                && !hidden(node)
                && !node
                    .ancestors()
                    .any(|parent| selected.contains(&parent.range().start))
        }) {
            if anonymous_boxes.is_none()
                && let Some((normalized, starts)) = wrap_inline_runs(xhtml, body)
            {
                let mut parsed = Self::parse_document(
                    &normalized,
                    original_revision,
                    Some(&starts),
                    publication_language,
                    kindle_elements,
                    extraction,
                )?;
                parsed.normalized_xhtml = Some(normalized);
                return Ok(parsed);
            }
            return Err("The chapter's inline content could not be laid out".into());
        }
        // A named anchor between paragraphs has no visible glyph of its own. Move to the
        // next rendered block, or to the last visible character for a trailing anchor.
        for anchor in body.descendants().filter(Node::is_element) {
            if !element_ids.contains_key(&anchor.id()) {
                continue;
            }
            for id in fragment_ids(anchor, &navigation_ids, &legacy_names, &xml_ids) {
                if fragments.contains_key(id) {
                    continue;
                }
                let next = blocks.partition_point(|block| block.key < anchor.range().start);
                let position = blocks
                    .get(next)
                    .map(|block| (block.key, 0))
                    .or_else(|| blocks.last().map(|block| (block.key, block.text.len())));
                if let Some(position) = position {
                    fragments.insert(id.into(), position);
                    fragment_owners.insert(id.into(), element_ids[&anchor.id()]);
                }
            }
        }
        // Some publishers insert an intentionally blank side of a leaf. Preserve
        // its spine location while continuing to reject unrenderable artwork.
        if blocks.is_empty()
            && body.descendants().any(|node| {
                !hidden(node)
                    && matches!(
                        node.tag_name().name(),
                        "svg"
                            | "img"
                            | "object"
                            | "iframe"
                            | "canvas"
                            | "math"
                            | "video"
                            | "audio"
                            | "embed"
                    )
            })
        {
            return Err("The chapter has no supported reading content".into());
        }
        let legacy_revision = blocks
            .iter()
            .any(|block| block.legacy.is_some())
            .then_some(original_revision);
        let revision = if legacy_revision.is_some() {
            original_revision ^ RUBY_TEXT_MODEL
        } else {
            original_revision
        };
        let head_end = head
            .and_then(|node| {
                xhtml[node.range()]
                    .rfind("</")
                    .map(|offset| node.range().start + offset)
            })
            .unwrap_or(body.range().start);
        let mut source = Self {
            revision,
            original_input_sha256: None,
            legacy_revision,
            previous_mobi: BTreeMap::new(),
            numeric_history: Vec::new(),
            ruby_history: BTreeMap::new(),
            origins,
            element_origins,
            blocks,
            raw_only_blocks,
            fragments,
            fragment_owners,
            list_counters: list_items.counters,
            stylesheets,
            no_publisher_styles,
            stylesheet_media,
            table_cells: tables.by_element(&element_ids),
            elements,
            insertions,
            normalized_xhtml: None,
            ruby_exclusions,
            head_end,
        };
        source.resolve_hyphenation_languages(
            publication_language.map(crate::TypographyLocale::publication),
            !extraction.ignore_embedded_language,
        );
        Ok(source)
    }

    /// The DOM element that supplied the existing destination, not the element
    /// of a later paragraph chosen for an empty anchor's canonical position.
    /// This permits CSS-hidden-target checks without changing saved tuples.
    pub(crate) fn fragment_owner(&self, id: &str) -> Option<usize> {
        self.fragment_owners.get(id).copied()
    }

    pub(crate) fn matches_input(&self, xhtml: &str) -> bool {
        self.original_input_sha256.is_some_and(|expected| {
            expected.as_slice()
                == ring::digest::digest(&ring::digest::SHA256, xhtml.as_bytes()).as_ref()
        })
    }

    /// Legacy MOBI block keys were byte offsets in the image/link-stripped XHTML.
    /// Retain them only when every historical text block matches in order; this
    /// also disambiguates repeated paragraphs without matching on quotations.
    pub(crate) fn accept_previous_mobi(&mut self, xml: &str) -> Result<()> {
        let previous = Self::parse(xml)?;
        let with_images = previous.blocks.iter().any(|block| !block.images.is_empty());
        let relevant =
            |block: &&Block| !block.text.is_empty() || (with_images && !block.images.is_empty());
        let mut current = self.blocks.iter().filter(relevant);
        let mut keys = BTreeMap::new();
        for old in previous.blocks.iter().filter(relevant) {
            let Some(now) = current.next() else {
                return Ok(());
            };
            if old.text != now.text
                || with_images
                    && !old
                        .images
                        .iter()
                        .map(|im| (&im.href, im.offset))
                        .eq(now.images.iter().map(|im| (&im.href, im.offset)))
            {
                return Ok(());
            }
            keys.insert(old.key, now.key);
        }
        if current.next().is_none() {
            for history in previous.numeric_history {
                for revision in history.revisions() {
                    self.previous_mobi.insert(revision, keys.clone());
                }
                self.numeric_history.push(history.remap(&keys));
            }
            self.previous_mobi.insert(previous.revision, keys);
        }
        Ok(())
    }
    pub(crate) fn current_key(&self, key: usize, revision: u64) -> Option<usize> {
        if let Some(keys) = self.previous_mobi.get(&revision)
            && revision != self.revision
        {
            return keys.get(&key).copied();
        }
        Some(key)
    }
    pub(crate) fn project_offset(
        &self,
        block: &Block,
        revision: u64,
        offset: usize,
    ) -> Option<usize> {
        let current = if revision == self.revision {
            offset
        } else if let Some(history) = self.numeric_history.iter().find(|h| h.accepts(revision)) {
            history.project(block, revision, offset)?
        } else if self.previous_mobi.contains_key(&revision) {
            offset
        } else if let Some(history) = self.ruby_history.get(&revision) {
            history.get(&block.key)?.project(offset, block.text.len())?
        } else if self.legacy_revision == Some(revision) {
            match &block.legacy {
                Some(legacy) => legacy.project(offset, block.text.len())?,
                None => offset,
            }
        } else {
            return None;
        };
        block.text.is_char_boundary(current).then_some(current)
    }

    pub fn with_styles(&self, xhtml: &str, stylesheet: &str) -> String {
        let xhtml = self.normalized_xhtml.as_deref().unwrap_or(xhtml);
        let mut html = String::new();
        html.push_str(&xhtml[..self.head_end]);
        html.push_str("<style>");
        html.push_str(stylesheet);
        html.push_str("</style>");
        let mut cursor = self.head_end;
        let mut exclusions = self.ruby_exclusions.iter().peekable();
        for &(offset, key) in &self.insertions {
            use std::fmt::Write;
            while let Some(span) = exclusions.next_if(|span| span.end <= offset) {
                html.push_str(&xhtml[cursor..span.start]);
                cursor = span.end;
            }
            html.push_str(&xhtml[cursor..offset]);
            write!(html, " {SOURCE_ATTRIBUTE}=\"{key}\"").unwrap();
            cursor = offset;
        }
        for span in exclusions {
            html.push_str(&xhtml[cursor..span.start]);
            cursor = span.end;
        }
        html.push_str(&xhtml[cursor..]);
        html
    }
}

fn identity_offsets(len: usize) -> LegacyOffsets {
    LegacyOffsets {
        len,
        runs: (len > 0)
            .then_some(OffsetRun {
                old: 0..len,
                current: 0..len,
            })
            .into_iter()
            .collect(),
    }
}

// XHTML permits inline runs alongside block children. Give each such run a
// layout box in place so its text, images and links stay in document order.
// The same normalized source feeds both layout engines and every anchor.
fn wrap_inline_runs(xhtml: &str, body: Node<'_, '_>) -> Option<(String, Vec<usize>)> {
    let mut parents = std::collections::HashSet::new();
    for block in body
        .descendants()
        .filter(|node| (is_block(*node) || node.has_tag_name("table")) && !hidden(*node))
    {
        for parent in block.ancestors().skip(1) {
            if !parents.insert(parent.id()) || parent == body {
                break;
            }
        }
    }
    let mut ranges = Vec::new();
    for parent in body
        .descendants()
        .filter(|node| parents.contains(&node.id()))
    {
        let mut pending: Option<Range<usize>> = None;
        let mut visible = false;
        for child in parent.children() {
            if is_block(child) || child.has_tag_name("table") || parents.contains(&child.id()) {
                if let Some(run) = pending.take()
                    && visible
                {
                    ranges.push(run);
                }
                visible = false;
                continue;
            }
            let bounds = child.range();
            pending.get_or_insert(bounds.clone()).end = bounds.end;
            visible |= child.descendants().any(|node| {
                !hidden(node)
                    && (may_be_illustration(node)
                        || node.has_tag_name("br")
                        || node.is_text()
                            && node.text().is_some_and(|text| !text.trim().is_empty()))
            });
        }
        if let Some(run) = pending
            && visible
        {
            ranges.push(run);
        }
    }
    if ranges.is_empty() {
        return None;
    }
    ranges.sort_unstable_by_key(|range| range.start);
    let mut normalized = String::with_capacity(xhtml.len() + 11 * ranges.len());
    let mut starts = Vec::with_capacity(ranges.len());
    let mut cursor = 0;
    for run in ranges {
        normalized.push_str(&xhtml[cursor..run.start]);
        starts.push(normalized.len());
        normalized.push_str("<div>");
        normalized.push_str(&xhtml[run.clone()]);
        normalized.push_str("</div>");
        cursor = run.end;
    }
    normalized.push_str(&xhtml[cursor..]);
    Some((normalized, starts))
}

fn is_block(node: Node<'_, '_>) -> bool {
    // MathML and SVG elements share some names with book elements (MathML's
    // `<annotation>` with FictionBook's): inside a formula or a drawing they
    // are never text blocks. A `<semantics>` formula with a TeX annotation
    // otherwise split its paragraph and the chapter failed to lay out.
    node.is_element()
        && !matches!(
            node.tag_name().namespace(),
            Some("http://www.w3.org/1998/Math/MathML" | "http://www.w3.org/2000/svg")
        )
        && is_block_tag(node.tag_name().name())
}

fn collapsible_whitespace_before_next_block(
    node: Node<'_, '_>,
    element_ids: &HashMap<NodeId, usize>,
) -> (Vec<usize>, bool) {
    fn collect_until_content(
        node: Node<'_, '_>,
        element_ids: &HashMap<NodeId, usize>,
        owners: &mut Vec<usize>,
        complete: &mut bool,
        depth: usize,
        visited: &mut usize,
    ) -> bool {
        if depth >= MAX_INLINE_WHITESPACE_SCAN_DEPTH || *visited >= MAX_INLINE_WHITESPACE_SCAN_NODES
        {
            *complete = false;
            return false;
        }
        *visited += 1;
        if hidden(node) {
            return true;
        }
        if is_block(node)
            || node.is_element() && (node.has_tag_name("br") || may_be_illustration(node))
        {
            return false;
        }
        if node.is_text() {
            let Some(text) = node.text() else {
                return true;
            };
            if text.is_empty() {
                return true;
            }
            if !text
                .chars()
                .all(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{c}'))
            {
                return false;
            }
            let Some(owner) = node
                .parent()
                .and_then(|parent| element_ids.get(&parent.id()).copied())
            else {
                *complete = false;
                return true;
            };
            if owners.contains(&owner) {
                return true;
            }
            if owners.len() == MAX_INLINE_WHITESPACE_OWNERS {
                *complete = false;
                return false;
            }
            owners.push(owner);
            return true;
        }
        for child in node.children() {
            if !collect_until_content(child, element_ids, owners, complete, depth + 1, visited) {
                return false;
            }
        }
        true
    }

    let mut owners = Vec::new();
    let mut complete = true;
    let mut current = node;
    let mut visited = 0;
    loop {
        let mut reached_boundary = false;
        for sibling in current.next_siblings().skip(1) {
            if !collect_until_content(
                sibling,
                element_ids,
                &mut owners,
                &mut complete,
                0,
                &mut visited,
            ) {
                reached_boundary = true;
                break;
            }
        }
        if reached_boundary || !complete {
            break;
        }
        let Some(parent) = current.parent() else {
            break;
        };
        current = parent;
    }
    (owners, complete)
}

pub(crate) fn is_block_tag(tag: &str) -> bool {
    // Keep the text-bearing block elements registered by CRE's fb2def.h.
    // CRE's XS_TAG1T/XS_TAG2T entries default to css_d_block; these tags also
    // need source block boundaries before the style/layout pass runs.
    matches!(
        tag,
        "body"
            | "address"
            | "article"
            | "section"
            | "div"
            | "aside"
            | "button"
            | "book-name"
            | "book-title"
            | "canvas"
            | "center"
            | "city"
            | "custom-info"
            | "datalist"
            | "details"
            | "dialog"
            | "dir"
            | "dl"
            | "p"
            | "li"
            | "dd"
            | "dt"
            | "email"
            | "fieldset"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
            | "figure"
            | "figcaption"
            | "footer"
            | "form"
            | "frame"
            | "frameset"
            | "header"
            | "hgroup"
            | "history"
            | "home-page"
            | "id"
            | "iframe"
            | "isbn"
            | "keywords"
            | "lang"
            | "legend"
            | "main"
            | "map"
            | "marquee"
            | "menu"
            | "multicol"
            | "nav"
            | "nickname"
            | "noembed"
            | "noframes"
            | "noscript"
            | "ol"
            | "optgroup"
            | "output"
            | "program-used"
            | "pre"
            | "publisher"
            | "search"
            | "select"
            | "sequence"
            | "src-lang"
            | "src-ocr"
            | "src-url"
            | "summary"
            | "template"
            | "td"
            | "th"
            | "ul"
            | "version"
            | "video"
            | "year"
            // CRE registers these text-bearing elements as block/preformatted.
            | "listing"
            | "plaintext"
            | "textarea"
            | "xmp"
            // CRE's classic reading sheets treat these semantic book elements
            // as independent blocks even when they appear in imported HTML.
            | "title"
            | "subtitle"
            | "annotation"
            | "poem"
            | "stanza"
            | "epigraph"
            // `cite` is not here: CRE's fb2def.h defines it inline
            // (`XS_TAG1I( cite )`, inline in HTML), and only fb2.css makes
            // FictionBook's block quote a block.
            | "v"
            | "text-author"
            | "date"
            | "hr"
    )
}

fn content_language(node: Node<'_, '_>, inherited: Option<Language>) -> Option<Language> {
    match language_attribute(node) {
        Some(tag) if tag.len() <= MAX_LANGUAGE_BYTES => {
            crate::TypographyLocale::parse(tag).map(crate::TypographyLocale::shaping_language)
        }
        Some(_) => None,
        None => inherited,
    }
}

/// An element's language tag. An empty tag (`lang=""`, common in Calibre
/// output) counts as absent, as in CREngine: the element keeps the inherited
/// or publication language instead of losing it.
fn language_attribute<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    let present = |tag: &&str| !tag.trim().is_empty();
    node.attribute((XML_NAMESPACE, "lang"))
        .filter(present)
        .or_else(|| node.attribute("lang").filter(present))
}

fn base_direction(node: Node<'_, '_>) -> BaseDirection {
    node.ancestors()
        .filter_map(|ancestor| ancestor.attribute("dir"))
        .find_map(parse_direction)
        .unwrap_or_default()
}

fn parse_direction(direction: &str) -> Option<BaseDirection> {
    if direction.eq_ignore_ascii_case("ltr") {
        Some(BaseDirection::Ltr)
    } else if direction.eq_ignore_ascii_case("rtl") {
        Some(BaseDirection::Rtl)
    } else if direction.eq_ignore_ascii_case("auto") {
        Some(BaseDirection::Auto)
    } else {
        None
    }
}

fn may_be_illustration(node: Node<'_, '_>) -> bool {
    node.has_tag_name("img") && node.has_attribute("src")
        || node.has_tag_name(("http://www.w3.org/2000/svg", "svg"))
        || is_mathml_root(node)
}

fn is_mathml_root(node: Node<'_, '_>) -> bool {
    node.is_element()
        && node.tag_name().name() == "math"
        && node
            .tag_name()
            .namespace()
            .is_none_or(|namespace| namespace == "http://www.w3.org/1998/Math/MathML")
}

// Common EPUB cover pages fit a single archive image to an SVG viewport. Keep
// the wrapper atomic so SVG metadata never becomes selectable reading text.
pub(crate) fn illustration_href<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    if node.has_tag_name("img") {
        return node.attribute("src");
    }
    if !node.has_tag_name(("http://www.w3.org/2000/svg", "svg")) {
        return None;
    }
    let mut artwork = node.children().filter(|child| {
        child.is_element() && !child.has_tag_name("title") && !child.has_tag_name("desc")
    });
    let image = artwork.next()?;
    if !image.has_tag_name(("http://www.w3.org/2000/svg", "image"))
        || artwork.next().is_some()
        || ["transform", "x", "y", "opacity", "preserveAspectRatio"]
            .iter()
            .any(|attr| image.has_attribute(*attr))
    {
        return None;
    }
    image
        .attribute("href")
        .or_else(|| image.attribute(("http://www.w3.org/1999/xlink", "href")))
}

fn hidden(node: Node<'_, '_>) -> bool {
    node.ancestors().any(hidden_element)
}

fn hidden_element(node: Node<'_, '_>) -> bool {
    node.parent_element()
        .is_some_and(|parent| parent.has_tag_name("svg"))
        || node.is_element()
            && (matches!(
                node.tag_name().name(),
                // CRE keeps <noscript> fallback content visible when scripts
                // are unavailable; scripts, styles and templates are source-only.
                "script" | "style" | "template"
            ) || node.has_attribute("hidden")
                && !matches!(
                    node.tag_name().name(),
                    "colgroup" | "col" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td"
                ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cre_registered_text_elements_have_native_block_source_boundaries() {
        for tag in [
            "address",
            "article",
            "aside",
            "blockquote",
            "book-name",
            "book-title",
            "button",
            "canvas",
            "center",
            "city",
            "custom-info",
            "datalist",
            "details",
            "dialog",
            "dir",
            "div",
            "dl",
            "dd",
            "dt",
            "email",
            "fieldset",
            "figcaption",
            "figure",
            "footer",
            "form",
            "frame",
            "frameset",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "header",
            "hgroup",
            "history",
            "home-page",
            "hr",
            "id",
            "iframe",
            "isbn",
            "keywords",
            "lang",
            "legend",
            "listing",
            "main",
            "map",
            "marquee",
            "menu",
            "multicol",
            "nav",
            "nickname",
            "noembed",
            "noframes",
            "noscript",
            "ol",
            "optgroup",
            "output",
            "p",
            "plaintext",
            "pre",
            "program-used",
            "publisher",
            "search",
            "section",
            "select",
            "sequence",
            "src-lang",
            "src-ocr",
            "src-url",
            "summary",
            "template",
            "textarea",
            "title",
            "subtitle",
            "annotation",
            "poem",
            "stanza",
            "epigraph",
            "v",
            "text-author",
            "date",
            "ul",
            "version",
            "video",
            "xmp",
            "year",
        ] {
            assert!(is_block_tag(tag), "CRE block tag {tag} was not recognized");
            assert_eq!(
                crate::book_style::flow::Display::native(tag),
                crate::book_style::flow::Display::Block,
                "CRE block tag {tag} must receive its native display"
            );
        }

        let source = Source::parse(
            "<html><body><main id='main'>Main text</main><center id='center'>Centered text</center><output id='output'>Output text</output><noscript id='fallback'>Fallback text</noscript></body></html>",
        )
        .unwrap();
        for id in ["main", "center", "output", "fallback"] {
            let owner = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            assert!(
                source.blocks.iter().any(|block| block.element == owner),
                "{id} must own a separate source block"
            );
        }
        assert!(
            source
                .blocks
                .iter()
                .any(|block| block.text == "Fallback text")
        );
    }

    #[test]
    fn cre_native_preformatted_tags_keep_a_raw_whitespace_projection() {
        for tag in ["pre", "listing", "plaintext", "textarea", "xmp"] {
            let markup = format!(
                "<html><body><{tag} id='sample'>first    line\nsecond line</{tag}></body></html>"
            );
            let source = Source::parse(&markup).unwrap();
            let owner = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some("sample"))
                .unwrap();
            let block = source
                .blocks
                .iter()
                .find(|block| block.element == owner)
                .unwrap();
            assert!(block.raw_whitespace.is_some(), "{tag}");
            let raw = block
                .raw_whitespace
                .as_ref()
                .unwrap()
                .bind(&block.text)
                .unwrap();
            assert!(raw.raw().contains("    line\nsecond"), "{tag}");
        }
    }

    #[test]
    fn soft_txt_breaks_keep_source_revision_block_and_byte_offsets() {
        let xhtml = "<html><body><p>Harbor line<br />break here</p></body></html>";
        let original = Source::parse(xhtml).unwrap();
        let softened = Source::parse_with_typography_and_ruby_and_soft_breaks(
            xhtml,
            None,
            true,
            &BTreeSet::new(),
            true,
            true,
        )
        .unwrap();

        assert_eq!(original.revision, softened.revision);
        assert_eq!(original.blocks.len(), softened.blocks.len());
        assert_eq!(original.blocks[0].key, softened.blocks[0].key);
        assert_eq!(original.blocks[0].text, "Harbor line\nbreak here");
        assert_eq!(softened.blocks[0].text, "Harbor line break here");
        assert_eq!(original.blocks[0].text.len(), softened.blocks[0].text.len());
        assert_eq!(
            original.blocks[0].text.find("break"),
            softened.blocks[0].text.find("break")
        );
    }

    #[test]
    fn soft_txt_breaks_preserve_blank_line_paragraph_boundaries() {
        let xhtml = "<html><body><p>Wrapped<br/>line</p><p>Next paragraph</p></body></html>";
        let original = Source::parse(xhtml).unwrap();
        let softened = Source::parse_with_typography_and_ruby_and_soft_breaks(
            xhtml,
            None,
            true,
            &BTreeSet::new(),
            true,
            true,
        )
        .unwrap();

        assert_eq!(softened.revision, original.revision);
        assert_eq!(softened.blocks.len(), 2);
        assert_eq!(softened.blocks[0].text, "Wrapped line");
        assert_eq!(softened.blocks[1].text, "Next paragraph");
        assert_eq!(softened.blocks[0].text.len(), original.blocks[0].text.len());
        assert_eq!(softened.blocks[1].text, original.blocks[1].text);
    }

    #[test]
    fn presentation_mathml_becomes_one_inline_formula_not_duplicate_token_text() {
        let source = Source::parse(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Before
                <math xmlns="http://www.w3.org/1998/Math/MathML">
                    <mfrac><msup><mi>x</mi><mn>2</mn></msup><mn>3</mn></mfrac>
                </math> after.</p></body></html>"#,
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 1);
        assert_eq!(source.blocks[0].text.trim(), "Before after.");
        assert_eq!(source.blocks[0].images.len(), 1);
        let formula = &source.blocks[0].images[0];
        assert!(formula.href.starts_with("reader-mathml:"));
        assert!(
            formula
                .mathml
                .as_deref()
                .is_some_and(|xml| xml.contains("<mfrac>"))
        );
        assert_eq!(formula.label, "x ^ 2 / 3");
    }

    #[test]
    fn soft_txt_breaks_keep_detected_indented_paragraph_starts_hard() {
        let xhtml = "<html><body><p>First<br/>continuation<br/>Second</p></body></html>";
        let original = Source::parse(xhtml).unwrap();
        let softened = Source::parse_with_typography_and_ruby_and_text_layout(
            xhtml,
            None,
            true,
            &BTreeSet::new(),
            true,
            true,
            &BTreeSet::from([1]),
        )
        .unwrap();

        assert_eq!(softened.revision, original.revision);
        assert_eq!(softened.blocks[0].text, "First continuation\nSecond");
        assert_eq!(softened.blocks[0].text.len(), original.blocks[0].text.len());
        let indent_at = softened.blocks[0].text.find('\n').unwrap() + 1;
        assert!(softened.blocks[0].pseudo_edges.iter().any(|edge| {
            edge.at == indent_at && matches!(edge.side, crate::book_style::pseudo::Side::Before)
        }));
        assert!(
            softened
                .stylesheets
                .iter()
                .any(|sheet| matches!(sheet, Stylesheet::ReaderTxtAutoLayout))
        );
    }

    #[test]
    fn standalone_empty_anchors_reach_visible_paragraphs_and_the_chapter_end() {
        let source = Source::parse("<html><body><p>North.</p><p id='marker'><a id='middle'/></p><a id='before'/><p>South.</p><a id='end'/></body></html>").unwrap();
        assert_eq!(source.fragments["middle"], (source.blocks[1].key, 0));
        assert_eq!(source.fragments["before"], (source.blocks[1].key, 0));
        assert_eq!(source.fragments["marker"], (source.blocks[1].key, 0));
        assert_eq!(
            source.fragments["end"],
            (source.blocks[1].key, "South.".len())
        );
    }

    #[test]
    fn reader_fb2_empty_line_is_a_preserved_empty_layout_block() {
        let source = Source::parse(
            r#"<html><body><p>Above.</p><p class="reader-fb2-empty-line"></p><p>Below.</p></body></html>"#,
        )
        .unwrap();

        assert_eq!(
            source
                .blocks
                .iter()
                .map(|block| block.text.as_str())
                .collect::<Vec<_>>(),
            ["Above.", "", "Below."]
        );
    }

    #[test]
    fn normalizes_mixed_text_and_images_without_losing_document_order_or_markup() {
        let xml = r##"<html><head></head><body><div id="group">Before <a href="#last">jump</a>.
          <p>Nested paragraph.</p><img src="photo.jpg"/><section><p>Middle.</p>
          Trailing <em id="last">words.</em></section>End.</div></body></html>"##;
        let source = Source::parse(xml).unwrap();
        assert_eq!(
            source
                .blocks
                .iter()
                .map(|b| b.text.as_str())
                .collect::<Vec<_>>(),
            [
                "Before jump.",
                "Nested paragraph.",
                "",
                "Middle.",
                "Trailing words.",
                "End."
            ]
        );
        assert_eq!(source.blocks[2].images[0].href, "photo.jpg");
        assert_eq!(source.blocks[0].links[0].href, "#last");
        assert_eq!(source.fragments["group"], (source.blocks[0].key, 0));
        assert_eq!(
            source.fragments["last"],
            (source.blocks[4].key, "Trailing ".len())
        );
        assert_eq!(source.revision, crate::revision(xml));
        let annotated = source.with_styles(xml, "body{color:black}");
        let dom = Document::parse(&annotated).unwrap();
        assert_eq!(
            dom.descendants()
                .filter(|node| node.has_attribute(SOURCE_ATTRIBUTE))
                .count(),
            6
        );
        assert!(
            Source::parse("<html><body><p>Single.</p></body></html>")
                .unwrap()
                .normalized_xhtml
                .is_none()
        );
    }

    #[test]
    fn page_sized_svg_covers_fit_the_page_and_sized_ones_keep_their_size() {
        let cover = |size: &str| {
            Source::parse(&format!(
                r#"<html><body><div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" {size} viewBox="0 0 600 900"><image width="600" height="900" xlink:href="cover.jpg"/></svg></div></body></html>"#
            ))
            .unwrap()
            .blocks[0]
                .images[0]
                .fit_page
        };
        assert!(cover(r#"width="100%" height="100%""#));
        assert!(cover(""));
        assert!(!cover(r#"width="300" height="450""#));
        let img = Source::parse(r#"<html><body><p><img src="a.png"/></p></body></html>"#).unwrap();
        assert!(!img.blocks[0].images[0].fit_page);
    }

    #[test]
    fn svg_image_wrappers_support_href_and_xlink_and_preserve_intentional_blank_pages() {
        for attr in ["href", "xlink:href"] {
            let xml = format!(
                r#"<html><body id="outer"><div><svg xmlns="http://www.w3.org/2000/svg"
                xmlns:xlink="http://www.w3.org/1999/xlink"><title>Cover description</title>
                <image {attr}="../images/art.jpg"/></svg></div></body></html>"#
            );
            let source = Source::parse(&xml).unwrap();
            assert_eq!(source.blocks.len(), 1);
            assert!(source.blocks[0].text.is_empty());
            assert_eq!(source.blocks[0].images[0].href, "../images/art.jpg");
            assert_eq!(source.fragments["outer"], (source.blocks[0].key, 0));
        }
        assert!(
            Source::parse("<html><body><div><p>  </p></div></body></html>")
                .unwrap()
                .blocks
                .is_empty()
        );
        assert!(
            Source::parse(
                r#"<html><body><svg xmlns="http://www.w3.org/2000/svg"><foreignObject/></svg></body></html>"#
            )
            .is_err()
        );
    }

    #[test]
    fn inherits_publisher_language_and_direction_with_inline_resets() {
        let xhtml = r#"<html xml:lang="zh-hant-TW" dir="RTL"><body><section>
            <p>Here <span lang="en-us"><em>English</em></span> <span xml:lang="">unknown</span> <span lang="bad tag">invalid</span>.</p>
            <p dir="lTr" id="later">Later.</p><p dir="auto">Automatic.</p>
            <p dir="invalid">Inherited.</p><p><ruby>字<rt xml:lang="ja">じ</rt></ruby></p>
            </section></body></html>"#;
        let source = Source::parse(xhtml).unwrap();
        let first = &source.blocks[0];
        assert_eq!(first.text, "Here English unknown invalid.");
        let locale = |word: &str| {
            let byte = first.text.find(word).unwrap();
            first
                .styled_text
                .iter()
                .find(|run| run.bytes.contains(&byte))
                .unwrap()
                .language
        };
        assert_eq!(first.language.unwrap().as_str(), "zh-Hant-TW");
        assert_eq!(locale("English").unwrap().as_str(), "en-US");
        // An empty tag is ignored, as in CREngine (`textlang.cpp`): it inherits.
        assert_eq!(locale("unknown").unwrap().as_str(), "zh-Hant-TW");
        assert_eq!(locale("invalid"), None);
        assert_eq!(first.direction, BaseDirection::Rtl);
        assert_eq!(source.blocks[1].direction, BaseDirection::Ltr);
        assert_eq!(source.blocks[2].direction, BaseDirection::Auto);
        assert_eq!(source.blocks[3].direction, BaseDirection::Rtl);
        assert_eq!(source.blocks[4].ruby[0].language.unwrap().as_str(), "ja");
        assert_eq!(source.fragments["later"], (source.blocks[1].key, 0));
    }

    #[test]
    fn an_empty_root_language_keeps_the_publication_language() {
        // Calibre conversions (corpus books 031, 063) write
        // `<html lang="" xml:lang="">`; KOReader keeps the book's language and
        // hyphenates, Reader read "no language" (2026-12-20).
        let xhtml = r#"<html lang="" xml:lang=""><body><p>Text.</p></body></html>"#;
        let english = Language::parse("en").ok();
        let mut source = Source::parse_with_language(xhtml, english.clone()).unwrap();
        assert_eq!(source.blocks[0].language.unwrap().as_str(), "en");
        source.resolve_hyphenation_languages(crate::TypographyLocale::parse("en"), true);
        assert_eq!(
            source.blocks[0].styled_text[0]
                .hyphenation_language
                .map(|locale| locale.as_str().to_owned()),
            Some("en".to_owned())
        );
    }

    #[test]
    fn ruby_projects_legacy_utf8_offsets_and_preserves_other_blocks() {
        let xhtml = "<html><body><p>A <ruby>日<rp>(</rp><rt>にち</rt><rp>)</rp>本<rt>ほん</rt></ruby> Z</p><p>Another paragraph.</p></body></html>";
        let source = Source::parse(xhtml).unwrap();
        let inline =
            Source::parse_with_typography_and_ruby(xhtml, None, true, &BTreeSet::new(), false)
                .unwrap();
        let old = crate::revision(xhtml);
        assert_ne!(old, source.revision);
        let block = &source.blocks[0];
        assert_eq!(block.text, "A 日本 Z");
        assert_eq!(&block.text[block.ruby[0].bytes.clone()], "日");
        assert_eq!(&block.text[block.ruby[1].bytes.clone()], "本");
        assert_eq!(block.ruby[1].annotation, "ほん");
        let legacy_text = "A 日(にち)本ほん Z";
        assert_eq!(inline.blocks[0].text, legacy_text);
        assert!(inline.blocks[0].ruby.is_empty());
        assert_ne!(inline.revision, source.revision);
        assert_eq!(
            inline.project_offset(
                &inline.blocks[0],
                source.revision,
                block.text.find("本").unwrap()
            ),
            legacy_text.find("本")
        );
        assert_eq!(
            source.project_offset(block, inline.revision, legacy_text.find("にち").unwrap()),
            Some(block.text.find("日").unwrap() + "日".len())
        );
        assert_eq!(
            source.project_offset(&source.blocks[1], inline.revision, 8),
            Some(8),
            "ruby model changes keep ordinary paragraphs addressable"
        );
        assert_eq!(
            inline.project_offset(&inline.blocks[1], source.revision, 8),
            Some(8),
            "the reverse model change keeps ordinary paragraphs addressable"
        );
        for word in ["日", "本", "Z"] {
            assert_eq!(
                source.project_offset(block, old, legacy_text.find(word).unwrap()),
                block.text.find(word)
            );
        }
        assert_eq!(
            source.project_offset(block, old, legacy_text.len()),
            Some(block.text.len())
        );
        assert_eq!(
            source.project_offset(block, old, legacy_text.len() + 1),
            None
        );
        assert_eq!(source.project_offset(&source.blocks[1], old, 8), Some(8));
        assert!(source.with_styles(xhtml, "").contains("<ruby>日本</ruby>"));

        let unsupported =
            "<html><body><p><ruby><rt>Missing base</rt></ruby> remains.</p></body></html>";
        let source = Source::parse(unsupported).unwrap();
        assert_eq!(source.revision, crate::revision(unsupported));
        assert!(source.blocks[0].ruby.is_empty());
        assert_eq!(source.blocks[0].text, "Missing base remains.");
    }
}
