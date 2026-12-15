//! Exact screen pages tied to one EPUB edition and layout.
pub(crate) mod background;
pub(crate) mod eager;
pub(crate) mod embedded_fonts;
pub(crate) mod folder_sources;

use std::cell::RefCell;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use super::BookConfig;
use crate::generated_contents::{
    MAX_CHAPTER_HEADINGS, OutlineEntry, OutlineTarget, heading_element_depth,
};
use crate::{Anchor, Engine, Probe, Settings, epub::Chapter, user_hyphenation, user_styles};

/// The file and the ordered reading font stack, including fallbacks. EPUB
/// publisher CSS and embedded fonts are members of the same archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScreenPageSources {
    book: FileStamp,
    fonts: Vec<FileStamp>,
}

impl ScreenPageSources {
    pub(super) fn book_stamp(&self) -> FileStamp {
        self.book.clone()
    }
    pub(super) fn read(config: &BookConfig) -> Option<Self> {
        if (config.settings.status_header_height == 0
            && !config.screen_pages.requested()
            && !config.hidden_flows.enabled)
            || config.engine != Engine::Parley
            || crate::epub_members::is_folder_book(&config.book)
        {
            return None;
        }
        Self::read_paths(&config.book, &config.font_files())
    }

    pub(super) fn read_paths(book: &Path, fonts: &[PathBuf]) -> Option<Self> {
        // A folder EPUB is opened through its mimetype marker; a stamp of that
        // single file cannot verify its other independently mutable members.
        if crate::epub_members::is_folder_book(book) {
            return None;
        }
        Some(Self {
            book: FileStamp::read(book)?,
            fonts: Self::read_fonts(fonts)?,
        })
    }

    pub(super) fn read_fonts(fonts: &[PathBuf]) -> Option<Vec<FileStamp>> {
        fonts.iter().map(|path| FileStamp::read(path)).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl FileStamp {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        Self::from_metadata(&fs::metadata(path).ok()?)
    }

    pub(crate) fn from_metadata(metadata: &fs::Metadata) -> Option<Self> {
        if !metadata.is_file() {
            return None;
        }
        Some(Self {
            len: metadata.len(),
            modified: metadata.modified().ok()?,
            #[cfg(unix)]
            identity: (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ),
        })
    }

    pub(crate) fn len(&self) -> u64 {
        self.len
    }
}

#[derive(Clone, Default)]
pub(crate) struct ScreenPages(Rc<RefCell<Option<Generation>>>, Rc<RefCell<Demand>>);

#[derive(Clone, Default)]
struct Demand {
    navigation: bool,
    markers: bool,
    typography: Typography,
    custom_targets: Vec<CustomTarget>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Typography {
    #[default]
    None,
    Pending,
    Counted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) chapter: usize,
    pub(super) page: usize,
    sample: PageSample,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CustomTarget {
    pub(crate) index: usize,
    pub(crate) chapter: usize,
    pub(crate) anchor: Option<Anchor>,
    pub(crate) starts_chapter: bool,
}

pub(crate) struct CustomLocations {
    pub(crate) pages: Vec<Option<usize>>,
    pub(crate) count: usize,
}

impl ScreenPages {
    pub(super) fn request_navigation(&self) {
        self.1.borrow_mut().navigation = true;
    }

    pub(super) fn request_markers(&self, required: bool) {
        self.1.borrow_mut().markers = required;
    }

    pub(super) fn request_custom_targets(&self, targets: Vec<CustomTarget>) {
        let changed = {
            let mut demand = self.1.borrow_mut();
            if demand.custom_targets == targets {
                false
            } else {
                demand.custom_targets = targets;
                true
            }
        };
        if changed {
            self.reset();
        }
    }

    fn custom_targets(&self) -> Vec<CustomTarget> {
        self.1.borrow().custom_targets.clone()
    }

    pub(super) fn requested(&self) -> bool {
        let demand = self.1.borrow();
        demand.navigation || demand.markers || demand.typography != Typography::None
    }

    pub(super) fn for_relayout(&self, typography: bool, eligible: bool) -> Self {
        let mut demand = self.1.borrow().clone();
        demand.typography = if eligible && (self.typography_pending() || typography) {
            Typography::Pending
        } else {
            Typography::None
        };
        Self(Default::default(), Rc::new(RefCell::new(demand)))
    }

