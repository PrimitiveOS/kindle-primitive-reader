use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use crate::scan_deskew::{DeskewCache, FULL_PAGE, Quad, source_rect};
use hayro::kurbo::{Affine, Point, Rect as SourceRect};
use primitive_app::{WIDTH, with_storage};
use primitive_ui::{CAPTION, Canvas, GrayImage, Input, Rect, TextStyle};

use crate::Result;
use crate::comic::{Comic, ImagePage};
use crate::djvu::{Djvu, MAX_DJVU_BYTES};
use crate::fixed::{
    MAX_PDF_BYTES, Pdf, PdfLink, PdfLinkTarget, PdfOutlineItem, RenderRequest, pdf_open_timing,
};
use crate::fixed_epub::{FixedEpub, FixedSpread, SpreadPlan};
use crate::fixed_text::{PdfPageText, PdfTextRect, PdfTextSpan};
use crate::library::hidden_flows::{HiddenFlows, PageFlows, ResolvedPoint};
use crate::library::{
    ContinuousCrop, DEFAULT_CROP_MARGIN, DocumentFormat, FixedContentFit, FixedPreferences as View,
    FixedReflowAlignment, FixedReflowColumns, FixedReflowDirection, FixedReflowSpacing,
    FixedReflowWordGap, FixedTextReflowDirection, FixedTileAxis, FixedTileZoom, HighlightPage,
    MAX_CONTINUOUS_GAP, MAX_CROP_MARGIN, MAX_HIGHLIGHT_TEXT_BYTES, PdfHighlight,
    SCAN_GAMMA_DEFAULT, valid_scan_gamma,
};
use crate::pdf_crop::{self, Seed, Seeds};
use crate::session::{
    PAGE_HEIGHT, PAGE_REFRESH_GAP, PagePaint, PageTurns, ReadingViewport, draw_document_and_footer,
};

#[path = "fixed_selection_range.rs"]
mod selection_range;

#[path = "comic_panel.rs"]
mod comic_panel;

#[path = "fixed_page_overlap.rs"]
mod page_overlap;

#[path = "pdf_text_session.rs"]
mod pdf_text_session;
use pdf_text_session::ReadingPdf;

#[cfg(test)]
#[path = "fixed_viewport_tests.rs"]
mod viewport_tests;

pub(crate) const SMALLER: Rect = Rect::new(840, PAGE_HEIGHT as i32 + 5, 120, 60);
const LARGER: Rect = Rect::new(974, PAGE_HEIGHT as i32 + 5, 120, 60);
pub(crate) const SEARCH_FIT_CLOSE: Rect = Rect::new(
    SMALLER.x,
    SMALLER.y,
    LARGER.x + LARGER.w - SMALLER.x,
    SMALLER.h,
);
const ZOOM: [f32; 5] = [1.0, 1.25, 1.5, 2.0, 3.0];
const MIN_ZOOM_FACTOR_HUNDREDTHS: u16 = 10;
const MAX_ZOOM_FACTOR_HUNDREDTHS: u16 = 2000;
const MAX_OCR_RASTER_SIDE: f32 = 1800.0;
const MAX_OCR_CACHE_BYTES: u64 = 512 * 1024;
const MAX_OCR_CACHE_PAGES: usize = 32;
const THUMBNAIL_WIDTH: u32 = 220;
const THUMBNAIL_HEIGHT: u32 = 300;
const SPREAD_GUTTER: u32 = 12;
const MAX_CONTRAST_SAMPLES: usize = 32_768;
const KOREADER_DEFAULT_FIXED_PAGE_MARGIN: f64 = 0.10;
const KINDLE_DISPLAY_DPI: f64 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameSize {
    width: u32,
    height: u32,
}

impl FrameSize {
    const fn portrait(height: u32) -> Self {
        Self {
            width: WIDTH,
            height,
        }
    }

    const fn with_height(self, height: u32) -> Self {
        Self { height, ..self }
    }
}

pub(crate) struct FixedReading {
    viewport: ReadingViewport,
    viewport_owner: Rc<()>,
    retained_viewport_anchor: Option<ViewportAnchor>,
    presentation_generation: u64,
    overlap_cue: Option<crate::session::page_overlap::Marker>,
    hidden_flows: Option<PageFlows>,
    crop_seeds: Seeds,
    detected_crops: CropCache,
    source: FixedDocument,
    provider_override: Option<crate::reading_profiles::FixedProvider>,
    page: usize,
    view: View,
    free_zoom_origin: Option<FreeZoomOrigin>,
    frame: GrayImage,
    dewatermark_threshold_cache: RefCell<Option<Option<crate::scan_dewatermark::ThresholdMap>>>,
    regional_raster_cache: RefCell<VecDeque<(usize, u32, u32, Vec<RegionalTextBox>)>>,
    deskew_cache: DeskewCache,
    visible: Vec<VisiblePage>,
    epub_spreads: Option<EpubSpreads>,
    turns: PageTurns,
    pending_scroll: (f32, f32),
    end_attempt: bool,
    outline: Vec<PdfOutlineItem>,
    ocr_path: Option<PathBuf>,
    last_ocr: Option<(usize, CachedRecognition)>,
    pub(crate) ocr_language: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ViewportAnchor {
    PageCenter(Point),
    Continuous(ContinuousAnchor),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ContinuousAnchor {
    page: usize,
    point: Point,
    row: f64,
}

#[derive(Clone, Copy, PartialEq)]
struct ViewportBasis {
    generation: u64,
    viewport: ReadingViewport,
    frame_size: FrameSize,
    page: usize,
    view: View,
    anchor: Option<ViewportAnchor>,
}

#[derive(Clone, Copy)]
struct FreeZoomOrigin {
    return_page: usize,
    zoom_page: usize,
    view: View,
    zoom_scale: f32,
}

/// A rendered resize waiting for the runtime's frame and input handoff.
#[allow(dead_code)] // The live viewport runner will use the staged frame before committing.
pub(crate) struct PreparedFixedViewport {
    owner: Rc<()>,
    basis: ViewportBasis,
    overlap_cue: Option<crate::session::page_overlap::Marker>,
    viewport: ReadingViewport,
    view: View,
    frame: GrayImage,
    visible: Vec<VisiblePage>,
    page: usize,
    anchor: Option<ViewportAnchor>,
    deskew_cache: DeskewCache,
    epub_spreads: Option<EpubSpreads>,
    detected_crops: Option<CropCache>,
}

impl PreparedFixedViewport {
    #[allow(dead_code)]
    pub(crate) fn frame(&self) -> &GrayImage {
        &self.frame
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
struct CachedRecognition {
    language: String,
    text: PdfPageText,
}

struct VisiblePage {
    index: usize,
    size: (f32, f32),
    crop: Option<PdfTextRect>,
    rows: Range<u32>,
    request: RenderRequest,
    correction: Affine,
}

impl VisiblePage {
    fn transform(&self) -> Result<Affine> {
        Ok(self.request.page_to_viewport(self.size)? * self.correction)
    }

    fn viewport_rect(&self, width: u32) -> hayro::kurbo::Rect {
        hayro::kurbo::Rect::new(
            0.0,
            f64::from(self.rows.start),
            f64::from(width),
            f64::from(self.rows.end),
        )
    }

    fn contains_source(&self, source: Point, width: u32) -> bool {
        source_rect(self.size, self.crop.unwrap_or(FULL_PAGE)).contains(source)
            && self
                .transform()
                .is_ok_and(|transform| self.viewport_rect(width).contains(transform * source))
    }
}

pub(crate) enum CropEdit {
    SemiAuto(Seed),
    Manual(Seed),
    Auto,
    Reset,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CropMode {
    SemiAuto,
    ContentFit,
    Continuous(ContinuousCrop),
}

impl CropMode {
    fn for_view(view: View) -> Option<Self> {
        if view.semi_auto_crop {
            Some(Self::SemiAuto)
        } else if view.content_fit.is_some() || view.manual_zoom {
            Some(Self::ContentFit)
        } else if view.continuous {
            view.continuous_crop.map(Self::Continuous)
        } else {
            None
        }
    }

    fn uses_margin(self) -> bool {
        matches!(
            self,
            Self::SemiAuto | Self::ContentFit | Self::Continuous(ContinuousCrop::Auto)
        )
    }
}

type CropCache = RefCell<BTreeMap<(usize, CropMode, u8), PdfTextRect>>;

#[derive(Clone, Copy)]
struct PageCrops<'a> {
    mode: CropMode,
    margin: u8,
    seeds: &'a Seeds,
    cache: &'a CropCache,
}

impl<'a> PageCrops<'a> {
    fn for_view(view: View, seeds: &'a Seeds, cache: &'a CropCache) -> Option<Self> {
        CropMode::for_view(view).map(|mode| Self {
            mode,
            margin: if mode.uses_margin() {
                view.crop_margin()
            } else {
                DEFAULT_CROP_MARGIN
            },
            seeds,
            cache,
        })
    }

    fn resolve(self, source: &FixedDocument, page: usize) -> Result<PdfTextRect> {
        let key = (page, self.mode, self.margin);
        if let Some(crop) = self.cache.borrow().get(&key).copied() {
            return Ok(crop);
        }
        let seed = self.seeds.get(page);
        let crop = if let FixedDocument::Pdf(pdf) = source {
            match self.mode {
                CropMode::SemiAuto => pdf_crop::detect(pdf, page, seed, WIDTH, self.margin),
                CropMode::ContentFit => pdf_crop::full_auto(pdf, page, seed, WIDTH, self.margin),
                CropMode::Continuous(ContinuousCrop::Manual) => pdf_crop::manual(pdf, page, seed),
                CropMode::Continuous(ContinuousCrop::Auto) => {
                    pdf_crop::full_auto(pdf, page, seed, WIDTH, self.margin)
                }
            }?
        } else {
            source.content_crop(page, self.margin, seed)?
        };
        let mut cache = self.cache.borrow_mut();
        if cache.len() == 64 {
            cache.pop_first();
        }
        cache.insert(key, crop);
        Ok(crop)
    }
}

struct EpubSpreads {
    plan: SpreadPlan,
    available: bool,
    right_to_left: bool,
}

pub(crate) enum FixedJump {
    /// Upright source points for PDF XYZ links and scan viewport history.
    LinkPoint(Point),
    /// A PDF FitH/FitV point and the fitting axis to install atomically.
    FitPoint(Point, crate::fixed::PdfDestinationFit),
    /// A PDF Fit destination: center the whole page at page-fit scale.
    FitPage,
    /// A validated upright PDF rectangle and its exact fitted scale.
    FitRectangle(SourceRect, f32),
    /// Source word rectangles in reading order, normalized to the upright page.
    Regions(Vec<PdfTextRect>),
}

/// Approximate a text block from adjacent extracted line rectangles. The
/// overlap/alignment checks keep a neighboring newspaper column from joining
/// the tapped paragraph while allowing indented and short final lines.
#[cfg(test)]
fn regional_text_block(lines: &[PdfTextSpan], point: Point) -> Option<PdfTextRect> {
    let lines: Vec<_> = lines.iter().map(|line| line.bounds).collect();
    regional_text_rect_block(&lines, point)
}

#[cfg(test)]
fn regional_text_rect_block(lines: &[PdfTextRect], point: Point) -> Option<PdfTextRect> {
    regional_text_rect_block_with_tolerance(lines, point, 0.04).map(pad_regional_text_block)
}

/// KOReader's raster `getPageBlock` clips split text-block rectangles to the
/// tap's scanline, then intersects the chosen rectangle with the
/// overlap-combined block that contains the tap.
#[derive(Clone, Copy)]
struct RegionalTextBox {
    box_rect: RegionalBoxRect,
    merged_block: RegionalBoxRect,
}

type RegionalBoxRect = (i32, i32, i32, i32);

fn regional_raster_text_block(
    boxes: &[RegionalTextBox],
    point: Point,
    width: u32,
    height: u32,
) -> Option<PdfTextRect> {
    if width == 0 || height == 0 || point.x < 0.0 || point.y < 0.0 || point.x > 1.0 || point.y > 1.0
    {
        return None;
    }
    let x = (point.x * f64::from(width)) as f32;
    let y = (point.y * f64::from(height)) as f32;
    let parent =
        boxes
            .iter()
            .map(|region| region.merged_block)
            .find(|&(left, top, right, bottom)| {
                left as f32 <= x && x <= right as f32 && top as f32 <= y && y <= bottom as f32
            })?;

    // KOPTContext:getPageBlock clips the stored split boxes to [floor(y),
    // floor(y) + 2), expands each clipped box one pixel at top/left, merges
    // overlaps, then intersects the selected scanline span with the full
    // overlap-combined region containing the tap.
    let scanline_top = (point.y * f64::from(height)) as i32;
    let scanline_bottom = scanline_top.saturating_add(2).min(height as i32);
    let clipped = boxes
        .iter()
        .filter_map(|region| {
            let (left, top, right, bottom) = region.box_rect;
            let clipped_left = left.max(0);
            let clipped_top = top.max(scanline_top);
            let clipped_right = right.min(width as i32);
            let clipped_bottom = bottom.min(scanline_bottom);
            (clipped_left < clipped_right && clipped_top < clipped_bottom).then_some((
                clipped_left - 1,
                clipped_top - 1,
                clipped_right,
                clipped_bottom,
            ))
        })
        .collect::<Vec<_>>();
    let selected = regional_combine_overlaps(clipped)
        .into_iter()
        .find(|&(left, _, right, _)| left as f32 <= x && x <= right as f32)?;
    // The scanline span gives the block's horizontal extent; its vertical extent
    // is the whole combined region containing the tap (koptcontext getPageBlock),
    // so a multi-line block zooms as a block rather than as one scanline.
    let (left, _, right, _) = selected;
    let (parent_left, parent_top, parent_right, parent_bottom) = parent;
    let x0 = left.max(parent_left);
    let y0 = parent_top;
    let x1 = right.min(parent_right);
    let y1 = parent_bottom;
    (x0 < x1 && y0 < y1).then_some(PdfTextRect {
        x0: x0 as f32 / width as f32,
        y0: y0 as f32 / height as f32,
        x1: x1 as f32 / width as f32,
        y1: y1 as f32 / height as f32,
    })
}

#[cfg(test)]
fn regional_text_rect_block_with_tolerance(
    lines: &[PdfTextRect],
    point: Point,
    hit_tolerance: f32,
) -> Option<PdfTextRect> {
    let mut ordered: Vec<_> = lines
        .iter()
        .copied()
        .filter(|rect| {
            rect.x0.is_finite()
                && rect.y0.is_finite()
                && rect.x1.is_finite()
                && rect.y1.is_finite()
                && rect.x0 >= 0.0
                && rect.y0 >= 0.0
                && rect.x0 < rect.x1
                && rect.y0 < rect.y1
                && rect.x1 <= 1.0
                && rect.y1 <= 1.0
        })
        .collect();
    ordered.sort_by(|left, right| left.y0.total_cmp(&right.y0));
    let (px, py) = (point.x as f32, point.y as f32);
    let (target, _) = ordered.iter().enumerate().min_by(|(_, left), (_, right)| {
        rect_distance_squared(**left, px, py).total_cmp(&rect_distance_squared(**right, px, py))
    })?;
    if rect_distance_squared(ordered[target], px, py) > hit_tolerance.powi(2) {
        return None;
    }
    let seed = ordered[target];
    let mut column: Vec<_> = ordered
        .into_iter()
        .filter(|line| same_text_column(seed, *line))
        .collect();
    column.sort_by(|left, right| left.y0.total_cmp(&right.y0));
    let target = column.iter().position(|line| *line == seed).unwrap_or(0);
    let mut first = target;
    while first > 0 && adjacent_text_lines(column[first - 1], column[first]) {
        first -= 1;
    }
    let mut last = target;
    while last + 1 < column.len() && adjacent_text_lines(column[last], column[last + 1]) {
        last += 1;
    }
    let block = column[first..=last]
        .iter()
        .copied()
        .reduce(union_text_rect)?;
    Some(block)
}

#[cfg(test)]
fn pad_regional_text_block(block: PdfTextRect) -> PdfTextRect {
    let pad_x = text_rect_width(block) * 0.015;
    let pad_y = text_rect_height(block).max(0.008) * 0.18;
    PdfTextRect {
        x0: (block.x0 - pad_x).max(0.0),
        y0: (block.y0 - pad_y).max(0.0),
        x1: (block.x1 + pad_x).min(1.0),
        y1: (block.y1 + pad_y).min(1.0),
    }
}

/// Threshold and reduce a page to Leptonica's 150–200 dpi segmentation scale.
/// `pixGetRegionsBinary` starts with `pixReduceRankBinaryCascade(..., 1, 0, 0,
/// 0)`: its rank-1 reduction keeps a reduced pixel when any source pixel in
/// the 2×2 cell is ink.
fn regional_reduce_rank(pixels: &[u8], width: usize, height: usize) -> (Vec<u8>, usize, usize) {
    regional_reduce_rank_with_level(pixels, width, height, 1)
}

fn regional_reduce_rank_with_level(
    pixels: &[u8],
    width: usize,
    height: usize,
    level: usize,
) -> (Vec<u8>, usize, usize) {
    let reduced_width = width / 2;
    let reduced_height = height / 2;
    let mut reduced = vec![0; reduced_width * reduced_height];
    for y in 0..reduced_height {
        for x in 0..reduced_width {
            let source = y * 2 * width + x * 2;
            let ink = (pixels[source] < 128) as usize
                + (pixels[source + 1] < 128) as usize
                + (pixels[source + width] < 128) as usize
                + (pixels[source + width + 1] < 128) as usize;
            reduced[y * reduced_width + x] = u8::from(ink >= level.max(1));
        }
    }
    (reduced, reduced_width, reduced_height)
}

/// Rank-reduce a binary mask (non-zero is foreground) by two. The grayscale
/// reduction above reads values below 128 as ink, which would count every
/// pixel of a 0/1 mask and mark the whole page as halftone.
fn regional_reduce_mask(
    mask: &[u8],
    width: usize,
    height: usize,
    level: usize,
) -> (Vec<u8>, usize, usize) {
    let reduced_width = width / 2;
    let reduced_height = height / 2;
    let mut reduced = vec![0; reduced_width * reduced_height];
    for y in 0..reduced_height {
        for x in 0..reduced_width {
            let source = y * 2 * width + x * 2;
            let ink = usize::from(mask[source] != 0)
                + usize::from(mask[source + 1] != 0)
                + usize::from(mask[source + width] != 0)
                + usize::from(mask[source + width + 1] != 0);
            reduced[y * reduced_width + x] = u8::from(ink >= level.max(1));
        }
    }
    (reduced, reduced_width, reduced_height)
}

/// Apply one rectangular binary morphology pass with a sliding sum. Leptonica
/// uses brick close/open sequences for text-line and text-block masks; keeping
/// this separable makes the same page-scale operations bounded on the Kindle.
fn regional_morph_pass(
    input: &[u8],
    width: usize,
    height: usize,
    span: usize,
    horizontal: bool,
    dilate: bool,
) -> Vec<u8> {
    let mut output = vec![0; input.len()];
    let (outer, inner) = if horizontal {
        (height, width)
    } else {
        (width, height)
    };
    let before = span / 2;
    let after = span - before - 1;
    let mut prefix = vec![0usize; inner + 1];
    for fixed in 0..outer {
        prefix[0] = 0;
        for along in 0..inner {
            let index = if horizontal {
                fixed * width + along
            } else {
                along * width + fixed
            };
            prefix[along + 1] = prefix[along] + (input[index] != 0) as usize;
        }
        for along in 0..inner {
            let start = along.saturating_sub(before);
            let end = (along + after + 1).min(inner);
            let count = prefix[end] - prefix[start];
            let complete = along >= before && along + after < inner;
            let value = if dilate {
                count > 0
            } else {
                complete && count == span
            };
            let index = if horizontal {
                fixed * width + along
            } else {
                along * width + fixed
            };
            output[index] = u8::from(value);
        }
    }
    output
}

fn regional_close_horizontal(input: &[u8], width: usize, height: usize, span: usize) -> Vec<u8> {
    let dilated = regional_morph_pass(input, width, height, span, true, true);
    regional_morph_pass(&dilated, width, height, span, true, false)
}

fn regional_open_square(input: &[u8], width: usize, height: usize, span: usize) -> Vec<u8> {
    let eroded = regional_morph_pass(input, width, height, span, true, false);
    let eroded = regional_morph_pass(&eroded, width, height, span, false, false);
    let dilated = regional_morph_pass(&eroded, width, height, span, true, true);
    regional_morph_pass(&dilated, width, height, span, false, true)
}

fn regional_close_rect(
    input: &[u8],
    width: usize,
    height: usize,
    horizontal_span: usize,
    vertical_span: usize,
) -> Vec<u8> {
    let mut dilated = input.to_vec();
    if horizontal_span > 1 {
        dilated = regional_morph_pass(&dilated, width, height, horizontal_span, true, true);
    }
    if vertical_span > 1 {
        dilated = regional_morph_pass(&dilated, width, height, vertical_span, false, true);
    }
    if horizontal_span > 1 {
        dilated = regional_morph_pass(&dilated, width, height, horizontal_span, true, false);
    }
    if vertical_span > 1 {
        dilated = regional_morph_pass(&dilated, width, height, vertical_span, false, false);
    }
    dilated
}

/// Match Leptonica's `pixCloseSafeBrick`: add an OFF border rounded up to full
/// 32-bit words from the largest brick half-span, close the padded mask, then
/// crop back to the source dimensions.
fn regional_close_rect_safe(
    input: &[u8],
    width: usize,
    height: usize,
    horizontal_span: usize,
    vertical_span: usize,
) -> Vec<u8> {
    if width == 0 || height == 0 || input.len() != width.saturating_mul(height) {
        return Vec::new();
    }
    let max_transition = (horizontal_span / 2).max(vertical_span / 2);
    let pad = max_transition.saturating_add(31) / 32 * 32;
    let padded_width = width.saturating_add(pad.saturating_mul(2));
    let padded_height = height.saturating_add(pad.saturating_mul(2));
    let mut padded = vec![0u8; padded_width.saturating_mul(padded_height)];
    for y in 0..height {
        let source = y * width;
        let target = (y + pad) * padded_width + pad;
        padded[target..target + width].copy_from_slice(&input[source..source + width]);
    }
    let closed = regional_close_rect(
        &padded,
        padded_width,
        padded_height,
        horizontal_span,
        vertical_span,
    );
    let mut output = vec![0u8; input.len()];
    for y in 0..height {
        let source = (y + pad) * padded_width + pad;
        let target = y * width;
        output[target..target + width].copy_from_slice(&closed[source..source + width]);
    }
    output
}

fn regional_open_rect(
    input: &[u8],
    width: usize,
    height: usize,
    horizontal_span: usize,
    vertical_span: usize,
) -> Vec<u8> {
    let mut eroded = input.to_vec();
    if horizontal_span > 1 {
        eroded = regional_morph_pass(&eroded, width, height, horizontal_span, true, false);
    }
    if vertical_span > 1 {
        eroded = regional_morph_pass(&eroded, width, height, vertical_span, false, false);
    }
    if horizontal_span > 1 {
        eroded = regional_morph_pass(&eroded, width, height, horizontal_span, true, true);
    }
    if vertical_span > 1 {
        eroded = regional_morph_pass(&eroded, width, height, vertical_span, false, true);
    }
    eroded
}

/// Build Leptonica-style text-block boxes: join text lines vertically, remove
/// narrow horizontal bridges, close each block independently, apply the
/// upstream component filters, then greedily split each component into
/// rectangles as KOReader does in `findPageBlocks`.
fn regional_text_block_components(
    text_lines: &[u8],
    vertical_whitespace: &[u8],
    width: usize,
    height: usize,
) -> Vec<(usize, usize, usize, usize)> {
    let joined = regional_close_rect(text_lines, width, height, 1, 10);
    let separated = regional_open_rect(&joined, width, height, 4, 1);
    let candidates = regional_components(&separated, width, height);
    let mut mask = vec![0; text_lines.len()];
    const EDGE: usize = 16;
    for (left, top, right, bottom) in candidates {
        let crop_left = left.saturating_sub(EDGE);
        let crop_top = top.saturating_sub(EDGE);
        let crop_right = (right + EDGE).min(width);
        let crop_bottom = (bottom + EDGE).min(height);
        let crop_width = crop_right - crop_left;
        let crop_height = crop_bottom - crop_top;
        let mut crop = vec![0; crop_width * crop_height];
        for y in top..bottom {
            let source_start = y * width + left;
            let target_start = (y - crop_top) * crop_width + (left - crop_left);
            crop[target_start..target_start + (right - left)]
                .copy_from_slice(&separated[source_start..source_start + (right - left)]);
        }
        // pixGenTextblockMask runs a 30×30 close and 3×3 dilation per
        // connected component, so neighboring columns never join here.
        let closed = regional_close_rect(&crop, crop_width, crop_height, 30, 30);
        let expanded = regional_morph_pass(&closed, crop_width, crop_height, 3, true, true);
        let expanded = regional_morph_pass(&expanded, crop_width, crop_height, 3, false, true);
        for y in 0..crop_height {
            let target_start = (crop_top + y) * width + crop_left;
            let source_start = y * crop_width;
            for x in 0..crop_width {
                if expanded[source_start + x] != 0 {
                    mask[target_start + x] = 1;
                }
            }
        }
    }
    let mask = regional_close_rect_safe(&mask, width, height, 10, 1);
    let mut without_whitespace = mask;
    for (pixel, whitespace) in without_whitespace.iter_mut().zip(vertical_whitespace) {
        if *whitespace != 0 {
            *pixel = 0;
        }
    }

    // `pixGenTextblockMask` keeps 8-connected components at least 25×5, then
    // `pixGetRegionsBinary` applies a 60×60 either-dimension filter using
    // 4-connectivity before expanding the surviving mask to source resolution.
    let line_components = regional_component_pixels(&without_whitespace, width, height)
        .into_iter()
        .filter(|(bounds, _)| {
            let (left, top, right, bottom) = *bounds;
            right - left >= 25 && bottom - top >= 5
        });
    let mut textblock_mask = vec![0u8; without_whitespace.len()];
    for (bounds, pixels) in line_components {
        let _ = bounds;
        for index in pixels {
            textblock_mask[index] = 1;
        }
    }
    let mut large_components = vec![0u8; textblock_mask.len()];
    for (bounds, pixels) in
        regional_component_pixels_with_connectivity(&textblock_mask, width, height, false)
    {
        let (left, top, right, bottom) = bounds;
        if right - left < 60 && bottom - top < 60 {
            continue;
        }
        for index in pixels {
            large_components[index] = 1;
        }
    }
    let expanded_width = width.saturating_mul(2);
    let expanded_height = height.saturating_mul(2);
    let expanded = regional_expand_replicate(&large_components, width, height);
    let expanded = regional_morph_pass(&expanded, expanded_width, expanded_height, 3, true, true);
    let expanded = regional_morph_pass(&expanded, expanded_width, expanded_height, 3, false, true);

    let mut split = Vec::new();
    for (bounds, pixels) in regional_component_pixels(&expanded, expanded_width, expanded_height) {
        let (left, top, right, bottom) = bounds;
        let component_width = right - left;
        let component_height = bottom - top;
        let mut component = vec![0u8; component_width * component_height];
        for index in pixels {
            let x = index % expanded_width;
            let y = index / expanded_width;
            component[(y - top) * component_width + (x - left)] = 1;
        }
        split.extend(
            regional_split_component(&component, component_width, component_height)
                .into_iter()
                .map(|(x0, y0, x1, y1)| (x0 + left, y0 + top, x1 + left, y1 + top)),
        );
    }
    split
}

type RegionalPixelRect = (usize, usize, usize, usize);

/// Return each eight-connected component with its foreground pixel indices.
/// Keeping component membership avoids accidentally splitting a neighboring
/// component whose bounding rectangle happens to overlap this one.
fn regional_component_pixels(
    mask: &[u8],
    width: usize,
    height: usize,
) -> Vec<(RegionalPixelRect, Vec<usize>)> {
    regional_component_pixels_with_connectivity(mask, width, height, true)
}

fn regional_component_pixels_with_connectivity(
    mask: &[u8],
    width: usize,
    height: usize,
    eight_connected: bool,
) -> Vec<(RegionalPixelRect, Vec<usize>)> {
    if width == 0 || height == 0 || mask.len() != width.saturating_mul(height) {
        return Vec::new();
    }
    let mut seen = vec![0u8; mask.len()];
    let mut queue = Vec::<usize>::new();
    let mut components = Vec::new();
    for seed in 0..mask.len() {
        if mask[seed] == 0 || seen[seed] != 0 {
            continue;
        }
        seen[seed] = 1;
        queue.push(seed);
        let (mut left, mut right, mut top, mut bottom) =
            (seed % width, seed % width, seed / width, seed / width);
        let mut cursor = 0;
        while cursor < queue.len() {
            let index = queue[cursor];
            cursor += 1;
            let x = index % width;
            let y = index / width;
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            let y0 = y.saturating_sub(1);
            let y1 = (y + 1).min(height - 1);
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(width - 1);
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if !eight_connected && nx != x && ny != y {
                        continue;
                    }
                    let neighbor = ny * width + nx;
                    if mask[neighbor] != 0 && seen[neighbor] == 0 {
                        seen[neighbor] = 1;
                        queue.push(neighbor);
                    }
                }
            }
        }
        components.push((
            (left, top, right + 1, bottom + 1),
            std::mem::take(&mut queue),
        ));
    }
    components
}

fn regional_expand_replicate_by(
    pixels: &[u8],
    width: usize,
    height: usize,
    factor: usize,
    output_width: usize,
    output_height: usize,
) -> Vec<u8> {
    let expanded_width = output_width;
    let expanded_height = output_height;
    let mut expanded = vec![0u8; expanded_width.saturating_mul(expanded_height)];
    if factor == 0 || pixels.len() != width.saturating_mul(height) {
        return expanded;
    }
    for y in 0..height {
        for x in 0..width {
            if pixels[y * width + x] == 0 {
                continue;
            }
            let target_left = x.saturating_mul(factor);
            let target_top = y.saturating_mul(factor);
            for target_y in target_top..target_top.saturating_add(factor).min(output_height) {
                expanded[target_y * expanded_width + target_left
                    ..target_y * expanded_width
                        + target_left.saturating_add(factor).min(output_width)]
                    .fill(1);
            }
        }
    }
    expanded
}

fn regional_expand_replicate(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    regional_expand_replicate_by(
        pixels,
        width,
        height,
        2,
        width.saturating_mul(2),
        height.saturating_mul(2),
    )
}

/// Recover Leptonica's text-only mask from the reduced page: detect halftone
/// regions at 1/8 of the full-page scale, expand their seeds, close the source mask, and
/// restricted-fill only the closed foreground before subtraction.
fn regional_remove_halftones(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    if pixels.len() != width.saturating_mul(height) || width < 16 || height < 16 {
        return pixels.to_vec();
    }
    let mut reduced = pixels.to_vec();
    let mut reduced_width = width;
    let mut reduced_height = height;
    for _ in 0..2 {
        (reduced, reduced_width, reduced_height) =
            regional_reduce_mask(&reduced, reduced_width, reduced_height, 4);
    }
    let seeds = regional_open_square(&reduced, reduced_width, reduced_height, 5);
    let seeds =
        regional_expand_replicate_by(&seeds, reduced_width, reduced_height, 4, width, height);
    let closed = regional_close_rect_safe(pixels, width, height, 4, 4);
    let mut filled = seeds.clone();
    let mut queue = Vec::<usize>::new();
    for (index, (&seed, &allowed)) in seeds.iter().zip(&closed).enumerate() {
        if seed != 0 && allowed != 0 {
            filled[index] = 1;
            queue.push(index);
        } else {
            filled[index] = 0;
        }
    }
    let mut cursor = 0;
    while cursor < queue.len() {
        let index = queue[cursor];
        cursor += 1;
        let x = index % width;
        let y = index / width;
        let neighbors = [
            if x > 0 { Some(index - 1) } else { None },
            if x + 1 < width { Some(index + 1) } else { None },
            if y > 0 { Some(index - width) } else { None },
            if y + 1 < height {
                Some(index + width)
            } else {
                None
            },
        ];
        for neighbor in neighbors.into_iter().flatten() {
            if closed[neighbor] != 0 && filled[neighbor] == 0 {
                filled[neighbor] = 1;
                queue.push(neighbor);
            }
        }
    }
    pixels
        .iter()
        .zip(filled)
        .map(|(pixel, halftone)| u8::from(*pixel != 0 && halftone == 0))
        .collect()
}

/// Return eight-connected mask component bounds.
fn regional_components(mask: &[u8], width: usize, height: usize) -> Vec<RegionalPixelRect> {
    regional_component_pixels(mask, width, height)
        .into_iter()
        .map(|(bounds, _)| bounds)
        .collect()
}

/// Port of Leptonica's bounded `pixSplitComponentIntoBoxa` sweep. Each pass
/// scans the remaining component from left, right, top and bottom, picks the
/// rectangle with the highest foreground-minus-background score, clears it,
/// and repeats up to KOReader's ten-rectangle limit (with no remainder box).
fn regional_split_component(pixels: &[u8], width: usize, height: usize) -> Vec<RegionalPixelRect> {
    if width < 2 || height < 2 || pixels.len() != width.saturating_mul(height) {
        return Vec::new();
    }
    const MIN_SUM: usize = 5;
    const SKIP_DISTANCE: usize = 10;
    const DELTA: usize = 20;
    const MAX_BACKGROUND: usize = 80;
    const MAX_RECTS: usize = 10;
    let mut remaining = pixels.to_vec();
    let mut bounds = (0, 0, width, height);
    let mut rectangles = Vec::new();
    for _ in 0..MAX_RECTS {
        let candidates = (0..4)
            .map(|side| {
                regional_search_rectangle(
                    &remaining,
                    width,
                    height,
                    bounds,
                    side,
                    MIN_SUM,
                    SKIP_DISTANCE,
                    DELTA,
                    MAX_BACKGROUND,
                )
            })
            .collect::<Vec<_>>();
        let mut best = 0usize;
        for index in 1..candidates.len() {
            if candidates[index].1 > candidates[best].1 {
                best = index;
            }
        }
        let (selected, score) = candidates[best];
        if score <= 0 || selected.0 >= selected.2 || selected.1 >= selected.3 {
            break;
        }
        for y in selected.1..selected.3 {
            remaining[y * width + selected.0..y * width + selected.2].fill(0);
        }
        rectangles.push(selected);
        let mut next: Option<(usize, usize, usize, usize)> = None;
        for y in bounds.1..bounds.3 {
            for x in bounds.0..bounds.2 {
                if remaining[y * width + x] != 0 {
                    next = Some(match next {
                        Some((left, top, right, bottom)) => {
                            (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1))
                        }
                        None => (x, y, x + 1, y + 1),
                    });
                }
            }
        }
        let Some(next_bounds) = next else { break };
        if next_bounds.2 - next_bounds.0 < 2 || next_bounds.3 - next_bounds.1 < 2 {
            break;
        }
        bounds = next_bounds;
    }
    rectangles
}

/// Scan one edge of the current component and return Leptonica's rectangle
/// candidate plus its score. `side` is left, right, top, bottom in that order.
#[allow(clippy::too_many_arguments)]
fn regional_search_rectangle(
    pixels: &[u8],
    width: usize,
    _height: usize,
    bounds: RegionalPixelRect,
    side: usize,
    min_sum: usize,
    skip_distance: usize,
    delta: usize,
    max_background: usize,
) -> (RegionalPixelRect, i64) {
    let (left, top, right, bottom) = bounds;
    let vertical_sweep = side < 2;
    let reverse = side == 1 || side == 3;
    let axis_start = if vertical_sweep { left } else { top };
    let axis_end = if vertical_sweep { right } else { bottom };
    let cross_start = if vertical_sweep { top } else { left };
    let cross_end = if vertical_sweep { bottom } else { right };
    let mut reference_at = None;
    let mut count_reference = 0usize;
    let mut at_reference = false;
    let mut min_value = usize::MAX;
    let mut max_value = 0usize;
    let mut score = 0i64;
    let mut scanned = 0usize;
    while scanned < axis_end - axis_start {
        let axis = if reverse {
            axis_end - scanned - 1
        } else {
            axis_start + scanned
        };
        let mut count = 0usize;
        let mut min_in_scan = usize::MAX;
        let mut max_in_scan = 0usize;
        for cross in cross_start..cross_end {
            let (x, y) = if vertical_sweep {
                (axis, cross)
            } else {
                (cross, axis)
            };
            if pixels[y * width + x] != 0 {
                count += 1;
                min_in_scan = min_in_scan.min(cross);
                max_in_scan = max_in_scan.max(cross);
            }
        }
        score += count as i64;
        if reference_at.is_none() && count >= min_sum {
            let at = if reverse {
                axis.saturating_sub(skip_distance)
            } else {
                axis.saturating_add(skip_distance)
            };
            if at < axis_start || at >= axis_end {
                return ((left, top, left + 1, top + 1), 0);
            }
            reference_at = Some(at);
        }
        if reference_at == Some(axis) {
            at_reference = true;
            count_reference = count;
            let background = max_in_scan
                .saturating_sub(min_in_scan)
                .saturating_add(usize::from(min_in_scan != usize::MAX))
                .saturating_sub(count);
            if background > max_background {
                return ((left, top, left + 1, top + 1), 0);
            }
        }
        if at_reference && count.abs_diff(count_reference) >= delta
            || at_reference && scanned + 1 == axis_end - axis_start
        {
            if min_value == usize::MAX {
                return ((left, top, left + 1, top + 1), 0);
            }
            let stop_inclusive = scanned + 1 == axis_end - axis_start;
            let (x0, y0, x1, y1) = match side {
                0 => (
                    left,
                    min_value,
                    if stop_inclusive { axis + 1 } else { axis },
                    max_value + 1,
                ),
                1 => (
                    if stop_inclusive { axis } else { axis + 1 },
                    min_value,
                    right,
                    max_value + 1,
                ),
                2 => (
                    min_value,
                    top,
                    max_value + 1,
                    if stop_inclusive { axis + 1 } else { axis },
                ),
                _ => (
                    min_value,
                    if stop_inclusive { axis } else { axis + 1 },
                    max_value + 1,
                    bottom,
                ),
            };
            if x0 >= x1 || y0 >= y1 {
                return ((left, top, left + 1, top + 1), 0);
            }
            let area = ((x1 - x0) * (y1 - y0)) as i64;
            return ((x0, y0, x1, y1), 2 * score - area);
        }
        if min_in_scan != usize::MAX {
            min_value = min_value.min(min_in_scan);
            max_value = max_value.max(max_in_scan);
        }
        scanned += 1;
    }
    ((left, top, left + 1, top + 1), 0)
}

/// `boxaCombineOverlaps` repeatedly unions intersecting rectangles until each
/// returned box is disjoint from every other box.
fn regional_combine_overlaps(mut boxes: Vec<RegionalBoxRect>) -> Vec<RegionalBoxRect> {
    let mut changed = true;
    while changed {
        changed = false;
        'merge: for first in 0..boxes.len() {
            for second in first + 1..boxes.len() {
                let a = boxes[first];
                let b = boxes[second];
                if a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3 {
                    boxes[first] = (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3));
                    boxes.remove(second);
                    changed = true;
                    break 'merge;
                }
            }
        }
    }
    boxes
}

/// Find split text-block boxes in a bounded full-page grayscale raster. The
/// threshold, rank reduction, morphology, component filters and rectangle
/// sweep follow the pinned Leptonica/KOReader pipeline within this raster.
fn regional_raster_boxes(pixels: &[u8], width: u32, height: u32) -> Vec<RegionalTextBox> {
    const MAX_SIDE: u32 = 1536;
    const MAX_PIXELS: u32 = MAX_SIDE * MAX_SIDE;
    if width < 100
        || height < 100
        || width > MAX_SIDE
        || height > MAX_SIDE
        || width.saturating_mul(height) > MAX_PIXELS
        || pixels.len() != width as usize * height as usize
    {
        return Vec::new();
    }

    let width_usize = width as usize;
    let height_usize = height as usize;
    // `pixThresholdToBinary` marks grayscale values below 128 as foreground.
    let (reduced, reduced_width, reduced_height) =
        regional_reduce_rank(pixels, width_usize, height_usize);
    if reduced_width < 100 || reduced_height < 100 {
        return Vec::new();
    }
    // `pixGetRegionsBinary` removes halftones before deriving vertical
    // whitespace and text-line masks.
    let text_pixels = regional_remove_halftones(&reduced, reduced_width, reduced_height);
    let inverted = text_pixels
        .iter()
        .map(|pixel| u8::from(*pixel == 0))
        .collect::<Vec<_>>();
    let broad_background = regional_open_rect(&inverted, reduced_width, reduced_height, 80, 60);
    let remaining_background = inverted
        .iter()
        .zip(&broad_background)
        .map(|(pixel, broad)| u8::from(*pixel != 0 && *broad == 0))
        .collect::<Vec<_>>();
    let thin_lines_removed =
        regional_open_rect(&remaining_background, reduced_width, reduced_height, 5, 1);
    let vertical_whitespace =
        regional_open_rect(&thin_lines_removed, reduced_width, reduced_height, 1, 200);
    // CRE/Leptonica closes the gaps between words (30×1), then opens a 3×3
    // neighborhood to suppress isolated specks. Pixel dimensions are in the
    // reduced raster, matching the upstream kernel scale.
    let closed = regional_close_horizontal(&text_pixels, reduced_width, reduced_height, 30);
    let text_without_whitespace = closed
        .iter()
        .zip(&vertical_whitespace)
        .map(|(pixel, whitespace)| u8::from(*pixel != 0 && *whitespace == 0))
        .collect::<Vec<_>>();
    let text_lines =
        regional_open_square(&text_without_whitespace, reduced_width, reduced_height, 3);
    let boxes = regional_text_block_components(
        &text_lines,
        &vertical_whitespace,
        reduced_width,
        reduced_height,
    );
    let adjusted_boxes = boxes
        .iter()
        .map(|&(left, top, right, bottom)| {
            (left as i32 - 1, top as i32 - 1, right as i32, bottom as i32)
        })
        .collect::<Vec<_>>();
    let merged_blocks = regional_combine_overlaps(adjusted_boxes.clone());
    let regions = adjusted_boxes
        .into_iter()
        .map(|box_rect @ (left, top, right, bottom)| {
            let center_x = (left + right) as f32 / 2.0;
            let center_y = (top + bottom) as f32 / 2.0;
            let merged = merged_blocks
                .iter()
                .find(|&&(bx0, by0, bx1, by1)| {
                    bx0 as f32 <= center_x
                        && center_x <= bx1 as f32
                        && by0 as f32 <= center_y
                        && center_y <= by1 as f32
                })
                .copied()
                .unwrap_or(box_rect);
            RegionalTextBox {
                box_rect,
                merged_block: merged,
            }
        })
        .collect::<Vec<_>>();
    regions
}

#[cfg(test)]
fn rect_distance_squared(rect: PdfTextRect, x: f32, y: f32) -> f32 {
    let dx = (rect.x0 - x).max(0.0).max(x - rect.x1);
    let dy = (rect.y0 - y).max(0.0).max(y - rect.y1);
    dx.mul_add(dx, dy * dy)
}

#[cfg(test)]
fn adjacent_text_lines(upper: PdfTextRect, lower: PdfTextRect) -> bool {
    let gap = (lower.y0 - upper.y1).max(0.0);
    let line_height = text_rect_height(upper)
        .min(text_rect_height(lower))
        .max(0.002);
    let overlap = (upper.x1.min(lower.x1) - upper.x0.max(lower.x0)).max(0.0);
    let narrow_width = text_rect_width(upper)
        .min(text_rect_width(lower))
        .max(0.001);
    let aligned = overlap / narrow_width >= 0.2
        || (upper.x0 - lower.x0).abs() <= (narrow_width * 0.55).max(0.018);
    gap <= line_height * 1.65 && aligned
}

#[cfg(test)]
fn same_text_column(seed: PdfTextRect, candidate: PdfTextRect) -> bool {
    let overlap = (seed.x1.min(candidate.x1) - seed.x0.max(candidate.x0)).max(0.0);
    let narrow_width = text_rect_width(seed)
        .min(text_rect_width(candidate))
        .max(0.001);
    overlap / narrow_width >= 0.2 || (seed.x0 - candidate.x0).abs() <= 0.05
}

#[cfg(test)]
fn text_rect_width(rect: PdfTextRect) -> f32 {
    rect.x1 - rect.x0
}

#[cfg(test)]
fn text_rect_height(rect: PdfTextRect) -> f32 {
    rect.y1 - rect.y0
}

#[cfg(test)]
fn union_text_rect(left: PdfTextRect, right: PdfTextRect) -> PdfTextRect {
    PdfTextRect {
        x0: left.x0.min(right.x0),
        y0: left.y0.min(right.y0),
        x1: left.x1.max(right.x1),
        y1: left.y1.max(right.y1),
    }
}

fn regional_fallback(point: Point) -> PdfTextRect {
    let half_width = 0.25;
    let half_height = 0.24;
    PdfTextRect {
        x0: ((point.x as f32) - half_width).clamp(0.0, 1.0 - half_width * 2.0),
        y0: ((point.y as f32) - half_height).clamp(0.0, 1.0 - half_height * 2.0),
        x1: ((point.x as f32) + half_width).clamp(half_width * 2.0, 1.0),
        y1: ((point.y as f32) + half_height).clamp(half_height * 2.0, 1.0),
    }
}

/// KOReader's regional zoom toggle exits through the Page zoom mode. Retain
/// the surrounding document context, while removing the temporary/free zoom
/// and any previously active fit or tile mode. A tile magnification remains
/// available to the next manual zoom, as KOReader keeps its zoom factor when
/// changing modes.
fn regional_zoom_page_fit(mut view: View) -> View {
    if let Some(tile) = view.tile_zoom
        && view.zoom_factor_hundredths.is_none()
    {
        view.zoom_factor_hundredths = Some((tile.width_factor * 100.0).round() as u16);
    }
    view.zoom = 0;
    view.tile_zoom = None;
    view.precise_scale = None;
    view.zoom_fit_axis = None;
    view.content_fit = None;
    view.manual_zoom = false;
    view.width_fit = false;
    view.height_fit = false;
    view.offset_x = 0.0;
    view.offset_y = 0.0;
    view
}

impl FixedJump {
    pub(crate) fn regions(bounds: &[PdfTextRect]) -> Option<Self> {
        (!bounds.is_empty()).then(|| Self::Regions(bounds.to_vec()))
    }
}

enum Fit {
    Page,
    Width,
    Height,
}

pub(crate) enum WordAtTouch {
    Ready(Option<PdfSelection>),
    Recognize { page: usize, point: Point },
}

#[derive(Clone)]
struct PdfSelectionEndpoint {
    page: usize,
    document: PdfPageText,
    word: usize,
    bytes: Range<usize>,
}

#[derive(Clone)]
pub(crate) struct PdfSelection {
    mark: PdfHighlight,
    first: PdfSelectionEndpoint,
    last: PdfSelectionEndpoint,
}

impl PdfSelection {
    pub(crate) fn at(page: usize, point: Point, document: PdfPageText) -> Option<Self> {
        let index = document
            .words
            .iter()
            .position(|word| source_rect((1.0, 1.0), word.bounds).contains(point))?;
        let bounds = document.words[index].bounds;
        let bytes = document.words[index].bytes.clone();
        let text = document.text[bytes.clone()].to_owned();
        let endpoint = PdfSelectionEndpoint {
            page,
            document,
            word: index,
            bytes,
        };
        Some(Self {
            mark: PdfHighlight {
                edited_text: None,
                updated_at: None,
                chapter_title: None,
                created_at: None,
                style: crate::highlight_style::HighlightStyle::default(),
                color: crate::highlight_style::HighlightColor::default(),
                page,
                bounds: vec![bounds],
                text,
                note: None,
                continuation: Vec::new(),
            },
            first: endpoint.clone(),
            last: endpoint,
        })
    }

    pub(crate) fn text(&self) -> &str {
        &self.mark.text
    }

    pub(crate) fn word_context(&self, count: usize) -> (String, String) {
        let before = if self.first.word == 0 {
            ""
        } else {
            let words = &self.first.document.words;
            &self.first.document.text[words[self.first.word.saturating_sub(count)].bytes.start
                ..words[self.first.word].bytes.start]
        };
        let after = if self.last.word + 1 == self.last.document.words.len() {
            ""
        } else {
            let words = &self.last.document.words;
            &self.last.document.text[words[self.last.word].bytes.end
                ..words[(self.last.word + count).min(words.len() - 1)]
                    .bytes
                    .end]
        };
        (
            crate::selection::bounded_context(before, count, true),
            crate::selection::bounded_context(after, count, false),
        )
    }

    pub(crate) fn page_bounds(&self) -> impl Iterator<Item = (usize, PdfTextRect)> + '_ {
        self.mark
            .parts()
            .flat_map(|(page, bounds, _)| bounds.iter().copied().map(move |bounds| (page, bounds)))
    }

    #[cfg(test)]
    pub(crate) fn bounds(&self) -> impl Iterator<Item = PdfTextRect> + '_ {
        self.page_bounds().map(|(_, bounds)| bounds)
    }

    pub(crate) fn page(&self) -> usize {
        self.mark.page
    }

    pub(crate) fn highlight(&self) -> &PdfHighlight {
        &self.mark
    }

    fn endpoints(&self) -> (&PdfSelectionEndpoint, &PdfSelectionEndpoint) {
        (&self.first, &self.last)
    }
}

impl FixedReading {
    pub(crate) fn viewport(&self) -> ReadingViewport {
        self.viewport
    }

    fn selection_document(&self, page: usize) -> Result<PdfPageText> {
        if self.view.force_ocr {
            return self
                .cached_ocr_for(page, self.ocr_language.as_deref())
                .ok_or_else(|| format!("Run OCR on page {} first", page + 1).into());
        }
        self.page_text(page)
    }

    fn selection_mark(
        &self,
        first: &PdfSelectionEndpoint,
        last: &PdfSelectionEndpoint,
    ) -> Result<PdfHighlight> {
        if first.page > last.page || last.page - first.page >= PdfHighlight::MAX_PAGES {
            return Err("This selection exceeds the 64-page limit".into());
        }
        let mut mark = PdfHighlight {
            edited_text: None,
            updated_at: None,
            chapter_title: None,
            created_at: None,
            style: crate::highlight_style::HighlightStyle::default(),
            color: crate::highlight_style::HighlightColor::default(),
            page: first.page,
            bounds: Vec::new(),
            text: String::new(),
            note: None,
            continuation: Vec::new(),
        };
        for page in first.page..=last.page {
            let loaded;
            let document = if page == first.page {
                &first.document
            } else if page == last.page {
                &last.document
            } else {
                loaded = self.selection_document(page)?;
                &loaded
            };
            if document.words.is_empty() {
                return Err(format!("Page {} has no selectable text", page + 1).into());
            }
            if document.truncated && page != last.page {
                return Err("The text on an intervening page is incomplete".into());
            }
            let from = if page == first.page { first.word } else { 0 };
            let to = if page == last.page {
                last.word
            } else {
                document.words.len() - 1
            };
            if from > to || to >= document.words.len() {
                return Err("The selected text range is unavailable".into());
            }
            let byte_start = if page == first.page {
                first.bytes.start
            } else {
                document.words[from].bytes.start
            };
            let byte_end = if page == last.page {
                last.bytes.end
            } else {
                document.words[to].bytes.end
            };
            let quote = &joined_selection_lines(
                document
                    .text
                    .get(byte_start..byte_end)
                    .ok_or("The selected text range is unavailable")?,
            );
            let bounds = if document.character_spans.is_empty() {
                selection_range::line_regions(document, from, to)?
            } else {
                selection_range::byte_regions(document, byte_start, byte_end)?
            };
            if page == first.page {
                mark.bounds = bounds;
            } else {
                if mark.text.len() + quote.len() + 1 > MAX_HIGHLIGHT_TEXT_BYTES {
                    return Err("This selection exceeds the 8,192-byte limit".into());
                }
                mark.text.push('\n');
                mark.continuation.push(HighlightPage {
                    page,
                    bounds,
                    text_offset: mark.text.len(),
                });
            }
            if mark.text.len() + quote.len() > MAX_HIGHLIGHT_TEXT_BYTES {
                return Err("This selection exceeds the 8,192-byte limit".into());
            }
            mark.text.push_str(quote);
        }
        if !mark.is_valid() {
            return Err("The selected text range is unavailable".into());
        }
        Ok(mark)
    }
}

/// KOReader's `KoptInterface:getTextFromBoxes`: the lines of a selection are
/// joined by a space, and a line ending in "-" or a soft hyphen is taken as
/// hyphenated, so the mark is dropped and the next line follows directly.
fn joined_selection_lines(quote: &str) -> String {
    let mut text = String::with_capacity(quote.len());
    for (index, line) in quote.split('\n').enumerate() {
        if index > 0 && !text.is_empty() {
            if text.ends_with('-') || text.ends_with('\u{ad}') {
                text.pop();
            } else {
                text.push(' ');
            }
        }
        text.push_str(line);
    }
    text
}

enum FixedDocument {
    Epub(Box<FixedEpub>),
    Xps(Box<crate::xps::FixedSequence>),
    Djvu(Box<Djvu>),
    Pdf(ReadingPdf),
    Comic(Comic),
    Gif(crate::gif_image::Sequence),
    Tiff(crate::tiff_image::Sequence),
    Image(ImagePage),
}

/// Read under the caller’s storage guard. The same owned buffer goes to the identity hash and Hayro.
pub(crate) fn pdf_bytes(path: &Path, expected_size: Option<u64>) -> io::Result<Vec<u8>> {
    Ok(pdf_bytes_with_stamp(path, expected_size)?.0)
}

/// Bind the bytes supplied to the PDF parser to a stable descriptor and path.
/// An unavailable stamp leaves the PDF readable but cannot authorize a later
/// source-verified jump.
pub(crate) fn pdf_bytes_with_stamp(
    path: &Path,
    expected_size: Option<u64>,
) -> io::Result<(Vec<u8>, Option<crate::session::screen_pages::FileStamp>)> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    let before = crate::session::screen_pages::FileStamp::from_metadata(&metadata);
    let size = metadata.len();
    if size > MAX_PDF_BYTES as u64 {
        return Err(io::Error::other(crate::fixed::PdfError::TooLarge));
    }
    if !metadata.is_file() || expected_size.is_some_and(|expected| expected != size) {
        return Err(io::Error::other("The PDF changed while opening"));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size as usize)
        .map_err(io::Error::other)?;
    bytes.resize(size as usize, 0);
    file.read_exact(&mut bytes)?;
    if file.read(&mut [0])? != 0 {
        return Err(io::Error::other("The PDF changed while opening"));
    }
    let after = file
        .metadata()
        .ok()
        .and_then(|metadata| crate::session::screen_pages::FileStamp::from_metadata(&metadata));
    let current = crate::session::screen_pages::FileStamp::read(path);
    let stamp =
        before.filter(|stamp| Some(stamp) == after.as_ref() && Some(stamp) == current.as_ref());
    Ok((bytes, stamp))
}

impl FixedReading {
    fn frame_size(&self) -> FrameSize {
        FrameSize {
            width: self.frame.width,
            height: self.frame.height,
        }
    }

    pub(crate) fn zoom_buttons(&self) -> (Rect, Rect) {
        let dx = self.viewport.dimensions().0 as i32 - WIDTH as i32;
        let y = self.viewport.page_height() as i32 + 5;
        (
            Rect::new(SMALLER.x + dx, y, SMALLER.w, SMALLER.h),
            Rect::new(LARGER.x + dx, y, LARGER.w, LARGER.h),
        )
    }

    pub(crate) fn pages_right_to_left(&self) -> bool {
        self.view.right_to_left
    }

    pub(crate) fn open(
        viewport_height: u32,
        format: DocumentFormat,
        path: &Path,
        page: usize,
        fonts: &[PathBuf],
        preferences: View,
        password: Option<&str>,
        prepared_pdf: Option<Vec<u8>>,
        crop_seeds: Option<Seeds>,
    ) -> Result<Option<Self>> {
        let provider_override = (format == DocumentFormat::Pptx)
            .then_some(crate::reading_profiles::FixedProvider::Pptx);
        let source = match format {
            DocumentFormat::Epub => {
                let source = with_storage(|| {
                    FixedEpub::open_at(path, fonts, (WIDTH, PAGE_HEIGHT)).map_err(io::Error::other)
                })?;
                let Some(book) = source else { return Ok(None) };
                FixedDocument::Epub(Box::new(book))
            }
            DocumentFormat::Xps => {
                let bytes = with_storage(|| {
                    let mut file = File::open(path)?;
                    let metadata = file.metadata()?;
                    if !metadata.is_file() || metadata.len() > crate::xps::MAX_INPUT as u64 {
                        return Err(io::Error::other(
                            "The XPS package exceeds the 32 MiB input limit",
                        ));
                    }
                    let mut bytes = Vec::new();
                    file.by_ref()
                        .take((crate::xps::MAX_INPUT + 1) as u64)
                        .read_to_end(&mut bytes)?;
                    if bytes.len() > crate::xps::MAX_INPUT {
                        return Err(io::Error::other(
                            "The XPS package exceeds the 32 MiB input limit",
                        ));
                    }
                    Ok(bytes)
                })?;
                let fallback = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .filter(|stem| !stem.is_empty())
                    .unwrap_or("XPS document");
                FixedDocument::Xps(Box::new(crate::xps::FixedSequence::open_with_fonts(
                    bytes,
                    fallback,
                    crate::font_context(fonts)?,
                )?))
            }
            DocumentFormat::Pptx => {
                let bytes = with_storage(|| {
                    let mut file = File::open(path)?;
                    let metadata = file.metadata()?;
                    if !metadata.is_file() || metadata.len() > crate::pptx::MAX_INPUT as u64 {
                        return Err(io::Error::other(
                            "The PowerPoint file exceeds the 16 MiB input limit",
                        ));
                    }
                    let mut bytes = Vec::new();
                    file.by_ref()
                        .take((crate::pptx::MAX_INPUT + 1) as u64)
                        .read_to_end(&mut bytes)?;
                    if bytes.len() > crate::pptx::MAX_INPUT || bytes.len() as u64 != metadata.len()
                    {
                        return Err(io::Error::other(
                            "The PowerPoint file changed or exceeds the 16 MiB input limit",
                        ));
                    }
                    Ok((bytes, metadata.len()))
                })?;
                let fallback = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .filter(|stem| !stem.is_empty())
                    .unwrap_or("PowerPoint presentation");
                let xps = crate::pptx::open_fixed(Cursor::new(bytes.0), bytes.1, fallback)?;
                FixedDocument::Xps(Box::new(crate::xps::FixedSequence::open_with_fonts(
                    xps,
                    fallback,
                    crate::font_context(fonts)?,
                )?))
            }
            DocumentFormat::Pdf => {
                let bytes = match prepared_pdf {
                    Some(bytes) => bytes,
                    None => with_storage(|| pdf_bytes(path, None))?,
                };
                let pdf = pdf_open_timing("parse", || {
                    Pdf::open_with_password(bytes, password.unwrap_or_default())
                })?;
                FixedDocument::Pdf(pdf.into())
            }
            DocumentFormat::Djvu => {
                let bytes = with_storage(|| {
                    let mut bytes = Vec::new();
                    File::open(path)?
                        .take((MAX_DJVU_BYTES + 1) as u64)
                        .read_to_end(&mut bytes)?;
                    Ok(bytes)
                })?;
                FixedDocument::Djvu(Box::new(Djvu::open(bytes)?))
            }
            format if format.is_comic() => FixedDocument::Comic(with_storage(|| {
                Comic::open(path).map_err(io::Error::other)
            })?),
            DocumentFormat::Gif => {
                let sequence = with_storage(|| {
                    let mut bytes = Vec::new();
                    File::open(path)?
                        .take(crate::comic::MAX_IMAGE_BYTES + 1)
                        .read_to_end(&mut bytes)?;
                    crate::gif_image::Sequence::open(bytes).map_err(io::Error::other)
                })?;
                if sequence.page_count() == 1 {
                    FixedDocument::Image(sequence.image_page(0)?)
                } else {
                    FixedDocument::Gif(sequence)
                }
            }
            DocumentFormat::Tiff => {
                let sequence = with_storage(|| {
                    let mut bytes = Vec::new();
                    File::open(path)?
                        .take(crate::comic::MAX_IMAGE_BYTES + 1)
                        .read_to_end(&mut bytes)?;
                    crate::tiff_image::Sequence::open(bytes).map_err(io::Error::other)
                })?;
                if sequence.page_count() == 1 {
                    FixedDocument::Image(sequence.image_page(0)?)
                } else {
                    FixedDocument::Tiff(sequence)
                }
            }
            format if format.is_still_image() => FixedDocument::Image(with_storage(|| {
                ImagePage::open(path).map_err(io::Error::other)
            })?),
            _ => return Ok(None),
        };
        let restore_crop = crop_seeds.is_some()
            || preferences.semi_auto_crop
            || preferences.content_fit.is_some()
            || preferences.manual_zoom;
        let mut reading = Self::with_source_height(
            source,
            page,
            preferences,
            viewport_height,
            crop_seeds.unwrap_or_default(),
        )?;
        reading.provider_override = provider_override;
        if restore_crop && !reading.is_continuous() {
            reading.restore_loaded_crop()?;
        }
        Ok(Some(reading))
    }

    pub(crate) fn inspect_image(image: ImagePage) -> Result<Self> {
        Self::with_source(FixedDocument::Image(image), 0, View::default())
    }

    /// Keep a rendered first-page cover in an independent, single-image inspection view.
    pub(crate) fn into_cover_view(self) -> Result<Self> {
        Self::inspect_image(ImagePage::from_grayscale(
            self.frame.width,
            self.frame.height,
            self.frame.pixels,
        )?)
    }

    /// Fit a detected panel in a separate viewer, leaving this reading view intact.
    pub(crate) fn inspect_panel(&self, x: f32, y: f32) -> Result<Option<Self>> {
        let Some(page) = self.page_at_point(x, y) else {
            return Ok(None);
        };
        let Some(source_point) = self.source_point(page, x, y) else {
            return Ok(None);
        };
        // The page's own size; the visible-page record exists only once a frame is
        // drawn, so fall back to the document's size for a touch before that.
        let page_size = match self.visible.iter().find(|visible| visible.index == page) {
            Some(visible) => visible.size,
            None => self.source.page_size(page)?,
        };
        let (image, turns, source_to_image_scale) = match &self.source {
            FixedDocument::Comic(comic) => (
                with_storage(|| comic.decode_page(page).map_err(io::Error::other))?,
                self.view.turns,
                1.0,
            ),
            FixedDocument::Pdf(_) | FixedDocument::Djvu(_) => {
                // Detect against the complete source page. Using the current display
                // frame made panel zoom fail when a page was already zoomed, cropped,
                // or panned. Comic spreads are resolved to their touched page above.
                let size = self.source.page_size(page)?;
                if !size.0.is_finite() || !size.1.is_finite() || size.0 <= 0.0 || size.1 <= 0.0 {
                    return Ok(None);
                }
                let scale = (comic_panel::SAMPLE_SIDE / size.0.max(size.1)).min(1.0);
                let width = (size.0 * scale).ceil().clamp(1.0, comic_panel::SAMPLE_SIDE) as u32;
                let height = (size.1 * scale).ceil().clamp(1.0, comic_panel::SAMPLE_SIDE) as u32;
                let request = RenderRequest {
                    width,
                    height,
                    scale,
                    x: 0.0,
                    y: 0.0,
                    turns: 0,
                };
                let pixels = match &self.source {
                    FixedDocument::Pdf(pdf) => pdf.render(page, request)?,
                    FixedDocument::Djvu(book) => book.render(page, request)?,
                    _ => unreachable!(),
                };
                (
                    ImagePage::from_grayscale(width, height, pixels)?,
                    self.view.turns,
                    scale,
                )
            }
            _ => return Ok(None),
        };
        let size = page_size;
        let point = Point::new(
            source_point.x * f64::from(size.0),
            source_point.y * f64::from(size.1),
        );
        let sample_point = Point::new(
            point.x * f64::from(source_to_image_scale),
            point.y * f64::from(source_to_image_scale),
        );
        let panel = comic_panel::panel_at(&image, sample_point.x as f32, sample_point.y as f32)?;
        panel
            .map(|image| {
                Self::with_source(
                    FixedDocument::Image(image),
                    0,
                    View {
                        turns,
                        ..View::default()
                    },
                )
            })
            .transpose()
    }

    pub(crate) fn set_panel_zoom_preferences(&mut self, enabled: bool, fallback: bool) {
        self.view.panel_zoom_enabled = Some(enabled);
        self.view.panel_zoom_fallback_to_text_selection = Some(fallback);
    }

    fn with_source(source: FixedDocument, page: usize, preferences: View) -> Result<Self> {
        Self::with_source_height(source, page, preferences, PAGE_HEIGHT, Seeds::default())
    }

    fn with_source_height(
        mut source: FixedDocument,
        page: usize,
        preferences: View,
        viewport_height: u32,
        crop_seeds: Seeds,
    ) -> Result<Self> {
        let page = page.min(source.count() - 1);
        let outline = match &source {
            FixedDocument::Epub(book) => book.outline(),
            FixedDocument::Pdf(pdf) => pdf_open_timing("outline", || pdf.outline()),
            FixedDocument::Xps(book) => book.outline(),
            _ => Vec::new(),
        };
        let view = preferences.normalized();
        let epub_spreads = source.epub_spreads(view, FrameSize::portrait(viewport_height));
        let mut deskew_cache = DeskewCache::default();
        let detected_crops = RefCell::default();
        let crops = PageCrops::for_view(view, &crop_seeds, &detected_crops);
        let mut present = || {
            source.presentation(
                page,
                view,
                epub_spreads.as_ref(),
                &mut deskew_cache,
                FrameSize::portrait(viewport_height),
                None,
                crops,
            )
        };
        let (page, view, frame, visible) = if matches!(&source, FixedDocument::Pdf(_)) {
            pdf_open_timing("first_raster", present)
        } else {
            present()
        }?;
        if let FixedDocument::Djvu(book) = &mut source {
            book.set_outline_page(page);
        }
        if let FixedDocument::Pdf(pdf) = &source {
            pdf.set_background_cleanup(view.background_cleanup);
        }
        Ok(Self {
            viewport: ReadingViewport::PORTRAIT,
            viewport_owner: Rc::new(()),
            retained_viewport_anchor: None,
            presentation_generation: 0,
            overlap_cue: None,
            hidden_flows: None,
            crop_seeds,
            detected_crops,
            source,
            provider_override: None,
            page,
            view,
            free_zoom_origin: None,
            frame,
            dewatermark_threshold_cache: RefCell::new(None),
            regional_raster_cache: RefCell::new(VecDeque::new()),
            deskew_cache,
            visible,
            epub_spreads,
            turns: PageTurns::new(Instant::now()),
            pending_scroll: (0.0, 0.0),
            end_attempt: false,
            outline,
            ocr_path: None,
            last_ocr: None,
            ocr_language: None,
        })
    }

    pub(crate) fn title(&self) -> Option<String> {
        match &self.source {
            FixedDocument::Epub(book) => Some(book.title().to_owned()),
            FixedDocument::Xps(book) => Some(book.title().to_owned()),
            FixedDocument::Pdf(pdf) => pdf.title(),
            _ => None,
        }
    }

    pub(crate) fn pdf_description_fields(
        &self,
    ) -> Option<(Option<String>, Option<String>, Option<String>)> {
        match &self.source {
            FixedDocument::Pdf(pdf) => Some(pdf.description_fields()),
            _ => None,
        }
    }

    pub(crate) fn djvu_publisher_metadata(&self) -> Option<djvu_rs::metadata::DjVuMetadata> {
        match &self.source {
            FixedDocument::Djvu(djvu) => djvu.publisher_metadata(),
            _ => None,
        }
    }

    pub(crate) fn hidden_flow_map(&self) -> Option<&PageFlows> {
        self.hidden_flows.as_ref()
    }

    pub(crate) fn set_hidden_flows(&mut self, data: &HiddenFlows) -> Result<()> {
        self.restore_hidden_flows(data, self.page, self.view)
    }

    pub(crate) fn restore_hidden_flows(
        &mut self,
        data: &HiddenFlows,
        saved_page: usize,
        saved_view: View,
    ) -> Result<()> {
        let next = data.enabled.then(|| {
            PageFlows::new(
                self.count(),
                0,
                data.points()
                    .iter()
                    .enumerate()
                    .filter(|(_, point)| {
                        point.position.chapter == 0 && point.position.anchor.is_none()
                    })
                    .map(|(index, point)| ResolvedPoint {
                        index,
                        page: point.position.page,
                        hidden: point.hidden,
                    })
                    .collect(),
            )
        });
        // Opening an unmasked continuous document can clamp a short last page
        // back into the preceding source page. Apply the saved source position
        // and view again under the restored mask, before saving any new state.
        let masked = next.as_ref().is_some_and(PageFlows::has_hidden);
        let (page, view) = if masked {
            (saved_page.min(self.count() - 1), saved_view.normalized())
        } else {
            (self.page, self.view)
        };
        if self.hidden_flows == next && page == self.page && view == self.view {
            return Ok(());
        }
        let redraw = self
            .hidden_flows
            .as_ref()
            .is_some_and(PageFlows::has_hidden)
            || masked;
        let previous = std::mem::replace(&mut self.hidden_flows, next);
        if redraw && let Err(error) = self.present(page, view) {
            self.hidden_flows = previous;
            return Err(error);
        }
        self.pause();
        Ok(())
    }

    pub(crate) fn next_reading_page(&self, page: usize, direction: isize) -> Option<usize> {
        self.hidden_flows.as_ref().map_or_else(
            || {
                page.checked_add_signed(direction)
                    .filter(|&page| page < self.count())
            },
            |flows| flows.next(page, direction),
        )
    }

    pub(crate) fn author(&self) -> Option<String> {
        match &self.source {
            FixedDocument::Epub(book) => book.author().map(str::to_owned),
            FixedDocument::Xps(book) => book.author().map(str::to_owned),
            FixedDocument::Pdf(pdf) => pdf.author(),
            _ => None,
        }
    }

    pub(crate) fn page(&self) -> usize {
        self.page
    }

    pub(crate) fn is_turning(&self) -> bool {
        !self.turns.pending.is_empty()
    }

    pub(crate) fn count(&self) -> usize {
        self.source.count()
    }

    pub(crate) fn page_label(&self, page: usize) -> Option<String> {
        match &self.source {
            FixedDocument::Epub(book) => book.page_label(page).map(str::to_owned),
            FixedDocument::Xps(book) => book.page_label(page).map(str::to_owned),
            FixedDocument::Pdf(pdf) => pdf.page_label(page),
            _ => None,
        }
    }

    pub(crate) fn find_page_label(&self, label: &str) -> Option<usize> {
        match &self.source {
            FixedDocument::Epub(book) => book.find_page_label(label),
            FixedDocument::Xps(book) => book.find_page_label(label),
            FixedDocument::Pdf(pdf) => pdf.find_page_label(label),
            _ => None,
        }
    }

    pub(crate) fn is_encrypted_pdf(&self) -> bool {
        matches!(&self.source, FixedDocument::Pdf(pdf) if pdf.is_encrypted())
    }

    pub(crate) fn pdf_geometry(&self, page: usize) -> Option<crate::pdf_annotations::PageGeometry> {
        match &self.source {
            FixedDocument::Pdf(pdf) => pdf.page_geometry(page),
            _ => None,
        }
    }

    pub(crate) fn annotation_page_size(&self, page: usize) -> Result<(f32, f32)> {
        self.source.page_size(page)
    }

    pub(crate) fn visible_pages(&self) -> impl Iterator<Item = usize> + '_ {
        let fixed = if self.visible.is_empty() {
            self.spread_pages()
        } else {
            [None, None]
        };
        self.visible
            .iter()
            .map(|page| page.index)
            .chain(fixed.into_iter().flatten())
    }

    /// Render one complete page for the overview in the current orientation.
    pub(crate) fn thumbnail(&self, page: usize) -> Result<GrayImage> {
        if page >= self.count() {
            return Err("That page is outside the document".into());
        }
        let (width, height, turns) = (THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT, self.view.turns);
        let pixels = match &self.source {
            FixedDocument::Xps(book) => {
                let (mut page_width, mut page_height) = book.page_size(page)?;
                if !turns.is_multiple_of(2) {
                    std::mem::swap(&mut page_width, &mut page_height);
                }
                let scale = (width as f32 / page_width).min(height as f32 / page_height);
                book.render_vectors(
                    page,
                    RenderRequest {
                        width,
                        height,
                        scale,
                        x: (width as f32 - page_width * scale).max(0.0) / 2.0,
                        y: (height as f32 - page_height * scale).max(0.0) / 2.0,
                        turns,
                    },
                )?
            }
            FixedDocument::Pdf(pdf) => pdf.fit(page, width, height, turns)?,
            FixedDocument::Epub(book) => with_storage(|| {
                book.decode_page(page)
                    .map_err(io::Error::other)?
                    .fit(width, height, turns)
                    .map_err(io::Error::other)
            })?,
            FixedDocument::Comic(comic) => with_storage(|| {
                comic
                    .decode_page(page)
                    .map_err(io::Error::other)?
                    .fit(width, height, turns)
                    .map_err(io::Error::other)
            })?,
            FixedDocument::Image(image) => image.fit(width, height, turns)?,
            FixedDocument::Gif(gif) => gif.image_page(page)?.fit(width, height, turns)?,
            FixedDocument::Tiff(tiff) => tiff.image_page(page)?.fit(width, height, turns)?,
            FixedDocument::Djvu(book) => {
                let (mut w, mut h) = book.page_size(page)?;
                if !turns.is_multiple_of(2) {
                    (w, h) = (h, w);
                }
                let scale = (width as f32 / w).min(height as f32 / h);
                book.render(
                    page,
                    RenderRequest {
                        width,
                        height,
                        scale,
                        x: (width as f32 - w * scale).max(0.0) / 2.0,
                        y: (height as f32 - h * scale).max(0.0) / 2.0,
                        turns,
                    },
                )?
            }
        };
        Ok(GrayImage {
            width,
            height,
            pixels,
        })
    }

    pub(crate) fn supports_continuous(&self) -> bool {
        true
    }

    pub(crate) fn is_continuous(&self) -> bool {
        self.view.continuous && self.supports_continuous()
    }

    pub(crate) fn set_continuous(&mut self, enabled: bool) -> Result<()> {
        self.set_continuous_with_page_position(enabled, None)
    }

    pub(crate) fn set_continuous_with_page_position(
        &mut self,
        enabled: bool,
        page_position: Option<f32>,
    ) -> Result<()> {
        let scan = PageStack::new(&self.source);
        if self.is_continuous() == enabled {
            return Ok(());
        }
        let mut view = self.view;
        let size = scan.page_size(self.page)?;
        let center = ((view_metrics(size, &view, self.frame_size()).height
            - self.frame.height as f32)
            / 2.0)
            .max(0.0);
        if enabled {
            view.offset_y = if view.height_fit {
                0.0
            } else {
                (view.offset_y - center).min(0.0)
            };
            // KOReader keeps the current page scale when switching between
            // page turns and scroll mode. Only the vertical origin changes
            // from page-centered coordinates to the stacked-page coordinate.
            view.continuous_return_spread |= view.spread;
            view.spread = false;
        } else {
            view.offset_y += center;
            view.spread = view.continuous_return_spread && self.supports_spreads();
            view.continuous_return_spread = false;
            if view.spread {
                view.offset_x = 0.0;
                view.offset_y = 0.0;
            }
        }
        view.continuous = enabled;
        if enabled && CropMode::for_view(view).is_some() {
            view = self.position_continuous_crop(view, self.frame.height, self.history_point())?;
        }
        self.present(self.page, view)?;
        if enabled
            && let Some(position) = page_position
            && position.is_finite()
            && (0.0..=1.0).contains(&position)
        {
            self.restore_history_page_fraction(self.page, position)?;
        }
        self.pause();
        Ok(())
    }

    pub(crate) fn set_continuous_gap(&mut self, gap: u16) -> Result<()> {
        if !self.supports_continuous() {
            return Err("Page spacing is available in continuous reading".into());
        }
        if gap > MAX_CONTINUOUS_GAP {
            return Err("This page gap exceeds Reader's limit".into());
        }
        if self.view.continuous_gap != gap {
            if self.is_continuous() {
                self.present(
                    self.page,
                    View {
                        continuous_gap: gap,
                        ..self.view
                    },
                )?;
                self.pause();
            } else {
                self.view.continuous_gap = gap;
            }
        }
        Ok(())
    }

    pub(crate) fn chapter_outline(&self) -> impl Iterator<Item = &PdfOutlineItem> {
        self.outline()
            .iter()
            .enumerate()
            .filter_map(|(index, item)| self.stable_outline_destination(index).then_some(item))
    }

    pub(crate) fn stable_outline_destination(&self, index: usize) -> bool {
        match &self.source {
            FixedDocument::Djvu(book) => book.stable_outline_destination(index),
            _ => true,
        }
    }

    pub(crate) fn outline(&self) -> &[PdfOutlineItem] {
        match &self.source {
            FixedDocument::Djvu(book) => book.outline(),
            _ => &self.outline,
        }
    }

    pub(crate) fn preferences(&self) -> View {
        self.view
    }

    pub(crate) fn set_auto_turn_pan(
        &mut self,
        horizontal_overlap: Option<u8>,
        vertical_overlap: Option<u8>,
        vertical_first: Option<bool>,
        bottom_to_top: Option<bool>,
    ) -> Result<()> {
        if horizontal_overlap.is_some_and(|value| value > 90)
            || vertical_overlap.is_some_and(|value| value > 90)
        {
            return Err("Zoom overlap must be from 0% to 90%".into());
        }
        let mut view = self.view;
        view.zoom_overlap_h = horizontal_overlap;
        view.zoom_overlap_v = vertical_overlap;
        view.zoom_direction_vertical = vertical_first;
        view.zoom_bottom_to_top = bottom_to_top;
        let scale_changed = view.tile_zoom.is_some_and(|tile| match tile.axis {
            FixedTileAxis::Columns => view.zoom_overlap_h() != self.view.zoom_overlap_h(),
            FixedTileAxis::Rows => view.zoom_overlap_v() != self.view.zoom_overlap_v(),
        });
        let direction_changed = self.view.zoom_direction_vertical()
            != view.zoom_direction_vertical()
            || self.view.zoom_bottom_to_top() != view.zoom_bottom_to_top();
        if direction_changed || scale_changed {
            let size = self
                .visible
                .iter()
                .find(|visible| visible.index == self.page)
                .map(|visible| visible.size)
                .map(Ok)
                .unwrap_or_else(|| self.source.page_size(self.page))?;
            if let Some(tile) = view.tile_zoom.filter(|_| scale_changed) {
                view.tile_zoom = Some(tile_zoom(
                    size,
                    &view,
                    self.frame_size(),
                    tile.axis,
                    tile.count_tenths,
                ));
            }
            let metrics = view_metrics(size, &view, self.frame_size());
            let x_limit = ((metrics.width - self.frame.width as f32) / 2.0).max(0.0);
            let y_limit = ((metrics.height - self.frame.height as f32) / 2.0).max(0.0);
            let x_start = if view.right_to_left {
                x_limit * 2.0
            } else {
                0.0
            };
            let y_start = if view.zoom_bottom_to_top() {
                y_limit * 2.0
            } else {
                0.0
            };
            self.present(
                self.page,
                View {
                    offset_x: x_limit - x_start,
                    offset_y: y_limit - y_start,
                    ..view
                },
            )?;
            self.pause();
        } else {
            self.view = view;
        }
        Ok(())
    }

    pub(crate) fn supports_scan_contrast(&self) -> bool {
        self.source.supports_scan_contrast()
    }

    pub(crate) fn supports_scan_gamma(&self) -> bool {
        self.source.supports_scan_gamma()
    }

    pub(crate) fn supports_djvu_render_modes(&self) -> bool {
        matches!(self.source, FixedDocument::Djvu(_))
    }

    pub(crate) fn set_djvu_render_mode(&mut self, mode: crate::djvu::DjvuRenderMode) -> Result<()> {
        if !self.supports_djvu_render_modes() {
            return Err("DjVu rendering modes are available only for DjVu documents".into());
        }
        self.view.djvu_render_mode = (mode != crate::djvu::DjvuRenderMode::Color).then_some(mode);
        Ok(())
    }

    pub(crate) fn scan_contrast(&self) -> bool {
        self.view.scan_contrast
    }

    pub(crate) fn set_scan_contrast(&mut self, higher: bool) -> Result<()> {
        if higher && !self.supports_scan_contrast() {
            return Err("Contrast adjustment is available for PDF, DjVu, and comics".into());
        }
        self.view.scan_contrast = higher;
        self.view.scan_gamma_tenths = None;
        self.dewatermark_threshold_cache.replace(None);
        Ok(())
    }

    pub(crate) fn set_scan_gamma(&mut self, tenths: u16) -> Result<()> {
        if !valid_scan_gamma(&tenths) {
            return Err("Contrast must be between 0.8 and 50.0".into());
        }
        if !self.supports_scan_gamma() {
            return Err("Numeric contrast is available for PDF and comic archives".into());
        }
        self.view.scan_contrast = false;
        self.view.scan_gamma_tenths = (tenths != SCAN_GAMMA_DEFAULT).then_some(tenths);
        self.dewatermark_threshold_cache.replace(None);
        Ok(())
    }

    pub(crate) fn set_dewatermark(&mut self, enabled: bool) -> Result<()> {
        if enabled && !self.supports_dewatermark() {
            return Err("Dewatermark is available for PDF, DjVu, and comics".into());
        }
        if enabled && self.view.scan_white_level.is_some() {
            return Err("Set Scan white level to 255 before using Dewatermark".into());
        }
        self.view.dewatermark = enabled;
        self.dewatermark_threshold_cache.replace(None);
        Ok(())
    }

    pub(crate) fn set_fixed_reflow_spacing(&mut self, spacing: FixedReflowSpacing) {
        self.view.fixed_reflow_spacing = (spacing != FixedReflowSpacing::Medium).then_some(spacing);
    }

    pub(crate) fn set_fixed_reflow_columns(&mut self, columns: FixedReflowColumns) {
        self.view.fixed_reflow_columns = (columns != FixedReflowColumns::Two).then_some(columns);
    }

    pub(crate) fn set_fixed_reflow_word_gap(&mut self, word_gap: FixedReflowWordGap) {
        self.view.fixed_reflow_word_gap =
            (word_gap != FixedReflowWordGap::Auto).then_some(word_gap);
    }

    pub(crate) fn set_fixed_reflow_alignment(&mut self, alignment: FixedReflowAlignment) {
        self.view.fixed_reflow_alignment =
            (alignment != FixedReflowAlignment::default()).then_some(alignment);
    }

    pub(crate) fn set_fixed_reflow_direction(&mut self, direction: FixedReflowDirection) {
        self.view.fixed_reflow_direction =
            (direction != FixedReflowDirection::default()).then_some(direction);
    }

    pub(crate) fn set_fixed_text_reflow_direction(&mut self, direction: FixedTextReflowDirection) {
        self.view.fixed_text_reflow_direction =
            (direction != FixedTextReflowDirection::default()).then_some(direction);
    }

    pub(crate) fn set_fixed_reflow_text_scale(&mut self, scale: u16) {
        self.view.fixed_reflow_text_scale =
            (scale != crate::library::DEFAULT_SCAN_REFLOW_TEXT_SCALE).then_some(scale);
    }

    pub(crate) fn set_fixed_reflow_quality(&mut self, quality: crate::library::FixedReflowQuality) {
        self.view.fixed_reflow_quality =
            (quality != crate::library::FixedReflowQuality::default()).then_some(quality);
    }

    pub(crate) fn set_fixed_text_reflow(&mut self, enabled: bool) {
        self.view.fixed_text_reflow = enabled;
    }

    pub(crate) fn set_force_ocr(&mut self, enabled: bool) -> Result<()> {
        if !self.supports_text() {
            return Err("OCR selection is available for PDF and DjVu".into());
        }
        self.view.force_ocr = enabled;
        Ok(())
    }

    pub(crate) fn set_straighten(&mut self, limit: u8) -> Result<()> {
        if !self.supports_text() || limit > crate::library::MAX_STRAIGHTEN_DEGREES {
            return Err("Auto straighten supports PDF and DjVu scans up to 25°".into());
        }
        if self.view.straighten_limit != limit {
            self.present(
                self.page,
                View {
                    straighten_limit: limit,
                    ..self.view
                },
            )?;
            self.pause();
        }
        Ok(())
    }

    pub(crate) fn set_dither(&mut self, enabled: bool) {
        self.view.dither = enabled;
    }

    pub(crate) fn supports_background_cleanup(&self) -> bool {
        matches!(self.source, FixedDocument::Pdf(_))
    }

    /// KOReader's PDF "background cleanup" (`koptoptions.lua` `background_cleanup`).
    pub(crate) fn set_background_cleanup(&mut self, enabled: bool) -> Result<()> {
        let FixedDocument::Pdf(pdf) = &self.source else {
            return Err("Background cleanup is available for PDF documents".into());
        };
        pdf.set_background_cleanup(enabled);
        if self.view.background_cleanup != enabled {
            let view = View {
                background_cleanup: enabled,
                ..self.view
            };
            self.present(self.page, view)?;
            self.pause();
        }
        Ok(())
    }

    pub(crate) fn set_scan_white_level(&mut self, level: Option<u8>) -> Result<()> {
        if level.is_some() && !self.supports_scan_contrast() {
            return Err("Scan white level is available for PDF, DjVu, and comics".into());
        }
        self.view.scan_white_level = level.filter(|&level| level != u8::MAX);
        self.dewatermark_threshold_cache.replace(None);
        Ok(())
    }

    pub(crate) fn supports_dewatermark(&self) -> bool {
        self.source.supports_dewatermark()
    }

    pub(crate) fn supports_rtl(&self) -> bool {
        matches!(
            self.source,
            FixedDocument::Comic(_) | FixedDocument::Epub(_) | FixedDocument::Xps(_)
        )
    }

    pub(crate) fn reverse_direction(&mut self) -> Result<()> {
        let right_to_left = !self.view.right_to_left;
        let epub_right_to_left = self.epub_spreads.as_ref().map(|_| right_to_left);
        if epub_right_to_left.is_some() || self.spread_pages()[1].is_some() {
            self.present(
                self.page,
                View {
                    right_to_left,
                    epub_right_to_left,
                    ..self.view
                },
            )?;
        } else {
            self.view.right_to_left = right_to_left;
        }
        self.pause();
        Ok(())
    }

    pub(crate) fn supports_spreads(&self) -> bool {
        self.epub_spreads
            .as_ref()
            .map_or_else(|| self.source.supports_spreads(), |epub| epub.available)
    }

    pub(crate) fn is_spread(&self) -> bool {
        self.view.spread
    }

    pub(crate) fn set_spread(&mut self, enabled: bool) -> Result<()> {
        if enabled && !self.supports_spreads() {
            return Err("Spreads are unavailable for this document".into());
        }
        if self.is_spread() != enabled {
            self.present(
                self.page,
                View {
                    spread: enabled,
                    content_fit: if enabled { None } else { self.view.content_fit },
                    manual_zoom: if enabled {
                        false
                    } else {
                        self.view.manual_zoom
                    },
                    crop: if enabled && (self.view.content_fit.is_some() || self.view.manual_zoom) {
                        None
                    } else {
                        self.view.crop
                    },
                    epub_spread: self.epub_spreads.as_ref().map(|_| enabled),
                    ..self.view
                },
            )?;
            self.pause();
        }
        Ok(())
    }

    fn spread_pages(&self) -> [Option<usize>; 2] {
        self.spread_pages_at(self.page)
    }

    fn spread_pages_at(&self, page: usize) -> [Option<usize>; 2] {
        let mut pages = [Some(page), None];
        if self.is_spread() {
            if let Some(epub) = &self.epub_spreads {
                if let Some(spread) = epub.plan.group(page) {
                    pages = spread.pages();
                }
            } else if matches!(&self.source, FixedDocument::Xps(_)) {
                pages = xps_spread_pages(page, self.count());
            } else {
                let first = comic_spread_start(page);
                pages = [Some(first), comic_spread_partner(first, self.count())];
            }
        }
        if let Some(flows) = &self.hidden_flows {
            let selected = flows.flow(page);
            pages = pages.map(|page| {
                page.filter(|&page| {
                    let flow = flows.flow(page);
                    flow == 0 || flow == selected
                })
            });
        }
        pages
    }

    pub(crate) fn supports_crop(&self) -> bool {
        self.supports_text()
    }

    pub(crate) fn supports_semi_auto_crop(&self) -> bool {
        matches!(self.source, FixedDocument::Pdf(_))
    }

    #[cfg(test)]
    pub(crate) fn load_crop_seeds(&mut self, seeds: Seeds) -> Result<()> {
        self.crop_seeds = seeds;
        self.detected_crops.get_mut().clear();
        self.restore_loaded_crop()
    }

    fn restore_loaded_crop(&mut self) -> Result<()> {
        if self.view.semi_auto_crop || self.view.content_fit.is_some() || self.view.manual_zoom {
            let resolved = self.resolve_crop(self.page, self.view)?;
            if resolved != self.view {
                if let Some(anchor) = self.history_point() {
                    self.jump_to(self.page, Some(&FixedJump::LinkPoint(anchor)))?;
                } else {
                    self.restore_view(resolved)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn crop_margin_applies(&self) -> bool {
        CropMode::for_view(self.view).is_some_and(CropMode::uses_margin)
    }

    pub(crate) fn set_crop_margin(&mut self, margin: u8) -> Result<()> {
        if margin > MAX_CROP_MARGIN {
            return Err("Page content margin must be from 0.00 to 1.50 inches".into());
        }
        if margin == self.view.crop_margin() {
            return Ok(());
        }
        let view = View {
            crop_margin_hundredths: (margin != DEFAULT_CROP_MARGIN).then_some(margin),
            ..self.view
        };
        if self.crop_margin_applies() {
            let target = self.history_point().map(FixedJump::LinkPoint);
            self.jump_to_view(self.page, target.as_ref(), view)?;
            self.pause();
        } else {
            self.view = view;
        }
        Ok(())
    }

    pub(crate) fn initial_crop_seed(&self, manual: bool) -> Result<(Seed, (f32, f32))> {
        let FixedDocument::Pdf(pdf) = &self.source else {
            return Err("Semi-auto crop is available for PDF".into());
        };
        let size = pdf.page_size(self.page)?;
        let found = self
            .crop_seeds
            .get(self.page)
            .and_then(|seed| seed.normalized(size));
        // An automatically measured box is not a previously saved manual selection.
        let legacy_crop = self
            .view
            .crop
            .filter(|_| !manual || CropMode::for_view(self.view).is_none());
        let area = match (manual, found.or(legacy_crop)) {
            (_, Some(area)) => area,
            (true, None) => pdf_crop::manual(pdf, self.page, None)?,
            (false, None) => {
                pdf_crop::detect(pdf, self.page, None, WIDTH, self.view.crop_margin())?
            }
        };
        Ok((Seed::from_normalized(area, size), size))
    }

    pub(crate) fn apply_crop(
        &mut self,
        original: View,
        viewport_height: u32,
        edit: CropEdit,
        anchor: Option<Point>,
        save: impl FnOnce(usize, View, &Seeds) -> io::Result<()>,
    ) -> Result<()> {
        let mut next = self.crop_seeds.clone();
        if let CropEdit::SemiAuto(seed) | CropEdit::Manual(seed) = edit {
            next.record(self.page, seed);
        }
        let previous = std::mem::replace(&mut self.crop_seeds, next.clone());
        let previous_cache = std::mem::take(self.detected_crops.get_mut());
        let view = View {
            semi_auto_crop: matches!(edit, CropEdit::SemiAuto(_)),
            content_fit: None,
            continuous_crop: match edit {
                CropEdit::Manual(_) => Some(ContinuousCrop::Manual),
                CropEdit::Auto => Some(ContinuousCrop::Auto),
                CropEdit::SemiAuto(_) | CropEdit::Reset => None,
            },
            crop: None,
            offset_x: if original.right_to_left {
                -f32::MAX
            } else {
                f32::MAX
            },
            offset_y: if original.zoom_bottom_to_top() {
                -f32::MAX
            } else {
                f32::MAX
            },
            ..original
        };
        let applied = (|| {
            let view = if view.continuous {
                self.position_continuous_crop(view, viewport_height, anchor)?
            } else {
                view
            };
            self.present_in_saved(self.page, view, viewport_height, |page, view| {
                save(page, view, &next)
            })
        })();
        if let Err(err) = applied {
            self.crop_seeds = previous;
            *self.detected_crops.get_mut() = previous_cache;
            return Err(err);
        }
        self.pause();
        Ok(())
    }

    fn position_continuous_crop(
        &mut self,
        view: View,
        height: u32,
        anchor: Option<Point>,
    ) -> Result<View> {
        let mut view = self.resolve_crop(
            self.page,
            View {
                offset_x: 0.0,
                offset_y: 0.0,
                ..view
            },
        )?;
        let Some(anchor) = anchor else {
            return Ok(view);
        };
        let scan = PageStack::new(&self.source);
        let size = scan.page_size(self.page)?;
        let metrics = view_metrics(size, &view, self.frame_size().with_height(height));
        let mut request = viewport(size, &mut view, self.frame_size().with_height(height));
        request.y = -metrics.top;
        let correction = scan.correction(self.page, size, &view, &mut self.deskew_cache)?;
        let point = (request.page_to_viewport(size)? * correction) * anchor;
        view.offset_x = -point.x as f32;
        view.offset_y = (-point.y as f32).clamp(-(metrics.height.round() - 1.0).max(0.0), 0.0);
        Ok(view)
    }

    fn resolve_crop(&self, page: usize, mut view: View) -> Result<View> {
        if view.content_fit.is_some() || view.manual_zoom {
            view.crop = Some(self.content_crop(page, view.crop_margin())?);
        } else if matches!(&self.source, FixedDocument::Pdf(_)) {
            if let Some(crops) = self.page_crops(view) {
                view.crop = Some(crops.resolve(&self.source, page)?);
            } else if view.continuous_crop.is_some() {
                view.crop = None;
            }
        } else {
            view.content_fit = None;
            view.semi_auto_crop = false;
            if view.continuous_crop.is_some() {
                view.crop = Some(self.content_crop(page, view.crop_margin())?);
            }
        }
        Ok(view)
    }

    fn page_crops(&self, view: View) -> Option<PageCrops<'_>> {
        PageCrops::for_view(view, &self.crop_seeds, &self.detected_crops)
    }

    fn content_crop(&self, page: usize, margin: u8) -> Result<PdfTextRect> {
        let key = (page, CropMode::ContentFit, margin);
        if let Some(crop) = self.detected_crops.borrow().get(&key).copied() {
            return Ok(crop);
        }
        let crop = self
            .source
            .content_crop(page, margin, self.crop_seeds.get(page))?;
        let mut cache = self.detected_crops.borrow_mut();
        if cache.len() == 64 {
            cache.pop_first();
        }
        cache.insert(key, crop);
        Ok(crop)
    }

    pub(crate) fn start_crop(&mut self) -> Result<View> {
        self.start_crop_at_height(self.frame.height)
    }

    pub(crate) fn start_crop_preview(&mut self) -> Result<(View, u32)> {
        let height = self.frame.height;
        self.start_crop_at_height(self.viewport.page_height())
            .map(|view| (view, height))
    }

    pub(crate) fn restore_crop_preview(&mut self, view: View, height: u32) -> Result<()> {
        self.present_in(self.page, view, height, || Ok(()))?;
        self.pause();
        Ok(())
    }

    fn start_crop_at_height(&mut self, height: u32) -> Result<View> {
        let original_page = self.page;
        let original = self.view;
        self.present_in(
            self.page,
            View {
                turns: original.turns,
                content_fit: original.content_fit,
                scan_contrast: original.scan_contrast,
                scan_gamma_tenths: original.scan_gamma_tenths,
                dewatermark: original.dewatermark,
                fixed_reflow_spacing: original.fixed_reflow_spacing,
                fixed_reflow_columns: original.fixed_reflow_columns,
                fixed_reflow_word_gap: original.fixed_reflow_word_gap,
                fixed_reflow_alignment: original.fixed_reflow_alignment,
                fixed_reflow_direction: original.fixed_reflow_direction,
                fixed_text_reflow_direction: original.fixed_text_reflow_direction,
                fixed_reflow_text_scale: original.fixed_reflow_text_scale,
                fixed_reflow_quality: original.fixed_reflow_quality,
                fixed_reflow_text_height: original.fixed_reflow_text_height,
                dither: original.dither,
                background_cleanup: original.background_cleanup,
                continuous_gap: original.continuous_gap,
                scan_white_level: original.scan_white_level,
                ..View::default()
            },
            height,
            || Ok(()),
        )?;
        Ok(original)
    }

    pub(crate) fn restore_view(&mut self, preferences: View) -> Result<()> {
        self.restore_view_at(self.page, preferences)
    }

    pub(crate) fn restore_view_at(&mut self, page: usize, preferences: View) -> Result<()> {
        self.present(page, preferences.normalized())
    }

    pub(crate) fn show_search_fit_page(&mut self, page: usize) -> Result<()> {
        let view = View {
            zoom: 0,
            tile_zoom: None,
            precise_scale: None,
            width_fit: false,
            height_fit: false,
            continuous: false,
            offset_x: 0.0,
            offset_y: 0.0,
            crop: None,
            semi_auto_crop: false,
            continuous_crop: None,
            ..self.view
        };
        if page != self.page || view != self.view {
            self.present(page, view)?;
        }
        self.pause();
        Ok(())
    }

    pub(crate) fn crop_point(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let point = self.source_point(self.page, x, y)?;
        Some((point.x as f32, point.y as f32))
    }

    pub(crate) fn auto_crop(&self) -> Option<PdfTextRect> {
        let mut left = self.frame.width;
        let mut right = 0;
        let mut top = self.frame.height;
        let mut bottom = 0;
        for (row, pixels) in self
            .frame
            .pixels
            .chunks_exact(self.frame.width as usize)
            .enumerate()
        {
            let Some(first) = pixels.iter().position(|gray| *gray < 192) else {
                continue;
            };
            let last = pixels.iter().rposition(|gray| *gray < 192)?;
            left = left.min(first as u32);
            right = right.max(last as u32);
            top = top.min(row as u32);
            bottom = bottom.max(row as u32);
        }
        if left >= right || top >= bottom {
            return None;
        }
        let a = self.crop_point(left as f32, top as f32)?;
        let b = self.crop_point(right as f32, bottom as f32)?;
        Some(PdfTextRect {
            x0: (a.0.min(b.0) - 0.015).max(0.0),
            y0: (a.1.min(b.1) - 0.015).max(0.0),
            x1: (a.0.max(b.0) + 0.015).min(1.0),
            y1: (a.1.max(b.1) + 0.015).min(1.0),
        })
    }

    pub(crate) fn supports_text(&self) -> bool {
        matches!(
            self.source,
            FixedDocument::Pdf(_) | FixedDocument::Djvu(_) | FixedDocument::Xps(_)
        )
    }

    pub(crate) fn page_text(&self, page: usize) -> Result<PdfPageText> {
        let extracted = match &self.source {
            FixedDocument::Pdf(pdf) => pdf.page_text(page).map_err(Into::into),
            FixedDocument::Djvu(book) => book.page_text(page).map_err(Into::into),
            FixedDocument::Xps(book) => book.page_text(page),
            _ => Err("This format has no embedded text layer".into()),
        };
        if extracted
            .as_ref()
            .is_ok_and(|text| !text.text.trim().is_empty())
        {
            return extracted;
        }
        self.cached_ocr(page).map_or(extracted, Ok)
    }

    fn regional_raster_block(&self, page: usize, point: Point) -> Option<PdfTextRect> {
        const MAX_SIDE: f32 = 1536.0;
        const CACHE_PAGES: usize = 8;
        {
            let mut cache = self.regional_raster_cache.borrow_mut();
            if let Some(index) = cache
                .iter()
                .position(|(cached_page, _, _, _)| *cached_page == page)
                && let Some(entry) = cache.remove(index)
            {
                let (cached_page, width, height, boxes) = entry;
                let block = regional_raster_text_block(&boxes, point, width, height);
                cache.push_back((cached_page, width, height, boxes));
                return block;
            }
        }

        let scan = PageStack::new(&self.source);
        let (page_width, page_height) = scan.page_size(page).ok()?;
        if !page_width.is_finite()
            || !page_height.is_finite()
            || page_width <= 0.0
            || page_height <= 0.0
        {
            return None;
        }
        // KOPTInterface renders page blocks at the device's display width
        // before passing them through its 300-DPI Leptonica pipeline. PDF and
        // XPS dimensions are logical page units, so scale those to the display
        // width. Raster-backed providers already report pixel dimensions.
        let display_scale = match &self.source {
            FixedDocument::Pdf(_) | FixedDocument::Xps(_) => self.frame.width as f32 / page_width,
            _ => 1.0,
        };
        let scale = display_scale.min(MAX_SIDE / page_width.max(page_height));
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let width = (page_width * scale).ceil().clamp(1.0, MAX_SIDE) as u32;
        let height = (page_height * scale).ceil().clamp(1.0, MAX_SIDE) as u32;
        let pixels = scan
            .render_mode(
                page,
                RenderRequest {
                    width,
                    height,
                    scale,
                    x: 0.0,
                    y: 0.0,
                    turns: 0,
                },
                Affine::IDENTITY,
                crate::djvu::DjvuRenderMode::Color,
            )
            .ok()?;
        if pixels.len() != width as usize * height as usize {
            return None;
        }
        let boxes = regional_raster_boxes(&pixels, width, height);
        let block = regional_raster_text_block(&boxes, point, width, height);
        let mut cache = self.regional_raster_cache.borrow_mut();
        cache.push_back((page, width, height, boxes));
        while cache.len() > CACHE_PAGES {
            cache.pop_front();
        }
        block
    }

    pub(crate) fn set_ocr_path(&mut self, path: PathBuf) {
        self.ocr_path = Some(path);
    }

    pub(crate) fn forget_ocr(&mut self) {
        self.last_ocr = None;
    }

    pub(crate) fn cached_ocr(&self, page: usize) -> Option<PdfPageText> {
        self.cached_ocr_for(page, None)
    }

    fn cached_ocr_for(&self, page: usize, language: Option<&str>) -> Option<PdfPageText> {
        if let Some((index, saved)) = &self.last_ocr
            && *index == page
        {
            return language
                .is_none_or(|lang| saved.language == lang)
                .then(|| saved.text.clone());
        }
        let path = self.ocr_path.as_ref()?.join(format!("{page}.json"));
        with_storage(|| {
            let meta = fs::symlink_metadata(&path)?;
            if !meta.is_file() || meta.len() > MAX_OCR_CACHE_BYTES {
                return Err(io::Error::other("Reader OCR cache is invalid"));
            }
            let mut bytes = Vec::new();
            File::open(path)?
                .take(MAX_OCR_CACHE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            let saved = serde_json::from_slice::<CachedRecognition>(&bytes)
                .or_else(|_| {
                    serde_json::from_slice(&bytes).map(|text| CachedRecognition {
                        language: "eng".to_owned(),
                        text,
                    })
                })
                .map_err(io::Error::other)?;
            if bytes.len() as u64 > MAX_OCR_CACHE_BYTES || !saved.text.valid_ocr_cache() {
                return Err(io::Error::other("Reader OCR cache is invalid"));
            }
            Ok(language
                .is_none_or(|lang| lang == saved.language)
                .then_some(saved.text))
        })
        .ok()
        .flatten()
    }

    pub(crate) fn remember_ocr(
        &mut self,
        page: usize,
        language: &str,
        text: PdfPageText,
    ) -> Result<()> {
        if !text.valid_ocr_cache() {
            return Err("OCR returned invalid text positions".into());
        }
        let saved = CachedRecognition {
            language: language.to_owned(),
            text,
        };
        let Some(directory) = &self.ocr_path else {
            self.last_ocr = Some((page, saved));
            return Ok(());
        };
        let path = directory.join(format!("{page}.json"));
        let bytes = serde_json::to_vec(&saved)?;
        self.last_ocr = Some((page, saved));
        if bytes.len() as u64 > MAX_OCR_CACHE_BYTES {
            return Ok(());
        }
        let save = with_storage(|| {
            fs::create_dir_all(directory)?;
            Ok(path.is_file()
                || fs::read_dir(directory)?.take(MAX_OCR_CACHE_PAGES).count() < MAX_OCR_CACHE_PAGES)
        })?;
        if save {
            primitive_app::save(&path, &bytes)?;
        }
        Ok(())
    }

    pub(crate) fn ocr_raster(&self, page: usize) -> Result<GrayImage> {
        let size = match &self.source {
            FixedDocument::Pdf(pdf) => pdf.page_size(page)?,
            FixedDocument::Djvu(book) => book.page_size(page)?,
            _ => return Err("OCR is available for PDF and DjVu".into()),
        };
        let scale = MAX_OCR_RASTER_SIDE / size.0.max(size.1);
        let width = (size.0 * scale).round().max(1.0) as u32;
        let height = (size.1 * scale).round().max(1.0) as u32;
        let request = RenderRequest {
            width,
            height,
            scale,
            x: 0.0,
            y: 0.0,
            turns: 0,
        };
        let pixels = match &self.source {
            FixedDocument::Pdf(pdf) => pdf.render(page, request)?,
            FixedDocument::Djvu(book) => book.render(page, request)?,
            _ => unreachable!(),
        };
        Ok(GrayImage {
            width,
            height,
            pixels,
        })
    }

    pub(crate) fn select_word(&self, x: f32, y: f32) -> Result<WordAtTouch> {
        let Some((page, point)) = self
            .page_at_point(x, y)
            .and_then(|page| Some((page, self.source_point(page, x, y)?)))
        else {
            return Ok(WordAtTouch::Ready(None));
        };
        let document = if self.view.force_ocr {
            let Some(text) = self.cached_ocr_for(page, self.ocr_language.as_deref()) else {
                return Ok(WordAtTouch::Recognize { page, point });
            };
            text
        } else {
            self.page_text(page)?
        };
        Ok(WordAtTouch::Ready(PdfSelection::at(page, point, document)))
    }

    /// Use the same transformed, visible word rectangles as fixed-page highlight drawing.
    pub(crate) fn selection_bounds(&self, selection: &PdfSelection) -> Option<Rect> {
        let viewport = hayro::kurbo::Rect::new(
            0.0,
            0.0,
            f64::from(self.frame.width),
            f64::from(self.frame.height),
        );
        let bounds = selection
            .page_bounds()
            .filter_map(|(page, bounds)| self.visible_rectangle(page, bounds))
            .map(|bounds| bounds.intersect(viewport))
            .filter(|bounds| bounds.width() > 0.0 && bounds.height() > 0.0)
            .reduce(|left, right| left.union(right))?;
        let x = bounds.x0.floor() as i32;
        let y = bounds.y0.floor() as i32;
        Some(Rect::new(
            x,
            y,
            bounds.x1.ceil() as i32 - x,
            bounds.y1.ceil() as i32 - y,
        ))
    }

    pub(crate) fn extend_selection(&self, selection: &mut PdfSelection, x: f32, y: f32) -> bool {
        let Some(page) = self.page_at_point(x, y) else {
            return false;
        };
        let document = if page == selection.first.page {
            selection.first.document.clone()
        } else if page == selection.last.page {
            selection.last.document.clone()
        } else if page > selection.first.page && page < selection.last.page {
            return true;
        } else if let Ok(document) = self.selection_document(page) {
            document
        } else {
            return false;
        };
        let Some(word) = self.word_at(page, &document, x, y) else {
            return false;
        };
        let word_bytes = document.words[word].bytes.clone();
        let bytes = self
            .character_range_at(page, &document, x, y)
            .unwrap_or_else(|| word_bytes.clone());
        let mut first = selection.first.clone();
        let mut last = selection.last.clone();
        if page < first.page {
            first = PdfSelectionEndpoint {
                page,
                document,
                word,
                bytes,
            };
        } else if page > last.page {
            last = PdfSelectionEndpoint {
                page,
                document,
                word,
                bytes,
            };
        } else if first.page == last.page {
            if word < first.word {
                first.word = word;
                first.bytes = bytes.clone();
            } else if word == first.word {
                first.bytes.start = bytes.start;
            }
            if word > last.word {
                last.word = word;
                last.bytes = bytes.clone();
            } else if word == last.word {
                last.bytes.end = bytes.end;
            }
        } else if page == first.page {
            if word < first.word {
                first.word = word;
                first.bytes = bytes;
            } else if word == first.word {
                first.bytes.start = bytes.start;
            }
        } else if page == last.page {
            if word > last.word {
                last.word = word;
                last.bytes = bytes;
            } else if word == last.word {
                last.bytes.end = bytes.end;
            }
        }
        let Ok(mark) = self.selection_mark(&first, &last) else {
            return false;
        };
        selection.mark = mark;
        selection.first = first;
        selection.last = last;
        true
    }

    pub(crate) fn link_at(&self, x: f32, y: f32) -> Option<PdfLink> {
        let page = self.page_at_point(x, y)?;
        let point = self.source_point(page, x, y)?;
        self.page_links(page)
            .into_iter()
            .find(|link| source_rect((1.0, 1.0), link.bounds).contains(point))
    }

    fn page_links(&self, page: usize) -> Vec<PdfLink> {
        match &self.source {
            FixedDocument::Pdf(pdf) => pdf.page_links(page).unwrap_or_default(),
            FixedDocument::Djvu(djvu) => djvu.page_links(page).unwrap_or_default(),
            FixedDocument::Xps(book) => book.page_links(page).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn visible_links(&self) -> Vec<PdfLink> {
        self.visible_pages()
            .flat_map(|page| self.visible_pdf_page_links(page))
            .collect()
    }

    fn visible_pdf_page_links(&self, page: usize) -> impl Iterator<Item = PdfLink> + '_ {
        self.page_links(page)
            .into_iter()
            .filter(move |link| self.visible_rectangle(page, link.bounds).is_some())
    }

    pub(crate) fn nearest_link(&self, x: f32, y: f32, internal_only: bool) -> Option<PdfLink> {
        let page = self.page_at_point(x, y)?;
        let point = self.source_point(page, x, y)?;
        let size = self.visible.iter().find(|entry| entry.index == page)?.size;
        let source = Point::new(point.x * f64::from(size.0), point.y * f64::from(size.1));
        self.visible_pdf_page_links(page)
            .filter(|link| match link.target {
                PdfLinkTarget::Page(_) => true,
                PdfLinkTarget::External => !internal_only && link.uri.is_some(),
                PdfLinkTarget::Unavailable => false,
            })
            .map(|link| {
                let rect = source_rect(size, link.bounds);
                let start = (rect.origin() - source).hypot2();
                let end = (Point::new(rect.x1, rect.y1) - source).hypot2();
                (start.min(end), link)
            })
            .min_by(|(a, _), (b, _)| a.total_cmp(b))
            .map(|(_, link)| link)
    }

    fn word_at(&self, page: usize, text: &PdfPageText, x: f32, y: f32) -> Option<usize> {
        let point = self.source_point(page, x, y)?;
        text.words
            .iter()
            .position(|word| source_rect((1.0, 1.0), word.bounds).contains(point))
    }

    fn character_range_at(
        &self,
        page: usize,
        text: &PdfPageText,
        x: f32,
        y: f32,
    ) -> Option<Range<usize>> {
        let point = self.source_point(page, x, y)?;
        text.character_spans
            .iter()
            .find(|span| source_rect((1.0, 1.0), span.bounds).contains(point))
            .map(|span| span.bytes.clone())
    }

    fn source_point(&self, index: usize, x: f32, y: f32) -> Option<Point> {
        if !(0.0..self.frame.width as f32).contains(&x) || self.page_at_point(x, y) != Some(index) {
            return None;
        }
        let page = self.visible.iter().find(|p| p.index == index)?;
        let transform = page.transform().ok()?;
        let source = transform.inverse() * Point::new(f64::from(x), f64::from(y));
        let normalized = Point::new(
            source.x / f64::from(page.size.0),
            source.y / f64::from(page.size.1),
        );
        source_rect((1.0, 1.0), page.crop.unwrap_or(FULL_PAGE))
            .contains(normalized)
            .then_some(normalized)
    }

    fn page_at(&self, y: f32) -> Option<usize> {
        if !(0.0..self.frame.height as f32).contains(&y) {
            return None;
        }
        if self.visible.is_empty() {
            return Some(self.page);
        }
        let row = y as u32;
        self.visible
            .iter()
            .find(|page| page.rows.contains(&row))
            .map(|page| page.index)
    }

    fn page_at_point(&self, x: f32, y: f32) -> Option<usize> {
        if !(0.0..self.frame.width as f32).contains(&x)
            || !(0.0..self.frame.height as f32).contains(&y)
        {
            return None;
        }
        if self.visible.is_empty() {
            return Some(self.page);
        }
        let point = Point::new(f64::from(x), f64::from(y));
        self.visible.iter().find_map(|page| {
            let source = page.transform().ok()?.inverse() * point;
            page.contains_source(source, self.frame.width)
                .then_some(page.index)
        })
    }

    fn projected_region(
        &self,
        index: usize,
        bounds: PdfTextRect,
    ) -> Option<(Quad, hayro::kurbo::Rect)> {
        let page = self.visible.iter().find(|p| p.index == index)?;
        let transform = page.transform().ok()?;
        let cropped = source_rect(page.size, bounds)
            .intersect(source_rect(page.size, page.crop.unwrap_or(FULL_PAGE)));
        if cropped.is_zero_area() {
            return None;
        }
        let quad = Quad::project(cropped, transform);
        let clip = page.viewport_rect(self.frame.width);
        let rect = quad.bounds().intersect(clip);
        (!rect.is_zero_area()).then_some((quad, rect))
    }

    pub(crate) fn annotation_rectangle(
        &self,
        index: usize,
        bounds: PdfTextRect,
    ) -> Option<hayro::kurbo::Rect> {
        self.projected_region(index, bounds)
            .map(|(quad, _)| quad.bounds())
    }

    pub(crate) fn visible_rectangle(
        &self,
        index: usize,
        bounds: PdfTextRect,
    ) -> Option<hayro::kurbo::Rect> {
        self.projected_region(index, bounds).map(|(_, rect)| rect)
    }

    #[cfg(test)]
    pub(crate) fn page_viewport(&self) -> Option<((f32, f32), RenderRequest)> {
        self.visible
            .iter()
            .find(|p| p.index == self.page)
            .map(|p| (p.size, p.request))
    }

    /// Whether a source point on the current page lies on the screen.
    #[cfg(test)]
    pub(crate) fn source_point_on_screen(&self, point: Point) -> bool {
        let Some(visible) = self.visible.iter().find(|entry| entry.index == self.page) else {
            return false;
        };
        let Ok(transform) = visible.request.page_to_viewport(visible.size) else {
            return false;
        };
        let shown = transform * visible.correction * point;
        (-0.5..=f64::from(self.frame.width) + 0.5).contains(&shown.x)
            && (-0.5..=f64::from(self.frame.height) + 0.5).contains(&shown.y)
    }

    /// The upper-left viewport position in upright page coordinates, including any page margin.
    pub(crate) fn history_point(&self) -> Option<Point> {
        let visible = self.visible.iter().find(|entry| entry.index == self.page)?;
        let transform = visible.request.page_to_viewport(visible.size).ok()? * visible.correction;
        let point = transform.inverse() * Point::ORIGIN;
        point.is_finite().then_some(point)
    }

    /// Return the displayed bounds of a visible fixed page after its active
    /// crop, zoom, rotation, and rendering correction have been applied.
    fn history_page_area(&self, page: usize) -> Option<(Affine, SourceRect)> {
        let visible = self.visible.iter().find(|entry| entry.index == page)?;
        let transform = visible.transform().ok()?;
        let source_area = source_rect(visible.size, visible.crop.unwrap_or(FULL_PAGE));
        let area = transform.transform_rect_bbox(source_area);
        (area.y0.is_finite()
            && area.y1.is_finite()
            && area.height().is_finite()
            && area.height() > 0.0)
            .then_some((transform, area))
    }

    pub(crate) fn resolved_crop_for_page(
        &self,
        page: usize,
    ) -> Result<Option<crate::fixed_text::PdfTextRect>> {
        Ok(self.resolve_crop(page, self.view)?.crop)
    }

    /// Keep a persisted PDF source point inside the active page crop after the
    /// reader's crop seed changes.
    pub(crate) fn point_in_resolved_crop(&self, page: usize, point: Point) -> Result<Point> {
        let view = self.resolve_crop(page, self.view)?;
        let size = self.source.page_size(page)?;
        let crop = source_rect(size, view.crop.unwrap_or(FULL_PAGE));
        if crop.contains(point) {
            return Ok(point);
        }
        Ok(Point::new(
            point.x.clamp(crop.x0, crop.x1),
            point.y.clamp(crop.y0, crop.y1),
        ))
    }

    /// The current viewport's vertical position as a fraction of the displayed
    /// fixed page, matching KOReader after zoom, rotation, and crop are applied.
    pub(crate) fn history_page_fraction(&self) -> Option<f32> {
        if self.view.fixed_text_reflow || !self.is_continuous() {
            return None;
        }
        let (_, area) = self.history_page_area(self.page)?;
        Some((-area.y0 / area.height()).clamp(0.0, 1.0) as f32)
    }

    /// Restore the saved viewport origin against the current page geometry.
    pub(crate) fn restore_history_page_fraction(
        &mut self,
        page: usize,
        fraction: f32,
    ) -> Result<()> {
        if self.view.fixed_text_reflow || !self.is_continuous() {
            return Err("Page scroll positions are unavailable in this view".into());
        }
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return Err("The saved fixed-page position is invalid".into());
        }
        let (transform, area) = self
            .history_page_area(page)
            .ok_or("The saved fixed-page position is unavailable")?;
        let screen_point = Point::new(0.0, area.y0 + area.height() * f64::from(fraction));
        let source_point = transform.inverse() * screen_point;
        self.restore_history_view_at(page, self.view, Some(source_point))
    }

    /// Resolve a PDF's nullable /XYZ coordinates against the current view.
    /// Missing geometry leaves the existing page-only jump in effect.
    pub(crate) fn pdf_destination_jump(
        &self,
        page: usize,
        point: Option<Point>,
        partial: Option<crate::fixed::PartialPdfDestination>,
    ) -> Option<FixedJump> {
        if let Some(crate::fixed::PartialPdfDestination {
            fit: crate::fixed::PdfDestinationFit::Rectangle(rect),
            ..
        }) = partial
        {
            return self
                .fit_pdf_rectangle(page, rect)
                .or_else(|| point.map(FixedJump::LinkPoint));
        }
        if let Some(point) = point {
            return Some(FixedJump::LinkPoint(point));
        }
        let FixedDocument::Pdf(pdf) = &self.source else {
            return None;
        };
        let partial = partial?;
        if partial.fit != crate::fixed::PdfDestinationFit::Current {
            if self.view.turns != 0
                || self.view.crop.is_some()
                || self.view.straighten_limit != 0
                || self.view.continuous
                || self.view.spread
                || self.view.semi_auto_crop
                || self.view.continuous_crop.is_some()
            {
                return None;
            }
            let size = pdf.page_size(page).ok()?;
            let target_view = View {
                width_fit: partial.fit == crate::fixed::PdfDestinationFit::Width,
                height_fit: partial.fit == crate::fixed::PdfDestinationFit::Height,
                zoom: 0,
                tile_zoom: None,
                precise_scale: None,
                ..self.view
            };
            let metrics = view_metrics(size, &target_view, self.frame_size());
            let expected = match partial.fit {
                crate::fixed::PdfDestinationFit::Page => {
                    metrics.width_scale.min(metrics.height_scale)
                }
                crate::fixed::PdfDestinationFit::Width => metrics.width_scale,
                crate::fixed::PdfDestinationFit::Height => metrics.height_scale,
                crate::fixed::PdfDestinationFit::Rectangle(_) => unreachable!(),
                crate::fixed::PdfDestinationFit::Current => unreachable!(),
            };
            if !expected.is_finite()
                || expected <= 0.0
                || metrics.scale.to_bits() != expected.to_bits()
            {
                return None;
            }
            if partial.fit == crate::fixed::PdfDestinationFit::Page {
                return Some(FixedJump::FitPage);
            }
            let needs_current = (partial.fit == crate::fixed::PdfDestinationFit::Width
                && partial.top.is_none())
                || (partial.fit == crate::fixed::PdfDestinationFit::Height
                    && partial.left.is_none());
            let current = if needs_current {
                self.history_point()?
            } else {
                Point::ORIGIN
            };
            return pdf
                .complete_partial_destination(self.page, current, page, partial)
                .map(|point| {
                    if self.view.width_fit == target_view.width_fit
                        && self.view.height_fit == target_view.height_fit
                        && self.view.zoom == 0
                        && self.view.tile_zoom.is_none()
                        && self.view.precise_scale.is_none()
                    {
                        FixedJump::LinkPoint(point)
                    } else {
                        FixedJump::FitPoint(point, partial.fit)
                    }
                });
        }
        // Reader's zoom is fit-relative: different page dimensions or a
        // per-page crop can change actual magnification even when the stored
        // zoom setting is unchanged. Only position a partial /XYZ target when
        // its effective scale is provably the current visible scale.
        if self.view.semi_auto_crop || self.view.continuous_crop.is_some() {
            return None;
        }
        let visible = self.visible.iter().find(|entry| entry.index == self.page)?;
        let target_size = pdf.page_size(page).ok()?;
        let target_scale = view_metrics(target_size, &self.view, self.frame_size()).scale;
        if !target_scale.is_finite()
            || target_scale <= 0.0
            || target_scale.to_bits() != visible.request.scale.to_bits()
        {
            return None;
        }
        pdf.complete_partial_destination(self.page, self.history_point()?, page, partial)
            .map(FixedJump::LinkPoint)
    }

    /// Return a fit only when the exact rectangle and centered view are
    /// representable without changing crop, rotation or rendering limits.
    fn fit_pdf_rectangle(&self, page: usize, rect: SourceRect) -> Option<FixedJump> {
        let FixedDocument::Pdf(pdf) = &self.source else {
            return None;
        };
        if self.view.turns != 0
            || self.view.crop.is_some()
            || self.view.straighten_limit != 0
            || self.view.continuous
            || self.view.spread
            || self.view.semi_auto_crop
            || self.view.continuous_crop.is_some()
            || !rect.is_finite()
        {
            return None;
        }
        let size = pdf.page_size(page).ok()?;
        if rect.x0 < 0.0
            || rect.y0 < 0.0
            || rect.x1 > f64::from(size.0)
            || rect.y1 > f64::from(size.1)
            || rect.width() <= 0.0
            || rect.height() <= 0.0
        {
            return None;
        }
        let scale = (f64::from(self.frame.width) / rect.width())
            .min(f64::from(self.frame.height) / rect.height()) as f32;
        if !scale.is_finite() || !(0.001..=64.0).contains(&scale) {
            return None;
        }
        let mut view = View {
            zoom: 0,
            tile_zoom: None,
            precise_scale: Some(scale),
            width_fit: false,
            height_fit: false,
            offset_x: 0.0,
            offset_y: 0.0,
            ..self.view
        };
        let metrics = view_metrics(size, &view, self.frame_size());
        if metrics.scale.to_bits() != scale.to_bits() {
            return None;
        }
        let request = viewport(size, &mut view, self.frame_size());
        let projected = request
            .page_to_viewport(size)
            .ok()?
            .transform_rect_bbox(rect);
        let delta = self.frame_center() - projected.center();
        let x = delta.x as f32;
        let y = delta.y as f32;
        if !x.is_finite()
            || !y.is_finite()
            || (x - clamp_offset(x, metrics.width, self.frame.width as f32)).abs() > 0.5
            || (y - clamp_offset(y, metrics.height, self.frame.height as f32)).abs() > 0.5
        {
            return None;
        }
        Some(FixedJump::FitRectangle(rect, scale))
    }

    pub(crate) fn jump(&mut self, page: usize) -> Result<()> {
        self.jump_to(page, None)
    }

    /// Show the page's reading start (top, then left or right by reading
    /// direction) instead of its centre. KOReader's first view of a newly
    /// opened document sits at the top of the page area; page turns already
    /// arrive at this edge (`fixed_view_step`).
    pub(crate) fn start_at_reading_edge(&mut self) -> Result<()> {
        if self.is_continuous() || self.is_spread() {
            return Ok(());
        }
        let size = self.source.page_size(self.page)?;
        let metrics = view_metrics(size, &self.view, self.frame_size());
        let x_limit = ((metrics.width - self.frame.width as f32) / 2.0).max(0.0);
        let y_limit = ((metrics.height - self.frame.height as f32) / 2.0).max(0.0);
        let view = View {
            offset_x: if self.view.right_to_left {
                -x_limit
            } else {
                x_limit
            },
            offset_y: if self.view.zoom_bottom_to_top() {
                -y_limit
            } else {
                y_limit
            },
            ..self.view
        };
        if view == self.view {
            return Ok(());
        }
        self.present(self.page, view)
    }

    /// Recheck a region fit after any transient view has been closed, so the
    /// caller can classify history using the destination actually applied.
    pub(crate) fn revalidate_fixed_jump(
        &self,
        page: usize,
        target: Option<FixedJump>,
    ) -> Option<FixedJump> {
        match target {
            Some(FixedJump::FitRectangle(rect, scale)) => {
                if matches!(self.fit_pdf_rectangle(page, rect),
                    Some(FixedJump::FitRectangle(_, checked)) if checked.to_bits() == scale.to_bits())
                {
                    Some(FixedJump::FitRectangle(rect, scale))
                } else {
                    Some(FixedJump::LinkPoint(Point::new(rect.x0, rect.y0)))
                }
            }
            other => other,
        }
    }

    #[cfg(test)]
    pub(crate) fn restore_history_offsets(&mut self, page: usize, x: f32, y: f32) -> Result<()> {
        self.present(
            page,
            View {
                offset_x: x,
                offset_y: y,
                ..self.view
            },
        )
    }

    pub(crate) fn jump_to(&mut self, page: usize, target: Option<&FixedJump>) -> Result<()> {
        if let Some(FixedJump::FitRectangle(rect, scale)) = target {
            let still_valid = matches!(
                self.fit_pdf_rectangle(page, *rect),
                Some(FixedJump::FitRectangle(_, checked)) if checked.to_bits() == scale.to_bits()
            );
            if !still_valid {
                return self.jump_to_view(
                    page,
                    Some(&FixedJump::LinkPoint(Point::new(rect.x0, rect.y0))),
                    self.view,
                );
            }
        }
        if self.page == page
            && let Some(FixedJump::Regions(regions)) = target
            && regions.iter().all(|&region| {
                self.projected_region(page, region)
                    .is_some_and(|(quad, visible)| quad.bounds() == visible)
            })
        {
            return Ok(());
        }
        self.jump_to_view(page, target, self.view)
    }

    /// Reapply a saved view with a source-point anchor after a viewport change.
    pub(crate) fn restore_history_view_at(
        &mut self,
        page: usize,
        view: View,
        point: Option<Point>,
    ) -> Result<()> {
        self.jump_to_view(page, point.map(FixedJump::LinkPoint).as_ref(), view)
    }

    fn jump_to_view(
        &mut self,
        page: usize,
        target: Option<&FixedJump>,
        original: View,
    ) -> Result<()> {
        let view = self.view_at_jump_target(page, target, original)?;
        self.present(page, view)
    }

    fn view_at_jump_target(
        &mut self,
        page: usize,
        target: Option<&FixedJump>,
        original: View,
    ) -> Result<View> {
        let original = match target {
            Some(FixedJump::FitRectangle(_, scale)) => View {
                width_fit: false,
                height_fit: false,
                zoom: 0,
                tile_zoom: None,
                precise_scale: Some(*scale),
                ..original
            },
            Some(FixedJump::FitPage) => View {
                width_fit: false,
                height_fit: false,
                zoom: 0,
                tile_zoom: None,
                precise_scale: None,
                ..original
            },
            Some(FixedJump::FitPoint(_, fit)) => View {
                width_fit: *fit == crate::fixed::PdfDestinationFit::Width,
                height_fit: *fit == crate::fixed::PdfDestinationFit::Height,
                zoom: 0,
                tile_zoom: None,
                precise_scale: None,
                ..original
            },
            _ => original,
        };
        let mut view = self.resolve_crop(
            page,
            View {
                offset_x: 0.0,
                offset_y: 0.0,
                ..original
            },
        )?;
        let continuous = view.continuous && self.supports_continuous();
        if let Some(target) = target {
            let scan = PageStack::new(&self.source);
            let size = scan.page_size(page)?;
            let metrics = view_metrics(size, &view, self.frame_size());
            let mut request = viewport(size, &mut view, self.frame_size());
            if continuous {
                request.y = -metrics.top;
            }
            let correction = scan.correction(page, size, &view, &mut self.deskew_cache)?;
            let transform = request.page_to_viewport(size)? * correction;
            let offset = match target {
                FixedJump::FitPage => hayro::kurbo::Vec2::ZERO,
                FixedJump::FitRectangle(rect, _) => {
                    self.frame_center() - transform.transform_rect_bbox(*rect).center()
                }
                FixedJump::LinkPoint(point) | FixedJump::FitPoint(point, _) => {
                    Point::ORIGIN - transform * *point
                }
                FixedJump::Regions(bounds) => {
                    let crop = source_rect(size, view.crop.unwrap_or(FULL_PAGE));
                    let mut visible = bounds.iter().filter_map(|&r| {
                        let clipped = source_rect(size, r).intersect(crop);
                        (!clipped.is_zero_area()).then(|| transform.transform_rect_bbox(clipped))
                    });
                    let Some(first) = visible.next() else {
                        // KOReader's content zoom only sizes the page: a jump
                        // to a passage its automatic trim leaves out opens the
                        // page at the top. A crop the reader set still refuses.
                        if (view.content_fit.is_some() || view.manual_zoom) && !view.semi_auto_crop
                        {
                            view.offset_x = 0.0;
                            view.offset_y = if continuous { 0.0 } else { f32::MAX };
                            return Ok(view);
                        }
                        return Err(
                            "This passage is outside the current crop. Reset the crop to view it."
                                .into(),
                        );
                    };
                    let all = visible.fold(first, |all, rect| all.union(rect));
                    // A long or multi-column passage can exceed the viewport on one axis.
                    let center = Point::new(
                        if all.width() <= f64::from(self.frame.width) {
                            all.center().x
                        } else {
                            first.center().x
                        },
                        if all.height() <= f64::from(self.frame.height) {
                            all.center().y
                        } else {
                            first.center().y
                        },
                    );
                    Point::new(
                        f64::from(self.frame.width) * 0.5,
                        f64::from(self.frame.height) * 0.5,
                    ) - center
                }
            };
            view.offset_x = offset.x as f32;
            view.offset_y = offset.y as f32;
            if continuous {
                let last_pixel = (metrics.height.round() - 1.0).max(0.0);
                view.offset_y = view.offset_y.clamp(-last_pixel, 0.0);
            }
        } else if view.width_fit && !continuous {
            view.offset_y = f32::MAX;
        }
        Ok(view)
    }

    pub(crate) fn fit(&mut self, width_fit: bool) -> Result<()> {
        self.apply_fit(if width_fit { Fit::Width } else { Fit::Page })
    }

    pub(crate) fn fit_height(&mut self) -> Result<()> {
        self.apply_fit(Fit::Height)
    }

    pub(crate) fn fit_content(&mut self, fit: FixedContentFit) -> Result<()> {
        self.present(
            self.page,
            View {
                zoom: 0,
                tile_zoom: None,
                precise_scale: None,
                content_fit: Some(fit),
                zoom_fit_axis: Some(fit),
                manual_zoom: false,
                width_fit: false,
                height_fit: false,
                semi_auto_crop: false,
                continuous_crop: None,
                crop: None,
                offset_x: 0.0,
                offset_y: f32::MAX,
                ..self.view
            },
        )?;
        self.pause();
        Ok(())
    }

    pub(crate) fn set_content_fit_target(&mut self, content: bool) -> Result<()> {
        if content {
            return self.fit_content(self.fit_axis());
        }
        let fit = match self.view.content_fit {
            Some(FixedContentFit::Full) => Fit::Page,
            Some(FixedContentFit::Width) => Fit::Width,
            Some(FixedContentFit::Height) => Fit::Height,
            None if self.view.manual_zoom
                || self.view.tile_zoom.is_some()
                || self.view.zoom > 0
                || self.view.precise_scale.is_some() =>
            {
                match self.fit_axis() {
                    FixedContentFit::Full => Fit::Page,
                    FixedContentFit::Width => Fit::Width,
                    FixedContentFit::Height => Fit::Height,
                }
            }
            None => return Ok(()),
        };
        self.apply_fit(fit)
    }

    /// Match KOReader's Manual zoom genus: detect the used content bounds, fit their
    /// width, then apply the saved manual factor (1.5× by default).
    pub(crate) fn set_manual_zoom_target(&mut self) -> Result<()> {
        if self.is_spread() {
            return Err("Manual zoom is unavailable in two-page view".into());
        }
        let factor = self.view.zoom_factor_hundredths.unwrap_or(150);
        self.present(
            self.page,
            View {
                zoom_factor_hundredths: Some(factor),
                zoom_fit_axis: Some(self.fit_axis()),
                tile_zoom: None,
                precise_scale: None,
                manual_zoom: true,
                content_fit: None,
                crop: None,
                offset_x: 0.0,
                offset_y: f32::MAX,
                ..self.view
            },
        )?;
        self.pause();
        Ok(())
    }

    /// Toggle KOReader-style regional zoom at a touch point. A raster page block
    /// selects the zoom region; when none contains the touch, use KOReader's 2×
    /// fallback. The source transform keeps the target aligned through page
    /// rotation, cropping and scan straightening.
    pub(crate) fn toggle_regional_zoom(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(page) = self.page_at_point(x, y) else {
            return Ok(false);
        };
        let Some(point) = self.source_point(page, x, y) else {
            return Ok(false);
        };
        if let Some(origin) = self.free_zoom_origin.take()
            && origin.zoom_page == page
            && self
                .view
                .precise_scale
                .is_some_and(|scale| scale.to_bits() == origin.zoom_scale.to_bits())
        {
            self.present(origin.return_page, regional_zoom_page_fit(origin.view))?;
            self.pause();
            return Ok(true);
        }
        if self.view.precise_scale.is_some() {
            self.present(page, regional_zoom_page_fit(self.view))?;
            self.pause();
            return Ok(true);
        }

        let original_page = self.page;
        let original = self.view;
        let size = self.source.page_size(page)?;
        let block = self
            .regional_raster_block(page, point)
            .unwrap_or_else(|| regional_fallback(point));
        let source_rect = SourceRect::new(
            f64::from(block.x0 * size.0),
            f64::from(block.y0 * size.1),
            f64::from(block.x1 * size.0),
            f64::from(block.y1 * size.1),
        );
        let correction = self
            .visible
            .iter()
            .find(|entry| entry.index == page)
            .map_or(Affine::IDENTITY, |entry| entry.correction);
        let mut unit_view = View {
            zoom: 0,
            tile_zoom: None,
            precise_scale: Some(1.0),
            zoom_fit_axis: None,
            content_fit: None,
            manual_zoom: false,
            width_fit: false,
            height_fit: false,
            continuous: false,
            spread: false,
            semi_auto_crop: false,
            continuous_crop: None,
            crop: None,
            offset_x: 0.0,
            offset_y: 0.0,
            ..self.view
        };
        let unit_request = viewport(size, &mut unit_view, self.frame_size());
        let unit_transform = unit_request.page_to_viewport(size)? * correction;
        let source_width = unit_transform.transform_rect_bbox(source_rect).width();
        if !source_width.is_finite() || source_width <= 0.0 {
            return Ok(false);
        }
        let max_scale = (24_000.0 / size.0.max(size.1)).max(0.001);
        // Match KOReader's fixed-page margin adjustment at its default 0.10
        // margin and the Oasis display density. The detected block determines
        // the target scale; the current zoom does not force an additional crop.
        let page_bounds = unit_transform.transform_rect_bbox(SourceRect::new(
            0.0,
            0.0,
            f64::from(size.0),
            f64::from(size.1),
        ));
        let page_width = page_bounds.width();
        if !page_width.is_finite() || page_width <= 0.0 {
            return Ok(false);
        }
        let block_fraction = f64::from(source_width) / page_width;
        let margin_pixels = KOREADER_DEFAULT_FIXED_PAGE_MARGIN * KINDLE_DISPLAY_DPI;
        let margin_factor =
            1.0 + 3.0 * margin_pixels * block_fraction / f64::from(self.frame.width);
        let scale =
            ((f64::from(self.frame.width) / source_width / margin_factor) as f32).min(max_scale);
        if !scale.is_finite() || scale <= 0.0 {
            return Ok(false);
        }

        let mut view = View {
            zoom: 0,
            tile_zoom: None,
            precise_scale: Some(scale),
            zoom_fit_axis: None,
            content_fit: None,
            manual_zoom: false,
            width_fit: false,
            height_fit: false,
            continuous: false,
            spread: false,
            semi_auto_crop: false,
            continuous_crop: None,
            crop: None,
            offset_x: 0.0,
            offset_y: 0.0,
            ..self.view
        };
        let request = viewport(size, &mut view, self.frame_size());
        let transform = request.page_to_viewport(size)? * correction;
        let block_center = Point::new(source_rect.center().x, source_rect.center().y);
        let block_view = transform * block_center;
        let touch_source = Point::new(
            f64::from(point.x) * f64::from(size.0),
            f64::from(point.y) * f64::from(size.1),
        );
        let touch_view = transform * touch_source;
        // KOReader centers the detected block horizontally but keeps the tapped
        // vertical position under the user's finger. Centering the block on both
        // axes makes the page jump vertically on every regional-zoom gesture.
        view.offset_x = (self.frame_center().x - block_view.x) as f32;
        view.offset_y = (f64::from(y) - touch_view.y) as f32;
        self.present(page, view)?;
        let zoom_scale = self.view.precise_scale.unwrap_or(scale);
        self.free_zoom_origin = Some(FreeZoomOrigin {
            return_page: original_page,
            zoom_page: page,
            view: original,
            zoom_scale,
        });
        self.pause();
        Ok(true)
    }

    pub(crate) fn set_fit_axis(&mut self, fit: FixedContentFit) -> Result<()> {
        if self.view.content_fit.is_some() {
            self.fit_content(fit)
        } else {
            self.apply_fit(match fit {
                FixedContentFit::Full => Fit::Page,
                FixedContentFit::Width => Fit::Width,
                FixedContentFit::Height => Fit::Height,
            })
        }
    }

    fn fit_axis(&self) -> FixedContentFit {
        self.view.zoom_fit_axis.unwrap_or_else(|| {
            self.view.content_fit.unwrap_or_else(|| {
                if self.view.width_fit {
                    FixedContentFit::Width
                } else if self.view.height_fit {
                    FixedContentFit::Height
                } else {
                    FixedContentFit::Full
                }
            })
        })
    }

    pub(crate) fn supports_tile_zoom(&self) -> bool {
        !self.is_spread()
    }

    pub(crate) fn tile_zoom_count_tenths(&self, axis: FixedTileAxis) -> u8 {
        let saved = match axis {
            FixedTileAxis::Columns => self.view.zoom_columns_tenths,
            FixedTileAxis::Rows => self.view.zoom_rows_tenths,
        };
        self.view
            .tile_zoom
            .filter(|tile| tile.axis == axis)
            .map_or(saved.unwrap_or(20), |tile| tile.count_tenths)
    }

    /// Recover KOReader's displayed row/column count from its saved width-relative zoom factor.
    pub(crate) fn koreader_tile_count_tenths(
        &self,
        axis: FixedTileAxis,
        zoom_factor: f64,
        overlap: u8,
    ) -> Option<u8> {
        if !(0.1..=20.0).contains(&zoom_factor) || overlap > 90 {
            return None;
        }
        let (mut page_width, mut page_height) = self.source.page_size(self.page).ok()?;
        if !self.view.turns.is_multiple_of(2) {
            std::mem::swap(&mut page_width, &mut page_height);
        }
        let frame = self.frame_size();
        if page_width <= 0.0 || page_height <= 0.0 || frame.width == 0 || frame.height == 0 {
            return None;
        }
        let zoom_width = f64::from(frame.width) / f64::from(page_width);
        let zoom_height = f64::from(frame.height) / f64::from(page_height);
        let axis_scale = match axis {
            FixedTileAxis::Columns => zoom_width,
            FixedTileAxis::Rows => zoom_height,
        };
        let relative_zoom = zoom_width * zoom_factor / axis_scale;
        let overlap = f64::from(overlap);
        let count = (overlap - 100.0 * relative_zoom) / (overlap - 100.0);
        count
            .is_finite()
            .then(|| (count * 10.0).round().clamp(1.0, 80.0) as u8)
    }

    fn tiled_metrics(&self) -> Option<ViewMetrics> {
        if self.view.tile_zoom.is_none() && self.view.precise_scale.is_none() {
            return None;
        }
        self.visible
            .iter()
            .find(|page| page.index == self.page)
            .map(|page| view_metrics(page.size, &self.view, self.frame_size()))
    }

    fn tiled_view_can_pan(&self) -> bool {
        self.tiled_metrics().is_some_and(|metrics| {
            metrics.width > self.frame.width as f32 + 0.5
                || metrics.height > self.frame.height as f32 + 0.5
        })
    }

    pub(crate) fn set_tile_zoom(&mut self, axis: FixedTileAxis, count_tenths: u8) -> Result<()> {
        if !self.supports_tile_zoom() || !(1..=80).contains(&count_tenths) {
            return Err("Choose a column or row count from 0.1 to 8.0".into());
        }
        let size = self.source.page_size(self.page)?;
        let tile_zoom = tile_zoom(size, &self.view, self.frame_size(), axis, count_tenths);
        let mut view = View {
            zoom_fit_axis: Some(self.fit_axis()),
            tile_zoom: Some(tile_zoom),
            precise_scale: None,
            zoom: 0,
            manual_zoom: false,
            content_fit: None,
            crop: if self.view.content_fit.is_some() || self.view.manual_zoom {
                None
            } else {
                self.view.crop
            },
            width_fit: false,
            height_fit: false,
            offset_x: if self.view.right_to_left {
                -f32::MAX
            } else {
                f32::MAX
            },
            offset_y: if self.view.zoom_bottom_to_top() {
                -f32::MAX
            } else {
                f32::MAX
            },
            ..self.view
        };
        match axis {
            FixedTileAxis::Columns => view.zoom_columns_tenths = Some(count_tenths),
            FixedTileAxis::Rows => view.zoom_rows_tenths = Some(count_tenths),
        }
        self.present(self.page, view)?;
        self.pause();
        Ok(())
    }

    fn apply_fit(&mut self, fit: Fit) -> Result<()> {
        let width_fit = matches!(fit, Fit::Width);
        let zoom_fit_axis = Some(match fit {
            Fit::Page => FixedContentFit::Full,
            Fit::Width => FixedContentFit::Width,
            Fit::Height => FixedContentFit::Height,
        });
        self.present(
            self.page,
            View {
                zoom_fit_axis,
                zoom: 0,
                tile_zoom: None,
                precise_scale: None,
                manual_zoom: false,
                content_fit: None,
                crop: if self.view.content_fit.is_some() || self.view.manual_zoom {
                    None
                } else {
                    self.view.crop
                },
                width_fit,
                height_fit: matches!(fit, Fit::Height),
                continuous: self.view.continuous,
                offset_x: 0.0,
                offset_y: if width_fit && !self.is_continuous() {
                    f32::MAX
                } else {
                    0.0
                },
                ..self.view
            },
        )?;
        self.pause();
        Ok(())
    }

    pub(crate) fn rotate(&mut self) -> Result<()> {
        self.set_rotation((self.view.turns + 1) % 4)
    }

    pub(crate) fn set_rotation(&mut self, turns: u8) -> Result<()> {
        self.present(
            self.page,
            View {
                turns: turns % 4,
                offset_x: 0.0,
                offset_y: 0.0,
                ..self.view
            },
        )
    }

    pub(crate) fn pause(&mut self) {
        self.turns = PageTurns::new(Instant::now());
        self.pending_scroll = (0.0, 0.0);
        self.end_attempt = false;
    }

    pub(crate) fn take_end_attempt(&mut self) -> bool {
        std::mem::take(&mut self.end_attempt)
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        if self.is_continuous() && self.pending_scroll != (0.0, 0.0) {
            Some(self.turns.next_refresh)
        } else {
            self.turns.deadline()
        }
    }

    pub(crate) fn tick(&mut self, now: Instant) -> Result<bool> {
        if self.is_continuous() {
            if now < self.turns.next_refresh || self.pending_scroll == (0.0, 0.0) {
                return Ok(false);
            }
            let (dx, dy) = std::mem::take(&mut self.pending_scroll);
            return self.apply_scroll(dx, dy);
        }
        let count = self.count();
        let mut page = self.page;
        let mut view = self.view;
        let mut end_attempt = false;
        for step in self.turns.take_due(now) {
            let candidate = if !self.is_spread() {
                self.fixed_view_step(page, view, step as f32, false)?
            } else {
                let next = if let Some(flows) = self
                    .hidden_flows
                    .as_ref()
                    .filter(|flows| flows.has_hidden())
                {
                    let pages = self.spread_pages_at(page);
                    let edge = if step > 0 {
                        pages.into_iter().flatten().max()
                    } else {
                        pages.into_iter().flatten().min()
                    }
                    .unwrap_or(page);
                    let adjacent = edge
                        .checked_add_signed(step)
                        .and_then(|start| flows.allowed_page(start, step, flows.flow(page)));
                    if step < 0 {
                        adjacent
                            .map(|previous| {
                                self.spread_pages_at(previous)
                                    .into_iter()
                                    .flatten()
                                    .min()
                                    .unwrap_or(previous)
                            })
                            .unwrap_or(page)
                    } else {
                        adjacent.unwrap_or(page)
                    }
                } else {
                    self.epub_spreads.as_ref().map_or_else(
                        || comic_spread_step(page, count, step),
                        |epub| epub.plan.step(page, step),
                    )
                };
                let view = if next == page {
                    view
                } else {
                    View {
                        offset_x: 0.0,
                        offset_y: 0.0,
                        ..view
                    }
                };
                Some((next, view))
            };
            if let Some((next, next_view)) = candidate {
                end_attempt = step > 0 && next == page && next_view == view;
                page = next;
                view = next_view;
            } else {
                end_attempt = step > 0;
            }
        }
        if page == self.page && view == self.view {
            self.end_attempt = end_attempt;
            return Ok(false);
        }
        self.present_page_turn(page, view)?;
        self.end_attempt = end_attempt;
        Ok(true)
    }

    pub(crate) fn input(&mut self, input: Input) -> Result<bool> {
        self.input_with_status(input, true)
    }

    pub(crate) fn frame_height(&self) -> u32 {
        self.frame.height
    }

    /// A drag of the scanned page or continuous strip is independent of page swipe settings.
    pub(crate) fn swipe_pans(&self, dx: f32, dy: f32) -> bool {
        self.is_continuous()
            || (!self.is_spread()
                && (self.view.zoom > 0
                    || self.tiled_view_can_pan()
                    || (self.view.width_fit
                        && (dy.abs() > dx.abs() || self.horizontal_overflow()))
                    || (self.view.height_fit && dx.abs() >= dy.abs())))
    }

    /// KOReader page flipping switches to panning when the selected view is not page-fit.
    pub(crate) fn page_flip_uses_pan(&self) -> bool {
        !self.is_continuous()
            && !self.is_spread()
            && (self.view.zoom > 0
                || self.view.manual_zoom
                || self.view.tile_zoom.is_some()
                || self.view.precise_scale.is_some()
                || self.view.content_fit.is_some()
                || self.view.width_fit
                || self.view.height_fit)
    }

    /// Whether the current page is wider than the frame under the present view.
    /// On a fit-width page, a horizontal swipe pans only when there is width to pan.
    fn horizontal_overflow(&self) -> bool {
        let Ok(size) = self.source.page_size(self.page) else {
            return false;
        };
        let metrics = view_metrics(size, &self.view, self.frame_size());
        metrics.width > self.frame.width as f32 + 0.5
    }

    pub(crate) fn input_with_status(&mut self, input: Input, show_zoom: bool) -> Result<bool> {
        let horizontal = if self.view.right_to_left { -1 } else { 1 };
        let (smaller, larger) = self.zoom_buttons();
        let direction = match input {
            Input::Tap(x, y) if show_zoom && smaller.contains(x, y) => return self.zoom(-1),
            Input::Tap(x, y) if show_zoom && larger.contains(x, y) => return self.zoom(1),
            Input::PageForward => 1,
            Input::PageBack => -1,
            Input::Swipe { dx, dy, .. } if self.is_continuous() => {
                return self.queue_scroll(dx, dy);
            }
            Input::Swipe { dx, dy, .. } if self.swipe_pans(dx, dy) => {
                let (x, y) = (self.view.offset_x, self.view.offset_y);
                self.present(
                    self.page,
                    View {
                        offset_x: x + dx,
                        offset_y: y + dy,
                        ..self.view
                    },
                )?;
                return Ok(true);
            }
            Input::Swipe { dx, dy, .. } => {
                let displacement = if dx.abs() >= dy.abs() {
                    dx * horizontal as f32
                } else {
                    dy
                };
                if displacement < 0.0 { 1 } else { -1 }
            }
            Input::Tap(x, y)
                if y < self.frame.height as f32 && x < self.frame.width as f32 / 3.0 =>
            {
                -horizontal
            }
            Input::Tap(x, y)
                if y < self.frame.height as f32 && x > self.frame.width as f32 * 2.0 / 3.0 =>
            {
                horizontal
            }
            _ => return Ok(false),
        };
        if self.is_continuous() {
            return self.queue_scroll(0.0, -(direction as f32) * self.continuous_page_step());
        }
        self.turns.pending.push(direction);
        self.tick(Instant::now())
    }

    /// KOReader's `paged_modes`: zoom modes that work best with page view.
    pub(crate) fn paged_zoom_label(&self) -> Option<&'static str> {
        let view = &self.view;
        if let Some(tile) = view.tile_zoom {
            return (tile.axis == FixedTileAxis::Columns)
                .then_some("Zoom to fit columns works best with page view.");
        }
        if view.manual_zoom || view.zoom > 0 || view.precise_scale.is_some() {
            return None;
        }
        match view.content_fit {
            Some(FixedContentFit::Full) => Some("Zoom to fit content works best with page view."),
            Some(FixedContentFit::Height) => {
                Some("Zoom to fit content height works best with page view.")
            }
            Some(FixedContentFit::Width) => None,
            None if view.height_fit => Some("Zoom to fit page height works best with page view."),
            None if view.width_fit => None,
            None => Some("Zoom to fit page works best with page view."),
        }
    }

    /// KOReader's continuous page turn (`ReaderPaging:onScrollPageRel`): the
    /// visible height less an overlap of `Screen:scaleBySize(30)` (30 units of
    /// a 600 px short side; 64 px on the Oasis 3).
    fn continuous_page_step(&self) -> f32 {
        let short_side = self.frame.width.min(self.frame.height) as f32;
        let overlap = (30.0 * short_side / 600.0).ceil();
        (self.frame.height as f32 - overlap).max(1.0)
    }

    pub(crate) fn automatic_turn(&mut self, distance_tenths: i16) -> Result<bool> {
        if distance_tenths == 0 {
            return Ok(false);
        }
        let distance = f32::from(distance_tenths) / 10.0;
        if self.is_continuous() {
            return self.queue_scroll(0.0, -distance * (self.frame.height as f32 * 0.9));
        }
        if !self.is_spread()
            && let Some((page, view)) = self.automatic_fixed_view(distance)?
        {
            self.present_page_turn(page, view)?;
            self.end_attempt = false;
            return Ok(true);
        }
        let direction = if distance > 0.0 { 1 } else { -1 };
        let pages = distance.abs().ceil().max(1.0) as usize;
        self.turns
            .pending
            .extend(std::iter::repeat(direction).take(pages));
        self.tick(Instant::now())
    }

    /// Apply the book's KOReader-compatible overlap and pan order for fixed-page AutoTurn.
    fn automatic_fixed_view(&self, distance: f32) -> Result<Option<(usize, View)>> {
        self.fixed_view_step(self.page, self.view, distance, false)
    }

    /// Traverse a search page's remaining fitted views without turning a page.
    /// Manual/free zoom and precise PDF destinations keep their existing path.
    pub(crate) fn search_view_step(&mut self, direction: i8) -> Result<bool> {
        if !matches!(direction, -1 | 1)
            || self.is_continuous()
            || self.is_spread()
            || self.view.precise_scale.is_some()
            || (self.view.tile_zoom.is_none() && self.view.zoom != 0)
        {
            return Ok(false);
        }
        let Some((page, view)) =
            self.fixed_view_step(self.page, self.view, f32::from(direction), true)?
        else {
            return Ok(false);
        };
        self.present_page_turn(page, view)?;
        self.pause();
        Ok(true)
    }

    /// Apply one fixed-page navigation step, panning through the current viewport first.
    fn fixed_view_step(
        &self,
        page: usize,
        current_view: View,
        distance: f32,
        same_page_only: bool,
    ) -> Result<Option<(usize, View)>> {
        const EDGE_EPSILON: f32 = 0.5;
        let origin_page = page;
        let origin_view = current_view;

        let size = self
            .visible
            .iter()
            .find(|visible| visible.index == page)
            .map(|visible| visible.size)
            .map(Ok)
            .unwrap_or_else(|| self.source.page_size(page))?;
        let metrics = view_metrics(size, &current_view, self.frame_size());
        let x_limit = ((metrics.width - self.frame.width as f32) / 2.0).max(0.0);
        let y_limit = ((metrics.height - self.frame.height as f32) / 2.0).max(0.0);
        let x_extent = x_limit * 2.0;
        let y_extent = y_limit * 2.0;
        let x_direction = distance.signum()
            * if current_view.right_to_left {
                -1.0
            } else {
                1.0
            };
        let y_direction = distance.signum()
            * if current_view.zoom_bottom_to_top() {
                -1.0
            } else {
                1.0
            };
        let x_visible = metrics.width.min(self.frame.width as f32);
        let y_visible = metrics.height.min(self.frame.height as f32);
        let x_position = (x_limit - current_view.offset_x).clamp(0.0, x_extent);
        let y_position = (y_limit - current_view.offset_y).clamp(0.0, y_extent);
        let at_edge = |position: f32, extent: f32, direction: f32| {
            if direction > 0.0 {
                position >= extent - EDGE_EPSILON
            } else {
                position <= EDGE_EPSILON
            }
        };

        let vertical_first = current_view.zoom_direction_vertical();
        // KOReader keeps overlap tied to the physical axis while the reading
        // direction only changes which axis is traversed first.
        let x_overlap = f32::from(current_view.zoom_overlap_h()) / 100.0;
        let y_overlap = f32::from(current_view.zoom_overlap_v()) / 100.0;
        let mut view = current_view;
        for (index, vertical_axis) in [vertical_first, !vertical_first].into_iter().enumerate() {
            let (limit, extent, position, direction, visible, overlap) = if vertical_axis {
                (
                    y_limit,
                    y_extent,
                    y_position,
                    y_direction,
                    y_visible,
                    y_overlap,
                )
            } else {
                (
                    x_limit,
                    x_extent,
                    x_position,
                    x_direction,
                    x_visible,
                    x_overlap,
                )
            };
            if limit <= EDGE_EPSILON {
                continue;
            }
            if at_edge(position, extent, direction) {
                continue;
            }
            // When moving to the second axis, reset the first axis to the next row or column.
            if index == 1 {
                if vertical_first && y_limit > EDGE_EPSILON {
                    let start = if y_direction > 0.0 { 0.0 } else { y_extent };
                    view.offset_y = y_limit - start;
                } else if !vertical_first && x_limit > EDGE_EPSILON {
                    let start = if x_direction > 0.0 { 0.0 } else { x_extent };
                    view.offset_x = x_limit - start;
                }
            }
            let next = (position + direction * visible * (1.0 - overlap) * distance.abs())
                .clamp(0.0, extent);
            if (next - position).abs() > EDGE_EPSILON {
                if vertical_axis {
                    view.offset_y = y_limit - next;
                } else {
                    view.offset_x = x_limit - next;
                }
                return Ok(Some((page, view)));
            }
        }

        if same_page_only {
            return Ok(None);
        }
        let direction = if distance > 0.0 { 1 } else { -1 };
        let page_steps = distance.abs().ceil().max(1.0) as usize;
        let mut page = page;
        for _ in 0..page_steps {
            let Some(next) = self.next_reading_page(page, direction) else {
                break;
            };
            page = next;
        }
        if page == origin_page && view == origin_view {
            return Ok(None);
        }

        let next_size = self.source.page_size(page)?;
        view = self.resolve_crop(page, view)?;
        let next_metrics = view_metrics(next_size, &view, self.frame_size());
        let next_x_limit = ((next_metrics.width - self.frame.width as f32) / 2.0).max(0.0);
        let next_y_limit = ((next_metrics.height - self.frame.height as f32) / 2.0).max(0.0);
        let next_x_start = if x_direction > 0.0 {
            0.0
        } else {
            next_x_limit * 2.0
        };
        let next_y_start = if y_direction > 0.0 {
            0.0
        } else {
            next_y_limit * 2.0
        };
        view.offset_x = next_x_limit - next_x_start;
        view.offset_y = next_y_limit - next_y_start;
        Ok(Some((page, view)))
    }

    pub(crate) fn drag_scroll(&mut self, dx: f32, dy: f32) -> Result<bool> {
        if (!self.is_continuous() && !self.swipe_pans(dx, dy)) || !dx.is_finite() || !dy.is_finite()
        {
            return Ok(false);
        }
        self.pause();
        let changed = self.apply_scroll(dx, dy)?;
        // A continuous drag can rest against the edge without opening the end dialog.
        self.end_attempt = false;
        Ok(changed)
    }

    fn apply_scroll(&mut self, dx: f32, dy: f32) -> Result<bool> {
        let previous = (self.page, self.view);
        let mut view = self.view;
        view.offset_x += dx;
        view.offset_y += dy;
        self.present(self.page, view)?;
        self.end_attempt = dy < -0.5
            && previous.0 == self.page
            && previous.1.offset_y == self.view.offset_y
            && self
                .visible
                .last()
                .is_some_and(|page| self.next_reading_page(page.index, 1).is_none());
        Ok(previous != (self.page, self.view))
    }

    fn queue_scroll(&mut self, dx: f32, dy: f32) -> Result<bool> {
        if dx.is_finite() && dy.is_finite() {
            let limit = self.frame.height as f32 * 8.0;
            self.pending_scroll.0 = (self.pending_scroll.0 + dx).clamp(-limit, limit);
            self.pending_scroll.1 = (self.pending_scroll.1 + dy).clamp(-limit, limit);
        }
        self.tick(Instant::now())
    }

    fn zoom(&mut self, delta: isize) -> Result<bool> {
        if let Some(metrics) = self.tiled_metrics() {
            let page_fit = metrics.width_scale.min(metrics.height_scale);
            let scale = metrics.scale / page_fit;
            let next = if delta > 0 {
                ZOOM.iter().position(|preset| *preset > scale + 0.001)
            } else {
                ZOOM.iter().rposition(|preset| *preset < scale - 0.001)
            };
            return match next {
                Some(index) => self.set_zoom(index),
                None => Ok(false),
            };
        }
        if self.view.manual_zoom {
            let delta = i16::try_from(delta.signum() * 10).unwrap_or(0);
            return self.adjust_zoom_factor_hundredths(delta);
        }
        self.set_zoom(
            self.view
                .zoom
                .saturating_add_signed(delta)
                .min(ZOOM.len() - 1),
        )
    }

    pub(crate) fn set_zoom(&mut self, zoom: usize) -> Result<bool> {
        if self.is_spread()
            || (zoom == self.view.zoom
                && !self.view.manual_zoom
                && self.view.tile_zoom.is_none()
                && self.view.precise_scale.is_none())
        {
            return Ok(false);
        }
        if zoom >= ZOOM.len() {
            return Err("That zoom level is unavailable".into());
        }
        let mut view = View {
            zoom,
            manual_zoom: false,
            tile_zoom: None,
            precise_scale: None,
            ..self.view
        };
        if self.is_continuous()
            && let FixedDocument::Pdf(pdf) = &self.source
        {
            let size = pdf.page_size(self.page)?;
            let old_height = view_metrics(size, &self.view, self.frame_size()).height;
            let new_height = view_metrics(size, &view, self.frame_size()).height;
            let old_boundary = old_height.round().max(1.0);
            if self.view.continuous_gap != 0
                && -view.offset_y >= old_boundary
                && self.page + 1 < self.count()
            {
                // The gap is measured in display pixels and does not scale with the document.
                view.offset_y += old_boundary - new_height.round().max(1.0);
            } else {
                view.offset_y *= new_height / old_height;
            }
        }
        self.present(self.page, view)?;
        Ok(true)
    }

    pub(crate) fn zoom_factor_hundredths(&self) -> u16 {
        self.view.zoom_factor_hundredths.unwrap_or_else(|| {
            if self.view.manual_zoom {
                150
            } else {
                (ZOOM[self.view.zoom] * 100.0).round().clamp(10.0, 2000.0) as u16
            }
        })
    }

    pub(crate) fn set_zoom_factor_hundredths(&mut self, factor: u16) -> Result<bool> {
        if !(MIN_ZOOM_FACTOR_HUNDREDTHS..=MAX_ZOOM_FACTOR_HUNDREDTHS).contains(&factor) {
            return Err("Zoom factor must be between 0.1× and 20×".into());
        }
        if self.is_spread()
            || (self.view.manual_zoom
                && self.zoom_factor_hundredths() == factor
                && self.view.tile_zoom.is_none()
                && self.view.precise_scale.is_none())
        {
            return Ok(false);
        }
        // Manual is its own zoom genus in KOReader; it replaces a content fit.
        let view = View {
            zoom_factor_hundredths: Some(factor),
            tile_zoom: None,
            precise_scale: None,
            manual_zoom: true,
            content_fit: None,
            zoom_fit_axis: self.view.zoom_fit_axis.or(self.view.content_fit),
            ..self.view
        };
        self.present(self.page, view)?;
        Ok(true)
    }

    pub(crate) fn adjust_zoom_factor_hundredths(&mut self, delta: i16) -> Result<bool> {
        let factor = i32::from(self.zoom_factor_hundredths());
        let next = (factor + i32::from(delta)).clamp(
            i32::from(MIN_ZOOM_FACTOR_HUNDREDTHS),
            i32::from(MAX_ZOOM_FACTOR_HUNDREDTHS),
        ) as u16;
        self.set_zoom_factor_hundredths(next)
    }

    fn present(&mut self, page: usize, view: View) -> Result<()> {
        self.present_in(page, view, self.frame.height, || Ok(()))
    }

    fn viewport_basis(&self) -> ViewportBasis {
        ViewportBasis {
            generation: self.presentation_generation,
            viewport: self.viewport,
            frame_size: self.frame_size(),
            page: self.page,
            view: self.view,
            anchor: self.retained_viewport_anchor,
        }
    }

    fn single_page_projection(&self) -> Result<((f32, f32), Affine)> {
        if let Some(visible) = self.visible.iter().find(|entry| entry.index == self.page) {
            return Ok((
                visible.size,
                visible.request.page_to_viewport(visible.size)? * visible.correction,
            ));
        }
        let size = self.source.page_size(self.page)?;
        let mut view = self.view;
        let request = viewport(size, &mut view, self.frame_size());
        Ok((size, request.page_to_viewport(size)?))
    }

    pub(crate) fn page_center_source(&self) -> Result<((f32, f32), Point)> {
        let (size, projection) = self.single_page_projection()?;
        let center = self.frame_center();
        let point = match self.retained_viewport_anchor {
            Some(ViewportAnchor::PageCenter(point)) => point,
            _ => projection.inverse() * center,
        };
        Ok((size, point))
    }

    fn frame_center(&self) -> Point {
        Point::new(
            f64::from(self.frame.width) * 0.5,
            f64::from(self.frame.height) * 0.5,
        )
    }

    pub(crate) fn zoom_inspection(&mut self, delta: isize) -> Result<bool> {
        let zoom = self
            .view
            .zoom
            .saturating_add_signed(delta)
            .min(ZOOM.len() - 1);
        if zoom == self.view.zoom {
            return Ok(false);
        }
        let (size, source_point) = self.page_center_source()?;
        let mut view = View {
            zoom,
            precise_scale: None,
            offset_x: 0.0,
            offset_y: 0.0,
            ..self.view
        };
        let request = viewport(size, &mut view, self.frame_size());
        let delta = self.frame_center() - request.page_to_viewport(size)? * source_point;
        view.offset_x = delta.x as f32;
        view.offset_y = delta.y as f32;
        self.present(self.page, view)?;
        self.retained_viewport_anchor = Some(ViewportAnchor::PageCenter(source_point));
        Ok(true)
    }

    /// Prepare the same document location in another logical screen size.
    #[allow(dead_code)] // The live viewport runner is gated on the shared handoff.
    pub(crate) fn prepare_viewport(
        &self,
        target: ReadingViewport,
    ) -> Result<PreparedFixedViewport> {
        match &self.source {
            FixedDocument::Epub(book) => {
                book.with_preserved_page_cache(|| self.prepare_viewport_frame(target))
            }
            _ => self.prepare_viewport_frame(target),
        }
    }

    fn prepare_viewport_frame(&self, target: ReadingViewport) -> Result<PreparedFixedViewport> {
        let (width, height) = target.dimensions();
        let viewport_size = FrameSize {
            width,
            height: if self.frame.height == self.viewport.dimensions().1 {
                height
            } else {
                target.page_height()
            },
        };
        let epub_spreads = self.source.epub_spreads(self.view, viewport_size);
        let flows = self
            .hidden_flows
            .as_ref()
            .filter(|flows| flows.has_hidden());
        let mut deskew_cache = DeskewCache::default();
        let mut detected_crops = None;
        let (page, view, frame, visible, anchor) = if self.is_continuous() {
            let anchor = self.continuous_viewport_anchor()?;
            let cache = RefCell::new(self.detected_crops.borrow().clone());
            let crops = PageCrops::for_view(self.view, &self.crop_seeds, &cache);
            let scan = PageStack::new(&self.source);
            let view = self.continuous_viewport_view(
                &scan,
                anchor,
                viewport_size,
                crops,
                &mut deskew_cache,
            )?;
            let (page, view, frame, visible) = continuous_frame(
                &scan,
                anchor.page,
                view,
                &mut deskew_cache,
                viewport_size,
                flows,
                crops,
            )?;
            let resolved = visible.iter().find(|entry| entry.index == anchor.page);
            if !resolved
                .is_some_and(|entry| entry.contains_source(anchor.point, viewport_size.width))
            {
                return Err(
                    "The resized page could not keep the current source point visible".into(),
                );
            }
            detected_crops = Some(cache);
            (
                page,
                view,
                frame,
                visible,
                Some(ViewportAnchor::Continuous(anchor)),
            )
        } else if self.is_spread()
            || epub_spreads
                .as_ref()
                .is_some_and(|epub| epub.plan.has_facing())
        {
            let (page, view, frame, visible) = self.source.presentation(
                self.page,
                self.view,
                epub_spreads.as_ref(),
                &mut deskew_cache,
                viewport_size,
                flows,
                None,
            )?;
            if page != self.page {
                return Err("The resized spread could not keep the selected page".into());
            }
            (page, view, frame, visible, None)
        } else {
            let (size, source_point) = self.page_center_source()?;
            if !source_point.is_finite()
                || !source_rect(size, self.view.crop.unwrap_or(FULL_PAGE)).contains(source_point)
            {
                return Err("The current source point is unavailable".into());
            }
            let mut view = View {
                offset_x: 0.0,
                offset_y: 0.0,
                ..self.view
            };
            if let Some(tile) = view.tile_zoom {
                view.tile_zoom = Some(tile_zoom(
                    size,
                    &view,
                    viewport_size,
                    tile.axis,
                    tile.count_tenths,
                ));
            }
            let correction = match ScanPage::from_document(&self.source) {
                Some(scan) => scan.correction(self.page, size, &view, &mut deskew_cache)?,
                None => Affine::IDENTITY,
            };
            let request = viewport(size, &mut view, viewport_size);
            let projected = (request.page_to_viewport(size)? * correction) * source_point;
            view.offset_x = (f64::from(width) * 0.5 - projected.x) as f32;
            view.offset_y = (f64::from(viewport_size.height) * 0.5 - projected.y) as f32;
            let (page, view, frame, visible) = self.source.presentation(
                self.page,
                view,
                epub_spreads.as_ref(),
                &mut deskew_cache,
                viewport_size,
                flows,
                None,
            )?;
            let visible_point = match visible.first() {
                Some(scan) => scan.contains_source(source_point, frame.width),
                None => {
                    let mut view = view;
                    let request = viewport(size, &mut view, viewport_size);
                    let point = request.page_to_viewport(size)? * source_point;
                    (0.0..f64::from(frame.width)).contains(&point.x)
                        && (0.0..f64::from(frame.height)).contains(&point.y)
                }
            };
            if page != self.page || !visible_point {
                return Err(
                    "The resized page could not keep the current source point visible".into(),
                );
            }
            (
                page,
                view,
                frame,
                visible,
                Some(ViewportAnchor::PageCenter(source_point)),
            )
        };
        Ok(PreparedFixedViewport {
            overlap_cue: None,
            owner: self.viewport_owner.clone(),
            basis: self.viewport_basis(),
            viewport: target,
            view,
            frame,
            visible,
            page,
            anchor,
            deskew_cache,
            epub_spreads,
            detected_crops,
        })
    }

    fn continuous_viewport_anchor(&self) -> Result<ContinuousAnchor> {
        if let Some(ViewportAnchor::Continuous(anchor)) = self.retained_viewport_anchor {
            return Ok(anchor);
        }
        for page in &self.visible {
            let transform = page.transform()?;
            let crop = source_rect(page.size, page.crop.unwrap_or(FULL_PAGE));
            let bounds = transform
                .transform_rect_bbox(crop)
                .intersect(page.viewport_rect(self.frame.width));
            if bounds.is_zero_area() {
                continue;
            }
            let x = bounds.center().x;
            let inverse = transform.inverse();
            // Deskew can leave blank corners on the top row. Pick the first
            // real point on the visible crop's center line.
            let mut y = bounds.y0 + 0.75;
            while y < bounds.y1 {
                let point = inverse * Point::new(x, y);
                if crop.contains(point) {
                    return Ok(ContinuousAnchor {
                        page: page.index,
                        point,
                        row: y,
                    });
                }
                y += 1.0;
            }
        }
        Err("The current scroll position is unavailable".into())
    }

    fn continuous_viewport_view(
        &self,
        scan: &PageStack<'_>,
        anchor: ContinuousAnchor,
        viewport_size: FrameSize,
        crops: Option<PageCrops<'_>>,
        cache: &mut DeskewCache,
    ) -> Result<View> {
        let mut view = View {
            offset_x: 0.0,
            offset_y: 0.0,
            ..self.view
        };
        let metrics = continuous_metrics(scan, anchor.page, &view, viewport_size, crops)?;
        let request = continuous_request(&metrics.metrics, &view, viewport_size, 0);
        let correction = scan.correction(
            anchor.page,
            metrics.size,
            &View {
                crop: metrics.crop,
                ..view
            },
            cache,
        )?;
        let projected = (request.page_to_viewport(metrics.size)? * correction) * anchor.point;
        view.offset_x = (f64::from(viewport_size.width) * 0.5 - projected.x) as f32;
        let row = anchor.row.min(f64::from(viewport_size.height) - 1.0);
        // A positive offset preserves an inter-page gap. Normal continuous
        // positioning backs up through the previous page to keep the gap.
        view.offset_y = (row - projected.y) as f32;
        Ok(view)
    }

    /// Commit only after the new frame has been accepted and while its source is still current.
    #[allow(dead_code)]
    pub(crate) fn commit_viewport(&mut self, next: PreparedFixedViewport) -> Result<()> {
        let mut next = next;
        self.exchange_prepared_viewport(&mut next)?;
        self.presentation_generation = self.presentation_generation.wrapping_add(1);
        self.pause();
        Ok(())
    }

    // A staged draw can borrow the candidate presentation and return the old
    // one without changing the presentation generation or pending turns.
    pub(crate) fn exchange_prepared_viewport(
        &mut self,
        next: &mut PreparedFixedViewport,
    ) -> Result<()> {
        if !self.owns_prepared_viewport(next) {
            return Err("The fixed reading view changed before the resize was committed".into());
        }
        use std::mem::swap;
        swap(&mut self.viewport, &mut next.viewport);
        swap(&mut self.overlap_cue, &mut next.overlap_cue);
        swap(&mut self.page, &mut next.page);
        swap(&mut self.view, &mut next.view);
        swap(&mut self.frame, &mut next.frame);
        self.dewatermark_threshold_cache.replace(None);
        swap(&mut self.visible, &mut next.visible);
        swap(&mut self.deskew_cache, &mut next.deskew_cache);
        swap(&mut self.retained_viewport_anchor, &mut next.anchor);
        swap(&mut self.epub_spreads, &mut next.epub_spreads);
        if let Some(crops) = next.detected_crops.as_mut() {
            swap(&mut self.detected_crops, crops);
        }
        next.basis = self.viewport_basis();
        Ok(())
    }

    pub(crate) fn owns_prepared_viewport(&self, next: &PreparedFixedViewport) -> bool {
        Rc::ptr_eq(&next.owner, &self.viewport_owner) && next.basis == self.viewport_basis()
    }

    pub(crate) fn resize(
        &mut self,
        viewport_height: u32,
        save: impl FnOnce() -> io::Result<()>,
    ) -> Result<()> {
        let mut view = self.view;
        if !view.spread && (view.offset_x != 0.0 || view.offset_y != 0.0) {
            let size = match &self.source {
                FixedDocument::Pdf(pdf) => pdf.page_size(self.page)?,
                FixedDocument::Djvu(book) => book.page_size(self.page)?,
                FixedDocument::Epub(book) => with_storage(|| {
                    book.decode_page(self.page)
                        .map(|image| image.page_size())
                        .map_err(io::Error::other)
                })?,
                FixedDocument::Xps(book) => book.page_size(self.page)?,
                FixedDocument::Comic(book) => with_storage(|| {
                    book.decode_page(self.page)
                        .map(|image| image.page_size())
                        .map_err(io::Error::other)
                })?,
                FixedDocument::Image(image) => image.page_size(),
                FixedDocument::Gif(gif) => gif.page_size(),
                FixedDocument::Tiff(tiff) => tiff.page_size(self.page)?,
            };
            let old = view_metrics(size, &view, self.frame_size());
            let new = view_metrics(size, &view, self.frame_size().with_height(viewport_height));
            let ratio = new.scale / old.scale;
            view.offset_x *= ratio;
            if view.continuous
                && view.continuous_gap > 0
                && -view.offset_y >= old.height.round()
                && self.page + 1 < self.count()
            {
                view.offset_y += old.height.round() - new.height.round();
            } else {
                view.offset_y *= ratio;
            }
        }
        self.present_in(self.page, view, viewport_height, save)
    }

    fn present_in(
        &mut self,
        page: usize,
        view: View,
        viewport_height: u32,
        save: impl FnOnce() -> io::Result<()>,
    ) -> Result<()> {
        self.present_in_saved(page, view, viewport_height, |_, _| save())
    }

    /// Paint first, persist the effective view, then replace the visible frame.
    pub(crate) fn restore_view_with(
        &mut self,
        view: View,
        save: impl FnOnce(usize, View) -> io::Result<()>,
    ) -> Result<()> {
        self.present_in_saved(self.page, view.normalized(), self.frame.height, save)
    }

    pub(crate) fn profile_provider(&self) -> Option<crate::reading_profiles::FixedProvider> {
        use crate::reading_profiles::FixedProvider;
        if self.provider_override.is_some() {
            return self.provider_override;
        }
        match self.source {
            FixedDocument::Pdf(_) => Some(FixedProvider::Pdf),
            FixedDocument::Djvu(_) => Some(FixedProvider::Djvu),
            FixedDocument::Xps(_) => Some(FixedProvider::Xps),
            FixedDocument::Comic(_) => Some(FixedProvider::Comic),
            FixedDocument::Epub(_) => Some(FixedProvider::Epub),
            FixedDocument::Gif(_) | FixedDocument::Tiff(_) | FixedDocument::Image(_) => {
                Some(FixedProvider::Image)
            }
        }
    }

    pub(crate) fn restore_fixed_profiles_with<'a>(
        &mut self,
        profiles: impl IntoIterator<
            Item = (
                crate::reading_profiles::FixedProfile,
                &'a [crate::reading_profiles::Field],
            ),
        >,
        saved_page_position: Option<f32>,
        save: impl FnOnce(usize, View) -> io::Result<()>,
    ) -> Result<()> {
        use crate::reading_profiles::{Field, Tile};
        let original_page = self.page;
        let page_anchor = self.history_point();
        let page_position = saved_page_position
            .filter(|position| position.is_finite() && (0.0..=1.0).contains(position))
            .or_else(|| self.history_page_fraction());
        let mut view = self.view;
        let original_tile = view.tile_zoom.map(|zoom| Tile {
            axis: zoom.axis,
            count_tenths: zoom.count_tenths,
        });
        let mut tile = original_tile;
        let provider = self.profile_provider();
        for (profile, fields) in profiles {
            if provider != Some(profile.provider) {
                return Err("Open a book that matches this profile's format".into());
            }
            let (projected, requested_tile) = profile.project(fields, view);
            view = projected;
            // Decoding migrates the legacy fit-and-zoom field into these granular fields.
            if fields.iter().any(|field| {
                matches!(
                    field,
                    Field::FitAndZoom | Field::ZoomTargetFit | Field::ZoomColumns | Field::ZoomRows
                )
            }) {
                tile = requested_tile;
            }
        }
        if view.continuous_crop.is_some() && !view.continuous {
            return Err("This viewing mode conflicts with the continuous page crop".into());
        }
        if tile.is_some()
            && (view.spread
                || (provider == Some(crate::reading_profiles::FixedProvider::Epub)
                    && view.epub_spread.unwrap_or(false)))
        {
            return Err("Tile zoom is unavailable while facing pages are enabled".into());
        }
        if tile == original_tile
            && (View {
                tile_zoom: self.view.tile_zoom,
                ..view
            }) == self.view
        {
            return save(self.page, self.view).map_err(Into::into);
        }
        if let Some(tile) = tile.filter(|_| {
            view.tile_zoom.is_none()
                || view.turns != self.view.turns
                || view.zoom_overlap_h() != self.view.zoom_overlap_h()
                || view.zoom_overlap_v() != self.view.zoom_overlap_v()
                || view.crop_margin() != self.view.crop_margin()
        }) {
            view = self.resolve_crop(self.page, view)?;
            let size = self.source.page_size(self.page)?;
            view.tile_zoom = Some(tile_zoom(
                size,
                &view,
                self.frame_size(),
                tile.axis,
                tile.count_tenths,
            ));
        }
        if view != self.view {
            if view.continuous {
                if let Some(position) = page_position {
                    let scan = PageStack::new(&self.source);
                    let crops = PageCrops::for_view(view, &self.crop_seeds, &self.detected_crops);
                    let metrics =
                        continuous_metrics(&scan, original_page, &view, self.frame_size(), crops)?;
                    // KOReader stores a per-page fraction, not a pixel offset.
                    // Recompute that offset after profile changes alter zoom,
                    // rotation, crop, or viewport geometry.
                    view.offset_y =
                        -(f64::from(metrics.metrics.height) * f64::from(position)).round() as f32;
                } else if let Some(anchor) = page_anchor {
                    view = self.view_at_jump_target(
                        original_page,
                        Some(&FixedJump::LinkPoint(anchor)),
                        view,
                    )?;
                }
            } else if let Some(anchor) = page_anchor {
                // Leaving continuous mode or changing a paged zoom profile
                // keeps the same source point at the viewport's top edge.
                view = self.view_at_jump_target(
                    original_page,
                    Some(&FixedJump::LinkPoint(anchor)),
                    view,
                )?;
            }
        }
        self.restore_view_with(view, save)
    }

    /// Borrow the candidate viewport to use the ordinary profile painter. The
    /// original session owns the source throughout, including a decrypted PDF.
    pub(crate) fn prepare_opening_profile_viewport<'a>(
        &mut self,
        target: ReadingViewport,
        profiles: impl IntoIterator<
            Item = (
                crate::reading_profiles::FixedProfile,
                &'a [crate::reading_profiles::Field],
            ),
        >,
    ) -> Result<PreparedFixedViewport> {
        let original_page = self.page;
        let generation = self.presentation_generation;
        let refresh = self.turns.next_refresh;
        let mut staged = self.prepare_viewport(target)?;
        // Even a noncontinuous profile can resolve an automatic crop while
        // painting. Keep that work with the candidate on both success and error.
        staged
            .detected_crops
            .get_or_insert_with(|| self.detected_crops.clone());
        self.exchange_prepared_viewport(&mut staged)?;
        let page_position = self.history_page_fraction();
        let result = self.restore_fixed_profiles_with(profiles, page_position, |page, _| {
            if page == original_page {
                Ok(())
            } else {
                Err(io::Error::other(
                    "This profile would move to a different page",
                ))
            }
        });
        self.presentation_generation = generation;
        self.turns.next_refresh = refresh;
        staged.basis = self.viewport_basis();
        self.exchange_prepared_viewport(&mut staged)?;
        result?;
        Ok(staged)
    }

    fn present_in_saved(
        &mut self,
        page: usize,
        view: View,
        viewport_height: u32,
        save: impl FnOnce(usize, View) -> io::Result<()>,
    ) -> Result<()> {
        let view = self.resolve_crop(page, view)?;
        let new_epub_spreads = if viewport_height != self.frame.height
            || view.epub_spread != self.view.epub_spread
            || view.epub_right_to_left != self.view.epub_right_to_left
        {
            self.source
                .epub_spreads(view, self.frame_size().with_height(viewport_height))
        } else {
            None
        };
        let spreads = new_epub_spreads.as_ref().or(self.epub_spreads.as_ref());
        let frame_size = self.frame_size().with_height(viewport_height);
        let (page, view, frame, visible) = self.source.presentation(
            page,
            view,
            spreads,
            &mut self.deskew_cache,
            frame_size,
            self.hidden_flows
                .as_ref()
                .filter(|flows| flows.has_hidden()),
            PageCrops::for_view(view, &self.crop_seeds, &self.detected_crops),
        )?;
        save(page, view)?;
        if new_epub_spreads.is_some() {
            self.epub_spreads = new_epub_spreads;
        }
        self.frame = frame;
        self.dewatermark_threshold_cache.replace(None);
        self.visible = visible;
        self.overlap_cue = None;
        self.retained_viewport_anchor = None;
        self.presentation_generation = self.presentation_generation.wrapping_add(1);
        if self.page != page
            && let FixedDocument::Djvu(book) = &mut self.source
        {
            book.set_outline_page(page);
        }
        self.page = page;
        self.view = view;
        self.turns.next_refresh = Instant::now() + PAGE_REFRESH_GAP;
        Ok(())
    }

    fn display_frame(&self, rows: Range<u32>) -> GrayImage {
        let mut frame = self.frame.clone();
        let contrast = if let Some(gamma) = self.view.scan_gamma_tenths {
            Some(scan_gamma_table(gamma))
        } else if self.view.scan_contrast {
            scan_contrast_table(&self.frame.pixels)
        } else {
            None
        };
        let white_level = self.view.scan_white_level;
        let dewatermark = if self.view.dewatermark && white_level.is_none() {
            self.dewatermark_threshold(contrast.as_ref())
        } else {
            None
        };
        if contrast.is_none() && white_level.is_none() && dewatermark.is_none() && !self.view.dither
        {
            return frame;
        }
        let width = self.frame.width as usize;
        let start = rows.start as usize;
        let pixels = &mut frame.pixels[start * width..rows.end as usize * width];
        for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                let gray = contrast
                    .as_ref()
                    .map_or(*pixel, |table| table[usize::from(*pixel)]);
                let threshold = white_level
                    .or_else(|| dewatermark.as_ref().map(|field| field.at(x, start + y)));
                let gray = threshold.map_or(gray, |white| scale_scan_white(gray, white));
                *pixel = if self.view.dither {
                    ordered_gray(gray, x, start + y)
                } else {
                    gray
                };
            }
        }
        frame
    }

    fn dewatermark_threshold(
        &self,
        contrast: Option<&[u8; 256]>,
    ) -> Option<crate::scan_dewatermark::ThresholdMap> {
        if let Some(threshold) = self.dewatermark_threshold_cache.borrow().as_ref() {
            return threshold.clone();
        }
        let threshold = crate::scan_dewatermark::adaptive_thresholds(
            &self.frame.pixels,
            self.frame.width as usize,
            self.frame.height as usize,
            contrast,
        );
        self.dewatermark_threshold_cache
            .replace(Some(threshold.clone()));
        threshold
    }

    pub(crate) fn draw(
        &self,
        canvas: &mut Canvas,
        notice: Option<&str>,
        marks: &[(usize, PdfTextRect)],
        selection: &[(usize, PdfTextRect)],
        paint: PagePaint,
    ) {
        let transient: Vec<_> = marks
            .iter()
            .copied()
            .map(|r| (r, crate::highlight_style::Paint::Temporary(220)))
            .collect();
        self.draw_with_footer(
            canvas,
            notice,
            &transient,
            selection,
            paint,
            false,
            crate::session::footer_caption_rect(SMALLER.x.saturating_sub(60), 28),
            CAPTION,
            false,
        );
    }

    pub(crate) fn page_status(&self) -> String {
        let physical = self.page + 1;
        let zoom = if self.view.manual_zoom {
            format!(
                "Manual · {:.2}×",
                f32::from(self.zoom_factor_hundredths()) / 100.0
            )
        } else if let Some(fit) = self.view.content_fit {
            match fit {
                FixedContentFit::Full => "Content · full",
                FixedContentFit::Width => "Content · width",
                FixedContentFit::Height => "Content · height",
            }
            .to_owned()
        } else if self.view.precise_scale.is_some() {
            "Fit region".to_owned()
        } else {
            self.view.tile_zoom.map_or_else(
                || format!("{}%", (ZOOM[self.view.zoom] * 100.0).round() as u16),
                |tile| {
                    format!(
                        "{:.1} {}",
                        f32::from(tile.count_tenths) / 10.0,
                        tile.axis.label().to_ascii_lowercase()
                    )
                },
            )
        };
        if self.is_spread() {
            match self.spread_pages() {
                [Some(first), Some(last)] => {
                    format!("Pages {}–{} of {}", first + 1, last + 1, self.count())
                }
                _ => format!("Page {physical} of {}", self.count()),
            }
        } else {
            match self.page_label(self.page) {
                Some(label) if label != physical.to_string() => {
                    format!("Page {label}  ·  {physical}/{}  ·  {zoom}", self.count())
                }
                _ => format!("Page {physical} of {}  ·  {zoom}", self.count()),
            }
        }
    }

    pub(crate) fn footer_caption(&self, notice: Option<&str>) -> String {
        notice
            .map(str::to_owned)
            .unwrap_or_else(|| self.page_status())
    }

    pub(crate) fn draw_with_footer(
        &self,
        canvas: &mut Canvas,
        notice: Option<&str>,
        marks: &[((usize, PdfTextRect), crate::highlight_style::Paint)],
        selection: &[(usize, PdfTextRect)],
        paint: PagePaint,
        hidden_status: bool,
        status_rect: Rect,
        status_style: TextStyle,
        show_footer_separator: bool,
    ) {
        self.draw_with_footer_cover(
            canvas,
            notice,
            marks,
            selection,
            paint,
            hidden_status,
            status_rect,
            status_style,
            show_footer_separator,
            None,
            self.viewport.page_height() as i32,
        );
    }

    pub(crate) fn draw_with_footer_cover(
        &self,
        canvas: &mut Canvas,
        notice: Option<&str>,
        marks: &[((usize, PdfTextRect), crate::highlight_style::Paint)],
        selection: &[(usize, PdfTextRect)],
        paint: PagePaint,
        hidden_status: bool,
        status_rect: Rect,
        status_style: TextStyle,
        show_footer_separator: bool,
        footer_font_file: Option<&str>,
        footer_cover_top: i32,
    ) {
        let mut frame = self.display_frame(paint.visible.clone());
        self.paint_page_overlap(&mut frame);
        let mut appearance = paint.highlight_appearance;
        if !selection.is_empty() {
            // Stock ReaderView draws saved gray marks and the temporary selection
            // with the selection opacity while KOReader's fixed-page temp table is populated.
            appearance.highlight_opacity = appearance.selection_opacity;
        }
        let ink = marks
            .iter()
            .copied()
            .chain(selection.iter().copied().map(|r| {
                (
                    r,
                    paint.selection_color.map_or(
                        crate::highlight_style::Paint::Selection,
                        |color| crate::highlight_style::Paint::SelectionColor {
                            color,
                            night: paint.inverted,
                            reflow: false,
                        },
                    ),
                )
            }));
        for ((index, region), paint_style) in ink {
            let Some((quad, clip)) = self.projected_region(index, region) else {
                continue;
            };
            let bounds = quad.bounds();
            if let Some((y, height)) = paint_style.line_band(
                bounds.y0.floor() as i32,
                bounds.height().ceil() as i32,
                frame.width,
                true,
            ) {
                let page = self
                    .visible
                    .iter()
                    .find(|page| page.index == index)
                    .unwrap();
                let x0 = clip.x0.floor().max(0.) as usize;
                let x1 = clip.x1.ceil().min(f64::from(self.frame.width)) as usize;
                let first = y.max(page.rows.start as i32).max(0) as usize;
                let end = (y + height).min(page.rows.end as i32).max(0) as usize;
                for row in first..end {
                    let start = row * frame.width as usize;
                    paint_style.draw_row(&mut frame.pixels[start + x0..start + x1], appearance);
                }
            } else {
                let mut first = clip.y0.floor() as i32;
                let mut last = clip.y1.ceil() as i32;
                if let Some(fill) = paint_style.fill_band(
                    bounds.y0.floor() as i32,
                    bounds.height().ceil() as i32,
                    appearance.line_height,
                ) {
                    first = first.max(fill.start);
                    last = last.min(fill.end);
                }
                for y in first.max(0) as usize..last.max(0) as usize {
                    let span = quad.row(y, frame.width as usize);
                    let start = y * frame.width as usize;
                    paint_style.draw_row(
                        &mut frame.pixels[start + span.start..start + span.end],
                        appearance,
                    );
                }
            }
        }
        for &((index, region), ink) in marks {
            if let Some((quad, _clip)) = self.projected_region(index, region) {
                let b = quad.bounds();
                let rect = crate::selection::HighlightRect {
                    x: b.x0.floor() as i32,
                    y: b.y0.floor() as i32,
                    width: b.width().ceil() as i32,
                    height: b.height().ceil() as i32,
                };
                let margin = crate::note_marker::margin(frame.width, 0, 0, paint.note_marker, true);
                crate::note_marker::paint(
                    &mut frame,
                    rect,
                    ink,
                    paint.note_marker,
                    margin,
                    paint.highlight_appearance,
                );
            }
        }
        let Some(full) = draw_document_and_footer(
            canvas,
            self.viewport,
            frame,
            paint,
            hidden_status && selection.is_empty(),
            show_footer_separator,
            footer_cover_top,
        ) else {
            return;
        };
        if !selection.is_empty() {
            return;
        }
        let label = self.footer_caption(notice);
        if let Some(font_file) = footer_font_file {
            canvas.text_with_font_file(status_rect, &label, status_style, font_file);
        } else {
            canvas.text(status_rect, &label, status_style);
        }
        if !full {
            return;
        }
        if !self.is_spread() {
            let (smaller, larger) = self.zoom_buttons();
            canvas.button(smaller, "-", false, false);
            canvas.button(larger, "+", false, false);
        }
        canvas.button(self.viewport.done(), "Exit", false, false);
    }
}

impl FixedDocument {
    fn count(&self) -> usize {
        match self {
            Self::Epub(book) => book.page_count(),
            Self::Xps(book) => book.page_count(),
            Self::Djvu(book) => book.page_count(),
            Self::Pdf(pdf) => pdf.page_count(),
            Self::Comic(comic) => comic.page_count(),
            Self::Gif(gif) => gif.page_count(),
            Self::Tiff(tiff) => tiff.page_count(),
            Self::Image(_) => 1,
        }
    }

    fn supports_spreads(&self) -> bool {
        match self {
            Self::Comic(comic) => comic.page_count() > 1,
            Self::Xps(book) => book.page_count() > 2,
            _ => false,
        }
    }

    fn page_size(&self, page: usize) -> Result<(f32, f32)> {
        match self {
            Self::Epub(book) => Ok(with_storage(|| {
                book.decode_page(page)
                    .map(|image| image.page_size())
                    .map_err(io::Error::other)
            })?),
            Self::Djvu(book) => Ok(book.page_size(page)?),
            Self::Pdf(pdf) => Ok(pdf.page_size(page)?),
            Self::Xps(book) => book.page_size(page),
            Self::Comic(comic) => Ok(with_storage(|| {
                comic
                    .decode_page(page)
                    .map(|image| image.page_size())
                    .map_err(io::Error::other)
            })?),
            Self::Image(image) => Ok(image.page_size()),
            Self::Gif(gif) => Ok(gif.page_size()),
            Self::Tiff(tiff) => Ok(tiff.page_size(page)?),
        }
    }

    fn content_crop(
        &self,
        page: usize,
        margin_hundredths: u8,
        seed: Option<Seed>,
    ) -> Result<PdfTextRect> {
        const MAX_SCAN_SIDE: f32 = 1536.0;
        let size = self.page_size(page)?;
        if !size.0.is_finite() || !size.1.is_finite() || size.0 <= 0.0 || size.1 <= 0.0 {
            return Err("This page has unsupported dimensions".into());
        }
        let scale = MAX_SCAN_SIDE / size.0.max(size.1);
        let width = (size.0 * scale).ceil().clamp(1.0, MAX_SCAN_SIDE) as u32;
        let height = (size.1 * scale).ceil().clamp(1.0, MAX_SCAN_SIDE) as u32;
        let request = RenderRequest {
            width,
            height,
            scale,
            x: 0.0,
            y: 0.0,
            turns: 0,
        };
        let mut pixels = match self {
            Self::Pdf(pdf) => pdf.render(page, request)?,
            Self::Djvu(book) => book.render(page, request)?,
            Self::Xps(book) => book.render_vectors(page, request)?,
            Self::Epub(book) => with_storage(|| {
                let image = book.decode_page(page).map_err(io::Error::other)?;
                image.render(request).map_err(io::Error::other)
            })?,
            Self::Comic(comic) => with_storage(|| {
                let image = comic.decode_page(page).map_err(io::Error::other)?;
                image.render(request).map_err(io::Error::other)
            })?,
            Self::Gif(gif) => gif.image_page(page)?.render(request)?,
            Self::Tiff(tiff) => tiff.image_page(page)?.render(request)?,
            Self::Image(image) => image.render(request)?,
        };
        crate::pdf_crop::full_auto_rendered(
            &mut pixels,
            width,
            size,
            scale,
            WIDTH,
            margin_hundredths,
            seed,
        )
    }

    fn epub_spreads(&self, view: View, viewport_size: FrameSize) -> Option<EpubSpreads> {
        let Self::Epub(book) = self else { return None };
        // Legacy explicit RTL selections still apply. An unset override otherwise follows the book.
        let right_to_left = view
            .epub_right_to_left
            .unwrap_or_else(|| view.right_to_left || book.right_to_left());
        let landscape = viewport_size.width > viewport_size.height;
        let plan = book.spread_plan(view.epub_spread, right_to_left, landscape);
        let available = plan.has_facing()
            || (view.epub_spread != Some(true)
                && book
                    .spread_plan(Some(true), right_to_left, landscape)
                    .has_facing());
        Some(EpubSpreads {
            plan,
            available,
            right_to_left,
        })
    }

    fn supports_scan_contrast(&self) -> bool {
        matches!(self, Self::Pdf(_) | Self::Djvu(_) | Self::Comic(_))
    }

    fn supports_dewatermark(&self) -> bool {
        self.supports_scan_contrast()
    }

    fn supports_scan_gamma(&self) -> bool {
        matches!(self, Self::Pdf(_) | Self::Comic(_))
    }

    fn presentation(
        &self,
        page: usize,
        mut view: View,
        epub_spreads: Option<&EpubSpreads>,
        cache: &mut DeskewCache,
        viewport_size: FrameSize,
        flows: Option<&PageFlows>,
        crops: Option<PageCrops<'_>>,
    ) -> Result<(usize, View, GrayImage, Vec<VisiblePage>)> {
        if let Some(epub) = epub_spreads {
            view.spread = epub.plan.has_facing();
            view.right_to_left = epub.right_to_left;
        } else {
            view.spread &= self.supports_spreads();
        }
        if !self.supports_scan_gamma() {
            view.scan_gamma_tenths = None;
        }
        if !self.supports_scan_contrast() {
            view.scan_contrast = false;
            view.scan_white_level = None;
            view.dewatermark = false;
        }
        if view.continuous {
            view.spread = false;
            let scan = PageStack::new(self);
            return continuous_frame(&scan, page, view, cache, viewport_size, flows, crops);
        }
        view.continuous = false;
        let page = if view.spread && epub_spreads.is_none() && flows.is_none() {
            comic_spread_start(page)
        } else {
            page
        };
        if let Some(scan) = ScanPage::from_document(self) {
            let size = scan.page_size(page)?;
            let request = viewport(size, &mut view, viewport_size);
            let correction = scan.correction(page, size, &view, cache)?;
            let pixels = scan.render_mode(
                page,
                request,
                correction,
                view.djvu_render_mode.unwrap_or_default(),
            )?;
            let pixels = mask_crop(pixels, view.crop, size, request, correction)?;
            let frame = GrayImage {
                width: viewport_size.width,
                height: viewport_size.height,
                pixels,
            };
            let visible = VisiblePage {
                index: page,
                size,
                crop: view.crop,
                rows: 0..viewport_size.height,
                request,
                correction,
            };
            return Ok((page, view, frame, vec![visible]));
        }
        if let Self::Xps(book) = self {
            view.straighten_limit = 0;
            view.force_ocr = false;
            if view.spread {
                let (pixels, visible, spread_view) =
                    xps_spread_presentation(book, page, view, viewport_size)?;
                view = spread_view;
                let frame = GrayImage {
                    width: viewport_size.width,
                    height: viewport_size.height,
                    pixels,
                };
                return Ok((page, view, frame, visible));
            }
            let size = book.page_size(page)?;
            let request = viewport(size, &mut view, viewport_size);
            let pixels = book.render_vectors(page, request)?;
            let frame = GrayImage {
                width: viewport_size.width,
                height: viewport_size.height,
                pixels,
            };
            let visible = VisiblePage {
                index: page,
                size,
                crop: view.crop,
                rows: 0..viewport_size.height,
                request,
                correction: Affine::IDENTITY,
            };
            return Ok((page, view, frame, vec![visible]));
        }
        view.straighten_limit = 0;
        view.force_ocr = false;
        let frame = self.frame(page, &mut view, epub_spreads, viewport_size, flows)?;
        // Record a single comic page or image's geometry, as the other paths do, so a
        // touch maps to its source point (panel zoom needs it). Spreads keep the
        // page-level mapping.
        let mut visible = Vec::new();
        if let Self::Comic(comic) = self
            && view.spread
            && epub_spreads.is_none()
        {
            // Each half of a comic spread, placed as comic_spread_pixels draws it.
            visible = comic_spread_visible(comic, page, view, viewport_size, flows)?;
        } else if !view.spread
            && epub_spreads.is_none()
            && matches!(self, Self::Comic(_) | Self::Image(_))
        {
            let size = self.page_size(page)?;
            let mut placed = view;
            let request = viewport(size, &mut placed, viewport_size);
            visible.push(VisiblePage {
                index: page,
                size,
                crop: view.crop,
                rows: 0..viewport_size.height,
                request,
                correction: Affine::IDENTITY,
            });
        }
        Ok((page, view, frame, visible))
    }

    fn frame(
        &self,
        page: usize,
        view: &mut View,
        epub_spreads: Option<&EpubSpreads>,
        viewport_size: FrameSize,
        flows: Option<&PageFlows>,
    ) -> Result<GrayImage> {
        let pixels = match self {
            Self::Epub(book) => with_storage(|| {
                if view.spread
                    && let Some(mut spread) = epub_spreads.and_then(|epub| epub.plan.group(page))
                {
                    if let Some(flows) = flows
                        && let FixedSpread::Facing { left, right } = spread
                    {
                        let selected = flows.flow(page);
                        let allowed = |page| flows.flow(page) == 0 || flows.flow(page) == selected;
                        spread = FixedSpread::Facing {
                            left: left.filter(|&page| allowed(page)),
                            right: right.filter(|&page| allowed(page)),
                        };
                    }
                    return book
                        .compose_spread(
                            spread,
                            viewport_size.width,
                            viewport_size.height,
                            view.turns,
                        )
                        .map_err(io::Error::other);
                }
                let image = book.decode_page(page).map_err(io::Error::other)?;
                image
                    .render(viewport(image.page_size(), view, viewport_size))
                    .map_err(io::Error::other)
            })?,
            Self::Pdf(_) | Self::Djvu(_) => unreachable!("scans use their page transform"),
            Self::Xps(book) if view.spread => {
                xps_spread_presentation(book, page, *view, viewport_size)?.0
            }
            Self::Xps(book) => {
                let size = book.page_size(page)?;
                book.render_vectors(page, viewport(size, view, viewport_size))?
            }
            Self::Comic(comic) if view.spread => {
                comic_spread_pixels(comic, page, *view, viewport_size, flows)?
            }
            Self::Comic(comic) => {
                let image = with_storage(|| comic.decode_page(page).map_err(io::Error::other))?;
                image.render(viewport(image.page_size(), view, viewport_size))?
            }
            Self::Image(image) => image.render(viewport(image.page_size(), view, viewport_size))?,
            Self::Gif(gif) => {
                let image = gif.image_page(page)?;
                image.render(viewport(image.page_size(), view, viewport_size))?
            }
            Self::Tiff(tiff) => {
                let image = tiff.image_page(page)?;
                image.render(viewport(image.page_size(), view, viewport_size))?
            }
        };
        Ok(GrayImage {
            width: viewport_size.width,
            height: viewport_size.height,
            pixels,
        })
    }
}

fn scale_scan_white(gray: u8, white: u8) -> u8 {
    if gray > white { 255 } else { gray }
}

fn ordered_gray(gray: u8, x: usize, y: usize) -> u8 {
    const BAYER4: [[u16; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    let level = gray / 17;
    let residual = u16::from(gray % 17) * 32;
    let threshold = (BAYER4[y % 4][x % 4] * 2 + 1) * 17;
    (level + u8::from(residual > threshold)) * 17
}

fn scan_gamma_table(tenths: u16) -> [u8; 256] {
    let gamma = f32::from(tenths) / 10.0;
    std::array::from_fn(|gray| ((gray as f32 / 255.0).powf(gamma) * 255.0) as u8)
}

fn scan_contrast_table(pixels: &[u8]) -> Option<[u8; 256]> {
    let stride = pixels.len().div_ceil(MAX_CONTRAST_SAMPLES).max(1);
    let mut histogram = [0; 256];
    for &gray in pixels.iter().step_by(stride) {
        histogram[usize::from(gray)] += 1;
    }
    // Treat any white margins separately, since they can surround a gray scan.
    let white_pixels = std::mem::take(&mut histogram[255]);
    let samples = histogram.iter().sum::<usize>();
    if samples == 0 {
        return None;
    }
    let ink = gray_percentile(&histogram, (samples * 2).div_ceil(100));
    let paper = gray_percentile(&histogram, (samples * 98).div_ceil(100));
    let paper = if paper - ink < 8 && white_pixels > 0 {
        255
    } else {
        paper
    };
    if paper - ink < 8 {
        return None;
    }

    let black = u16::from(ink.min(112));
    let white = u16::from(paper.max(216));
    let range = white - black;
    Some(std::array::from_fn(|gray| {
        let gray = gray as u16;
        let relative = gray.saturating_sub(black).min(range);
        let stretched = (relative * 255 + range / 2) / range;
        // Preserve most of the original tone so pale ink retains visible separation.
        ((gray * 3 + stretched * 2 + 2) / 5) as u8
    }))
}

fn gray_percentile(histogram: &[usize; 256], rank: usize) -> u8 {
    let mut cumulative = 0;
    histogram
        .iter()
        .position(|count| {
            cumulative += count;
            cumulative >= rank
        })
        .unwrap_or(255) as u8
}

fn comic_spread_start(page: usize) -> usize {
    if page == 0 { 0 } else { (page - 1) / 2 * 2 + 1 }
}

fn comic_spread_partner(page: usize, count: usize) -> Option<usize> {
    (page > 0 && page + 1 < count).then_some(page + 1)
}

fn xps_spread_pages(page: usize, count: usize) -> [Option<usize>; 2] {
    let first = comic_spread_start(page);
    [Some(first), comic_spread_partner(first, count)]
}

fn comic_spread_step(page: usize, count: usize, direction: isize) -> usize {
    if direction < 0 {
        page.saturating_sub(2)
    } else if page == 0 {
        1
    } else {
        (page + 2).min(comic_spread_start(count - 1))
    }
}

fn xps_spread_presentation(
    book: &crate::xps::FixedSequence,
    page: usize,
    view: View,
    viewport_size: FrameSize,
) -> Result<(Vec<u8>, Vec<VisiblePage>, View)> {
    let width = viewport_size.width;
    let height = viewport_size.height;
    let pages = xps_spread_pages(page, book.page_count());
    let Some(second_page) = pages[1] else {
        let index = pages[0].ok_or("The XPS spread has no first page")?;
        let size = book.page_size(index)?;
        let mut page_view = View {
            spread: false,
            ..view
        };
        let request = viewport(size, &mut page_view, viewport_size);
        let pixels = book.render_vectors(index, request)?;
        return Ok((
            pixels,
            vec![VisiblePage {
                index,
                size,
                crop: page_view.crop,
                rows: 0..height,
                request,
                correction: Affine::IDENTITY,
            }],
            page_view,
        ));
    };
    let gutter = SPREAD_GUTTER.min(width.saturating_sub(2));
    let first_width = (width - gutter) / 2;
    let second_x = first_width + gutter;
    let slots = [
        (
            pages[0].ok_or("The XPS spread has no first page")?,
            0,
            first_width,
        ),
        (second_page, second_x, width - second_x),
    ];
    let slots = if view.right_to_left {
        [slots[1], slots[0]]
    } else {
        slots
    };
    let mut pixels = vec![255; width as usize * height as usize];
    let mut visible = Vec::with_capacity(2);
    let mut spread_view = view;
    for (slot_index, (index, x, slot_width)) in slots.into_iter().enumerate() {
        let size = book.page_size(index)?;
        let mut page_view = View {
            spread: false,
            ..view
        };
        let page_request = viewport(
            size,
            &mut page_view,
            FrameSize {
                width: slot_width,
                height,
            },
        );
        let raster = book.render_vectors(index, page_request)?;
        let expected = slot_width as usize * height as usize;
        if raster.len() != expected {
            return Err("An XPS spread page has an invalid raster size".into());
        }
        for (row, page_row) in pixels
            .chunks_exact_mut(width as usize)
            .zip(raster.chunks_exact(slot_width as usize))
        {
            row[x as usize..(x + slot_width) as usize].copy_from_slice(page_row);
        }
        let visible_request = RenderRequest {
            width,
            height,
            x: page_request.x + x as f32,
            ..page_request
        };
        visible.push(VisiblePage {
            index,
            size,
            crop: page_view.crop,
            rows: 0..height,
            request: visible_request,
            correction: Affine::IDENTITY,
        });
        if slot_index == 0 {
            spread_view = page_view;
        }
    }
    Ok((pixels, visible, spread_view))
}

fn comic_spread_visible(
    comic: &Comic,
    page: usize,
    view: View,
    viewport_size: FrameSize,
    flows: Option<&PageFlows>,
) -> Result<Vec<VisiblePage>> {
    let first = comic_spread_start(page);
    let Some(partner) = comic_spread_partner(first, comic.page_count()) else {
        return Ok(Vec::new());
    };
    let mut pages = [Some(first), Some(partner)];
    if let Some(flows) = flows {
        let selected = flows.flow(page);
        pages = pages
            .map(|page| page.filter(|&page| flows.flow(page) == 0 || flows.flow(page) == selected));
    }
    let halves = if view.right_to_left {
        [pages[1], pages[0]]
    } else {
        pages
    };
    let first_width = (viewport_size.width - SPREAD_GUTTER) / 2;
    let second_x = first_width + SPREAD_GUTTER;
    let mut visible = Vec::with_capacity(2);
    for (index, x, width) in [
        (halves[0], 0, first_width),
        (halves[1], second_x, viewport_size.width - second_x),
    ] {
        let Some(index) = index else {
            continue;
        };
        let size = with_storage(|| {
            comic
                .decode_page(index)
                .map(|image| image.page_size())
                .map_err(io::Error::other)
        })?;
        let mut page_view = View {
            spread: false,
            ..view
        };
        let request = viewport(
            size,
            &mut page_view,
            FrameSize {
                width,
                height: viewport_size.height,
            },
        );
        visible.push(VisiblePage {
            index,
            size,
            crop: page_view.crop,
            rows: 0..viewport_size.height,
            request: RenderRequest {
                width: viewport_size.width,
                height: viewport_size.height,
                x: request.x + x as f32,
                ..request
            },
            correction: Affine::IDENTITY,
        });
    }
    // Reading order, whatever the physical (right-to-left) placement.
    visible.sort_by_key(|page| page.index);
    Ok(visible)
}

fn comic_spread_pixels(
    comic: &Comic,
    page: usize,
    view: View,
    viewport_size: FrameSize,
    flows: Option<&PageFlows>,
) -> Result<Vec<u8>> {
    Ok(with_storage(|| {
        let fit = |index, width| {
            comic
                .decode_page(index)
                .and_then(|image| image.fit(width, viewport_size.height, view.turns))
                .map_err(io::Error::other)
        };
        let first = comic_spread_start(page);
        let Some(partner) = comic_spread_partner(first, comic.page_count()) else {
            return fit(first, viewport_size.width);
        };
        let mut pages = [Some(first), Some(partner)];
        if let Some(flows) = flows {
            let selected = flows.flow(page);
            pages = pages.map(|page| {
                page.filter(|&page| flows.flow(page) == 0 || flows.flow(page) == selected)
            });
        }
        let halves = if view.right_to_left {
            [pages[1], pages[0]]
        } else {
            pages
        };
        let first_width = (viewport_size.width - SPREAD_GUTTER) / 2;
        let second_x = first_width + SPREAD_GUTTER;
        let mut pixels = vec![255; (viewport_size.width * viewport_size.height) as usize];
        for (index, x, width) in [
            (halves[0], 0, first_width),
            (halves[1], second_x, viewport_size.width - second_x),
        ] {
            let Some(index) = index else {
                continue;
            };
            let raster = fit(index, width)?;
            let occupied = x as usize..(x + width) as usize;
            for (row, half_row) in pixels
                .chunks_exact_mut(viewport_size.width as usize)
                .zip(raster.chunks_exact(width as usize))
            {
                row[occupied.clone()].copy_from_slice(half_row);
            }
        }
        Ok(pixels)
    })?)
}

fn continuous_frame(
    scan: &PageStack<'_>,
    page: usize,
    view: View,
    cache: &mut DeskewCache,
    viewport_size: FrameSize,
    flows: Option<&PageFlows>,
    crops: Option<PageCrops<'_>>,
) -> Result<(usize, View, GrayImage, Vec<VisiblePage>)> {
    let (page, view) = continuous_position(scan, page, view, viewport_size, flows, crops)?;
    let mut pixels = vec![255; (viewport_size.width * viewport_size.height) as usize];
    let mut visible = Vec::new();
    // Each rendered page contributes at least one pixel row, so a viewport
    // height bound prevents pathological documents from turning into an
    // unbounded page scan while allowing the stack to fill the whole screen.
    let visible_page_limit = viewport_size.height as usize;
    let mut top = view.offset_y as i32;
    let count = scan.page_count();
    let last = flows
        .and_then(|flows| flows.allowed_page(count - 1, -1, flows.flow(page)))
        .unwrap_or(count - 1);
    for index in std::iter::successors(Some(page), |&page| {
        adjacent_flow_page(page, 1, count, flows)
    }) {
        if top >= viewport_size.height as i32 || visible.len() >= visible_page_limit {
            break;
        }
        let ContinuousMetrics {
            size,
            metrics,
            height,
            crop,
        } = continuous_metrics(scan, index, &view, viewport_size, crops)?;
        let bottom = top + height;
        if bottom <= 0 {
            top = bottom + continuous_gap_after(index, last, &view);
            continue;
        }
        let rows = top.max(0) as u32..bottom.min(viewport_size.height as i32) as u32;
        let request = continuous_request(&metrics, &view, viewport_size, top);
        let slice = RenderRequest {
            height: rows.end - rows.start,
            y: request.y - rows.start as f32,
            ..request
        };
        let correction = scan.correction(index, size, &View { crop, ..view }, cache)?;
        let raster = mask_crop(
            scan.render_mode(
                index,
                slice,
                correction,
                view.djvu_render_mode.unwrap_or_default(),
            )?,
            crop,
            size,
            slice,
            correction,
        )?;
        pixels[(rows.start * viewport_size.width) as usize
            ..(rows.end * viewport_size.width) as usize]
            .copy_from_slice(&raster);
        visible.push(VisiblePage {
            index,
            size,
            crop,
            rows,
            request,
            correction,
        });
        top = bottom + continuous_gap_after(index, last, &view);
    }
    let image = GrayImage {
        width: viewport_size.width,
        height: viewport_size.height,
        pixels,
    };
    Ok((page, view, image, visible))
}

fn continuous_request(
    metrics: &ViewMetrics,
    view: &View,
    viewport_size: FrameSize,
    top: i32,
) -> RenderRequest {
    let offset = clamp_offset(view.offset_x, metrics.width, viewport_size.width as f32);
    RenderRequest {
        width: viewport_size.width,
        height: viewport_size.height,
        scale: metrics.scale,
        x: (viewport_size.width as f32 - metrics.width) / 2.0 - metrics.left + offset,
        y: top as f32 - metrics.top,
        turns: view.turns,
    }
}

fn continuous_position(
    scan: &PageStack<'_>,
    mut page: usize,
    mut view: View,
    viewport_size: FrameSize,
    flows: Option<&PageFlows>,
    crops: Option<PageCrops<'_>>,
) -> Result<(usize, View)> {
    let count = scan.page_count();
    let last = flows
        .and_then(|flows| flows.allowed_page(count - 1, -1, flows.flow(page)))
        .unwrap_or(count - 1);
    let length = |index| -> Result<i32> {
        let height = continuous_metrics(scan, index, &view, viewport_size, crops)?.height;
        Ok(height + continuous_gap_after(index, last, &view))
    };
    let mut offset = (-view.offset_y.round()) as i32;
    while offset < 0 {
        let Some(previous) = adjacent_flow_page(page, -1, count, flows) else {
            break;
        };
        page = previous;
        offset += length(page)?;
    }
    let mut span = length(page)?;
    while offset >= span {
        let Some(next) = adjacent_flow_page(page, 1, count, flows) else {
            break;
        };
        offset -= span;
        page = next;
        span = length(page)?;
    }
    offset = offset.clamp(0, span);

    // Keep the last page flush with the bottom when a full viewport remains.
    let mut available = span - offset;
    for index in std::iter::successors(adjacent_flow_page(page, 1, count, flows), |&page| {
        adjacent_flow_page(page, 1, count, flows)
    }) {
        if available >= viewport_size.height as i32 {
            break;
        }
        available += length(index)?;
    }
    let mut deficit = (viewport_size.height as i32 - available).max(0);
    let selected_flow = flows.map_or(0, |flows| flows.flow(page));
    while deficit > offset {
        let Some(previous) = adjacent_flow_page(page, -1, count, flows) else {
            break;
        };
        if selected_flow != 0 && flows.is_some_and(|flows| flows.flow(previous) != selected_flow) {
            break;
        }
        deficit -= offset;
        page = previous;
        offset = length(page)?;
    }
    let resolved = continuous_metrics(scan, page, &view, viewport_size, crops)?;
    view.offset_y = -((offset - deficit).max(0) as f32);
    view.offset_x = clamp_offset(
        view.offset_x,
        resolved.metrics.width,
        viewport_size.width as f32,
    );
    view.crop = resolved.crop;
    Ok((page, view))
}

fn adjacent_flow_page(
    page: usize,
    direction: isize,
    count: usize,
    flows: Option<&PageFlows>,
) -> Option<usize> {
    flows.map_or_else(
        || {
            page.checked_add_signed(direction)
                .filter(|&page| page < count)
        },
        |flows| flows.next(page, direction),
    )
}

fn continuous_gap_after(page: usize, last: usize, view: &View) -> i32 {
    if page < last {
        i32::from(view.continuous_gap)
    } else {
        0
    }
}

struct ContinuousMetrics {
    size: (f32, f32),
    metrics: ViewMetrics,
    height: i32,
    crop: Option<PdfTextRect>,
}

/// Renderer shared by KOReader-style continuous paging for every fixed-page
/// provider. PDF and DjVu keep their deskew path; image, XPS, and fixed-layout
/// EPUB pages use their native page rasterizer. The one-page comic cache avoids
/// decoding the same archive member once for its size and again for drawing.
struct PageStack<'a> {
    document: &'a FixedDocument,
    // Comic archives do not carry dimensions in their directory index, so
    // asking for a page's size decodes it. Keep that image until the
    // immediately following render rather than decompressing it twice.
    // This cache lives for one presentation and retains at most one page.
    comic_page: RefCell<Option<(usize, ImagePage)>>,
}

impl<'a> PageStack<'a> {
    fn new(document: &'a FixedDocument) -> Self {
        Self {
            document,
            comic_page: RefCell::new(None),
        }
    }

    fn page_count(&self) -> usize {
        self.document.count()
    }

    fn page_size(&self, page: usize) -> Result<(f32, f32)> {
        if let Some((cached, image)) = self
            .comic_page
            .try_borrow()
            .map_err(|_| "A fixed page is still being rendered")?
            .as_ref()
            && *cached == page
        {
            return Ok(image.page_size());
        }
        if let FixedDocument::Comic(comic) = self.document {
            let image = with_storage(|| comic.decode_page(page).map_err(io::Error::other))?;
            let size = image.page_size();
            *self
                .comic_page
                .try_borrow_mut()
                .map_err(|_| "A fixed page is still being rendered")? = Some((page, image));
            return Ok(size);
        }
        self.document.page_size(page)
    }

    fn render_mode(
        &self,
        page: usize,
        request: RenderRequest,
        correction: Affine,
        mode: crate::djvu::DjvuRenderMode,
    ) -> Result<Vec<u8>> {
        match self.document {
            FixedDocument::Pdf(pdf) => Ok(pdf.render_transformed(page, request, correction)?),
            FixedDocument::Djvu(book) => {
                Ok(book.render_transformed_mode(page, request, correction, mode)?)
            }
            FixedDocument::Xps(book) => book.render_vectors(page, request),
            FixedDocument::Epub(book) => Ok(with_storage(|| {
                let image = book.decode_page(page).map_err(io::Error::other)?;
                image.render(request).map_err(io::Error::other)
            })?),
            FixedDocument::Comic(comic) => {
                let cached = self
                    .comic_page
                    .try_borrow()
                    .map_err(|_| "A fixed page is still being rendered")?;
                if let Some((cached_page, image)) = cached.as_ref()
                    && *cached_page == page
                {
                    return image.render(request);
                }
                drop(cached);
                Ok(with_storage(|| {
                    let image = comic.decode_page(page).map_err(io::Error::other)?;
                    image.render(request).map_err(io::Error::other)
                })?)
            }
            FixedDocument::Gif(gif) => gif.image_page(page)?.render(request),
            FixedDocument::Tiff(tiff) => tiff.image_page(page)?.render(request),
            FixedDocument::Image(image) => image.render(request),
        }
    }

    fn correction(
        &self,
        page: usize,
        size: (f32, f32),
        view: &View,
        cache: &mut DeskewCache,
    ) -> Result<Affine> {
        match self.document {
            FixedDocument::Pdf(pdf) => ScanPage::Pdf(pdf).correction(page, size, view, cache),
            FixedDocument::Djvu(book) => ScanPage::Djvu(book).correction(page, size, view, cache),
            _ => Ok(Affine::IDENTITY),
        }
    }
}

fn continuous_metrics(
    scan: &PageStack<'_>,
    page: usize,
    view: &View,
    viewport_size: FrameSize,
    crops: Option<PageCrops<'_>>,
) -> Result<ContinuousMetrics> {
    let size = scan.page_size(page)?;
    let crop = match crops {
        Some(crops) => Some(crops.resolve(scan.document, page)?),
        None => view.crop,
    };
    let metrics = view_metrics(size, &View { crop, ..*view }, viewport_size);
    if !metrics.height.is_finite() || metrics.height <= 0.0 {
        return Err("This fixed page has unsupported dimensions".into());
    }
    let height = metrics.height.round().max(1.0) as i32;
    Ok(ContinuousMetrics {
        size,
        metrics,
        height,
        crop,
    })
}

#[derive(Clone, Copy)]
enum ScanPage<'a> {
    Pdf(&'a Pdf),
    Djvu(&'a Djvu),
}

impl<'a> ScanPage<'a> {
    fn from_document(source: &'a FixedDocument) -> Option<Self> {
        match source {
            FixedDocument::Pdf(pdf) => Some(Self::Pdf(pdf)),
            FixedDocument::Djvu(book) => Some(Self::Djvu(book)),
            _ => None,
        }
    }

    fn page_size(self, page: usize) -> Result<(f32, f32)> {
        match self {
            Self::Pdf(pdf) => Ok(pdf.page_size(page)?),
            Self::Djvu(book) => Ok(book.page_size(page)?),
        }
    }

    fn page_count(self) -> usize {
        match self {
            Self::Pdf(pdf) => pdf.page_count(),
            Self::Djvu(book) => book.page_count(),
        }
    }

    fn render(self, page: usize, request: RenderRequest, correction: Affine) -> Result<Vec<u8>> {
        match self {
            Self::Pdf(pdf) => Ok(pdf.render_transformed(page, request, correction)?),
            Self::Djvu(book) => Ok(book.render_transformed(page, request, correction)?),
        }
    }

    fn render_mode(
        self,
        page: usize,
        request: RenderRequest,
        correction: Affine,
        mode: crate::djvu::DjvuRenderMode,
    ) -> Result<Vec<u8>> {
        match self {
            Self::Pdf(pdf) => Ok(pdf.render_transformed(page, request, correction)?),
            Self::Djvu(book) => Ok(book.render_transformed_mode(page, request, correction, mode)?),
        }
    }

    fn correction(
        self,
        page: usize,
        size: (f32, f32),
        view: &View,
        cache: &mut DeskewCache,
    ) -> Result<Affine> {
        cache.correction(page, size, view.straighten_limit, view.crop, |request| {
            self.render(page, request, Affine::IDENTITY)
        })
    }
}

fn mask_crop(
    mut pixels: Vec<u8>,
    crop: Option<PdfTextRect>,
    size: (f32, f32),
    request: RenderRequest,
    correction: Affine,
) -> Result<Vec<u8>> {
    if let Some(crop) = crop {
        let quad = Quad::project(
            source_rect(size, crop),
            request.page_to_viewport(size)? * correction,
        );
        for (y, row) in pixels.chunks_exact_mut(request.width as usize).enumerate() {
            let span = quad.row(y, row.len());
            row[..span.start].fill(255);
            row[span.end..].fill(255);
        }
    }
    Ok(pixels)
}

struct ViewMetrics {
    scale: f32,
    width: f32,
    height: f32,
    left: f32,
    top: f32,
    width_scale: f32,
    height_scale: f32,
}

fn tile_zoom(
    size: (f32, f32),
    view: &View,
    viewport_size: FrameSize,
    axis: FixedTileAxis,
    count_tenths: u8,
) -> FixedTileZoom {
    let metric = view_metrics(size, view, viewport_size);
    let (overlap, basis) = match axis {
        FixedTileAxis::Columns => (view.zoom_overlap_h(), 1.0),
        FixedTileAxis::Rows => (
            view.zoom_overlap_v(),
            metric.height_scale / metric.width_scale,
        ),
    };
    let count = f32::from(count_tenths) / 10.0;
    let width_factor = (count - (count - 1.0) * f32::from(overlap) / 100.0) * basis;
    FixedTileZoom {
        axis,
        count_tenths,
        width_factor,
    }
}

fn view_metrics(
    (mut width, mut height): (f32, f32),
    view: &View,
    viewport_size: FrameSize,
) -> ViewMetrics {
    if !view.turns.is_multiple_of(2) {
        (width, height) = (height, width);
    }
    let viewport_width = viewport_size.width as f32;
    let height_px = viewport_size.height as f32;
    let (left, top, right, bottom) = view
        .crop
        .map(|r| match view.turns % 4 {
            0 => (r.x0, r.y0, r.x1, r.y1),
            1 => (1.0 - r.y1, r.x0, 1.0 - r.y0, r.x1),
            2 => (1.0 - r.x1, 1.0 - r.y1, 1.0 - r.x0, 1.0 - r.y0),
            _ => (r.y0, 1.0 - r.x1, r.y1, 1.0 - r.x0),
        })
        .unwrap_or((0.0, 0.0, 1.0, 1.0));
    let crop_width = width * (right - left);
    let crop_height = height * (bottom - top);
    let width_scale = viewport_width / crop_width;
    let height_scale = height_px / crop_height;
    let fit = if view.manual_zoom {
        width_scale
    } else {
        match view.content_fit {
            Some(FixedContentFit::Full) => width_scale.min(height_scale),
            Some(FixedContentFit::Width) => width_scale,
            Some(FixedContentFit::Height) => height_scale,
            None if view.width_fit => width_scale,
            None if view.height_fit => height_scale,
            None => width_scale.min(height_scale),
        }
    };
    let scale = view
        .precise_scale
        .unwrap_or_else(|| {
            view.tile_zoom.map_or_else(
                || {
                    fit * if view.manual_zoom {
                        f32::from(view.zoom_factor_hundredths.unwrap_or(150)) / 100.0
                    } else {
                        ZOOM[view.zoom]
                    }
                },
                |tile| width_scale * tile.width_factor,
            )
        })
        .min(24_000.0 / width.max(height));
    ViewMetrics {
        scale,
        width: crop_width * scale,
        height: crop_height * scale,
        left: left * width * scale,
        top: top * height * scale,
        width_scale,
        height_scale,
    }
}

fn clamp_offset(offset: f32, projected: f32, viewport: f32) -> f32 {
    let limit = ((projected - viewport) / 2.0).max(0.0);
    offset.clamp(-limit, limit)
}

fn viewport(size: (f32, f32), view: &mut View, viewport_size: FrameSize) -> RenderRequest {
    let metrics = view_metrics(size, view, viewport_size);
    let viewport_width = viewport_size.width as f32;
    let height_px = viewport_size.height as f32;
    view.offset_x = clamp_offset(view.offset_x, metrics.width, viewport_width);
    view.offset_y = clamp_offset(view.offset_y, metrics.height, height_px);
    RenderRequest {
        width: viewport_size.width,
        height: viewport_size.height,
        scale: metrics.scale,
        x: (viewport_width - metrics.width) / 2.0 - metrics.left + view.offset_x,
        y: (height_px - metrics.height) / 2.0 - metrics.top + view.offset_y,
        turns: view.turns,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fixed::PdfLinkTarget;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    impl WordAtTouch {
        fn ready(self) -> Option<PdfSelection> {
            match self {
                Self::Ready(word) => word,
                Self::Recognize { .. } => panic!("unexpected OCR request"),
            }
        }
    }

    pub(crate) struct ComicFixture(pub(crate) PathBuf);

    impl ComicFixture {
        fn owned_path(kind: &str) -> PathBuf {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let index = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            std::env::temp_dir().join(format!(
                "reader-{kind}-test-{}-{index}.cbz",
                std::process::id()
            ))
        }
        pub(crate) fn panels() -> Self {
            use comic_panel::tests::{HEIGHT, WIDTH, grid};

            let fixture = Self(Self::owned_path("panel"));
            let mut archive = zip::ZipWriter::new(File::create(&fixture.0).unwrap());
            let pixels = grid();
            for index in 0..2 {
                archive
                    .start_file(
                        format!("{index}.pgm"),
                        zip::write::SimpleFileOptions::default(),
                    )
                    .unwrap();
                write!(archive, "P5\n{WIDTH} {HEIGHT}\n255\n").unwrap();
                archive.write_all(&pixels).unwrap();
            }
            archive.finish().unwrap();
            fixture
        }

        fn striped() -> Self {
            let fixture = Self(Self::owned_path("spread"));
            let mut archive = zip::ZipWriter::new(File::create(&fixture.0).unwrap());
            for (index, intensity) in [32, 64, 128, 192].into_iter().enumerate() {
                archive
                    .start_file(
                        format!("{index}.pgm"),
                        zip::write::SimpleFileOptions::default(),
                    )
                    .unwrap();
                archive.write_all(b"P5\n8 16\n255\n").unwrap();
                archive.write_all(&[intensity; 128]).unwrap();
            }
            archive.finish().unwrap();
            fixture
        }

        fn text_lines() -> Self {
            let fixture = Self(Self::owned_path("text-lines"));
            let (width, height) = (400, 480);
            let mut pixels = vec![255; width * height];
            for index in 0..12 {
                let top = 80 + index * 24;
                for (left, right) in [(50, 180 - index), (240, 370 - index)] {
                    for y in top..top + 8 {
                        pixels[y * width + left..y * width + right].fill(0);
                    }
                }
            }
            let mut archive = zip::ZipWriter::new(File::create(&fixture.0).unwrap());
            archive
                .start_file("0.pgm", zip::write::SimpleFileOptions::default())
                .unwrap();
            write!(archive, "P5\n{width} {height}\n255\n").unwrap();
            archive.write_all(&pixels).unwrap();
            archive.finish().unwrap();
            fixture
        }
    }

    impl Drop for ComicFixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn panel_zoom_maps_a_rotated_and_panned_touch_without_changing_the_comic_pose() {
        use comic_panel::tests::{HEIGHT as SOURCE_HEIGHT, WIDTH as SOURCE_WIDTH};

        let fixture = ComicFixture::panels();
        let comic = Comic::open(&fixture.0).unwrap();
        let original = FixedReading::with_source(
            FixedDocument::Comic(comic),
            1,
            View {
                zoom: 1,
                turns: 1,
                offset_x: 85.0,
                ..View::default()
            },
        )
        .unwrap();
        let size = (SOURCE_WIDTH as f32, SOURCE_HEIGHT as f32);
        let mut preferences = original.preferences();
        let transform = viewport(size, &mut preferences, FrameSize::portrait(PAGE_HEIGHT))
            .page_to_viewport(size)
            .unwrap();
        let touch = transform * hayro::kurbo::Point::new(90.0, 106.0);
        let before = original.frame.pixels.clone();
        let panel = original
            .inspect_panel(touch.x as f32, touch.y as f32)
            .unwrap()
            .unwrap();
        let gray = panel.frame.pixels[((PAGE_HEIGHT / 2) * WIDTH + WIDTH / 2) as usize];
        assert_eq!(gray, 197);
        assert_eq!(panel.preferences().turns, 1);
        assert_eq!(original.page(), 1);
        assert_eq!(original.preferences(), preferences);
        assert_eq!(original.frame.pixels, before);

        let gutter = transform * hayro::kurbo::Point::new(160.0, 220.0);
        assert!(
            original
                .inspect_panel(gutter.x as f32, gutter.y as f32)
                .unwrap()
                .is_none()
        );
    }

    struct EpubFixture(PathBuf);

    impl EpubFixture {
        fn striped(spread: &str) -> Self {
            Self::striped_with_invalid_leaf(spread, None)
        }

        fn striped_with_invalid_leaf(spread: &str, invalid_leaf: Option<usize>) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "reader-fixed-spread-{}-{}.epub",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let file = File::options()
                .create_new(true)
                .write(true)
                .open(&path)
                .unwrap();
            let fixture = Self(path);
            let mut archive = zip::ZipWriter::new(file);
            let mut add = |name: &str, data: &str| {
                archive
                    .start_file(
                        name,
                        zip::write::SimpleFileOptions::default()
                            .compression_method(zip::CompressionMethod::Stored),
                    )
                    .unwrap();
                archive.write_all(data.as_bytes()).unwrap();
            };
            add("mimetype", "application/epub+zip");
            add(
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0">
                    <rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles>
                   </container>"#,
            );
            let mut manifest = String::new();
            let mut spine = String::new();
            for (index, (properties, tone)) in [
                ("page-spread-left", 32),
                ("rendition:page-spread-right", 64),
                ("page-spread-left", 128),
                ("rendition:page-spread-center", 96),
                ("", 160),
                ("", 192),
            ]
            .into_iter()
            .enumerate()
            {
                manifest.push_str(&format!(
                    r#"<item id="p{index}" href="p{index}.xhtml" media-type="application/xhtml+xml"/>"#,
                ));
                spine.push_str(&format!(
                    r#"<itemref idref="p{index}" properties="{properties}"/>"#
                ));
                let width = if invalid_leaf == Some(index) { 0 } else { 80 };
                add(
                    &format!("p{index}.xhtml"),
                    &format!(
                        r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Page</title>
                        <meta name="viewport" content="width={width},height=120"/></head><body>
                        <div style="position:absolute;left:0;top:0;width:80px;height:120px;background:rgb({tone},{tone},{tone})"/>
                        </body></html>"#,
                    ),
                );
            }
            add(
                "book.opf",
                &format!(
                    r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
                    <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
                    <dc:title>Spread Tests</dc:title><meta property="rendition:layout">pre-paginated</meta>
                    <meta property="rendition:spread">{spread}</meta></metadata>
                    <manifest>{manifest}</manifest><spine page-progression-direction="rtl">{spine}</spine></package>"#,
                ),
            );
            archive.finish().unwrap();
            fixture
        }

        fn open(&self, page: usize, view: View) -> FixedReading {
            let fonts = [crate::test_fixture("fonts/Silkscreen-Regular.ttf")];
            FixedReading::open(
                PAGE_HEIGHT,
                DocumentFormat::Epub,
                &self.0,
                page,
                &fonts,
                view,
                None,
                None,
                None,
            )
            .unwrap()
            .unwrap()
        }
    }

    impl Drop for EpubFixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn striped_pdf(pages: usize) -> Pdf {
        Pdf::open(striped_pdf_bytes(pages)).unwrap()
    }

    pub(crate) fn striped_pdf_bytes(pages: usize) -> Vec<u8> {
        striped_pdf_sized_bytes(pages, 120, 80)
    }

    pub(crate) fn striped_pdf_sized_bytes(pages: usize, width: u32, height: u32) -> Vec<u8> {
        let kids = (0..pages)
            .map(|index| format!("{} 0 R", 3 + index * 2))
            .collect::<Vec<_>>()
            .join(" ");
        let font = 3 + pages * 2;
        let link = font + 1;
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!(
                "<< /Type /Pages /Kids [{kids}] /Count {pages} /Resources << /Font << /F1 {font} 0 R >> >> >>"
            ),
        ];
        for index in 0..pages {
            let contents = 4 + index * 2;
            let mut stream = format!(
                "{:.2} g 0 0 {width} {height} re f\n",
                (index + 1) as f32 * 0.1
            );
            let annotation = if index == 1 {
                stream.push_str(&format!(
                    "0 g BT /F1 12 Tf 10 {} Td (Second) Tj ET\n",
                    height.saturating_sub(17)
                ));
                format!("/Annots [{link} 0 R]")
            } else {
                String::new()
            };
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Contents {contents} 0 R {annotation} >>"
            ));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{stream}endstream",
                stream.len()
            ));
        }
        objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned());
        objects.push("<< /Subtype /Link /Rect [8 60 60 76] /Dest [3 0 R /Fit] >>".to_owned());
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
        }
        let xref = pdf.len();
        writeln!(pdf, "xref\n0 {}\n0000000000 65535 f ", offsets.len() + 1).unwrap();
        for offset in offsets {
            writeln!(pdf, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            pdf,
            "trailer\n<< /Root 1 0 R /Size {} >>\nstartxref\n{xref}\n%%EOF",
            objects.len() + 1
        )
        .unwrap();
        pdf
    }

    fn reading(pdf: Pdf, view: View) -> FixedReading {
        FixedReading::with_source(FixedDocument::Pdf(pdf.into()), 0, view).unwrap()
    }

    #[test]
    fn regional_zoom_groups_adjacent_lines_without_crossing_into_the_next_column() {
        let span = |bytes, bounds| PdfTextSpan { bytes, bounds };
        let lines = [
            span(
                0..8,
                PdfTextRect {
                    x0: 0.10,
                    y0: 0.10,
                    x1: 0.44,
                    y1: 0.12,
                },
            ),
            span(
                9..17,
                PdfTextRect {
                    x0: 0.10,
                    y0: 0.125,
                    x1: 0.48,
                    y1: 0.145,
                },
            ),
            span(
                18..24,
                PdfTextRect {
                    x0: 0.10,
                    y0: 0.150,
                    x1: 0.33,
                    y1: 0.170,
                },
            ),
            span(
                25..34,
                PdfTextRect {
                    x0: 0.58,
                    y0: 0.10,
                    x1: 0.91,
                    y1: 0.12,
                },
            ),
            span(
                35..44,
                PdfTextRect {
                    x0: 0.58,
                    y0: 0.125,
                    x1: 0.90,
                    y1: 0.145,
                },
            ),
        ];
        let block = regional_text_block(&lines, Point::new(0.30, 0.135)).unwrap();
        assert!(block.x0 <= 0.10);
        assert!(block.x1 >= 0.48 && block.x1 < 0.58);
        assert!(block.y0 < 0.10 && block.y1 > 0.17);
    }

    #[test]
    fn regional_raster_block_groups_scan_lines_without_crossing_the_gutter() {
        let (width, height) = (400_usize, 480_usize);
        let mut pixels = vec![255; width * height];
        // Lines of letter-like strokes (3 px ink, 2 px gap). Solid bars read as a
        // picture and are removed with halftones, as in Leptonica.
        for (left, right, top, bottom) in [
            (40, 160, 40, 52),
            (40, 150, 64, 76),
            (40, 136, 88, 100),
            (240, 360, 40, 52),
            (240, 352, 64, 76),
            (240, 338, 88, 100),
        ] {
            for y in top..bottom {
                for x in (left..right).filter(|x| (x - left) % 5 < 3) {
                    pixels[y * width + x] = 0;
                }
            }
        }

        let boxes = regional_raster_boxes(&pixels, width as u32, height as u32);
        assert!(!boxes.is_empty());
        let left_block =
            regional_raster_text_block(&boxes, Point::new(0.25, 0.15), width as u32, height as u32)
                .unwrap();
        // Text starts at 0.10; morphology on the stroked glyphs trims a few pixels.
        assert!(left_block.x0 <= 0.115, "{left_block:?}");
        assert!(left_block.x1 > 0.37 && left_block.x1 < 0.60);
        assert!(left_block.y0 < 0.09 && left_block.y1 > 0.20);
        assert!(
            regional_raster_text_block(
                &boxes,
                Point::new(0.50, 0.10),
                width as u32,
                height as u32,
            )
            .is_none()
        );
        assert!(
            regional_raster_boxes(&vec![255; width * height], width as u32, height as u32)
                .is_empty()
        );
    }

    #[test]
    fn regional_raster_block_uses_full_source_page_when_view_is_cropped() {
        let fixture = ComicFixture::text_lines();
        let comic = Comic::open(&fixture.0).unwrap();
        let reader = FixedReading::with_source(
            FixedDocument::Comic(comic),
            0,
            View {
                zoom: 2,
                crop: Some(PdfTextRect {
                    x0: 0.0,
                    y0: 0.0,
                    x1: 0.5,
                    y1: 0.3,
                }),
                ..View::default()
            },
        )
        .unwrap();
        let point = Point::new(22.0 / 80.0, 32.0 / 120.0);
        let block = reader.regional_raster_block(0, point).unwrap();
        assert!(block.x0 < 0.15);
        assert!(block.x1 > 0.40 && block.x1 < 0.60);
        // The crop ends above line three, but full-page detection retains it.
        assert!(block.y0 < 0.18 && block.y1 > 0.35);
    }

    #[test]
    fn regional_zoom_exits_to_page_fit_as_koreader_does() {
        let bytes = fs::read(crate::test_fixture("gray-background-scan.pdf")).unwrap();
        let mut reader = reading(
            Pdf::open(bytes.clone()).unwrap(),
            View {
                width_fit: true,
                ..View::default()
            },
        );
        let origin = reader.preferences();

        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert!(reader.preferences().precise_scale.is_some());
        assert_ne!(reader.preferences(), origin);

        let mut reopened = reading(Pdf::open(bytes).unwrap(), reader.preferences());
        assert!(
            reopened
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert!(reopened.preferences().precise_scale.is_none());

        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert!(origin.width_fit);
        assert!(!reader.preferences().width_fit);
        assert!(reader.preferences().precise_scale.is_none());
        assert_eq!(reader.page(), 0);
    }

    #[test]
    fn regional_zoom_page_fit_preserves_document_context_and_tile_magnification() {
        let crop = PdfTextRect {
            x0: 0.1,
            y0: 0.2,
            x1: 0.8,
            y1: 0.9,
        };
        let view = regional_zoom_page_fit(View {
            turns: 3,
            continuous: true,
            crop: Some(crop),
            offset_x: 12.0,
            offset_y: -8.0,
            tile_zoom: Some(FixedTileZoom {
                axis: FixedTileAxis::Rows,
                count_tenths: 24,
                width_factor: 1.75,
            }),
            ..View::default()
        });
        assert_eq!(view.turns, 3);
        assert!(view.continuous);
        assert_eq!(view.crop, Some(crop));
        assert!(view.tile_zoom.is_none());
        assert_eq!(view.zoom_factor_hundredths, Some(175));
        assert!(view.precise_scale.is_none());
        assert!(!view.width_fit && !view.height_fit && !view.manual_zoom);
        assert_eq!((view.offset_x, view.offset_y), (0.0, 0.0));
    }

    #[test]
    fn regional_zoom_accepts_rotated_pages_and_restores_the_original_view() {
        let bytes = fs::read(crate::test_fixture("gray-background-scan.pdf")).unwrap();
        let initial = View {
            turns: 1,
            ..View::default()
        };
        let mut reader = reading(Pdf::open(bytes).unwrap(), initial);
        let origin = reader.preferences();

        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert_eq!(reader.preferences().turns, 1);
        assert!(reader.preferences().precise_scale.is_some());
        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert_eq!(reader.preferences(), origin);
    }

    #[test]
    fn regional_zoom_maps_a_cropped_touch_and_restores_the_crop() {
        let bytes = fs::read(crate::test_fixture("gray-background-scan.pdf")).unwrap();
        let initial = View {
            crop: Some(PdfTextRect {
                x0: 0.1,
                y0: 0.1,
                x1: 0.9,
                y1: 0.9,
            }),
            ..View::default()
        };
        let mut reader = reading(Pdf::open(bytes).unwrap(), initial);
        let origin = reader.preferences();

        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert!(reader.preferences().precise_scale.is_some());
        assert_eq!(reader.preferences().crop, None);
        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert_eq!(reader.preferences(), origin);
    }

    #[test]
    fn regional_zoom_from_continuous_scrolling_restores_its_page_and_scroll_view() {
        let mut reader = reading(
            striped_pdf(4),
            View {
                width_fit: true,
                continuous: true,
                ..View::default()
            },
        );
        let origin_page = reader.page();
        let origin = reader.preferences();
        let divider = reader.visible[0].rows.end;
        let touch_y = divider as f32 + 12.0;
        let zoom_page = reader.page_at(touch_y).unwrap();
        assert_ne!(zoom_page, origin_page);

        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, touch_y)
                .unwrap()
        );
        assert_eq!(reader.page(), zoom_page);
        assert!(!reader.preferences().continuous);
        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert_eq!(reader.page(), origin_page);
        assert!(reader.preferences().continuous);
        assert!(!reader.preferences().width_fit);
        assert!(reader.preferences().precise_scale.is_none());
        assert_eq!(reader.preferences().turns, origin.turns);
    }

    #[test]
    fn regional_zoom_selects_a_spread_page_by_touch_and_restores_the_pair() {
        let fixture = ComicFixture::striped();
        let mut reader = FixedReading::open(
            PAGE_HEIGHT,
            DocumentFormat::Cbz,
            &fixture.0,
            1,
            &[],
            View::default(),
            None,
            None,
            None,
        )
        .unwrap()
        .unwrap();
        reader.set_spread(true).unwrap();
        let origin_page = reader.page();
        let origin = reader.preferences();
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);
        let target = &reader.visible[1];
        let target_page = target.index;
        let source_center = Point::new(
            f64::from(target.size.0) * 0.5,
            f64::from(target.size.1) * 0.5,
        );
        let touch = target.transform().unwrap() * source_center;
        assert_eq!(
            reader.page_at_point(touch.x as f32, touch.y as f32),
            Some(target_page)
        );

        assert!(
            reader
                .toggle_regional_zoom(touch.x as f32, touch.y as f32)
                .unwrap()
        );
        assert_eq!(reader.page(), target_page);
        assert!(!reader.is_spread());
        assert!(
            reader
                .toggle_regional_zoom(WIDTH as f32 * 0.5, PAGE_HEIGHT as f32 * 0.5)
                .unwrap()
        );
        assert_eq!(reader.page(), origin_page);
        assert_eq!(reader.preferences(), origin);
        assert!(reader.is_spread());
    }

    #[test]
    fn tile_zoom_uses_stock_overlap_to_traverse_a_scan_then_turns_the_page() {
        let mut reader = reading(striped_pdf(3), View::default());
        reader.set_tile_zoom(FixedTileAxis::Columns, 20).unwrap();
        let view = reader.preferences();
        let tile = view.tile_zoom.unwrap();
        assert!((tile.width_factor - 1.6).abs() < 0.0001);
        let (size, initial) = reader.page_viewport().unwrap();
        assert!((initial.scale - (WIDTH as f32 / size.0 * 1.6)).abs() < 0.001);
        assert!(initial.x.abs() < 0.01);
        assert!(initial.y > 0.0);
        let origin = reader.history_point().unwrap();

        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageForward).unwrap());
        assert_eq!(reader.page(), 0);
        let edge = reader.history_point().unwrap();
        assert!(
            ((edge.x - origin.x) * f64::from(initial.scale) - f64::from(WIDTH) * 0.6).abs() < 0.05
        );

        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageForward).unwrap());
        assert_eq!(reader.page(), 1);
        assert!((reader.history_point().unwrap() - origin).hypot() < 0.05);

        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageBack).unwrap());
        assert_eq!(reader.page(), 0);
        assert!((reader.history_point().unwrap() - edge).hypot() < 0.05);
    }

    #[test]
    fn tile_zoom_respects_rotated_row_geometry_and_retains_width_factor_across_page_sizes() {
        let mut reader = reading(
            striped_pdf(3),
            View {
                turns: 1,
                zoom_overlap_v: Some(20),
                ..View::default()
            },
        );
        reader.set_tile_zoom(FixedTileAxis::Rows, 25).unwrap();
        let view = reader.preferences();
        let tiles = view.tile_zoom.unwrap();
        let (size, shown) = reader.page_viewport().unwrap();
        // The rotated page height is the unrotated width. 2.5 rows at
        // 20% overlap cover exactly 2.2 screen heights in the source.
        assert!((shown.scale * size.0 / PAGE_HEIGHT as f32 - 2.2).abs() < 0.001);
        assert!(shown.y.abs() < 0.01);
        let other = view_metrics((250.0, 100.0), &view, FrameSize::portrait(PAGE_HEIGHT));
        assert!((other.scale - WIDTH as f32 / 100.0 * tiles.width_factor).abs() < 0.001);

        reader.show_search_fit_page(1).unwrap();
        assert!(reader.preferences().tile_zoom.is_none());
        reader.restore_view_at(0, view).unwrap();
        assert_eq!(reader.preferences(), view);
        assert_eq!(reader.page_viewport().unwrap().1.scale, shown.scale);
        reader
            .set_auto_turn_pan(None, Some(40), None, None)
            .unwrap();
        let changed = reader.page_viewport().unwrap().1;
        assert!((changed.scale * size.0 / PAGE_HEIGHT as f32 - 1.9).abs() < 0.001);

        reader.set_zoom(0).unwrap();
        assert!(reader.preferences().tile_zoom.is_none());
        reader.set_tile_zoom(FixedTileAxis::Rows, 25).unwrap();
        assert!(reader.zoom(-1).unwrap());
        assert_eq!(reader.preferences().zoom, 2);
        assert!(reader.preferences().tile_zoom.is_none());
        reader.set_tile_zoom(FixedTileAxis::Rows, 25).unwrap();
        reader.fit_height().unwrap();
        assert!(reader.preferences().tile_zoom.is_none());
        assert_eq!(reader.preferences().zoom_overlap_v(), 40);
    }

    #[test]
    fn tile_zoom_renders_djvu_and_starts_at_the_saved_right_edge() {
        let path = crate::test_fixture("beacon-atlas.djvu");
        let mut reader = FixedReading::open(
            PAGE_HEIGHT,
            DocumentFormat::Djvu,
            &path,
            0,
            &[],
            View {
                right_to_left: true,
                ..View::default()
            },
            None,
            None,
            None,
        )
        .unwrap()
        .unwrap();
        reader.set_tile_zoom(FixedTileAxis::Columns, 30).unwrap();
        let (size, request) = reader.page_viewport().unwrap();
        assert!((request.scale * size.0 / WIDTH as f32 - 2.2).abs() < 0.001);
        assert!((request.x + request.scale * size.0 - WIDTH as f32).abs() < 0.01);
        assert!(reader.frame.pixels.iter().any(|pixel| *pixel < 255));
    }

    #[test]
    fn forced_ocr_reuses_only_the_chosen_language_and_keeps_legacy_english() {
        let pdf = Pdf::open(include_bytes!("../tests/fixtures/tilted-scan.pdf").to_vec()).unwrap();
        let mut reader = reading(pdf, View::default());
        let tmp = std::env::temp_dir().join(format!("reader-ocr-language-{}", std::process::id()));
        let mut words = reader.page_text(0).unwrap();
        words.words.truncate(1);
        words.lines.clear();
        words.text.truncate(words.words[0].bytes.end);
        reader.set_ocr_path(tmp.clone());
        reader.remember_ocr(0, "fra", words.clone()).unwrap();
        assert!(reader.cached_ocr_for(0, Some("eng")).is_none());
        assert!(reader.cached_ocr_for(0, Some("fra")).is_some());
        reader.forget_ocr();
        assert!(reader.cached_ocr_for(0, Some("eng")).is_none());
        assert_eq!(reader.cached_ocr_for(0, Some("fra")).unwrap(), words);
        fs::write(tmp.join("0.json"), serde_json::to_vec(&words).unwrap()).unwrap();
        assert!(reader.cached_ocr_for(0, Some("fra")).is_none());
        assert_eq!(reader.cached_ocr_for(0, Some("eng")).unwrap(), words);
        fs::remove_file(tmp.join("0.json")).unwrap();
        fs::remove_dir(tmp).unwrap();
    }

    #[test]
    fn passage_navigation_keeps_visible_words_and_reveals_cropped_rotated_regions() {
        let first = PdfTextRect {
            x0: 0.10,
            y0: 0.20,
            x1: 0.15,
            y1: 0.25,
        };
        let second = PdfTextRect {
            x0: 0.16,
            y0: 0.20,
            x1: 0.21,
            y1: 0.25,
        };
        let crop = PdfTextRect {
            x0: 0.08,
            y0: 0.10,
            x1: 0.93,
            y1: 0.90,
        };
        let target = FixedJump::regions(&[first, second]).unwrap();
        for (continuous, turns) in [(false, 0), (false, 1), (true, 0), (true, 3)] {
            let view = View {
                zoom: 4,
                continuous,
                width_fit: continuous,
                turns,
                crop: Some(crop),
                ..View::default()
            };
            let mut reader =
                FixedReading::with_source(FixedDocument::Pdf(striped_pdf(4).into()), 0, view)
                    .unwrap();
            reader.jump_to(1, Some(&target)).unwrap();
            assert_eq!(reader.page(), 1);
            assert_eq!(reader.preferences().crop, Some(crop));
            assert_eq!(reader.preferences().zoom, 4);
            for region in [first, second] {
                let (quad, clipped) = reader.projected_region(1, region).unwrap();
                assert_eq!(quad.bounds(), clipped);
            }
            let before = reader.preferences();
            reader.jump_to(1, Some(&target)).unwrap();
            assert_eq!(reader.preferences(), before);
            let outside = PdfTextRect {
                x0: 0.0,
                y0: 0.02,
                x1: 0.03,
                y1: 0.04,
            };
            assert!(
                reader
                    .jump_to(2, FixedJump::regions(&[outside]).as_ref())
                    .is_err()
            );
            assert_eq!(reader.page(), 1);
            assert_eq!(reader.preferences(), before);
            // The first word remains the anchor when the full passage is wider than the viewport.
            let distant = PdfTextRect {
                x0: 0.83,
                y0: 0.75,
                x1: 0.90,
                y1: 0.84,
            };
            reader
                .jump_to(2, FixedJump::regions(&[first, distant]).as_ref())
                .unwrap();
            let (quad, clipped) = reader.projected_region(2, first).unwrap();
            assert_eq!(quad.bounds(), clipped);
        }
    }

    #[test]
    fn continuous_position_fraction_round_trips_after_zoom_rotation_and_crop() {
        let crop = PdfTextRect {
            x0: 0.08,
            y0: 0.12,
            x1: 0.92,
            y1: 0.88,
        };
        let mut reader = reading(
            Pdf::open(striped_pdf_sized_bytes(1, 1200, 800)).unwrap(),
            View {
                continuous: true,
                turns: 1,
                zoom: 4,
                offset_y: -120.0,
                crop: Some(crop),
                ..View::default()
            },
        );
        let original = reader.history_page_fraction().unwrap();
        assert!(original > 0.0);

        reader.restore_history_page_fraction(0, 0.42).unwrap();

        let restored = reader.history_page_fraction().unwrap();
        assert!((restored - 0.42).abs() < 0.01, "restored {restored}");
    }

    #[test]
    fn following_an_xyz_link_positions_the_painted_target_in_paged_and_scrolling_views() {
        let content = "0 g 174 586 12 12 re f";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 800 400] /Annots [5 0 R] >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 6 0 R >>".to_owned(),
            "<< /Subtype /Link /Rect [30 30 70 70] /Dest [4 0 R /XYZ 180 592 null] >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
        ];
        let crop = PdfTextRect {
            x0: 0.05,
            y0: 0.10,
            x1: 0.95,
            y1: 0.90,
        };
        for (continuous, turns) in [(false, 0), (true, 0), (false, 1), (true, 3)] {
            let pdf = Pdf::open(crate::fixed::tests::pdf_objects(&objects)).unwrap();
            let link = &pdf.page_links(0).unwrap()[0];
            assert_eq!(link.target, PdfLinkTarget::Page(1));
            let preferences = View {
                zoom: 4,
                width_fit: continuous,
                continuous,
                turns,
                crop: Some(crop),
                ..View::default()
            };
            let mut reader =
                FixedReading::with_source(FixedDocument::Pdf(pdf.into()), 0, preferences).unwrap();
            reader
                .jump_to(1, link.destination_point.map(FixedJump::LinkPoint).as_ref())
                .unwrap();
            assert_eq!(reader.page(), 1);
            assert_eq!(reader.preferences().zoom, 4);
            assert_eq!(reader.preferences().crop, Some(crop));
            let visible = &reader.visible[0];
            let point = visible.request.page_to_viewport(visible.size).unwrap()
                * link.destination_point.unwrap();
            assert!((-0.5..f64::from(WIDTH)).contains(&point.x));
            assert!((-0.5..f64::from(PAGE_HEIGHT)).contains(&point.y));
            let pixel = point.y.round().max(0.0) as usize * WIDTH as usize
                + point.x.round().max(0.0) as usize;
            assert!(reader.frame.pixels[pixel] < 32);
        }
    }

    #[test]
    fn straightening_keeps_source_words_links_and_highlights_aligned_in_each_view() {
        let pdf = Pdf::open(include_bytes!("../tests/fixtures/tilted-scan.pdf").to_vec()).unwrap();
        let mut reader = reading(pdf, View::default());
        let original = reader.frame.pixels.clone();
        reader.set_straighten(5).unwrap();
        assert!(
            original == reader.frame.pixels,
            "8° is over the user's 5° limit"
        );
        reader.set_straighten(10).unwrap();
        assert!(original != reader.frame.pixels);
        let angle = |page: &VisiblePage| {
            let c = page.correction.as_coeffs();
            c[1].atan2(c[0]).to_degrees()
        };
        assert!(
            (angle(&reader.visible[0]) - 8.0).abs() < 1.0,
            "{}",
            angle(&reader.visible[0])
        );
        let words = reader.page_text(0).unwrap();
        let trail = words
            .words
            .iter()
            .find(|w| &words.text[w.bytes.clone()] == "Trail")
            .unwrap()
            .bounds;
        let link = match &reader.source {
            FixedDocument::Pdf(pdf) => pdf.page_links(0).unwrap().into_iter().next().unwrap(),
            _ => unreachable!(),
        };
        let verify = |reader: &FixedReading| {
            let point = reader.visible_rectangle(0, trail).unwrap().center();
            let word = reader
                .select_word(point.x as f32, point.y as f32)
                .unwrap()
                .ready()
                .unwrap();
            assert_eq!(word.text(), "Trail");
            assert_eq!(word.bounds().next(), Some(trail));
            let (quad, rect) = reader.projected_region(0, link.bounds).unwrap();
            let center = rect.center();
            assert_eq!(
                reader
                    .link_at(center.x as f32, center.y as f32)
                    .map(|link| link.target),
                Some(PdfLinkTarget::Page(1))
            );
            // A projected box corner is outside this rotated annotation parallelogram.
            let y = rect.y0.ceil() as usize + 1;
            let span = quad.row(y, WIDTH as usize);
            let x = if span.start as f64 - rect.x0 > 2.0 {
                rect.x0 + 0.5
            } else {
                rect.x1 - 1.0
            };
            assert_eq!(reader.link_at(x as f32, y as f32 + 0.5), None);
        };
        verify(&reader);
        reader.rotate().unwrap();
        verify(&reader);
        reader
            .restore_view(View {
                straighten_limit: 10,
                crop: Some(PdfTextRect {
                    x0: 0.04,
                    y0: 0.04,
                    x1: 0.96,
                    y1: 0.96,
                }),
                ..View::default()
            })
            .unwrap();
        verify(&reader);
        reader.set_continuous(true).unwrap();
        verify(&reader);
        assert_eq!(reader.visible.len(), 2);
        assert!((angle(&reader.visible[1]) + 8.0).abs() < 1.0);
        let prefs = reader.preferences();
        let restored: View = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(restored.straighten_limit, 10);
        let count = reader.deskew_cache.angles_count();
        reader.set_straighten(0).unwrap();
        assert_eq!(reader.deskew_cache.angles_count(), count);
        reader.restore_view(View::default()).unwrap();
        assert!(reader.frame.pixels == original);
    }

    #[test]
    #[ignore = "PDF two-page spreads are not a KOReader feature (readerpaging.lua at the pinned commit has no dual-page mode); Reader offers spreads for comics only. Decided 2026-12-16, docs/baseline-2026-12-14.md."]
    fn facing_spread_hit_testing_routes_selection_and_links_to_touched_page() {
        let content = |text: &str| format!("BT /F1 24 Tf 100 700 Td ({text}) Tj ET");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Resources << /Font << /F1 8 0 R >> >> /Contents 9 0 R >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Resources << /Font << /F1 8 0 R >> >> /Contents 7 0 R /Annots [6 0 R] >>".to_owned(),
            "<< /Subtype /Link /Rect [40 40 140 100] /Dest [3 0 R /Fit] >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content("Second").len(),
                content("Second")
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content("First").len(),
                content("First")
            ),
        ];
        let pdf = Pdf::open(crate::fixed::tests::pdf_objects(&objects)).unwrap();
        let mut reader =
            FixedReading::with_source(FixedDocument::Pdf(pdf.into()), 1, View::default()).unwrap();
        reader.set_spread(true).unwrap();
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);

        let first_text = reader.page_text(1).unwrap();
        let first_word = first_text
            .words
            .iter()
            .find(|word| &first_text.text[word.bytes.clone()] == "First")
            .unwrap();
        let first_center = reader
            .visible_rectangle(1, first_word.bounds)
            .unwrap()
            .center();
        let mut selection = reader
            .select_word(first_center.x as f32, first_center.y as f32)
            .unwrap()
            .ready()
            .unwrap();

        let text = reader.page_text(2).unwrap();
        let word = text
            .words
            .iter()
            .find(|word| &text.text[word.bytes.clone()] == "Second")
            .unwrap();
        let word_center = reader.visible_rectangle(2, word.bounds).unwrap().center();
        assert!(reader.extend_selection(
            &mut selection,
            word_center.x as f32,
            word_center.y as f32
        ));
        assert_eq!(selection.text(), "First\nSecond");

        let link = reader.page_links(2).into_iter().next().unwrap();
        let link_center = reader.visible_rectangle(2, link.bounds).unwrap().center();
        assert_eq!(
            reader
                .link_at(link_center.x as f32, link_center.y as f32)
                .map(|link| link.target),
            Some(PdfLinkTarget::Page(0))
        );
    }

    #[test]
    fn continuous_composites_adjacent_pages_and_projects_each_page_overlay() {
        let mut reader = reading(
            striped_pdf(4),
            View {
                width_fit: true,
                continuous: true,
                ..View::default()
            },
        );
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [0, 1]);
        let divider = reader.visible[0].rows.end;
        assert_eq!(reader.visible[1].rows.start, divider);
        let pixel = |y: u32| reader.frame.pixels[(y * WIDTH + WIDTH / 2) as usize];
        assert!(pixel(divider - 12) < pixel(divider + 12));
        assert_eq!(reader.page_at(divider as f32 - 1.0), Some(0));
        assert_eq!(reader.page_at(divider as f32), Some(1));
        let second = reader
            .visible_rectangle(
                1,
                PdfTextRect {
                    x0: 0.1,
                    y0: 0.0,
                    x1: 0.9,
                    y1: 1.0,
                },
            )
            .unwrap();
        assert_eq!(second.y0, f64::from(divider));
        assert!(second.y1 <= f64::from(PAGE_HEIGHT));
        let text = reader.page_text(1).unwrap();
        let word = reader
            .visible_rectangle(1, text.words[0].bounds)
            .unwrap()
            .center();
        let selection = reader
            .select_word(word.x as f32, word.y as f32)
            .unwrap()
            .ready()
            .unwrap();
        assert_eq!(selection.page(), 1);
        assert_eq!(selection.text(), "Second");
        assert_eq!(
            reader
                .link_at(word.x as f32, word.y as f32)
                .map(|link| link.target),
            Some(PdfLinkTarget::Page(0))
        );

        let now = Instant::now();
        reader.turns.next_refresh = now + PAGE_REFRESH_GAP;
        reader.pending_scroll = (0.0, -(divider as f32 + 30.0));
        assert!(!reader.tick(now).unwrap());
        assert_eq!(reader.deadline(), Some(now + PAGE_REFRESH_GAP));
        assert!(reader.tick(now + PAGE_REFRESH_GAP).unwrap());
        assert_eq!(reader.page(), 1);
        assert_eq!(reader.preferences().offset_y, -30.0);
        assert_eq!(reader.page_at(0.0), Some(1));
    }

    #[test]
    fn automatic_turn_scrolls_a_signed_fraction_of_the_pdf_viewport() {
        let mut reader = reading(
            striped_pdf(6),
            View {
                width_fit: true,
                continuous: true,
                ..View::default()
            },
        );
        let start = reader.preferences().offset_y;
        reader.turns.next_refresh = Instant::now();
        assert!(reader.automatic_turn(5).unwrap());
        let middle = reader.preferences().offset_y;
        assert!(middle < start);
        reader.turns.next_refresh = Instant::now();
        assert!(reader.automatic_turn(-5).unwrap());
        assert!(reader.preferences().offset_y > middle);
    }

    #[test]
    fn automatic_turn_pans_zoomed_fixed_pages_with_koreader_overlap_and_edge_turns() {
        let mut reader = reading(
            striped_pdf(3),
            View {
                height_fit: true,
                ..View::default()
            },
        );
        let initial = reader.preferences().offset_x;

        assert!(reader.automatic_turn(5).unwrap());
        assert_eq!(reader.page(), 0);
        assert!((reader.preferences().offset_x - (initial - WIDTH as f32 * 0.3)).abs() < 1.0);

        assert!(reader.automatic_turn(-5).unwrap());
        assert_eq!(reader.page(), 0);
        assert!((reader.preferences().offset_x - initial).abs() < 1.0);

        assert!(reader.automatic_turn(5).unwrap());
        assert_eq!(reader.page(), 0);
        assert!(reader.automatic_turn(5).unwrap());
        assert_eq!(reader.page(), 0);
        let right_edge = ((view_metrics((120.0, 80.0), &reader.view, reader.frame_size()).width
            - WIDTH as f32)
            / 2.0)
            .max(0.0);
        assert!((reader.preferences().offset_x + right_edge).abs() < 1.0);

        assert!(reader.automatic_turn(5).unwrap());
        assert_eq!(reader.page(), 1);
        assert!((reader.preferences().offset_x - right_edge).abs() < 1.0);
    }

    #[test]
    fn a_new_tall_page_starts_at_its_top_like_koreader_not_its_centre() {
        let mut reader = reading(
            Pdf::open(striped_pdf_sized_bytes(2, 80, 200)).unwrap(),
            View {
                width_fit: true,
                ..View::default()
            },
        );
        assert_eq!(reader.preferences().offset_y, 0.0);
        reader.start_at_reading_edge().unwrap();
        let metrics = view_metrics((80.0, 200.0), &reader.view, reader.frame_size());
        let top = ((metrics.height - reader.frame.height as f32) / 2.0).max(0.0);
        assert!(top > 0.0);
        assert_eq!(reader.preferences().offset_y, top);
        // The first turn moves down the same page; the page edge stays the start.
        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageForward).unwrap());
        assert_eq!(reader.page(), 0);
        assert!(reader.preferences().offset_y < top);

        let mut right_to_left = reading(
            Pdf::open(striped_pdf_sized_bytes(1, 200, 80)).unwrap(),
            View {
                height_fit: true,
                right_to_left: true,
                ..View::default()
            },
        );
        right_to_left.start_at_reading_edge().unwrap();
        assert!(right_to_left.preferences().offset_x < 0.0);
    }

    fn top_block_pdf() -> Vec<u8> {
        let stream = "0 g 100 500 200 200 re f\n";
        crate::fixed::tests::pdf_objects(&[
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 800] >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_owned(),
            format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        ])
    }

    #[test]
    fn content_zoom_jump_outside_the_trim_opens_the_page_instead_of_refusing() {
        let mut reader = reading(
            Pdf::open(top_block_pdf()).unwrap(),
            View {
                content_fit: Some(FixedContentFit::Width),
                zoom_fit_axis: Some(FixedContentFit::Width),
                ..View::default()
            },
        );
        reader.jump(0).unwrap();
        let crop = reader.preferences().crop.unwrap();
        let outside = PdfTextRect {
            x0: 0.8,
            y0: 0.85,
            x1: 0.9,
            y1: 0.9,
        };
        assert!(outside.x0 >= crop.x1 && outside.y0 >= crop.y1);
        assert!(reader.visible_rectangle(0, outside).is_none());
        reader
            .jump_to(0, Some(&FixedJump::Regions(vec![outside])))
            .unwrap();
        assert_eq!(reader.page(), 0);
        let metrics = view_metrics((600.0, 800.0), &reader.view, reader.frame_size());
        let top = ((metrics.height - reader.frame.height as f32) / 2.0).max(0.0);
        assert_eq!(reader.preferences().offset_y, top);
    }

    #[test]
    fn manual_zoom_replaces_a_content_fit_and_keeps_its_axis() {
        let mut reader = reading(
            Pdf::open(top_block_pdf()).unwrap(),
            View {
                content_fit: Some(FixedContentFit::Height),
                ..View::default()
            },
        );
        assert!(reader.set_zoom_factor_hundredths(200).unwrap());
        let view = reader.preferences();
        assert!(view.manual_zoom);
        assert_eq!(view.content_fit, None);
        assert_eq!(view.zoom_fit_axis, Some(FixedContentFit::Height));
    }

    #[test]
    fn selection_lines_join_like_koreader_and_drop_line_end_hyphens() {
        assert_eq!(
            joined_selection_lines("robust adver-\nsarial training\nis fast"),
            "robust adversarial training is fast"
        );
        assert_eq!(joined_selection_lines("soft\u{ad}\nhyphen"), "softhyphen");
        assert_eq!(joined_selection_lines("one line"), "one line");
    }

    #[test]
    fn paged_zoom_modes_are_named_like_koreader() {
        let label = |view: View| {
            reading(
                Pdf::open(striped_pdf_sized_bytes(1, 80, 200)).unwrap(),
                view,
            )
            .paged_zoom_label()
        };
        assert_eq!(
            label(View::default()),
            Some("Zoom to fit page works best with page view.")
        );
        assert_eq!(
            label(View {
                width_fit: true,
                ..View::default()
            }),
            None
        );
        assert_eq!(
            label(View {
                content_fit: Some(FixedContentFit::Width),
                ..View::default()
            }),
            None
        );
        assert_eq!(
            label(View {
                content_fit: Some(FixedContentFit::Height),
                ..View::default()
            }),
            Some("Zoom to fit content height works best with page view.")
        );
    }

    #[test]
    fn continuous_page_turns_keep_koreaders_small_overlap() {
        let reader = reading(
            Pdf::open(striped_pdf_sized_bytes(2, 80, 200)).unwrap(),
            View {
                continuous: true,
                width_fit: true,
                ..View::default()
            },
        );
        let short = reader.frame.width.min(reader.frame.height) as f32;
        let overlap = (30.0 * short / 600.0).ceil();
        assert_eq!(
            reader.continuous_page_step(),
            reader.frame.height as f32 - overlap
        );
        // On the Oasis 3 (1264 px short side) the overlap is 64 px, not 10%.
        assert_eq!((30.0_f32 * 1264.0 / 600.0).ceil(), 64.0);
    }

    #[test]
    fn manual_fixed_page_turns_pan_to_page_edges_before_changing_pages() {
        let mut reader = reading(
            Pdf::open(striped_pdf_sized_bytes(3, 200, 80)).unwrap(),
            View {
                height_fit: true,
                ..View::default()
            },
        );
        let turn = |reader: &mut FixedReading, input| {
            reader.turns.next_refresh = Instant::now();
            reader.input(input).unwrap()
        };

        assert!(turn(&mut reader, Input::PageForward));
        assert_eq!(reader.page(), 0);
        let first_pan = reader.preferences().offset_x;
        assert!(first_pan < 0.0);

        assert!(turn(&mut reader, Input::PageForward));
        assert_eq!(reader.page(), 0);
        let right_edge = reader.preferences().offset_x;
        assert!(right_edge < first_pan);

        assert!(turn(&mut reader, Input::PageForward));
        assert_eq!(reader.page(), 1);
        assert!(reader.preferences().offset_x > 0.0);

        assert!(turn(&mut reader, Input::PageBack));
        assert_eq!(reader.page(), 0);
        assert!((reader.preferences().offset_x - right_edge).abs() < 1.0);

        reader.jump(2).unwrap();
        let metrics = view_metrics((200.0, 80.0), &reader.view, reader.frame_size());
        let edge = ((metrics.width - WIDTH as f32) / 2.0).max(0.0);
        reader
            .present(
                2,
                View {
                    offset_x: -edge,
                    ..reader.preferences()
                },
            )
            .unwrap();
        let final_view = reader.preferences();
        assert!(!turn(&mut reader, Input::PageForward));
        assert_eq!(reader.page(), 2);
        assert_eq!(reader.preferences(), final_view);
    }

    #[test]
    fn automatic_turn_uses_configured_horizontal_overlap_percentages() {
        let mut distances = Vec::new();
        for overlap in [0, 40, 90] {
            let mut reader = reading(
                Pdf::open(striped_pdf_sized_bytes(2, 200, 80)).unwrap(),
                View {
                    height_fit: true,
                    ..View::default()
                },
            );
            reader
                .set_auto_turn_pan(Some(overlap), Some(40), None, None)
                .unwrap();
            let start = reader.preferences().offset_x;
            assert!(reader.automatic_turn(5).unwrap());
            distances.push((reader.preferences().offset_x - start).abs());
        }

        assert!((distances[0] - WIDTH as f32 * 0.5).abs() < 1.0);
        assert!((distances[1] - WIDTH as f32 * 0.3).abs() < 1.0);
        assert!((distances[2] - WIDTH as f32 * 0.05).abs() < 1.0);
        assert!(distances[0] > distances[1] && distances[1] > distances[2]);
    }

    #[test]
    fn automatic_turn_uses_vertical_overlap_on_the_vertical_screen_axis() {
        let mut distances = Vec::new();
        for overlap in [0, 40, 90] {
            let mut reader = reading(
                Pdf::open(striped_pdf_sized_bytes(2, 80, 240)).unwrap(),
                View {
                    width_fit: true,
                    ..View::default()
                },
            );
            reader
                .set_auto_turn_pan(Some(0), Some(overlap), None, None)
                .unwrap();
            let start = reader.preferences().offset_y;
            assert!(reader.automatic_turn(5).unwrap());
            distances.push((reader.preferences().offset_y - start).abs());
        }

        assert!((distances[0] - PAGE_HEIGHT as f32 * 0.5).abs() < 1.0);
        assert!((distances[1] - PAGE_HEIGHT as f32 * 0.3).abs() < 1.0);
        assert!((distances[2] - PAGE_HEIGHT as f32 * 0.05).abs() < 1.0);
        assert!(distances[0] > distances[1] && distances[1] > distances[2]);
    }

    #[test]
    fn automatic_turn_reads_vertical_first_and_keeps_overlap_on_screen_axes() {
        let mut reader = reading(
            Pdf::open(striped_pdf_sized_bytes(2, 120, 240)).unwrap(),
            View {
                zoom: 4,
                ..View::default()
            },
        );
        reader
            .set_auto_turn_pan(Some(0), Some(90), Some(true), Some(false))
            .unwrap();
        let before = reader.preferences();
        assert!(reader.automatic_turn(5).unwrap());
        let after = reader.preferences();

        assert_eq!(after.offset_x, before.offset_x);
        assert!((after.offset_y - before.offset_y).abs() < PAGE_HEIGHT as f32 * 0.06);
        assert!(after.offset_y < before.offset_y);
    }

    #[test]
    fn automatic_turn_can_read_a_tall_fixed_page_from_bottom_to_top() {
        let mut reader = reading(
            Pdf::open(striped_pdf_sized_bytes(2, 80, 240)).unwrap(),
            View {
                width_fit: true,
                ..View::default()
            },
        );
        reader
            .set_auto_turn_pan(None, None, None, Some(true))
            .unwrap();
        let bottom = reader.preferences().offset_y;
        assert!(bottom < 0.0);
        assert!(reader.automatic_turn(5).unwrap());
        assert!(reader.preferences().offset_y > bottom);
    }

    #[test]
    fn automatic_turn_respects_fixed_page_reading_direction() {
        let mut reader = reading(
            striped_pdf(2),
            View {
                height_fit: true,
                right_to_left: true,
                ..View::default()
            },
        );
        assert!(reader.automatic_turn(5).unwrap());
        assert_eq!(reader.page(), 0);
        assert!(reader.preferences().offset_x > 0.0);
    }

    #[test]
    fn automatic_turn_scrolls_down_a_tall_fixed_page_before_turning() {
        let pdf = Pdf::open(striped_pdf_sized_bytes(3, 80, 120)).unwrap();
        let mut reader = reading(
            pdf,
            View {
                width_fit: true,
                ..View::default()
            },
        );
        let metrics = view_metrics((80.0, 120.0), &reader.view, reader.frame_size());
        let bottom_offset = (metrics.height - reader.frame.height as f32) / 2.0;
        assert!(bottom_offset > 0.0);

        assert!(reader.automatic_turn(5).unwrap());
        assert_eq!(reader.page(), 0);
        assert!((reader.preferences().offset_y + bottom_offset).abs() < 1.0);

        assert!(reader.automatic_turn(5).unwrap());
        assert_eq!(reader.page(), 1);
        assert!((reader.preferences().offset_y - bottom_offset).abs() < 1.0);
    }

    #[test]
    fn continuous_page_gap_preserves_transformed_selection_and_empty_hits() {
        let mut reader = reading(
            striped_pdf(4),
            View {
                width_fit: true,
                continuous: true,
                ..View::default()
            },
        );
        let divider = reader.visible[0].rows.end;
        let text = reader.page_text(1).unwrap();
        let bounds = text.words[0].bounds;
        let word_before = reader.visible_rectangle(1, bounds).unwrap().center();

        reader.set_continuous_gap(48).unwrap();
        assert_eq!(reader.page(), 0);
        assert_eq!(reader.visible[0].rows.end, divider);
        assert_eq!(reader.visible[1].rows.start, divider + 48);
        let gap = (divider * WIDTH) as usize..((divider + 48) * WIDTH) as usize;
        assert!(reader.frame.pixels[gap].iter().all(|&tone| tone == 255));
        assert_eq!(reader.page_at((divider + 12) as f32), None);
        assert!(
            reader
                .link_at(word_before.x as f32, (divider + 12) as f32)
                .is_none()
        );
        assert!(
            reader
                .select_word(word_before.x as f32, (divider + 12) as f32)
                .unwrap()
                .ready()
                .is_none()
        );
        let word = reader.visible_rectangle(1, bounds).unwrap().center();
        assert_eq!(word.x, word_before.x);
        assert_eq!(word.y - word_before.y, 48.0);
        let chosen = reader
            .select_word(word.x as f32, word.y as f32)
            .unwrap()
            .ready()
            .unwrap();
        assert_eq!(chosen.text(), "Second");
        assert_eq!(
            reader
                .link_at(word.x as f32, word.y as f32)
                .map(|link| link.target),
            Some(PdfLinkTarget::Page(0))
        );

        // A viewport whose origin falls inside a gap starts the next page below it.
        let in_gap = View {
            offset_y: -((divider + 12) as f32),
            ..reader.preferences()
        };
        reader.present(0, in_gap).unwrap();
        assert_eq!(reader.page(), 0);
        assert_eq!(reader.visible[0].rows.start, 36);
        assert_eq!(reader.page_at(35.0), None);
        assert_eq!(reader.page_at(36.0), Some(1));
        reader.set_zoom(1).unwrap();
        assert_eq!(reader.visible[0].rows.start, 36);
        assert_eq!(reader.page_at(36.0), Some(1));

        reader.jump(reader.count() - 1).unwrap();
        assert_eq!(reader.visible.last().unwrap().rows.end, PAGE_HEIGHT);
        assert!(reader.set_continuous_gap(MAX_CONTINUOUS_GAP + 1).is_err());
        assert_eq!(reader.preferences().continuous_gap, 48);
        reader.set_continuous(false).unwrap();
        reader.set_continuous(true).unwrap();
        assert_eq!(reader.preferences().continuous_gap, 48);
    }

    #[test]
    fn continuous_clamps_document_bottom_and_toggles_back_to_paged_with_crop() {
        let pdf = striped_pdf(3);
        let crop = PdfTextRect {
            x0: 0.05,
            y0: 0.15,
            x1: 0.95,
            y1: 0.85,
        };
        let view = View {
            width_fit: true,
            continuous: true,
            crop: Some(crop),
            ..View::default()
        };
        let mut reader = reading(pdf, view);
        let end = reader.count() - 1;
        reader
            .present(
                end,
                View {
                    offset_y: -800.0,
                    ..view
                },
            )
            .unwrap();
        assert_eq!(reader.visible.last().unwrap().rows.end, PAGE_HEIGHT);
        assert_eq!(reader.visible.last().unwrap().index, end);
        assert!(reader.page() < end);
        let saved = reader.preferences();
        let roundtrip: View = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(saved, roundtrip);
        reader.set_continuous(false).unwrap();
        assert!(!reader.is_continuous());
        assert!(reader.preferences().width_fit);
        assert_eq!(reader.preferences().crop, Some(crop));
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [reader.page()]);
    }

    #[test]
    fn thumbnail_is_bounded_and_keeps_the_page_aspect_ratio() {
        let mut reader = reading(striped_pdf(2), View::default());
        let thumbnail = reader.thumbnail(1).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (220, 300));
        assert_eq!(thumbnail.pixels.len(), 220 * 300);
        assert_eq!(thumbnail.pixels[0], 255);
        assert!(thumbnail.pixels[150 * 220 + 110] < 128);
        assert!(reader.thumbnail(2).is_err());
        reader.rotate().unwrap();
        let rotated = reader.thumbnail(1).unwrap();
        assert_ne!(rotated.pixels, thumbnail.pixels);
    }

    #[test]
    fn fit_height_pans_landscape_pages_and_round_trips_the_saved_view() {
        let mut reader = reading(striped_pdf(3), View::default());
        let (size, whole_page) = reader.page_viewport().unwrap();
        reader.fit_height().unwrap();
        let (_, fit_height) = reader.page_viewport().unwrap();
        assert!(fit_height.scale > whole_page.scale);
        assert!((size.1 * fit_height.scale - PAGE_HEIGHT as f32).abs() < 0.01);
        assert!(size.0 * fit_height.scale > WIDTH as f32);

        let swipe = |reader: &mut FixedReading, dx, dy| {
            reader
                .input(Input::Swipe {
                    dx,
                    dy,
                    start_y: PAGE_HEIGHT as f32 / 2.0,
                })
                .unwrap()
        };
        assert!(swipe(&mut reader, 10_000.0, 10.0));
        let positive = reader.preferences().offset_x;
        assert!(positive > 0.0);
        assert_eq!(reader.page(), 0);
        assert!(reader.preferences().offset_y.abs() < 0.01);
        assert!(swipe(&mut reader, -10_000.0, -10.0));
        assert_eq!(reader.preferences().offset_x, -positive);
        assert_eq!(reader.page(), 0);

        let saved = reader.preferences();
        let roundtrip: View = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(roundtrip.height_fit && !roundtrip.width_fit);
        assert_eq!(saved, roundtrip);
        assert_eq!(reader.start_crop().unwrap(), saved);
        assert!(!reader.preferences().height_fit);
        reader.restore_view(roundtrip).unwrap();
        assert_eq!(reader.preferences(), saved);
        reader.turns.next_refresh = Instant::now();
        assert!(swipe(&mut reader, 2.0, -100.0));
        assert_eq!(reader.page(), 1);
        let page_metrics = view_metrics(size, &reader.view, FrameSize::portrait(PAGE_HEIGHT));
        let page_start = ((page_metrics.width - WIDTH as f32) / 2.0).max(0.0);
        assert!((reader.preferences().offset_x - page_start).abs() < 1.0);

        assert!(reader.zoom(1).unwrap());
        assert_eq!(
            reader.page_viewport().unwrap().1.scale,
            fit_height.scale * ZOOM[1]
        );
        reader.fit(true).unwrap();
        assert!(reader.preferences().width_fit && !reader.preferences().height_fit);
        reader.fit(false).unwrap();
        assert!(!reader.preferences().width_fit && !reader.preferences().height_fit);
        reader.set_continuous(true).unwrap();
        assert!(reader.is_continuous());
        // KOReader keeps scroll mode when zooming to page height and only warns that
        // it "works best with page view" (readerzooming.lua `setZoomMode`).
        reader.fit_height().unwrap();
        assert!(reader.is_continuous());
        assert!(reader.preferences().height_fit);
    }

    #[test]
    fn zoom_target_and_fit_axis_change_independently() {
        let mut reader = reading(striped_pdf(3), View::default());
        reader.fit(true).unwrap();
        assert!(reader.preferences().width_fit);

        reader.set_content_fit_target(true).unwrap();
        assert_eq!(
            reader.preferences().content_fit,
            Some(FixedContentFit::Width)
        );
        assert!(!reader.preferences().width_fit);

        reader.set_fit_axis(FixedContentFit::Height).unwrap();
        assert_eq!(
            reader.preferences().content_fit,
            Some(FixedContentFit::Height)
        );
        reader.set_content_fit_target(false).unwrap();
        let preferences = reader.preferences();
        assert!(preferences.content_fit.is_none());
        assert!(preferences.height_fit);
        assert!(!preferences.width_fit);

        let round_trip: View =
            serde_json::from_slice(&serde_json::to_vec(&preferences).unwrap()).unwrap();
        assert_eq!(round_trip, preferences);
    }

    #[test]
    fn ordered_dither_quantizes_every_tone_and_preserves_its_tile_average() {
        for gray in 0..=255 {
            let values = (0..4)
                .flat_map(|y| (0..4).map(move |x| ordered_gray(gray, x, y)))
                .collect::<Vec<_>>();
            assert!(values.iter().all(|tone| tone % 17 == 0));
            let total = values.iter().map(|&tone| i32::from(tone)).sum::<i32>();
            assert!((total - 16 * i32::from(gray)).abs() <= 8);
            assert_eq!(ordered_gray(gray, 0, 0), ordered_gray(gray, 4, 8));
        }
    }

    #[test]
    fn dither_and_scan_white_only_adjust_displayed_rows_without_changing_geometry() {
        let mut reader = reading(striped_pdf(2), View::default());
        let page = reader.page();
        let source = reader.frame.pixels.clone();
        let original_viewport = reader.page_viewport().unwrap();
        assert_eq!(scale_scan_white(0, 220), 0);
        assert_eq!(scale_scan_white(220, 220), 220);
        assert_eq!(scale_scan_white(255, 220), 255);
        assert_eq!(scale_scan_white(155, 220), 155);
        assert_eq!(scale_scan_white(0, 0), 0);
        assert_eq!(scale_scan_white(1, 0), 255);
        reader.set_scan_white_level(Some(u8::MAX)).unwrap();
        assert_eq!(reader.preferences().scan_white_level, None);
        reader.set_scan_white_level(Some(0)).unwrap();

        // The stripes are 25 and 51: 51 turns white while 25 stays a mid-tone for dithering.
        reader.set_scan_white_level(Some(40)).unwrap();
        let lighter = reader.display_frame(0..PAGE_HEIGHT).pixels;
        assert!(
            lighter
                .iter()
                .zip(&source)
                .any(|(&pixel, &original)| pixel > original)
        );
        assert!(
            lighter
                .iter()
                .zip(&source)
                .all(|(&pixel, &original)| pixel >= original)
        );
        reader.set_dither(true);
        let row = PAGE_HEIGHT / 2 + 1;
        let range = (row * WIDTH) as usize..((row + 1) * WIDTH) as usize;
        let partial = reader.display_frame(row..row + 1).pixels;
        let full = reader.display_frame(0..PAGE_HEIGHT).pixels;
        assert_ne!(&full[range.clone()], &lighter[range.clone()]);
        assert!(full[range.clone()].iter().all(|tone| tone % 17 == 0));
        assert_eq!(&partial[range.clone()], &full[range.clone()]);
        assert_eq!(&partial[..range.start], &source[..range.start]);
        assert_eq!(&partial[range.end..], &source[range.end..]);
        assert_eq!(reader.page(), page);
        let viewport = reader.page_viewport().unwrap();
        assert_eq!(viewport.0, original_viewport.0);
        assert_eq!(viewport.1.y, original_viewport.1.y);
        assert_eq!(viewport.1.scale, original_viewport.1.scale);
        assert_eq!(reader.frame.pixels, source);

        reader.fit(true).unwrap();
        let saved: View =
            serde_json::from_slice(&serde_json::to_vec(&reader.preferences()).unwrap()).unwrap();
        assert!(saved.dither);
        assert_eq!(saved.scan_white_level, Some(40));
        reader.set_dither(false);
        reader.set_scan_white_level(None).unwrap();
        assert_eq!(
            reader.display_frame(0..PAGE_HEIGHT).pixels,
            reader.frame.pixels
        );
    }

    #[test]
    fn dewatermark_uses_an_automatic_white_threshold_and_preserves_source_geometry() {
        let mut reader = reading(striped_pdf(2), View::default());
        let width = reader.frame.width as usize;
        let height = reader.frame.height as usize;
        let count = width * height;
        let mut source = vec![220; count];
        source[..count / 10].fill(30);
        source[count / 10..count / 5].fill(120);
        reader.frame.pixels.clone_from(&source);
        let expected_threshold = crate::scan_dewatermark::threshold(&source, None).unwrap();
        assert!((120..220).contains(&expected_threshold));

        let viewport = reader.page_viewport().unwrap();
        reader.set_dewatermark(true).unwrap();
        let cleaned = reader.display_frame(0..height as u32);
        assert!(cleaned.pixels[..count / 10].iter().all(|&tone| tone == 30));
        assert!(
            cleaned.pixels[count / 10..count / 5]
                .iter()
                .all(|&tone| tone == 120)
        );
        assert!(cleaned.pixels[count / 5..].iter().all(|&tone| tone == 255));
        assert_eq!(reader.frame.pixels, source);
        let restored_viewport = reader.page_viewport().unwrap();
        assert_eq!(restored_viewport.0, viewport.0);
        assert_eq!(restored_viewport.1.x, viewport.1.x);
        assert_eq!(restored_viewport.1.y, viewport.1.y);
        assert_eq!(restored_viewport.1.scale, viewport.1.scale);
        let saved: View =
            serde_json::from_slice(&serde_json::to_vec(&reader.preferences()).unwrap()).unwrap();
        assert!(saved.dewatermark);

        // The stock UI makes Dewatermark unavailable while a manual white
        // threshold is selected. The stored toggle returns when 255 is restored.
        reader.set_scan_white_level(Some(100)).unwrap();
        let manually_cleaned = reader.display_frame(0..height as u32);
        assert!(
            manually_cleaned.pixels[count / 10..count / 5]
                .iter()
                .all(|&tone| tone == 255)
        );
        reader.set_scan_white_level(None).unwrap();
        assert_ne!(reader.display_frame(0..height as u32).pixels, source);
        reader.set_dewatermark(false).unwrap();
        assert_eq!(reader.display_frame(0..height as u32).pixels, source);
        assert_eq!(reader.page(), 0);
        assert_eq!(reader.frame.pixels.len(), width * height);
    }

    #[test]
    fn scan_gamma_matches_pinned_mupdf_ramp() {
        let source = [
            0, 17, 33, 51, 68, 85, 102, 119, 135, 153, 170, 187, 204, 221, 238, 255,
        ];
        let stock = [
            (
                8,
                [
                    0, 29, 49, 70, 88, 105, 122, 138, 153, 169, 184, 198, 213, 227, 241, 255,
                ],
            ),
            (10, source),
            (
                15,
                [
                    0, 4, 11, 22, 35, 49, 64, 81, 98, 118, 138, 160, 182, 205, 229, 255,
                ],
            ),
            (
                20,
                [
                    0, 1, 4, 10, 18, 28, 40, 55, 71, 91, 113, 137, 163, 191, 222, 255,
                ],
            ),
            (
                23,
                [
                    0, 0, 2, 6, 12, 20, 30, 44, 59, 78, 100, 124, 152, 183, 217, 255,
                ],
            ),
            (
                40,
                [0, 0, 0, 0, 1, 3, 6, 12, 20, 33, 50, 73, 104, 143, 193, 255],
            ),
            (
                60,
                [0, 0, 0, 0, 0, 0, 1, 2, 5, 11, 22, 39, 66, 108, 168, 255],
            ),
            (100, [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 4, 11, 27, 60, 127, 255]),
            (500, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 255]),
        ];
        for (gamma, expected) in stock {
            let found = scan_gamma_table(gamma);
            assert_eq!(
                source.map(|tone| found[usize::from(tone)]),
                expected,
                "gamma {gamma}"
            );
        }
    }

    fn scan_word_point(reading: &FixedReading) -> Point {
        let text = reading.page_text(0).unwrap();
        text.words
            .iter()
            .find_map(|word| {
                reading
                    .visible_rectangle(0, word.bounds)
                    .map(|rect| rect.center())
            })
            .expect("authored page contains visible words")
    }

    fn scan_word(reading: &FixedReading, point: Point) -> (String, Option<Rect>) {
        let WordAtTouch::Ready(Some(word)) =
            reading.select_word(point.x as f32, point.y as f32).unwrap()
        else {
            panic!("Expected a word at its original source coordinates");
        };
        (word.text().to_owned(), reading.selection_bounds(&word))
    }

    #[test]
    fn scan_gamma_repaints_pdf_without_changing_selection_geometry() {
        let mut reader = reading(
            Pdf::open(crate::fixed::tests::document()).unwrap(),
            View::default(),
        );
        let original = reader.frame.pixels.clone();
        let viewport = reader.page_viewport();
        let point = scan_word_point(&reader);
        let original_selection = scan_word(&reader, point);
        reader.set_scan_gamma(23).unwrap();
        assert!(!reader.scan_contrast());
        assert_eq!(reader.preferences().scan_gamma_tenths, Some(23));
        assert_ne!(reader.display_frame(0..PAGE_HEIGHT).pixels, original);
        assert_eq!(reader.frame.pixels, original);
        assert_eq!(reader.page_viewport(), viewport);
        assert_eq!(scan_word(&reader, point), original_selection);
        reader.set_scan_white_level(Some(220)).unwrap();
        reader.set_dither(true);
        assert_eq!(scan_word(&reader, point), original_selection);
        assert!(reader.set_scan_gamma(7).is_err());
        assert!(reader.set_scan_gamma(501).is_err());
        assert_eq!(reader.preferences().scan_gamma_tenths, Some(23));
        reader.set_scan_contrast(true).unwrap();
        assert!(reader.scan_contrast());
        assert_eq!(reader.preferences().scan_gamma_tenths, None);
        reader.set_scan_white_level(None).unwrap();
        reader.set_dither(false);
        reader.set_scan_gamma(10).unwrap();
        assert_eq!(reader.display_frame(0..PAGE_HEIGHT).pixels, original);
    }

    #[test]
    fn scan_gamma_discards_djvu_defaults_and_preserves_adaptive_contrast_and_geometry() {
        let inherited = crate::document_defaults::FixedDefaults::from_view(View {
            scan_gamma_tenths: Some(23),
            ..View::default()
        })
        .apply(View::default());
        assert_eq!(inherited.scan_gamma_tenths, Some(23));
        let djvu = Djvu::open(crate::djvu::tests::grayscale_document()).unwrap();
        let mut reader =
            FixedReading::with_source(FixedDocument::Djvu(Box::new(djvu)), 0, inherited).unwrap();
        let original = reader.frame.pixels.clone();
        let viewport = reader.page_viewport();
        let point = scan_word_point(&reader);
        let original_selection = scan_word(&reader, point);
        assert!(reader.supports_scan_contrast());
        assert!(!reader.supports_scan_gamma());
        assert_eq!(reader.preferences().scan_gamma_tenths, None);
        assert_eq!(reader.display_frame(0..PAGE_HEIGHT).pixels, original);

        let legacy: View = serde_json::from_str(r#"{"scan_contrast":true}"#).unwrap();
        reader.restore_view(legacy).unwrap();
        assert!(reader.scan_contrast());
        assert_ne!(reader.display_frame(0..PAGE_HEIGHT).pixels, original);
        for value in [10, 23] {
            assert!(reader.set_scan_gamma(value).is_err());
            assert!(reader.scan_contrast());
            assert_eq!(reader.preferences().scan_gamma_tenths, None);
        }
        assert_eq!(reader.page_viewport(), viewport);
        assert_eq!(scan_word(&reader, point), original_selection);
        reader.set_scan_contrast(false).unwrap();
        assert_eq!(reader.display_frame(0..PAGE_HEIGHT).pixels, original);
    }

    #[test]
    fn scan_gamma_repaints_comic_archives_without_changing_navigation_geometry() {
        let comic = Comic::open(&crate::test_fixture("harbor-signals.cbz")).unwrap();
        let mut reader =
            FixedReading::with_source(FixedDocument::Comic(comic), 0, View::default()).unwrap();
        let original = reader.frame.pixels.clone();
        let viewport = reader.page_viewport();
        assert!(reader.supports_scan_gamma());
        reader.set_scan_gamma(23).unwrap();
        assert_eq!(reader.preferences().scan_gamma_tenths, Some(23));
        assert_ne!(reader.display_frame(0..PAGE_HEIGHT).pixels, original);
        assert_eq!(reader.frame.pixels, original);
        assert_eq!(reader.page_viewport(), viewport);
    }

    #[test]
    fn scan_contrast_stretches_gray_paper_and_keeps_light_ink_visible() {
        let mut scan = vec![255; 120];
        scan.extend([220; 80]);
        scan.extend([155; 25]);
        scan.extend([230; 15]);
        let adjusted = scan_contrast_table(&scan).unwrap();
        assert_eq!((adjusted[0], adjusted[255]), (0, 255));
        assert!(adjusted.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(adjusted[220] > 220);
        assert!(adjusted[155] < 155);

        let mut faint = vec![242; 500];
        faint.extend([226; 20]);
        let adjusted = scan_contrast_table(&faint).unwrap();
        assert!(adjusted[242] - adjusted[226] >= 16);
        assert!(adjusted[254] < 255);
        assert!(scan_contrast_table(&[200; 64]).is_none());
        assert!(scan_contrast_table(&[255; 64]).is_none());
    }

    #[test]
    fn scan_contrast_only_changes_visible_paint_and_persists_through_fit() {
        let mut reader = reading(striped_pdf(2), View::default());
        assert!(reader.supports_scan_contrast());
        let original = reader.frame.pixels.clone();
        let point = reader.crop_point(WIDTH as f32 / 2.0, PAGE_HEIGHT as f32 / 2.0);
        assert_eq!(reader.display_frame(0..PAGE_HEIGHT).pixels, original);

        reader.set_scan_contrast(true).unwrap();
        let row = PAGE_HEIGHT / 2;
        let adjusted = reader.display_frame(row..row + 1).pixels;
        let selected = (row * WIDTH) as usize..((row + 1) * WIDTH) as usize;
        assert_ne!(adjusted[selected.clone()], original[selected.clone()]);
        assert_eq!(adjusted[..selected.start], original[..selected.start]);
        assert_eq!(adjusted[selected.end..], original[selected.end..]);
        assert_eq!(reader.frame.pixels, original);
        assert_eq!(
            reader.crop_point(WIDTH as f32 / 2.0, PAGE_HEIGHT as f32 / 2.0),
            point
        );

        reader.fit(true).unwrap();
        let saved: View =
            serde_json::from_slice(&serde_json::to_vec(&reader.preferences()).unwrap()).unwrap();
        assert!(saved.scan_contrast);
        reader.set_scan_contrast(false).unwrap();
        assert_eq!(
            reader.display_frame(0..PAGE_HEIGHT).pixels,
            reader.frame.pixels
        );
    }

    #[test]
    fn full_height_preserves_a_zoomed_source_point_continuous_gaps_and_spreads() {
        use primitive_app::HEIGHT;
        let mut r = reading(
            striped_pdf(7),
            View {
                zoom: 2,
                height_fit: true,
                offset_x: 68.0,
                offset_y: -94.0,
                ..View::default()
            },
        );
        let center = |r: &FixedReading| {
            r.crop_point(WIDTH as f32 * 0.5, r.frame.height as f32 * 0.5)
                .unwrap()
        };
        let p = center(&r);
        let first = r.frame.clone();
        assert!(
            r.resize(HEIGHT, || Err(io::Error::other("storage unavailable")))
                .is_err()
        );
        assert_eq!(r.frame, first);
        r.resize(HEIGHT, || Ok(())).unwrap();
        let q = center(&r);
        assert!((p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01);
        r.resize(PAGE_HEIGHT, || Ok(())).unwrap();
        assert_eq!(r.frame, first);
        r.fit(true).unwrap();
        r.set_continuous(true).unwrap();
        r.set_continuous_gap(74).unwrap();
        r.jump(2).unwrap();
        let start = r.source_point(r.page, WIDTH as f32 / 2.0, 10.0);
        r.resize(HEIGHT, || Ok(())).unwrap();
        assert_eq!(r.frame.height, HEIGHT);
        assert_eq!(r.source_point(r.page, WIDTH as f32 / 2.0, 10.0), start);
        assert!(r.visible.len() >= 2 && r.visible.last().unwrap().rows.end == HEIGHT);
        r.resize(PAGE_HEIGHT, || Ok(())).unwrap();
        assert_eq!(r.visible.last().unwrap().rows.end, PAGE_HEIGHT);

        let fixture = ComicFixture::striped();
        let mut comic = FixedReading::open(
            PAGE_HEIGHT,
            DocumentFormat::Cbz,
            &fixture.0,
            0,
            &[],
            View::default(),
            None,
            None,
            None,
        )
        .unwrap()
        .unwrap();
        comic.set_spread(true).unwrap();
        comic.jump(1).unwrap();
        let before = comic.frame.clone();
        comic.resize(HEIGHT, || Ok(())).unwrap();
        assert_eq!(comic.visible_pages().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(comic.frame.pixels.len(), (WIDTH * HEIGHT) as usize);
        comic.resize(PAGE_HEIGHT, || Ok(())).unwrap();
        assert_eq!(comic.frame, before);
    }

    #[test]
    fn comic_spread_keeps_cover_and_tail_solo_and_pairs_direct_jumps() {
        let fixture = ComicFixture::striped();
        let mut reader = FixedReading::open(
            PAGE_HEIGHT,
            DocumentFormat::Cbz,
            &fixture.0,
            0,
            &[],
            View {
                zoom: 1,
                ..View::default()
            },
            None,
            None,
            None,
        )
        .unwrap()
        .unwrap();

        let center = |reader: &FixedReading, x: u32| {
            reader.frame.pixels[(PAGE_HEIGHT / 2 * WIDTH + x) as usize]
        };
        assert!(reader.supports_spreads());
        reader.set_spread(true).unwrap();
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [0]);
        assert_eq!(center(&reader, WIDTH / 2), 32);

        let turn = |reader: &mut FixedReading, input| {
            reader.turns.next_refresh = Instant::now();
            reader.input(input).unwrap()
        };
        assert!(turn(&mut reader, Input::PageForward));
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(center(&reader, WIDTH / 4), 64);
        assert_eq!(center(&reader, WIDTH / 2), 255);
        assert_eq!(center(&reader, WIDTH * 3 / 4), 128);

        reader.reverse_direction().unwrap();
        assert_eq!(center(&reader, WIDTH / 4), 128);
        assert_eq!(center(&reader, WIDTH * 3 / 4), 64);
        assert!(turn(&mut reader, Input::PageForward));
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [3]);
        assert_eq!(center(&reader, WIDTH / 2), 192);
        assert!(!turn(&mut reader, Input::PageForward));
        assert!(turn(&mut reader, Input::PageBack));
        reader.jump(2).unwrap();
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);

        let preferences: View =
            serde_json::from_slice(&serde_json::to_vec(&reader.preferences()).unwrap()).unwrap();
        assert!(preferences.spread);
        assert!(preferences.right_to_left);
        assert!(turn(&mut reader, Input::PageBack));
        assert_eq!(reader.page(), 0);
        reader.set_spread(false).unwrap();
        assert!(!reader.preferences().spread);
        assert_eq!(reader.preferences().zoom, 1);
        for target in [1, 2] {
            for _ in 0..16 {
                if reader.page() == target {
                    break;
                }
                assert!(turn(&mut reader, Input::PageForward));
            }
            assert_eq!(reader.page(), target);
            assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [target]);
        }
    }

    #[test]
    fn comic_spread_mode_returns_after_reopening_continuous_reading() {
        let legacy: View = serde_json::from_str(r#"{"continuous":true}"#).unwrap();
        assert!(legacy.continuous);
        assert!(!legacy.continuous_return_spread);

        let fixture = ComicFixture::striped();
        let mut reader = FixedReading::open(
            PAGE_HEIGHT,
            DocumentFormat::Cbz,
            &fixture.0,
            1,
            &[],
            View::default(),
            None,
            None,
            None,
        )
        .unwrap()
        .unwrap();

        reader.set_spread(true).unwrap();
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);
        reader.set_continuous(true).unwrap();
        assert!(reader.is_continuous());
        assert!(!reader.is_spread());
        let saved = serde_json::to_vec(&reader.preferences()).unwrap();
        let preferences: View = serde_json::from_slice(&saved).unwrap();
        let mut reopened = FixedReading::open(
            PAGE_HEIGHT,
            DocumentFormat::Cbz,
            &fixture.0,
            1,
            &[],
            preferences,
            None,
            None,
            None,
        )
        .unwrap()
        .unwrap();
        reopened.set_continuous(false).unwrap();
        assert!(!reopened.is_continuous());
        assert!(reopened.is_spread());
        assert_eq!(reopened.visible_pages().collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn xps_spreads_keep_cover_and_tail_solo_and_pair_facing_pages() {
        assert_eq!(xps_spread_pages(0, 6), [Some(0), None]);
        assert_eq!(xps_spread_pages(1, 6), [Some(1), Some(2)]);
        assert_eq!(xps_spread_pages(2, 6), [Some(1), Some(2)]);
        assert_eq!(xps_spread_pages(3, 6), [Some(3), Some(4)]);
        assert_eq!(xps_spread_pages(4, 6), [Some(3), Some(4)]);
        assert_eq!(xps_spread_pages(5, 6), [Some(5), None]);
        assert_eq!(xps_spread_pages(0, 3), [Some(0), None]);
        assert_eq!(xps_spread_pages(1, 3), [Some(1), Some(2)]);
    }

    #[test]
    fn custom_flows_keep_hidden_comic_and_fixed_epub_slots_blank_during_navigation() {
        use crate::library::{ReadingPosition, hidden_flows::FlowPoint};
        let mut data = HiddenFlows::default();
        data.enabled = true;
        for (page, hidden) in [(1, true), (2, false)] {
            data.insert(FlowPoint {
                position: ReadingPosition {
                    chapter: 0,
                    page,
                    anchor: None,
                },
                hidden,
            })
            .unwrap();
        }
        let comic = ComicFixture::striped();
        let mut reader = FixedReading::open(
            PAGE_HEIGHT,
            DocumentFormat::Cbz,
            &comic.0,
            0,
            &[],
            View {
                spread: true,
                ..Default::default()
            },
            None,
            None,
            None,
        )
        .unwrap()
        .unwrap();
        reader.set_hidden_flows(&data).unwrap();
        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageForward).unwrap());
        assert_eq!(reader.page(), 2);
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [2]);
        let pixel = |reader: &FixedReading, x: u32| {
            reader.frame.pixels[(PAGE_HEIGHT / 2 * WIDTH + x) as usize]
        };
        assert_eq!(pixel(&reader, WIDTH / 4), 255);
        assert_eq!(pixel(&reader, WIDTH * 3 / 4), 128);
        reader.reverse_direction().unwrap();
        assert_eq!(pixel(&reader, WIDTH / 4), 128);
        assert_eq!(pixel(&reader, WIDTH * 3 / 4), 255);
        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageBack).unwrap());
        assert_eq!(reader.page(), 0);
        // Direct jumps keep the hidden page available and preserve its original partner.
        reader.jump(1).unwrap();
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);
        data.enabled = false;
        reader.set_hidden_flows(&data).unwrap();
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);

        data.enabled = true;
        let fixture = EpubFixture::striped("both");
        let mut reader = fixture.open(0, View::default());
        reader.set_hidden_flows(&data).unwrap();
        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageForward).unwrap());
        assert_eq!(reader.page(), 2);
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [2]);
        assert_eq!(pixel(&reader, WIDTH / 4), 128);
        assert_eq!(pixel(&reader, WIDTH * 3 / 4), 255);
        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageForward).unwrap());
        assert_eq!(reader.page(), 3);
        reader.turns.next_refresh = Instant::now();
        assert!(reader.input(Input::PageBack).unwrap());
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [2]);
        reader.jump(1).unwrap();
        assert_eq!(reader.page(), 1);
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn spread_viewports_keep_selected_leaves_and_physical_order() {
        fn center(reader: &FixedReading, x: u32) -> u8 {
            reader.frame.pixels[(reader.frame.height / 2 * reader.frame.width + x) as usize]
        }

        let comic = ComicFixture::striped();
        let mut book = FixedReading::with_source(
            FixedDocument::Comic(Comic::open(&comic.0).unwrap()),
            2,
            View {
                spread: true,
                right_to_left: true,
                turns: 2,
                ..View::default()
            },
        )
        .unwrap();
        let page = book.page();
        assert_eq!(book.visible_pages().collect::<Vec<_>>(), [1, 2]);
        let original = book.frame.pixels.clone();
        let wide = book.prepare_viewport(ReadingViewport::LANDSCAPE).unwrap();
        assert_eq!(book.frame.pixels, original);
        book.commit_viewport(wide).unwrap();
        assert_eq!(book.page(), page);
        assert_eq!(book.visible_pages().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(book.frame.width, 1680);
        assert_eq!((center(&book, 420), center(&book, 1260)), (128, 64));
        assert_eq!(book.view.turns, 2);
        let back = book.prepare_viewport(ReadingViewport::PORTRAIT).unwrap();
        book.commit_viewport(back).unwrap();
        assert_eq!(book.frame.pixels, original);

        // A hidden comic partner leaves the original physical slot blank
        // even when the selected page is the second leaf of the pair.
        let mut hidden = HiddenFlows::default();
        hidden.enabled = true;
        for (page, is_hidden) in [(1, true), (2, false)] {
            hidden
                .insert(crate::library::hidden_flows::FlowPoint {
                    position: crate::library::ReadingPosition {
                        chapter: 0,
                        page,
                        anchor: None,
                    },
                    hidden: is_hidden,
                })
                .unwrap();
        }
        book.set_hidden_flows(&hidden).unwrap();
        book.jump(2).unwrap();
        let wide = book.prepare_viewport(ReadingViewport::LANDSCAPE).unwrap();
        book.commit_viewport(wide).unwrap();
        assert_eq!(book.page(), 2);
        assert_eq!(book.visible_pages().collect::<Vec<_>>(), [2]);
        assert_eq!((center(&book, 420), center(&book, 1260)), (128, 255));

        let epub = EpubFixture::striped("landscape");
        let mut book = epub.open(2, View::default());
        assert!(!book.is_spread());
        assert_eq!(book.visible_pages().collect::<Vec<_>>(), [2]);
        let original = book.frame.pixels.clone();
        let wide = book.prepare_viewport(ReadingViewport::LANDSCAPE).unwrap();
        book.commit_viewport(wide).unwrap();
        assert!(book.is_spread());
        assert_eq!(book.page(), 2);
        assert_eq!(book.visible_pages().collect::<Vec<_>>(), [1, 2]);
        assert_eq!((center(&book, 839), center(&book, 840)), (128, 64));
        let back = book.prepare_viewport(ReadingViewport::PORTRAIT).unwrap();
        book.commit_viewport(back).unwrap();
        assert!(!book.is_spread());
        assert_eq!(book.page(), 2);
        assert_eq!(book.frame.pixels, original);

        let mut book = epub.open(
            2,
            View {
                epub_spread: Some(false),
                ..View::default()
            },
        );
        let wide = book.prepare_viewport(ReadingViewport::LANDSCAPE).unwrap();
        book.commit_viewport(wide).unwrap();
        assert!(!book.is_spread());
        assert_eq!(book.visible_pages().collect::<Vec<_>>(), [2]);
        assert_eq!(center(&book, 840), 128);
    }

    #[test]
    fn invalid_epub_spread_leaves_the_page_and_its_cached_decode_available() {
        let epub = EpubFixture::striped_with_invalid_leaf("landscape", Some(1));
        let book = epub.open(2, View::default());
        let original = book.frame.pixels.clone();
        let failed = book
            .prepare_viewport(ReadingViewport::LANDSCAPE)
            .err()
            .unwrap();
        assert!(
            failed
                .to_string()
                .contains("viewport exceeds Reader's size limits")
        );
        assert_eq!(book.page(), 2);
        assert_eq!(book.viewport, ReadingViewport::PORTRAIT);
        assert_eq!(book.frame.pixels, original);

        // Without the archive only the previously decoded source leaf is available.
        fs::remove_file(&epub.0).unwrap();
        let FixedDocument::Epub(source) = &book.source else {
            unreachable!()
        };
        assert_eq!(source.decode_page(2).unwrap().page_size(), (80.0, 120.0));
    }

    #[test]
    fn epub_spreads_honor_physical_slots_and_keep_a_selected_spine_page() {
        let fixture = EpubFixture::striped("both");
        let mut reader = fixture.open(0, View::default());
        let pixel = |reader: &FixedReading, x: u32| {
            reader.frame.pixels[(PAGE_HEIGHT / 2 * WIDTH + x) as usize]
        };
        assert!(reader.supports_spreads());
        assert!(reader.is_spread());
        assert!(reader.preferences().right_to_left);
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [0]);
        assert_eq!(pixel(&reader, WIDTH / 4), 32);
        assert_eq!(pixel(&reader, WIDTH * 3 / 4), 255);

        reader.jump(2).unwrap();
        assert_eq!(reader.page(), 2);
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(pixel(&reader, WIDTH / 2 - 1), 128);
        assert_eq!(pixel(&reader, WIDTH / 2), 64);
        let saved: View =
            serde_json::from_slice(&serde_json::to_vec(&reader.preferences()).unwrap()).unwrap();
        let mut reopened = fixture.open(reader.page(), saved);
        assert_eq!(reopened.page(), 2);
        assert_eq!(reopened.visible_pages().collect::<Vec<_>>(), [1, 2]);

        reopened.set_spread(false).unwrap();
        assert_eq!(reopened.page(), 2);
        assert_eq!(reopened.visible_pages().collect::<Vec<_>>(), [2]);
        reopened.fit_height().unwrap();
        assert_eq!(reopened.preferences().epub_spread, Some(false));
        reopened.set_spread(true).unwrap();
        assert_eq!(reopened.page(), 2);
        assert_eq!(reopened.visible_pages().collect::<Vec<_>>(), [1, 2]);
        reopened.turns.next_refresh = Instant::now();
        assert!(reopened.input(Input::PageForward).unwrap());
        assert_eq!(reopened.page(), 3);
        assert_eq!(reopened.visible_pages().collect::<Vec<_>>(), [3]);
        assert_eq!(pixel(&reopened, WIDTH / 2), 96);

        reopened.reverse_direction().unwrap();
        assert_eq!(reopened.preferences().epub_right_to_left, Some(false));
        assert!(!reopened.preferences().right_to_left);
        let preferences: View =
            serde_json::from_slice(&serde_json::to_vec(&reopened.preferences()).unwrap()).unwrap();
        let mut reopened = fixture.open(reopened.page(), preferences);
        assert!(!reopened.preferences().right_to_left);
        assert_eq!(reopened.preferences().epub_spread, Some(true));
        assert_eq!(reopened.page(), 3);

        reopened.jump(2).unwrap();
        assert_eq!(reopened.page(), 2);
        assert_eq!(pixel(&reopened, WIDTH / 2 - 1), 128);
        assert_eq!(pixel(&reopened, WIDTH / 2), 64);
        reopened.jump(5).unwrap();
        assert_eq!(reopened.visible_pages().collect::<Vec<_>>(), [4, 5]);
        assert_eq!(pixel(&reopened, WIDTH / 2 - 1), 160);
        assert_eq!(pixel(&reopened, WIDTH / 2), 192);
        reopened.turns.next_refresh = Instant::now();
        assert!(!reopened.input(Input::PageForward).unwrap());
        assert_eq!(reopened.page(), 5);
    }

    #[test]
    fn epub_spread_none_keeps_all_spine_items_centered() {
        let fixture = EpubFixture::striped("none");
        let mut reader = fixture.open(1, View::default());
        assert_eq!(reader.page(), 1);
        assert_eq!(reader.visible_pages().collect::<Vec<_>>(), [1]);
        assert!(!reader.supports_spreads());
        assert!(!reader.is_spread());
        assert!(reader.set_spread(true).is_err());
    }
}
