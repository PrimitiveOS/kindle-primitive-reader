//! Bounded, source-preserving preparation for foreign EPUB and FB3 note references.
//!
//! This module only prepares candidates. It does not add visual page bands;
//! a consumer must first verify the actual styles and route every paint and
//! interaction through the retained foreign chapter and source.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use crate::{
    Anchor, Line, Settings,
    book_style::{BookStyle, WritingMode, flow::Display},
    epub::Book,
    flow_view::ChapterFlow,
    parley_layout::ParleyChapter,
    source::Source,
    user_hyphenation,
    user_styles::Snapshot,
};
use parley::FontContext;

use super::Reference;

const MAX_REFERENCES: usize = 128;
// Bound unique targets attempted, not only successfully laid-out notes. A
// malformed note must not let a page build append an unbounded set of
// temporary chapters before the successful-note limit is reached.
const MAX_NOTE_TARGETS: usize = 8;
// Foreign preparation runs during foreground layout. Keep the target much
// smaller than the ordinary chapter ceiling; larger chapters remain links.
const MAX_CHAPTER_BYTES: usize = 64 * 1024;
const MAX_TOTAL_CHAPTER_BYTES: usize = 128 * 1024;
const MAX_CHAPTER_TAGS: usize = 1024;
const MAX_NOTE_BYTES: usize = 8192;
const MAX_NOTE_BLOCKS: usize = 32;
const MAX_NOTE_ELEMENTS: usize = 256;
const MAX_NOTE_LINKS: usize = 128;
const MAX_NOTE_IMAGES: usize = 4;
const MAX_NOTE_IMAGE_BYTES: usize = 512 * 1024;
const MAX_NOTE_RUBY: usize = 32;
const MAX_NOTE_RUBY_BYTES: usize = 2048;
const MAX_ANCESTORS: usize = 64;

/// An original host-chapter link pointing to one prepared foreign note.
pub(crate) struct Link {
    pub(crate) host_block: usize,
    pub(crate) bytes: Range<usize>,
    pub(crate) note: usize,
}

/// The actual target chapter and Source. Blocks use canonical source keys;
/// foreign anchors must use `book`, `chapter`, and `source.revision`.
pub(crate) struct Note {
    pub(crate) book: u64,
    pub(crate) chapter: String,
    pub(crate) id: String,
    pub(crate) root: usize,
    pub(crate) source: Source,
    pub(crate) blocks: Vec<usize>,
    shaping_language: Option<parley::Language>,
    hyphenation_language: Option<crate::TypographyLocale>,
    respect_embedded: bool,
}

pub(crate) struct Plan {
    pub(crate) notes: Vec<Note>,
    pub(crate) links: Vec<Link>,
}

/// An isolated complete note layout. This is still not a page band; callers
/// must prove page placement and route interaction to the retained Source.
pub(crate) struct Layout {
    pub(crate) note: Note,
    pub(crate) renderer: ParleyChapter,
    pub(crate) flow: ChapterFlow,
    pub(crate) lines: Vec<Line>,
    pub(crate) settings: Settings,
    pub(crate) extent: f32,
    pub(crate) root_scale: f32,
    pub(crate) separator_on_right: bool,
}

/// A single foreign note copied into blank space on an existing body page.
/// It does not change host page ranges, page count or progress anchors.
#[derive(Clone, Copy)]
struct Placement {
    page: usize,
    y: u32,
    clear_from: u32,
    separator: Option<(u32, bool)>,
}

pub(crate) struct Band {
    pub(crate) layout: Layout,
    rows: u32,
    placements: Vec<Placement>,
}