    pub(crate) fn typography_pending(&self) -> bool {
        self.1.borrow().typography == Typography::Pending
    }

    pub(super) fn clear_typography(&self) {
        self.1.borrow_mut().typography = Typography::None;
    }

    fn complete_typography(&self) {
        if self.typography_pending() {
            self.1.borrow_mut().typography = Typography::Counted;
        }
    }

    pub(super) fn target(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        ordinal: usize,
    ) -> Option<Target> {
        self.position(config, probe, chapter, page)?;
        let zero = ordinal.checked_sub(1)?;
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        let prefix = generation.prefix.as_ref()?;
        if zero >= *prefix.last()? {
            return None;
        }
        let chapter = prefix
            .partition_point(|&start| start <= zero)
            .checked_sub(1)?;
        Some(Target {
            chapter,
            page: zero - prefix[chapter],
            sample: generation.samples[chapter]?,
        })
    }

    pub(super) fn target_in_flow(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        flow: usize,
        ordinal: usize,
    ) -> Option<Target> {
        self.position(config, probe, chapter, page)?;
        self.0.borrow().as_ref()?.flow_target(flow, ordinal)
    }

    pub(super) fn validates_target(
        &self,
        config: &BookConfig,
        probe: &Probe,
        target: Target,
    ) -> bool {
        let slot = self.0.borrow();
        slot.as_ref().is_some_and(|generation| {
            generation.matches(config, probe)
                && generation
                    .spine
                    .get(target.chapter)
                    .is_some_and(|entry| entry.href == probe.chapter)
                && target.sample == PageSample::new(probe)
                && target.page < probe.page_count()
        })
    }

    /// A provisional target must still be the same source and edition, but
    /// its page count can change when quote depth is prepared.
    pub(super) fn validates_provisional_target(
        &self,
        config: &BookConfig,
        probe: &Probe,
        target: Target,
    ) -> bool {
        let slot = self.0.borrow();
        slot.as_ref().is_some_and(|generation| {
            generation.matches(config, probe)
                && generation
                    .spine
                    .get(target.chapter)
                    .is_some_and(|entry| entry.href == probe.chapter)
                && target.sample.source_revision == probe.source.revision
                && probe.page_count() > 0
        })
    }

    pub(super) fn reset(&self) {
        *self.0.borrow_mut() = None;
    }

    pub(super) fn observe(&self, config: &BookConfig, probe: &Probe, chapter: usize) {
        let Some(sources) = probe.screen_page_sources.as_ref() else {
            self.reset();
            return;
        };
        let mut slot = self.0.borrow_mut();
        if slot.as_ref().is_some_and(|generation| {
            !generation.matches(config, probe) || !generation.same_spine(probe.chapter_entries())
        }) {
            *slot = None;
        }
        let targets = self.custom_targets();
        let generation =
            slot.get_or_insert_with(|| Generation::new(config, probe, sources, targets.clone()));
        generation.record(chapter, &probe.chapter, PageSample::new(probe));
        if !generation.rejected && generation.heading_pages[chapter].is_none() {
            generation.heading_pages[chapter] = Some(heading_pages(probe));
        }
        if !generation.rejected && generation.custom_pages[chapter].is_none() {
            generation.custom_pages[chapter] = Some(custom_pages(probe, &targets, chapter));
        }
        if !generation.rejected
            && let Some(flows) = &probe.flow_pages
        {
            generation.flow_pages[chapter] = Some(flows.clone());
        }
        if generation.prefix.is_some() {
            self.complete_typography();
        }
    }

    pub(super) fn publisher_markers(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        allow_depth: impl Fn(usize) -> bool,
    ) -> Option<(Vec<usize>, usize)> {
        let (_, count) = self.position(config, probe, chapter, page)?;
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        let prefix = generation.prefix.as_ref()?;
        let mut marks = Vec::new();
        for (chapter, local) in generation.heading_pages.iter().enumerate() {
            for &(heading, page) in local.as_ref()?.publisher.as_ref()? {
                if allow_depth(probe.toc.get(heading)?.depth) {
                    marks.push(prefix[chapter] + page);
                }
            }
        }
        marks.sort_unstable();
        marks.dedup();
        Some((marks, count))
    }

    /// Resolve publisher headings to both their measured page and spine item.
    /// Footer and Skim use source-size weighted tracks, so absolute screen
    /// page numbers alone cannot be used as tick fractions on those tracks.
    pub(super) fn publisher_locations(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        allow_depth: impl Fn(usize) -> bool,
    ) -> Option<AlternativeLocations> {
        let (current, count) = self.position(config, probe, chapter, page)?;
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        let prefix = generation.prefix.as_ref()?;
        let mut starts = Vec::new();
        for (chapter, local) in generation.heading_pages.iter().enumerate() {
            let start = *prefix.get(chapter)?;
            let pages = prefix.get(chapter + 1)?.checked_sub(start)?;
            for &(index, page) in local.as_ref()?.publisher.as_ref()? {
                if page >= pages {
                    return None;
                }
                if allow_depth(probe.toc.get(index)?.depth) {
                    starts.push(AlternativeLocation {
                        index,
                        chapter,
                        page,
                        pages,
                        absolute: start + page,
                    });
                }
            }
        }
        starts.sort_by_key(|heading| heading.absolute);
        Some(AlternativeLocations {
            starts,
            current: current - 1,
            count,
        })
    }

    pub(super) fn alternative_locations(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        entries: &[OutlineEntry],
        allow_depth: impl Fn(usize) -> bool,
    ) -> Option<AlternativeLocations> {
        let (current, count) = self.position(config, probe, chapter, page)?;
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        let prefix = generation.prefix.as_ref()?;
        let mut starts = Vec::new();
        for (index, entry) in entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| allow_depth(entry.depth))
        {
            let (chapter, local) = match &entry.target {
                OutlineTarget::Chapter(chapter) => (*chapter, 0),
                OutlineTarget::Heading(chapter, anchor) => {
                    let sample = generation.samples.get(*chapter)?.as_ref()?;
                    if anchor.book != generation.publication
                        || anchor.revision != sample.source_revision
                        || anchor.chapter != generation.spine.get(*chapter)?.href
                        || anchor.offset != 0
                    {
                        return None;
                    }
                    let headings = &generation
                        .heading_pages
                        .get(*chapter)?
                        .as_ref()?
                        .alternative;
                    let Ok(index) =
                        headings.binary_search_by_key(&anchor.block, |&(block, _)| block)
                    else {
                        // This source heading was suppressed in the measured layout.
                        continue;
                    };
                    (*chapter, headings[index].1)
                }
            };
            let start = *prefix.get(chapter)?;
            let pages = prefix.get(chapter + 1)?.checked_sub(start)?;
            if local >= pages {
                return None;
            }
            starts.push(AlternativeLocation {
                index,
                chapter,
                page: local,
                pages,
                absolute: start + local,
            });
        }
        // Keep source order within a rendered page for title selection.
        starts.sort_by_key(|heading| heading.absolute);
        Some(AlternativeLocations {
            starts,
            current: current - 1,
            count,
        })
    }

    pub(super) fn custom_locations(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        targets: &[CustomTarget],
    ) -> Option<CustomLocations> {
        self.position(config, probe, chapter, page)?;
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        if generation.custom_targets != targets {
            return None;
        }
        let prefix = generation.prefix.as_ref()?;
        let mut pages = vec![None; targets.len()];
        for (chapter, local) in generation.custom_pages.iter().enumerate() {
            let start = *prefix.get(chapter)?;
            let count = prefix.get(chapter + 1)?.checked_sub(start)?;
            for &(index, page) in local.as_ref()? {
                if page >= count {
                    return None;
                }
                *pages.get_mut(index)? = Some(start + page);
            }
        }
        Some(CustomLocations {
            pages,
            count: *prefix.last()?,
        })
    }

    pub(super) fn position(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
    ) -> Option<(usize, usize)> {
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        if !generation.matches(config, probe)
            || generation.spine.get(chapter)?.href != probe.chapter
            || *generation.samples.get(chapter)? != Some(PageSample::new(probe))
        {
            return None;
        }
        generation.position(chapter, page)
    }

    /// Return the exact page ordinal inside the active flow once each chapter
    /// has an indexed page count and a resolved flow map.
    pub(super) fn flow_position(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
    ) -> Option<(usize, usize, usize)> {
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        if !generation.matches(config, probe)
            || generation.spine.get(chapter)?.href != probe.chapter
            || *generation.samples.get(chapter)? != Some(PageSample::new(probe))
        {
            return None;
        }
        generation.flow_position(chapter, page)
    }