impl Band {
    pub(crate) fn unplaced(layout: Layout) -> Self {
        let rows = layout.extent.ceil() as u32;
        Self {
            layout,
            rows,
            placements: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn new(page: usize, layout: Layout, host: &[u8]) -> Option<Self> {
        let mut band = Self::unplaced(layout);
        let y = band.layout.settings.text_height().checked_sub(band.rows)?;
        let gap = (band.layout.settings.font_size.ceil() as u32 / 3).max(1);
        let separator = y.checked_sub(gap)?;
        if !Self::page_blank(band.layout.settings, separator, host) {
            return None;
        }
        band.place(page, y, separator, Some(band.layout.separator_on_right));
        Some(band)
    }

    pub(crate) fn rows(&self) -> u32 {
        self.rows
    }

    pub(crate) fn rtl_lines(&self) -> usize {
        let blocks = self.layout.renderer.pagination_rtl_blocks();
        self.layout
            .lines
            .iter()
            .filter(|line| blocks.contains(&line.block))
            .count()
    }

    pub(crate) fn line_count(&self) -> usize {
        self.layout.lines.len()
    }

    /// The complete stack, separator included, may cover only blank host pixels.
    pub(crate) fn page_blank(settings: Settings, clear_from: u32, pixels: &[u8]) -> bool {
        let width = settings.width as usize;
        let Some(total) = width.checked_mul(settings.height as usize) else {
            return false;
        };
        if pixels.len() != total || clear_from > settings.text_height() {
            return false;
        }
        let first = (settings.top_margin() + clear_from) as usize * width;
        let end = (settings.top_margin() + settings.text_height()) as usize * width;
        pixels
            .get(first..end)
            .is_some_and(|rows| rows.iter().all(|&pixel| pixel == 255))
    }

    /// Positions are planned together for the whole page before being installed.
    pub(crate) fn place(&mut self, page: usize, y: u32, clear_from: u32, separator: Option<bool>) {
        self.placements.retain(|placement| placement.page != page);
        self.placements.push(Placement {
            page,
            y,
            clear_from,
            separator: separator.map(|right| (clear_from, right)),
        });
    }

    #[cfg(test)]
    pub(crate) fn add_page(&mut self, page: usize, host: &[u8]) -> bool {
        if self.displays(page) {
            return true;
        }
        let Some(original) = self.placements.first().copied() else {
            return false;
        };
        if !Self::page_blank(self.layout.settings, original.clear_from, host) {
            return false;
        }
        self.placements.push(Placement { page, ..original });
        true
    }

    fn placement(&self, page: usize) -> Option<Placement> {
        self.placements
            .iter()
            .find(|placement| placement.page == page)
            .copied()
    }

    pub(crate) fn y_offset(&self, page: usize) -> u32 {
        self.placement(page)
            .expect("the note is not displayed on that page")
            .y
    }

    pub(crate) fn displays(&self, page: usize) -> bool {
        self.placement(page).is_some()
    }

    pub(crate) fn remove_page(&mut self, page: usize) {
        self.placements.retain(|placement| placement.page != page);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.placements.is_empty()
    }

    pub(crate) fn host_is_blank(&self, page: usize, pixels: &[u8]) -> bool {
        self.placement(page)
            .is_some_and(|p| Self::page_blank(self.layout.settings, p.clear_from, pixels))
    }

    /// Caller validates the untouched host for every note before painting into
    /// a temporary buffer, so errors cannot leave a partially displayed stack.
    pub(crate) fn paint_on(&mut self, page: usize, pixels: &mut [u8]) -> crate::Result<bool> {
        let Some(placement) = self.placement(page) else {
            return Ok(false);
        };
        let settings = self.layout.settings;
        let width = settings.width as usize;
        let note = self
            .layout
            .renderer
            .capture(0.0..self.layout.extent, settings)?;
        if note.len() != pixels.len() {
            return Ok(false);
        }
        let from = settings.top_margin() as usize * width;
        let to = (settings.top_margin() + placement.y) as usize * width;
        let count = self.rows as usize * width;
        let Some(note_rows) = note.get(from..from + count) else {
            return Ok(false);
        };
        let Some(target) = pixels.get_mut(to..to + count) else {
            return Ok(false);
        };
        target.copy_from_slice(note_rows);
        if let Some((separator, right)) = placement.separator {
            let left = if right {
                width - settings.right_margin() as usize - width / 7
            } else {
                settings.left_margin() as usize
            };
            let start = (settings.top_margin() + separator) as usize * width + left;
            let Some(rule) = pixels.get_mut(start..start + width / 7) else {
                return Ok(false);
            };
            rule.fill(85);
        }
        Ok(true)
    }

    #[cfg(test)]
    pub(crate) fn paint(&mut self, pixels: &mut [u8]) -> crate::Result<bool> {
        let Some(page) = self.placements.first().map(|p| p.page) else {
            return Ok(false);
        };
        if !self.host_is_blank(page, pixels) {
            return Ok(false);
        }
        self.paint_on(page, pixels)
    }

    /// True even in note margins so a blank part of the band cannot fall
    /// through to a host-chapter hit behind the overlay.
    pub(crate) fn contains(&self, page: usize, x: f32, y: f32) -> bool {
        let Some(placement) = self.placement(page) else {
            return false;
        };
        let settings = self.layout.settings;
        let top = (settings.top_margin() + placement.y) as f32;
        (0.0..settings.width as f32).contains(&x) && (top..top + self.rows as f32).contains(&y)
    }

    pub(crate) fn coordinates(&self, page: usize, x: f32, y: f32) -> Option<(f32, f32)> {
        if !self.contains(page, x, y) {
            return None;
        }
        let settings = self.layout.settings;
        let left = settings.left_margin() as f32;
        let right = (settings.width - settings.right_margin()) as f32;
        if !(left..right).contains(&x) {
            return None;
        }
        Some((
            x - left,
            y - (settings.top_margin() + self.y_offset(page)) as f32,
        ))
    }

    /// Both values are needed by callers: relative links inside the note are
    /// resolved against the foreign chapter, not the host chapter.
    pub(crate) fn link_at(&self, page: usize, x: f32, y: f32) -> Option<(&str, &str)> {
        let (x, y) = self.coordinates(page, x, y)?;
        if let Some((_, _, href)) = self.layout.renderer.image_link_context_at(
            0.0..self.layout.extent,
            self.layout.settings,
            x,
            y,
        ) {
            return Some((&self.layout.note.chapter, href));
        }
        let anchor = self.layout.anchor_at(x, y)?;
        let block = self
            .layout
            .note
            .source
            .blocks
            .iter()
            .find(|block| block.key == anchor.block)?;
        let link = block
            .links
            .iter()
            .find(|link| link.bytes.contains(&anchor.offset))?;
        Some((&self.layout.note.chapter, &link.href))
    }
}

impl Layout {
    #[cfg(feature = "kindle")]
    pub(crate) fn image_note_reference_at(
        &self,
        target: &crate::epub::Destination,
        x: f32,
        y: f32,
    ) -> Option<crate::footnotes::ReferenceContext> {
        let (key, ordinal, href) =
            self.renderer
                .image_link_context_at(0.0..self.extent, self.settings, x, y)?;
        let resolved = Book::resolve_link(&self.note.chapter, href).ok()?;
        if &resolved != target {
            return None;
        }
        super::image_reference_context(&self.note.source, key, ordinal, href)
    }
}

impl Note {
    pub(crate) fn layout(
        mut self,
        book: &mut Book,
        mut fonts: FontContext,
        settings: Settings,
        styles: &Snapshot,
        hyphenation: &user_hyphenation::Rules,
    ) -> Option<Layout> {
        if settings.validate().is_err()
            // Foreign-band hit testing is restricted to text columns. Until it
            // supports exact margin hits, keep potentially bleeding text in
            // its original chapter, where interaction remains available.
            || settings.publisher_signed_horizontal_margins
            || settings.fit_content == crate::FitContentMode::Web
            || settings.hanging_punctuation
            || book.revision() != self.book
            || shaping_language(book, settings) != self.shaping_language
            || settings.typography.resolve(book.publication_typography()) != self.hyphenation_language
            || settings.typography.respect_embedded != self.respect_embedded
        {
            return None;
        }
        let current = book.chapter(book.chapter_index(&self.chapter)?).ok()?;
        if !self.source.matches_input(&current) {
            return None;
        }
        // FictionBook 3 keeps its own note layout. Other books are EPUB spine documents.
        let targets = if book.complete_fb3_notes().is_some() {
            super::in_page::Targets::detached_fb3(&self.source, self.root, styles)?
        } else {
            super::in_page::Targets::detached_epub(&self.source, self.root, styles)?
        };
        let author =
            BookStyle::load_with_base(book, &self.chapter, &self.source, &mut fonts, settings)
                .with_user_css(styles)
                .ok()?;
        let (mut computed, quotes) =
            author.compute_deferred_quotes(&self.source.elements, settings, Some(&targets));
        // This stage does not carry generated quotation state or paint
        // arbitrary positioned boxes. Bounded floats use the shared renderer's
        // retained geometry and source hit map below.
        if !quotes.is_empty() {
            return None;
        }
        let native_tables = native_table_roots(&self.source, self.root)?;
        #[cfg(feature = "kindle")]
        super::apply_css_reference_hints(&mut self.source, &computed);
        let mut ancestor = self.source.elements.get(self.root)?.parent;
        while let Some(index) = ancestor {
            if table_display(computed.get(index)?.display) {
                return None;
            }
            ancestor = self.source.elements.get(index)?.parent;
        }
        // Build the same bounded CSS table repair map used by the chapter
        // renderer. A foreign note may use a repaired table only when every
        // cell and text block it needs has a retained source-to-cell mapping.
        // Otherwise it stays a link instead of painting geometry that cannot
        // be selected or anchored back to its source.
        for (index, style) in computed.iter_mut().enumerate() {
            if !descendant(&self.source, index, self.root) {
                style.flow.suppressed = true;
            }
        }
        let mut table_flow = crate::table_layout::TableFlow::new(&self.source, &computed).ok()?;
        if settings.repair_css_tables {
            table_flow = table_flow.with_repaired_css(&self.source, &computed);
        }
        let css_tables = repaired_css_table_roots(&self.source, self.root, &computed, &table_flow)?;
        let list_items: BTreeSet<_> = self
            .source
            .blocks
            .iter()
            .filter_map(|block| block.list_item.map(|item| item.element))
            .filter(|&index| descendant(&self.source, index, self.root))
            .collect();
        for (index, style) in computed.iter_mut().enumerate() {
            if descendant(&self.source, index, self.root) {
                let native_display = Display::native(&self.source.elements[index].tag);
                let native_table_role = table_display(native_display);
                let computed_table_role = table_display(style.display);
                let inline_native_table = native_display == Display::Table
                    && style.display == Display::InlineTable
                    && native_tables.contains(&index);
                let list_item_display =
                    matches!(style.display, Display::ListItem | Display::LegacyListItem);
                if style.flow.suppressed
                    || !style.flow.painted
                    || style.generated.is_some()
                    || style.first_letter.is_some()
                    || style.first_line.is_some()
                    || style.writing_mode != WritingMode::Horizontal
                    || !(matches!(
                        style.display,
                        Display::Inline
                            | Display::Block
                            | Display::Ruby
                            | Display::ListItem
                            | Display::LegacyListItem
                    ) || native_table_role && style.display == native_display
                        || inline_native_table
                        || computed_table_role
                            && css_table_for(&self.source, index, self.root, &css_tables).is_some())
                    || computed_table_role
                        && native_table_role
                        && style.display != native_display
                        && !inline_native_table
                    || computed_table_role
                        && !native_table_role
                        && css_table_for(&self.source, index, self.root, &css_tables).is_none()
                    || list_item_display && !list_items.contains(&index)
                    || style.page_breaks != Default::default()
                    || native_table_role
                        && native_display == Display::Table
                        && !native_tables.contains(&index)
                {
                    return None;
                }
            }
        }
        let root_scale = computed.get(self.root)?.size_scale;
        let flow = ChapterFlow::from_styles(&self.source, &computed).ok()?;
        let (renderer, lines, extent) = ParleyChapter::with_flow(
            book,
            &self.chapter,
            &self.source,
            fonts,
            settings,
            &computed,
            hyphenation,
            &flow,
            Some(&targets),
        )
        .ok()?;
        let gap = settings.font_size.ceil();
        // Joined-note paragraphs carry canonical source locations through the
        // compact table map. `anchor_at` checks the resolved block against this
        // note's owned block set, so a caption or nested-cell layout can keep
        // its interaction instead of forcing the whole note back to a link.
        if !extent.is_finite()
            || extent <= 0.0
            || extent + gap >= settings.text_height() as f32
            || lines.is_empty()
            || lines.iter().any(|line| !self.blocks.contains(&line.block))
            || !renderer.publisher_height_spaces().is_empty()
            || !renderer.fitted_height_tails().is_empty()
        {
            return None;
        }
        let rtl_blocks = renderer.pagination_rtl_blocks();
        let rtl_lines = lines
            .iter()
            .filter(|line| rtl_blocks.contains(&line.block))
            .count();
        let separator_on_right = rtl_lines > lines.len() / 2;
        Some(Layout {
            note: self,
            renderer,
            flow,
            lines,
            settings,
            extent,
            root_scale,
            separator_on_right,
        })
    }
}

impl Layout {
    /// Coordinates are in the foreign renderer's local text columns. The
    /// returned anchor always refers to the foreign canonical source.
    pub(crate) fn anchor_at(&self, x: f32, y: f32) -> Option<Anchor> {
        let (key, offset) = self.renderer.source_at(x, y, &(0.0..self.extent), true)?;
        let block = self
            .note
            .source
            .blocks
            .iter()
            .find(|block| block.key == key)?;
        if !self.note.blocks.contains(&key)
            || offset > block.text.len()
            || !block.text.is_char_boundary(offset)
        {
            return None;
        }
        Some(Anchor {
            raw_caret: None,
            book: self.note.book,
            chapter: self.note.chapter.clone(),
            revision: self.note.source.revision,
            block: key,
            offset,
            illustration: None,
            side_bias: None,
        })
    }
}

/// Prepare only explicit cross-chapter references with unique, complete note
/// roots. Every failure leaves the original link untouched.
#[cfg(test)]
fn prepare(book: &mut Book, chapter: &str, host: &Source) -> Option<Plan> {
    prepare_for_settings(book, chapter, host, Settings::default())
}

/// Match the host's effective book-language override and embedded-tag policy.
pub(crate) fn prepare_for_settings(
    book: &mut Book,
    chapter: &str,
    host: &Source,
    settings: Settings,
) -> Option<Plan> {
    let language = shaping_language(book, settings);
    let hyphenation_language = settings.typography.resolve(book.publication_typography());
    let respect_embedded = settings.typography.respect_embedded;
    let mut targets = Vec::new();
    let mut detached_paths = BTreeSet::new();
    let mut inspected = 0;
    // Own this small index so the EPUB branch below can validate resources
    // through Book's mutable archive reader without holding a Book borrow.
    let manifest = book.complete_fb3_notes().cloned();
    for block in &host.blocks {
        if inside_note(host, block.element) {
            continue;
        }
        for link in &block.links {
            inspected += 1;
            if inspected > MAX_REFERENCES {
                // A later reference could compete for a page already planned
                // above. Do not publish a partial reference inventory.
                return None;
            }
            if link.note_reference != Reference::Explicit
                || block
                    .text
                    .get(link.bytes.clone())
                    .is_none_or(|label| label.trim().is_empty())
            {
                continue;
            }
            let Ok(target) = Book::resolve_link(chapter, &link.href) else {
                continue;
            };
            let Some(id) = target.fragment else { continue };
            if target.path == chapter {
                continue;
            }
            let listed = match &manifest {
                Some(manifest) => manifest.get(&id) == Some(&target.path),
                None if book.chapter_index(&target.path).is_some() => true,
                None if book.is_reflowable_epub() => {
                    // Validate all manifest-only paths together after scanning
                    // references, so package.xml is parsed only once.
                    detached_paths.insert(target.path.clone());
                    targets.push((block.key, link.bytes.clone(), target.path, id));
                    continue;
                }
                None => false,
            };
            if !listed {
                continue;
            }
            targets.push((block.key, link.bytes.clone(), target.path, id));
        }
    }
    if !detached_paths.is_empty() {
        #[cfg(feature = "kindle")]
        let valid = book
            .validate_detached_note_manifest_targets(&detached_paths)
            .unwrap_or_default();
        #[cfg(not(feature = "kindle"))]
        let valid = BTreeSet::new();
        targets.retain(|(_, _, path, _)| !detached_paths.contains(path) || valid.contains(path));
    }
    let mut plan = Plan {
        notes: Vec::new(),
        links: Vec::new(),
    };
    let mut resolved = BTreeMap::<(String, String), Option<usize>>::new();
    let mut total_bytes = 0usize;
    for (block, bytes, path, id) in targets {
        let key = (path.clone(), id.clone());
        let note = if let Some(note) = resolved.get(&key) {
            *note
        } else {
            let candidate = if resolved.len() < MAX_NOTE_TARGETS {
                prepare_one(
                    book,
                    &path,
                    &id,
                    detached_paths.contains(&path),
                    &mut total_bytes,
                    language,
                    hyphenation_language,
                    respect_embedded,
                )
            } else {
                None
            };
            let index = candidate.map(|candidate| {
                let index = plan.notes.len();
                plan.notes.push(candidate);
                index
            });
            resolved.insert(key, index);
            index
        };
        if let Some(note) = note {
            plan.links.push(Link {
                host_block: block,
                bytes,
                note,
            });
        }
    }
    (!plan.links.is_empty()).then_some(plan)
}

fn shaping_language(book: &Book, settings: Settings) -> Option<parley::Language> {
    settings
        .typography
        .resolve(book.language.map(crate::TypographyLocale::publication))
        .map(crate::TypographyLocale::shaping_language)
}

fn prepare_one(
    book: &mut Book,
    chapter: &str,
    id: &str,
    detached_manifest_validated: bool,
    total: &mut usize,
    language: Option<parley::Language>,
    hyphenation_language: Option<crate::TypographyLocale>,
    respect_embedded: bool,
) -> Option<Note> {
    let index = if let Some(index) = book.chapter_index(chapter) {
        index
    } else {
        #[cfg(feature = "kindle")]
        {
            if detached_manifest_validated {
                book.append_detached_note_validated(chapter).ok()?
            } else {
                book.append_detached_note(chapter).ok()?
            }
        }
        #[cfg(not(feature = "kindle"))]
        {
            return None;
        }
    };
    let xhtml = book.chapter(index).ok()?;
    let size = xhtml.len();
    if size > MAX_CHAPTER_BYTES || total.checked_add(size)? > MAX_TOTAL_CHAPTER_BYTES {
        return None;
    }
    // Bound DOM allocation before parsing. Valid markup escapes literal '<'.
    if xhtml.bytes().filter(|byte| *byte == b'<').count() > MAX_CHAPTER_TAGS {
        return None;
    }
    *total += size;
    let mut source = book
        .chapter_source_with_language(chapter, &xhtml, language, respect_embedded)
        .ok()?;
    source.resolve_hyphenation_languages(hyphenation_language, respect_embedded);
    let root = source.fragment_owner(id)?;
    let blocks = simple_note(&source, root, id)?;
    if !note_images_bounded(book, chapter, &source, root) {
        return None;
    }
    Some(Note {
        book: book.revision(),
        chapter: chapter.to_owned(),
        id: id.to_owned(),
        root,
        source,
        blocks,
        shaping_language: language,
        hyphenation_language,
        respect_embedded,
    })
}

/// Foreign note assets are read once for a conservative preflight and again
/// by the ordinary chapter renderer. Bound both the number of image boxes and
/// the aggregate package/data bytes before keeping the note candidate.
fn note_images_bounded(book: &mut Book, chapter: &str, source: &Source, root: usize) -> bool {
    let mut images = 0usize;
    let mut bytes = 0usize;
    for block in &source.blocks {
        if !descendant(source, block.element, root) {
            continue;
        }
        for image in &block.images {
            images += 1;
            if images > MAX_NOTE_IMAGES {
                return false;
            }
            // MathML is self-contained. A self-contained SVG is admitted by
            // the strict validator; SVGs with external image resources keep
            // the original link path.
            if image.mathml.is_some() {
                continue;
            }
            let remaining = MAX_NOTE_IMAGE_BYTES.saturating_sub(bytes);
            if remaining == 0 {
                return false;
            }
            let asset = if let Some(svg) = &image.inline_svg {
                if crate::svg_image::intrinsic_dimensions(svg.as_bytes()).is_err() {
                    return false;
                }
                svg.as_bytes().to_vec()
            } else if image.href.starts_with("data:image/svg+xml") {
                let Ok(svg) = crate::svg_image::svg_data_document(&image.href) else {
                    return false;
                };
                if svg.len() > remaining || crate::svg_image::intrinsic_dimensions(&svg).is_err() {
                    return false;
                }
                svg
            } else if image.href.starts_with("data:") {
                let Ok(asset) = crate::svg_image::svg_data_image(&image.href, remaining) else {
                    return false;
                };
                if crate::epub_raster_dimensions(&asset).is_err() {
                    return false;
                }
                asset
            } else {
                let Ok(path) = Book::resolve(chapter, &image.href) else {
                    return false;
                };
                if crate::svg_image::is_package_svg(&path) {
                    let Ok(svg) = book
                        .resource_limited(&path, remaining.min(crate::svg_image::MAX_SVG_BYTES))
                    else {
                        return false;
                    };
                    if crate::svg_image::intrinsic_dimensions(&svg).is_err() {
                        return false;
                    }
                    svg
                } else {
                    let Ok(asset) = book.resource_limited(&path, remaining) else {
                        return false;
                    };
                    if crate::epub_raster_dimensions(&asset).is_err() {
                        return false;
                    }
                    asset
                }
            };
            let Some(total) = bytes.checked_add(asset.len()) else {
                return false;
            };
            if total > MAX_NOTE_IMAGE_BYTES {
                return false;
            }
            bytes = total;
        }
    }
    true
}

fn has_note_type(value: &str) -> bool {
    value
        .split(' ')
        .any(|token| matches!(token, "note" | "endnote" | "footnote" | "rearnote"))
}

fn has_note_role(value: &str) -> bool {
    value.split(' ').any(|token| {
        matches!(
            token,
            "doc-note" | "doc-endnote" | "doc-footnote" | "doc-rearnote"
        )
    })
}

/// KOReader's in-page EPUB preset classifies note roots by semantic token,
/// independent of their HTML element name. `role` is retained in the bounded
/// selector inventory; when that inventory overflowed, it cannot safely prove
/// the role is absent or unique.
pub(super) fn is_epub_note_root(element: &crate::source::Element) -> bool {
    if element.type_attribute.as_deref().is_some_and(has_note_type) {
        return true;
    }
    if !element.selector_other_complete {
        return false;
    }
    let mut roles = element
        .selector_other_attributes
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("role"));
    roles
        .next()
        .is_some_and(|(_, role)| has_note_role(role) && roles.next().is_none())
}

fn inside_note(source: &Source, mut element: usize) -> bool {
    for _ in 0..MAX_ANCESTORS {
        let Some(node) = source.elements.get(element) else {
            return true;
        };
        if is_epub_note_root(node) {
            return true;
        }
        let Some(parent) = node.parent else {
            return false;
        };
        element = parent;
    }
    true
}

fn descendant(source: &Source, mut element: usize, root: usize) -> bool {
    for _ in 0..MAX_ANCESTORS {
        if element == root {
            return true;
        }
        let Some(parent) = source.elements.get(element).and_then(|node| node.parent) else {
            return false;
        };
        element = parent;
    }
    false
}

/// Keep this first stage deliberately narrow. The renderer must separately
/// reject unsupported computed CSS and generated layouts before painting.
fn simple_note(source: &Source, root: usize, id: &str) -> Option<Vec<usize>> {
    let element = source.elements.get(root)?;
    if !is_epub_note_root(element)
        || element.id.as_deref() != Some(id)
        || element.selector_only
        || element.anonymous
    {
        return None;
    }
    native_table_roots(source, root)?;
    let mut elements = 0;
    for (index, element) in source.elements.iter().enumerate() {
        if !descendant(source, index, root) {
            continue;
        }
        elements += 1;
        if elements > MAX_NOTE_ELEMENTS || element.selector_only {
            return None;
        }
    }
    let mut blocks = Vec::new();
    let mut bytes = 0usize;
    let mut links = 0usize;
    let mut images = 0usize;
    let mut ruby_count = 0usize;
    let mut ruby_bytes = 0usize;
    let mut source_ruby_count = 0usize;
    for (index, element) in source.elements.iter().enumerate() {
        if descendant(source, index, root) && element.tag.eq_ignore_ascii_case("rt") {
            source_ruby_count = source_ruby_count.checked_add(1)?;
        }
    }
    for block in &source.blocks {
        if !descendant(source, block.element, root) {
            continue;
        }
        bytes = bytes.checked_add(block.text.len())?;
        links = links.checked_add(block.links.len())?;
        images = images.checked_add(block.images.len())?;
        ruby_count = ruby_count.checked_add(block.ruby.len())?;
        ruby_bytes = block.ruby.iter().try_fold(ruby_bytes, |total, ruby| {
            total.checked_add(ruby.annotation.len())
        })?;
        if bytes > MAX_NOTE_BYTES
            || links > MAX_NOTE_LINKS
            || images > MAX_NOTE_IMAGES
            || ruby_count > MAX_NOTE_RUBY
            || ruby_bytes > MAX_NOTE_RUBY_BYTES
            || blocks.len() == MAX_NOTE_BLOCKS
            || block
                .links
                .iter()
                .any(|link| link.note_reference == Reference::Explicit)
        {
            return None;
        }
        blocks.push(block.key);
    }
    // `Source` deliberately omits ruby annotations that exceed its tighter
    // inline-rendering budget. A note must not silently turn those omitted
    // readings into an incomplete foreign copy.
    if source_ruby_count != ruby_count {
        return None;
    }
    (!blocks.is_empty() && bytes > 0).then_some(blocks)
}

fn table_display(display: Display) -> bool {
    matches!(
        display,
        Display::InlineTable
            | Display::Table
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableColumnGroup
            | Display::TableColumn
            | Display::TableCell
            | Display::TableCaption
    )
}

/// Native table geometry can be copied into a cross-spine band only when the
/// entire table belongs to the note and every cell made the bounded native
/// table map. Reclassified CSS table boxes are admitted only after a separate
/// bounded layout check proves complete source-to-cell mappings.
fn native_table_roots(source: &Source, root: usize) -> Option<BTreeSet<usize>> {
    let mut roots = BTreeSet::new();
    let mut cells = BTreeSet::new();
    let mut ancestor = source.elements.get(root)?.parent;
    while let Some(index) = ancestor {
        if table_display(Display::native(&source.elements.get(index)?.tag)) {
            return None;
        }
        ancestor = source.elements.get(index)?.parent;
    }
    for &(element, cell) in &source.table_cells {
        if !descendant(source, element, root) {
            continue;
        }
        if !matches!(cell.table, crate::table_layout::TableKey::Native(_)) {
            return None;
        }
        let mut table = element;
        while source.elements.get(table)?.tag != "table" {
            table = source.elements.get(table)?.parent?;
        }
        if !descendant(source, table, root) {
            return None;
        }
        roots.insert(table);
        cells.insert(element);
    }
    for (index, element) in source.elements.iter().enumerate() {
        if !descendant(source, index, root) {
            continue;
        }
        if element.tag == "table" && !roots.contains(&index)
            || matches!(element.tag.as_str(), "td" | "th") && !cells.contains(&index)
        {
            return None;
        }
    }
    Some(roots)
}

/// Find repaired CSS table roots wholly within a note and verify that every
/// table cell and source text block has a canonical cell mapping. Nested CSS
/// tables are admitted only when their own root was repaired and mapped.
/// Tables crossing the note boundary or text without a canonical mapping keep
/// their original link fallback.
fn repaired_css_table_roots(
    source: &Source,
    note_root: usize,
    styles: &[crate::book_style::Style],
    flow: &crate::table_layout::TableFlow<'_>,
) -> Option<BTreeSet<usize>> {
    let roots: BTreeSet<_> = source
        .elements
        .iter()
        .enumerate()
        .filter_map(|(index, _)| {
            (descendant(source, index, note_root)
                && flow.css_root(index)
                && matches!(
                    styles.get(index)?.display,
                    Display::Table | Display::InlineTable
                ))
            .then_some(index)
        })
        .collect();
    for &root in &roots {
        let mut cells = 0usize;
        for (index, style) in styles.iter().enumerate() {
            if !descendant(source, index, root) {
                continue;
            }
            let native_display = Display::native(&source.elements.get(index)?.tag);
            if matches!(style.display, Display::Table | Display::InlineTable)
                && !table_display(native_display)
                && !roots.contains(&index)
            {
                return None;
            }
            if style.display == Display::TableCell {
                if flow.cell(index).is_none() {
                    return None;
                }
                cells += 1;
            }
        }
        if cells == 0 {
            return None;
        }
        for block in &source.blocks {
            if !descendant(source, block.element, root) {
                continue;
            }
            let mut current = Some(block.element);
            let mut in_cell = false;
            let mut in_caption = false;
            let mut depth = 0;
            while let Some(index) = current {
                if index == root {
                    break;
                }
                let style = styles.get(index)?;
                in_cell |= style.display == Display::TableCell;
                in_caption |= style.display == Display::TableCaption;
                current = source.elements.get(index)?.parent;
                depth += 1;
                if depth > MAX_ANCESTORS {
                    return None;
                }
            }
            if in_cell && flow.block_cell(block).is_none()
                || !in_cell && !in_caption && flow.block_cell(block).is_none()
            {
                return None;
            }
        }
    }
    Some(roots)
}

fn css_table_for(
    source: &Source,
    element: usize,
    note_root: usize,
    roots: &BTreeSet<usize>,
) -> Option<usize> {
    let mut current = Some(element);
    let mut depth = 0;
    while let Some(index) = current {
        if roots.contains(&index) {
            return Some(index);
        }
        if index == note_root {
            break;
        }
        current = source.elements.get(index)?.parent;
        depth += 1;
        if depth > MAX_ANCESTORS {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests;