    pub(super) fn flow_count(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        flow: usize,
    ) -> Option<usize> {
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        if !generation.matches(config, probe)
            || generation.spine.get(chapter)?.href != probe.chapter
            || *generation.samples.get(chapter)? != Some(PageSample::new(probe))
            || page >= probe.page_count()
        {
            return None;
        }
        generation.flow_count(flow)
    }

    pub(super) fn flow_position_for_ordinal(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        ordinal: usize,
    ) -> Option<(usize, usize, usize)> {
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        if !generation.matches(config, probe)
            || generation.spine.get(chapter)?.href != probe.chapter
            || *generation.samples.get(chapter)? != Some(PageSample::new(probe))
        {
            return None;
        }
        generation.flow_position_for_ordinal(ordinal)
    }

    pub(super) fn flow_marker_ordinals(
        &self,
        config: &BookConfig,
        probe: &Probe,
        chapter: usize,
        page: usize,
        flow: usize,
    ) -> Option<(Vec<usize>, usize)> {
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        if !generation.matches(config, probe)
            || generation.spine.get(chapter)?.href != probe.chapter
            || *generation.samples.get(chapter)? != Some(PageSample::new(probe))
        {
            return None;
        }
        generation.flow_marker_ordinals(flow)
    }

    pub(super) fn position_in_chapter(
        &self,
        config: &BookConfig,
        probe: &Probe,
        current_chapter: usize,
        chapter: usize,
        page: usize,
    ) -> Option<(usize, usize)> {
        let slot = self.0.borrow();
        let generation = slot.as_ref()?;
        if !generation.matches(config, probe)
            || generation.samples.get(current_chapter)?.as_ref() != Some(&PageSample::new(probe))
            || generation.samples.get(chapter)?.is_none()
        {
            return None;
        }
        generation.position(chapter, page)
    }
}

struct Generation {
    id: Rc<()>,
    book: PathBuf,
    publication: u64,
    layout_settings: Settings,
    fonts: Vec<PathBuf>,
    font_roles: crate::FontRoles,
    styles: user_styles::Snapshot,
    hyphenation: Rc<user_hyphenation::Rules>,
    hide_nonlinear: bool,
    facing_pages: bool,
    sources: ScreenPageSources,
    spine: Vec<Chapter>,
    samples: Vec<Option<PageSample>>,
    heading_pages: Vec<Option<HeadingPages>>,
    custom_targets: Vec<CustomTarget>,
    custom_pages: Vec<Option<Vec<(usize, usize)>>>,
    missing: usize,
    prefix: Option<Vec<usize>>,
    rejected: bool,
    background_rejected: bool,
    hidden_flows: crate::library::hidden_flows::HiddenFlows,
    flow_indexed: bool,
    flow_pages: Vec<Option<crate::library::hidden_flows::PageFlows>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PageSample {
    source_revision: u64,
    count: usize,
}

impl PageSample {
    fn new(probe: &Probe) -> Self {
        Self {
            source_revision: probe.source.revision,
            count: probe.page_count(),
        }
    }
}

impl Generation {
    fn new(
        config: &BookConfig,
        probe: &Probe,
        sources: &ScreenPageSources,
        custom_targets: Vec<CustomTarget>,
    ) -> Self {
        let spine = probe.chapter_entries().to_vec();
        let missing = spine.len();
        Self {
            id: Rc::new(()),
            book: config.book.clone(),
            publication: probe.book,
            layout_settings: layout_settings(configured_layout_settings(config)),
            fonts: config.fonts.clone(),
            font_roles: config.font_roles.clone(),
            styles: config.user_styles.clone(),
            hyphenation: config.user_hyphenation.clone(),
            hide_nonlinear: config.hide_nonlinear,
            facing_pages: config.facing_pages,
            sources: sources.clone(),
            spine,
            samples: vec![None; missing],
            heading_pages: vec![None; missing],
            custom_targets,
            custom_pages: vec![None; missing],
            missing,
            prefix: None,
            rejected: false,
            background_rejected: false,
            hidden_flows: config.hidden_flows.as_ref().clone(),
            flow_indexed: probe.flow_pages.is_some(),
            flow_pages: vec![None; missing],
        }
    }

    fn matches(&self, config: &BookConfig, probe: &Probe) -> bool {
        config.engine == Engine::Parley
            && self.hide_nonlinear == config.hide_nonlinear
            && self.facing_pages == config.facing_pages
            && &self.hidden_flows == config.hidden_flows.as_ref()
            && self.flow_indexed == probe.flow_pages.is_some()
            && self.layout_settings == layout_settings(configured_layout_settings(config))
            && layout_settings(configured_probe_settings(config, probe.is_vertical()))
                == layout_settings(probe.settings)
            && self.publication == probe.book
            && self.book == config.book
            && self.fonts == config.fonts
            && self.font_roles == config.font_roles
            && self.styles == config.user_styles
            && self.hyphenation == config.user_hyphenation
            && probe.screen_page_sources.as_ref() == Some(&self.sources)
    }

    fn same_spine(&self, spine: &[Chapter]) -> bool {
        same_spine(&self.spine, spine)
    }

    fn record(&mut self, chapter: usize, href: &str, sample: PageSample) {
        if self.rejected {
            return;
        }
        if sample.count == 0
            || self
                .spine
                .get(chapter)
                .is_none_or(|entry| entry.href != href)
        {
            self.reject();
            return;
        }
        let entry = &mut self.samples[chapter];
        if let Some(previous) = entry {
            if *previous != sample {
                self.reject();
            }
            return;
        }
        *entry = Some(sample);
        self.missing -= 1;
        if self.missing == 0 {
            self.prefix = checked_prefix(&self.samples);
            if self.prefix.is_none() {
                self.reject();
            }
        }
    }

    fn reject(&mut self) {
        self.prefix = None;
        self.rejected = true;
    }

    fn position(&self, chapter: usize, page: usize) -> Option<(usize, usize)> {
        let prefix = self.prefix.as_ref()?;
        let start = *prefix.get(chapter)?;
        let end = *prefix.get(chapter.checked_add(1)?)?;
        (page < end - start).then(|| (start + page + 1, *prefix.last().unwrap()))
    }

    fn flow_position(&self, chapter: usize, page: usize) -> Option<(usize, usize, usize)> {
        let flow_pages = self.flow_pages.get(chapter)?.as_ref()?;
        let page_count = self.samples.get(chapter)?.as_ref()?.count;
        if page >= page_count {
            return None;
        }
        let flow = flow_pages.flow(page);
        self.flow_position_in_chapter(chapter, page, flow)
    }

    fn flow_position_in_chapter(
        &self,
        chapter: usize,
        page: usize,
        flow: usize,
    ) -> Option<(usize, usize, usize)> {
        let flow_pages = self.flow_pages.get(chapter)?.as_ref()?;
        let page_count = self.samples.get(chapter)?.as_ref()?.count;
        if page >= page_count || flow_pages.flow(page) != flow {
            return None;
        }
        let mut current = 1_usize;
        let total = self.flow_count(flow)?;
        for (index, map) in self.flow_pages.iter().enumerate() {
            let map = map.as_ref()?;
            let count = self.samples.get(index)?.as_ref()?.count;
            let in_flow = map.count_in(flow, 0..count);
            if index < chapter {
                current = current.checked_add(in_flow)?;
            }
        }
        current = current.checked_add(flow_pages.count_in(flow, 0..page))?;
        (total > 0 && current <= total).then_some((current, total, flow))
    }

    fn flow_position_for_ordinal(&self, ordinal: usize) -> Option<(usize, usize, usize)> {
        let zero = ordinal.checked_sub(1)?;
        let prefix = self.prefix.as_ref()?;
        if zero >= *prefix.last()? {
            return None;
        }
        let chapter = prefix
            .partition_point(|&start| start <= zero)
            .checked_sub(1)?;
        let page = zero.checked_sub(*prefix.get(chapter)?)?;
        self.flow_position(chapter, page)
    }

    fn flow_marker_ordinals(&self, flow: usize) -> Option<(Vec<usize>, usize)> {
        let total = self.flow_count(flow)?;
        let mut markers = Vec::new();
        let mut preceding = 0_usize;
        for (chapter, pages) in self.flow_pages.iter().enumerate() {
            let pages = pages.as_ref()?;
            let count = self.samples.get(chapter)?.as_ref()?.count;
            for page in 0..count {
                if pages.flow(page) == flow && (page == 0 || pages.flow(page - 1) != flow) {
                    let ordinal = preceding
                        .checked_add(pages.count_in(flow, 0..page))?
                        .checked_add(1)?;
                    markers.push(ordinal);
                }
            }
            preceding = preceding.checked_add(pages.count_in(flow, 0..count))?;
        }
        Some((markers, total))
    }

    fn flow_count(&self, flow: usize) -> Option<usize> {
        let mut total = 0_usize;
        for (index, map) in self.flow_pages.iter().enumerate() {
            let map = map.as_ref()?;
            let count = self.samples.get(index)?.as_ref()?.count;
            total = total.checked_add(map.count_in(flow, 0..count))?;
        }
        (total > 0).then_some(total)
    }

    fn flow_target(&self, flow: usize, ordinal: usize) -> Option<Target> {
        let mut remaining = ordinal.checked_sub(1)?;
        for (chapter, map) in self.flow_pages.iter().enumerate() {
            let map = map.as_ref()?;
            let sample = self.samples.get(chapter)?.as_ref()?;
            let count = map.count_in(flow, 0..sample.count);
            if remaining < count {
                return Some(Target {
                    chapter,
                    page: map.nth(flow, remaining)?,
                    sample: *sample,
                });
            }
            remaining = remaining.checked_sub(count)?;
        }
        None
    }
}

pub(crate) struct AlternativeLocation {
    pub(crate) index: usize,
    pub(crate) chapter: usize,
    pub(crate) page: usize,
    pub(crate) pages: usize,
    pub(crate) absolute: usize,
}

pub(crate) struct AlternativeLocations {
    pub(crate) starts: Vec<AlternativeLocation>,
    pub(crate) current: usize,
    pub(crate) count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HeadingPages {
    publisher: Option<Vec<(usize, usize)>>,
    alternative: Vec<(usize, usize)>,
}

// Keep outline indexing bounded independently of the displayed tick density.
pub(super) fn heading_pages(probe: &Probe) -> HeadingPages {
    const MAX_HEADINGS: usize = 16_384;
    let mut alternative: Vec<_> = probe
        .source
        .blocks
        .iter()
        .filter(|block| heading_element_depth(&probe.source.elements[block.element]).is_some())
        .take(MAX_CHAPTER_HEADINGS)
        .filter_map(|block| {
            let anchor = Anchor {
                raw_caret: None,
                book: probe.book,
                chapter: probe.chapter.clone(),
                revision: probe.source.revision,
                block: block.key,
                offset: 0,
                illustration: None,
                side_bias: None,
            };
            Some((block.key, probe.page_for(&anchor)?))
        })
        .collect();
    alternative.sort_unstable_by_key(|&(block, _)| block);
    HeadingPages {
        publisher: (probe.toc.len() < MAX_HEADINGS).then(|| probe.local_contents_pages().to_vec()),
        alternative,
    }
}

fn custom_pages(probe: &Probe, targets: &[CustomTarget], chapter: usize) -> Vec<(usize, usize)> {
    targets
        .iter()
        .filter(|target| target.chapter == chapter)
        .filter_map(|target| {
            let page = if target.starts_chapter {
                Some(0)
            } else {
                target
                    .anchor
                    .as_ref()
                    .and_then(|anchor| probe.page_for(anchor))
            }?;
            (page < probe.page_count()).then_some((target.index, page))
        })
        .collect()
}

pub(super) fn layout_settings(settings: Settings) -> Settings {
    let defaults = Settings::default();
    // These controls only repaint or change interaction state in Reading::reflow.
    Settings {
        font_gamma_index: defaults.font_gamma_index,
        hanging_punctuation: defaults.hanging_punctuation,
        text_contrast: defaults.text_contrast,
        page_overlap_enabled: defaults.page_overlap_enabled,
        page_overlap_lines: defaults.page_overlap_lines,
        page_overlap_style: defaults.page_overlap_style,
        invert_night_images: defaults.invert_night_images,
        smooth_images: defaults.smooth_images,
        link_vertical_margins: defaults.link_vertical_margins,
        ..settings
    }
}

/// Foreground pagination suppresses in-page footnote bands in scroll and
/// custom hidden-flow layouts. Background indexes must use the same effective
/// settings or their chapter totals can disagree with the visible document.
pub(super) fn configured_layout_settings(config: &BookConfig) -> Settings {
    Settings {
        in_page_footnotes: config.settings.in_page_footnotes
            && !config.scroll
            && !config.hidden_flows.enabled,
        ..config.effective_settings()
    }
}

/// Facing EPUBs paginate each leaf at half of the viewport width. Keep this
/// calculation shared with the foreground layout so the whole-book worker
/// measures the same page geometry.
pub(super) fn configured_facing_settings(config: &BookConfig, full: Settings) -> Option<Settings> {
    let geometry = config.requested_facing_geometry()?;
    let width = geometry.leaf_width();
    let margin_limit = width / 4;
    Some(Settings {
        width,
        margin: config.settings.margin.min(margin_limit),
        margin_sides: None,
        margin_left: Some(config.settings.left_margin().min(margin_limit)),
        margin_right: Some(config.settings.right_margin().min(margin_limit)),
        margin_top: Some(config.settings.top_margin()),
        margin_bottom: Some(config.settings.bottom_margin()),
        ..full
    })
}

/// The active chapter can fall back to the full viewport when its source uses
/// vertical writing, even while facing pages remain enabled for other items.
pub(super) fn configured_probe_settings(config: &BookConfig, vertical: bool) -> Settings {
    let full = configured_layout_settings(config);
    if vertical {
        full
    } else {
        configured_facing_settings(config, full).unwrap_or(full)
    }
}

fn same_spine(expected: &[Chapter], actual: &[Chapter]) -> bool {
    expected.len() == actual.len()
        && expected.iter().zip(actual).all(|(expected, actual)| {
            expected.href == actual.href
                && expected.nonlinear == actual.nonlinear
                && expected.is_svg == actual.is_svg
        })
}

fn checked_prefix(samples: &[Option<PageSample>]) -> Option<Vec<usize>> {
    let mut prefix = Vec::with_capacity(samples.len() + 1);
    let mut total = 0_usize;
    prefix.push(total);
    for sample in samples {
        let count = sample.as_ref()?.count;
        if count == 0 {
            return None;
        }
        total = total.checked_add(count)?;
        prefix.push(total);
    }
    Some(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{PAGE_HEIGHT, Reading};
    use primitive_app::{App, WIDTH};

    fn sample(count: usize) -> Option<PageSample> {
        Some(PageSample {
            source_revision: 1,
            count,
        })
    }

    #[test]
    fn screen_pages_prefix_rejects_incomplete_zero_and_overflowing_counts() {
        assert_eq!(
            checked_prefix(&[sample(3), sample(1), sample(7)]),
            Some(vec![0, 3, 4, 11])
        );
        assert_eq!(checked_prefix(&[sample(3), None, sample(7)]), None);
        assert_eq!(checked_prefix(&[sample(0)]), None);
        assert_eq!(checked_prefix(&[sample(usize::MAX), sample(1)]), None);
    }

    pub(super) fn config(fixture: &str) -> BookConfig {
        BookConfig {
            viewport: crate::session::ReadingViewport::PORTRAIT,
            user_styles: Default::default(),
            user_hyphenation: Default::default(),
            engine: Engine::Parley,
            book: crate::test_fixture(fixture),
            fonts: vec![crate::test_fixture("fonts/Silkscreen-Regular.ttf")],
            font_roles: Default::default(),
            settings: Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                font_size: 58.0,
                status_header_height: 48,
                ..Settings::default()
            },
            scroll: false,
            facing_pages: false,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
        }
    }

    #[test]
    fn screen_pages_map_normal_layouts_in_spine_order_and_reset_on_usb() {
        let mut reading = Reading::restore(config("field-notes-epub2.epub"), 1, 0, None).unwrap();
        let second = reading.probe.page_count();
        assert_eq!(reading.whole_book_screen_pages(), None);
        reading.jump(1, None).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);

        reading.jump(0, None).unwrap();
        let first = reading.probe.page_count();
        assert_eq!(reading.whole_book_screen_pages(), Some((1, first + second)));
        reading.jump(1, None).unwrap();
        assert_eq!(
            reading.whole_book_screen_pages(),
            Some((first + 1, first + second))
        );
        let cache = reading.config.screen_pages.0.borrow();
        let complete = cache.as_ref().unwrap();
        assert_eq!(
            complete.position(0, first - 1),
            Some((first, first + second))
        );
        assert_eq!(
            complete.position(1, second - 1),
            Some((first + second, first + second))
        );
        assert_eq!(complete.position(1, second), None);
        assert_eq!(complete.position(2, 0), None);
        drop(cache);

        let mut cache = reading.config.screen_pages.0.borrow_mut();
        let complete = cache.as_mut().unwrap();
        let mut invalid = PageSample::new(&reading.probe);
        invalid.source_revision ^= 1;
        complete.record(1, &reading.probe.chapter, invalid);
        assert_eq!(complete.position(1, 0), None);
        drop(cache);

        reading.storage_returned().unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
        reading.jump(0, None).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
        reading.jump(1, None).unwrap();
        assert!(reading.whole_book_screen_pages().is_some());
        assert!(reading.jump(usize::MAX, None).is_err());
        assert_eq!(reading.whole_book_screen_pages(), None);
    }

    #[test]
    fn screen_pages_invalidate_css_font_fallback_and_geometry_changes() {
        let mut reading = Reading::open(config("field-notes-epub2.epub")).unwrap();
        reading.jump(1, None).unwrap();
        assert!(reading.whole_book_screen_pages().is_some());
        let mut config = reading.config.clone();
        config.user_styles =
            user_styles::Snapshot::new("p { font-size: 125% !important; }".into()).unwrap();
        reading = Reading::restore(config, 1, 0, None).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
        reading.jump(0, None).unwrap();
        assert!(reading.whole_book_screen_pages().is_some());

        let mut fonts = reading.config.fonts.clone();
        fonts.push(crate::test_fixture("fonts/NotoSans-Regular.ttf"));
        reading.set_fonts(fonts, Default::default()).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
        reading.jump(1, None).unwrap();
        assert!(reading.whole_book_screen_pages().is_some());

        let settings = Settings {
            height: PAGE_HEIGHT - 64,
            ..reading.config.settings
        };
        reading.reflow(settings).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
        reading.jump(0, None).unwrap();
        assert!(reading.whole_book_screen_pages().is_some());
        // Scrolling keeps the line layout, so the paged count still describes the book;
        // Go to page and relative jumps use it while scrolling.
        reading.set_scroll(true).unwrap();
        reading.jump(1, None).unwrap();
        assert!(reading.whole_book_screen_pages().is_some());
        reading.set_scroll(false).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
        // Facing pages change the page geometry: the count is dropped at once, then
        // rebuilt for spreads, like the reflow case above.
        let single = reading.whole_book_screen_pages();
        reading.set_facing_pages(true).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
        reading.jump(0, None).unwrap();
        let spreads = reading.whole_book_screen_pages();
        assert!(spreads.is_some());
        assert_ne!(spreads, single, "the count describes spreads, not single pages");
    }

    #[test]
    fn screen_pages_keep_the_completed_count_through_repaints() {
        let mut reading = Reading::open(config("field-notes-epub2.epub")).unwrap();
        reading.jump(1, None).unwrap();
        let expected = reading.whole_book_screen_pages().unwrap();
        let anchor = reading.anchor();
        let mut settings = reading.config.settings;
        settings.font_gamma_index = 24;
        settings.text_contrast = true;
        reading.reflow(settings).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), Some(expected));

        settings.page_overlap_enabled = true;
        settings.page_overlap_lines = 7;
        settings.page_overlap_style = crate::PageOverlapStyle::Line;
        reading.reflow(settings).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), Some(expected));

        settings.invert_night_images = true;
        settings.link_vertical_margins = true;
        reading.reflow(settings).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), Some(expected));
        assert_eq!(reading.anchor(), anchor);

        settings.font_size += 8.0;
        reading.reflow(settings).unwrap();
        assert_eq!(reading.whole_book_screen_pages(), None);
    }

    #[test]
    fn screen_pages_keep_default_layouts_out_and_index_vertical_layouts() {
        let mut default_config = config("field-notes-epub2.epub");
        default_config.settings.status_header_height = 0;
        let mut default_reading = Reading::open(default_config).unwrap();
        default_reading.jump(1, None).unwrap();
        assert!(default_reading.config.screen_pages.0.borrow().is_none());

        let mut vertical = Reading::open(config("vertical-chapters.epub")).unwrap();
        vertical.jump(1, None).unwrap();
        assert!(vertical.probe.is_vertical());
        assert!(vertical.can_index_document_screen_pages());
        vertical.jump(2, None).unwrap();
        vertical.jump(0, None).unwrap();
        assert!(vertical.whole_book_screen_pages().is_some());
    }
}
