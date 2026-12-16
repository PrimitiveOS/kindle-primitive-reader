//! Decode one visible DjVu viewport and expose embedded scan text.

use djvu_rs::djvu_render::{RenderRect, RenderRequest as DecodeRequest, UserRotation};
use djvu_rs::{Document, Page, ParseOptions, ResourceLimits, Rotation, TextZone, TextZoneKind};
use djvu_zp::ZpDecoder;
use hayro::kurbo::{Affine, Point, Rect};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::Cursor;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::fixed::{MAX_VIEWPORT_PIXELS, RenderRequest};
use crate::fixed_text::{PdfPageText, PdfTextRect, PdfTextSpan};

#[path = "djvu_contents.rs"]
mod contents;

pub const MAX_DJVU_BYTES: usize = 32 * 1024 * 1024;
const MAX_DJVU_PAGES: u64 = 10_000;
const MAX_COMPONENTS: u64 = 12_000;
const MAX_IFF_DEPTH: usize = 16;
const MAX_IFF_CHUNKS: usize = 64_000;
const MAX_PAGE_PIXELS: u64 = 16 * 1024 * 1024;
// FGbz's indexed JB2 decoder materializes one i32 blit identifier per source
// pixel. Keep that additional plane within a 16 MiB bound; this still covers
// the Oasis viewport at 2× density while preventing a 64 MiB map for the
// largest accepted DjVu pages.
const MAX_FGBZ_PIXELS: u64 = 4 * 1024 * 1024;
const MAX_DECODED_PAGE_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_RENDER_CACHE_BYTES: usize = 8 * 1024 * 1024;
const MAX_WAVELET_COEFFICIENT_BYTES: u64 = 48 * 1024 * 1024;
const MAX_TEXT_LAYER_BYTES: usize = 512 * 1024;
const MAX_TEXT_BYTES: usize = 96 * 1024;
const MAX_ZONE_TEXT_BYTES: usize = 1024 * 1024;
const ZONE_BYTES: usize = 17;

/// Layer selection exposed by KOReader's DjVu reader menu.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DjvuRenderMode {
    /// Composite the background, foreground colors and text mask.
    #[default]
    Color,
    /// Render a monochrome page for scanned black-and-white documents.
    BlackAndWhite,
    /// Render a color page; unlike Color, do not fall back to a bitonal stencil.
    ColorOnly,
    /// Render only the bilevel text mask.
    MaskOnly,
    /// Render only the color background layer.
    ColorBackground,
    /// Render only the color foreground layer.
    ColorForeground,
}

impl DjvuRenderMode {
    pub const ALL: [Self; 6] = [
        Self::Color,
        Self::BlackAndWhite,
        Self::ColorOnly,
        Self::MaskOnly,
        Self::ColorBackground,
        Self::ColorForeground,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::BlackAndWhite => "Black & white",
            Self::ColorOnly => "Color only",
            Self::MaskOnly => "Mask only",
            Self::ColorBackground => "Color background",
            Self::ColorForeground => "Color foreground",
        }
    }
}

pub struct Djvu {
    document: Document,
    contents: contents::Contents,
    mode_source_cache: std::cell::RefCell<Option<(usize, DjvuRenderMode, Vec<u8>)>>,
    #[cfg(feature = "kindle")]
    links: std::cell::RefCell<Option<(usize, Vec<crate::fixed::PdfLink>)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DjvuError {
    TooLarge,
    UnsupportedOrDamaged,
    MissingPage,
    InvalidPageSize,
    InvalidViewport,
    RenderFailed,
    TextExtractionFailed,
}

impl fmt::Display for DjvuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "This DjVu document exceeds Reader's 32 MB limit.",
            Self::UnsupportedOrDamaged => {
                "This DjVu document is damaged, unsupported, or exceeds Reader's limits."
            }
            Self::MissingPage => "That page is outside this DjVu document.",
            Self::InvalidPageSize => "This DjVu page has unsupported dimensions.",
            Self::InvalidViewport => "This DjVu view is too large to draw on the Kindle.",
            Self::RenderFailed => "Reader could not draw this DjVu page.",
            Self::TextExtractionFailed => "Reader could not extract text from this DjVu page.",
        })
    }
}

impl std::error::Error for DjvuError {}

impl Djvu {
    #[cfg(feature = "kindle")]
    pub(crate) fn publisher_metadata(&self) -> Option<djvu_rs::metadata::DjVuMetadata> {
        catch_unwind(AssertUnwindSafe(|| self.document.inner().metadata()))
            .ok()?
            .ok()?
    }

    pub fn open(bytes: Vec<u8>) -> Result<Self, DjvuError> {
        if bytes.len() > MAX_DJVU_BYTES {
            return Err(DjvuError::TooLarge);
        }
        let iff = bytes.strip_prefix(b"AT&T").unwrap_or(&bytes);
        let mut chunks = 0;
        validate_iff_chunks(iff, 0, &mut chunks)?;

        let options = ParseOptions {
            limits: Some(ResourceLimits {
                max_file_bytes: Some(MAX_DJVU_BYTES as u64),
                max_pages: Some(MAX_DJVU_PAGES),
                max_components: Some(MAX_COMPONENTS),
                max_page_pixels: Some(MAX_PAGE_PIXELS),
                max_decoded_bytes: Some(MAX_DECODED_PAGE_BYTES),
                max_render_pixels: Some(u64::from(MAX_VIEWPORT_PIXELS)),
                ..ResourceLimits::default()
            }),
        };
        let document = catch_unwind(AssertUnwindSafe(|| {
            // The byte-backed parser has no companion-file resolver.
            Document::from_bytes_with_options(bytes, &options)
        }))
        .map_err(|_| DjvuError::UnsupportedOrDamaged)?
        .map_err(|_| DjvuError::UnsupportedOrDamaged)?;
        if document.page_count() == 0 {
            return Err(DjvuError::UnsupportedOrDamaged);
        }
        let contents = contents::Contents::read(&document);
        Ok(Self {
            document,
            contents,
            mode_source_cache: std::cell::RefCell::new(None),
            #[cfg(feature = "kindle")]
            links: std::cell::RefCell::new(None),
        })
    }

    /// Publisher contents for the current page, including labels without a local destination.
    pub fn outline(&self) -> &[crate::fixed::PdfOutlineItem] {
        &self.contents.rows
    }

    pub(crate) fn stable_outline_destination(&self, index: usize) -> bool {
        self.contents.stable(index)
    }

    pub(crate) fn set_outline_page(&mut self, page: usize) {
        self.contents.set_page(page, self.document.page_count());
    }

    pub fn page_count(&self) -> usize {
        self.document.page_count()
    }

    pub fn page_size(&self, index: usize) -> Result<(f32, f32), DjvuError> {
        display_size(&self.page(index)?)
    }

    /// Local rectangular page links, in normalized upright display coordinates.
    #[cfg(feature = "kindle")]
    pub(crate) fn page_links(&self, index: usize) -> Result<Vec<crate::fixed::PdfLink>, DjvuError> {
        if let Some((page, links)) = self.links.borrow().as_ref()
            && *page == index
        {
            return Ok(links.clone());
        }
        let links = catch_unwind(AssertUnwindSafe(|| self.read_links(index)))
            .map_err(|_| DjvuError::UnsupportedOrDamaged)??;
        *self.links.borrow_mut() = Some((index, links.clone()));
        Ok(links)
    }

    #[cfg(feature = "kindle")]
    fn read_links(&self, index: usize) -> Result<Vec<crate::fixed::PdfLink>, DjvuError> {
        use crate::fixed::{PdfLink, PdfLinkTarget};
        use djvu_rs::annotation::Shape;
        const MAX_ANNOTATION_BYTES: usize = 256 * 1024;
        const MAX_LINKS: usize = 1024;
        let page = self.page(index)?;
        let inner = self
            .document
            .inner()
            .page(index)
            .map_err(|_| DjvuError::UnsupportedOrDamaged)?;
        if [b"ANTa", b"ANTz"].into_iter().any(|id| {
            inner
                .raw_chunk(id)
                .is_some_and(|data| data.len() > MAX_ANNOTATION_BYTES)
        }) {
            return Ok(Vec::new());
        }
        // The project's patched BZZ decoder bounds decompression before this
        // stricter annotation-size check and before the S-expression parser.
        let Some(data) = inner
            .chunk_payload(b"ANTz", b"ANTa")
            .map_err(|_| DjvuError::UnsupportedOrDamaged)?
        else {
            return Ok(Vec::new());
        };
        if data.len() > MAX_ANNOTATION_BYTES {
            return Ok(Vec::new());
        }
        let (_, areas) = djvu_rs::annotation::parse_annotations(&data)
            .map_err(|_| DjvuError::UnsupportedOrDamaged)?;
        if areas.len() > MAX_LINKS {
            return Ok(Vec::new());
        }
        let urls: Vec<_> = areas.iter().map(|area| area.url.clone()).collect();
        let destinations = contents::maparea_targets(&self.document, &urls, index);
        let (width, height) = (page.width(), page.height());
        let (display_width, display_height) = display_size(&page)?;
        let mut links = Vec::new();
        for (area, destination) in areas.into_iter().zip(destinations) {
            let rect = match area.shape {
                Shape::Rect(rect) | Shape::Text(rect) => rect,
                _ => continue,
            };
            let Some(right) = rect.x.checked_add(rect.width).filter(|&x| x <= width) else {
                continue;
            };
            let Some(bottom) = rect.y.checked_add(rect.height).filter(|&y| y <= height) else {
                continue;
            };
            if right == rect.x || bottom == rect.y {
                continue;
            }
            // DjVu map areas use a bottom-left origin; text::Rect::rotate uses
            // the top-left coordinates shared by Reader's fixed-page surface.
            let upright = djvu_rs::text::Rect {
                x: rect.x,
                y: height - bottom,
                width: rect.width,
                height: rect.height,
            }
            .rotate(width, height, page.rotation());
            let bounds = PdfTextRect {
                x0: upright.x as f32 / display_width,
                y0: upright.y as f32 / display_height,
                x1: (upright.x + upright.width) as f32 / display_width,
                y1: (upright.y + upright.height) as f32 / display_height,
            };
            let (target, uri) = if let Some(page) = destination {
                (PdfLinkTarget::Page(page), None)
            } else if area.url.len() <= 4096
                && !area.url.chars().any(char::is_control)
                && url::Url::parse(&area.url)
                    .ok()
                    .is_some_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
            {
                (PdfLinkTarget::External, Some(area.url))
            } else {
                continue;
            };
            links.push(PdfLink {
                bounds,
                target,
                uri,
                destination_point: None,
                destination_partial: None,
            });
        }
        Ok(links)
    }

    /// Return one row-major grayscale viewport, with white outside the page.
    pub fn render(&self, index: usize, request: RenderRequest) -> Result<Vec<u8>, DjvuError> {
        self.render_transformed(index, request, Affine::IDENTITY)
    }

    pub(crate) fn render_transformed_mode(
        &self,
        index: usize,
        request: RenderRequest,
        correction: Affine,
        mode: DjvuRenderMode,
    ) -> Result<Vec<u8>, DjvuError> {
        if mode == DjvuRenderMode::Color {
            return self.render_transformed(index, request, correction);
        }
        let page = self.page(index)?;
        let size = display_size(&page)?;
        self.validate_wavelet_planes(index)?;
        let inner = self
            .document
            .inner()
            .page(index)
            .map_err(|_| DjvuError::UnsupportedOrDamaged)?;
        let has_color = [b"BG44", b"BGjp", b"FG44", b"FGjp", b"FGbz"]
            .into_iter()
            .any(|id| inner.raw_chunk(id).is_some());
        // DjVuLibre's COLORONLY mode accepts color pages only. BLACK mode
        // renders color pages normally and uses the bilevel stencil otherwise.
        if mode == DjvuRenderMode::ColorOnly && !has_color {
            return Err(DjvuError::RenderFailed);
        }
        if mode == DjvuRenderMode::ColorOnly || (mode == DjvuRenderMode::BlackAndWhite && has_color)
        {
            return self.render_transformed(index, request, correction);
        }
        {
            let cached = self.mode_source_cache.borrow();
            if let Some((cached_page, cached_mode, source)) = cached.as_ref()
                && *cached_page == index
                && *cached_mode == mode
            {
                let transform = request
                    .page_to_viewport(size)
                    .map_err(|_| DjvuError::InvalidViewport)?
                    * correction;
                return project_grayscale(source, size, request, transform);
            }
        }
        let source = catch_unwind(AssertUnwindSafe(|| {
            self.render_mode_source(index, &page, mode)
        }))
        .map_err(|_| DjvuError::RenderFailed)??;
        if source.len() <= MAX_RENDER_CACHE_BYTES {
            *self.mode_source_cache.borrow_mut() = Some((index, mode, source.clone()));
        }
        let transform = request
            .page_to_viewport(size)
            .map_err(|_| DjvuError::InvalidViewport)?
            * correction;
        project_grayscale(&source, size, request, transform)
    }

    fn render_mode_source(
        &self,
        index: usize,
        page: &Page<'_>,
        mode: DjvuRenderMode,
    ) -> Result<Vec<u8>, DjvuError> {
        let inner = self
            .document
            .inner()
            .page(index)
            .map_err(|_| DjvuError::UnsupportedOrDamaged)?;
        let (page_width, page_height) = (u32::from(page.width()), u32::from(page.height()));
        let display_width = page.display_width();
        let display_height = page.display_height();
        let pixels = u64::from(display_width) * u64::from(display_height);
        if pixels == 0 || pixels > MAX_PAGE_PIXELS {
            return Err(DjvuError::InvalidPageSize);
        }
        let fgbz_bytes = (mode == DjvuRenderMode::ColorForeground)
            .then(|| inner.raw_chunk(b"FGbz"))
            .flatten();
        let fgbz = fgbz_bytes.map(decode_fgbz_palette).transpose()?;
        let indexed_mask = if fgbz.is_some() {
            if pixels > MAX_FGBZ_PIXELS {
                return Err(DjvuError::InvalidPageSize);
            }
            let sjbz = inner.raw_chunk(b"Sjbz").ok_or(DjvuError::RenderFailed)?;
            let (mask_width, mask_height) = jb2_image_dimensions(sjbz)?;
            let mask_pixels = u64::from(mask_width) * u64::from(mask_height);
            if mask_pixels > MAX_FGBZ_PIXELS {
                return Err(DjvuError::InvalidPageSize);
            }
            Some(
                inner
                    .extract_mask_indexed()
                    .map_err(|_| DjvuError::RenderFailed)?
                    .ok_or(DjvuError::RenderFailed)?,
            )
        } else {
            None
        };
        let cached_mask = if matches!(
            mode,
            DjvuRenderMode::BlackAndWhite | DjvuRenderMode::MaskOnly
        ) || mode == DjvuRenderMode::ColorForeground
        {
            indexed_mask
                .is_none()
                .then(|| inner.decoded_mask())
                .flatten()
        } else {
            None
        };
        let mask = indexed_mask
            .as_ref()
            .map(|(bitmap, _)| bitmap)
            .or_else(|| cached_mask.as_deref());
        if mode == DjvuRenderMode::MaskOnly && mask.is_none() {
            return Err(DjvuError::RenderFailed);
        }
        if mode == DjvuRenderMode::BlackAndWhite && mask.is_none() {
            return Err(DjvuError::RenderFailed);
        }

        let background = if matches!(mode, DjvuRenderMode::ColorBackground) {
            inner
                .decoded_bg44()
                .and_then(|image| image.to_rgb().ok())
                .or_else(|| {
                    inner
                        .raw_chunk(b"BGjp")
                        .and_then(|bytes| decode_jpeg_layer(bytes).ok())
                })
        } else {
            None
        };
        if mode == DjvuRenderMode::ColorBackground && background.is_none() {
            return Err(DjvuError::RenderFailed);
        }
        let foreground = if mode == DjvuRenderMode::ColorForeground {
            inner.decoded_fg44().or_else(|| {
                inner
                    .raw_chunk(b"FGjp")
                    .and_then(|bytes| decode_jpeg_layer(bytes).ok())
                    .map(std::sync::Arc::new)
            })
        } else {
            None
        };
        if mode == DjvuRenderMode::ColorForeground && foreground.is_none() && fgbz.is_none() {
            return Err(DjvuError::RenderFailed);
        }
        if background
            .as_ref()
            .is_some_and(|pixmap| !pixmap_has_valid_storage(pixmap))
            || foreground
                .as_ref()
                .is_some_and(|pixmap| !pixmap_has_valid_storage(pixmap))
        {
            return Err(DjvuError::RenderFailed);
        }
        if let Some(bitmap) = &mask {
            let expected = (bitmap.width as usize).div_ceil(8) * bitmap.height as usize;
            if bitmap.data.len() != expected {
                return Err(DjvuError::RenderFailed);
            }
        }
        if let Some((bitmap, blit_map)) = &indexed_mask {
            let Some(expected) = (bitmap.width as usize).checked_mul(bitmap.height as usize) else {
                return Err(DjvuError::RenderFailed);
            };
            if blit_map.len() != expected || expected > MAX_FGBZ_PIXELS as usize {
                return Err(DjvuError::RenderFailed);
            }
        }

        let mut output = vec![255; pixels as usize];
        for y in 0..display_height {
            for x in 0..display_width {
                let (sx, sy) = display_to_native(x, y, page_width, page_height, page.rotation());
                let mask_black = mask
                    .as_ref()
                    .is_some_and(|bitmap| sample_mask(bitmap, sx, sy, page_width, page_height));
                let value = match mode {
                    DjvuRenderMode::BlackAndWhite | DjvuRenderMode::MaskOnly => {
                        if mask_black {
                            0
                        } else {
                            255
                        }
                    }
                    DjvuRenderMode::ColorBackground => sample_pixmap_gray(
                        background.as_ref().expect("validated background"),
                        sx,
                        sy,
                        page_width,
                        page_height,
                    ),
                    DjvuRenderMode::ColorForeground => {
                        if mask.is_none() || mask_black {
                            if let Some((palette, indices)) = &fgbz {
                                let (bitmap, blit_map) =
                                    indexed_mask.as_ref().expect("validated indexed mask");
                                grayscale(sample_fgbz_color(
                                    palette,
                                    indices,
                                    bitmap,
                                    blit_map,
                                    sx,
                                    sy,
                                    page_width,
                                    page_height,
                                ))
                            } else {
                                sample_pixmap_gray(
                                    foreground.as_ref().expect("validated foreground"),
                                    sx,
                                    sy,
                                    page_width,
                                    page_height,
                                )
                            }
                        } else {
                            255
                        }
                    }
                    DjvuRenderMode::Color | DjvuRenderMode::ColorOnly => unreachable!(),
                };
                output[y as usize * display_width as usize + x as usize] = value;
            }
        }
        Ok(output)
    }

    pub(crate) fn render_transformed(
        &self,
        index: usize,
        request: RenderRequest,
        correction: Affine,
    ) -> Result<Vec<u8>, DjvuError> {
        let page = self.page(index)?;
        let size = display_size(&page)?;
        self.validate_wavelet_planes(index)?;
        let transform = request
            .page_to_viewport(size)
            .map_err(|_| DjvuError::InvalidViewport)?
            * correction;
        if correction == Affine::IDENTITY
            && request.scale == 1.0
            && request.x.fract() == 0.0
            && request.y.fract() == 0.0
        {
            return self.render_native(&page, request, size);
        }
        self.render_projected(&page, request, size, transform)
    }

    fn render_native(
        &self,
        page: &Page<'_>,
        request: RenderRequest,
        (width, height): (f32, f32),
    ) -> Result<Vec<u8>, DjvuError> {
        let mut output = vec![255; (request.width * request.height) as usize];
        let turns = request.turns % 4;
        let (turn_width, turn_height) = if turns.is_multiple_of(2) {
            (width as i32, height as i32)
        } else {
            (height as i32, width as i32)
        };
        let (x, y) = (request.x as i32, request.y as i32);
        let (left, top) = (x.max(0), y.max(0));
        let right = (x + turn_width).min(request.width as i32);
        let bottom = (y + turn_height).min(request.height as i32);
        if left >= right || top >= bottom {
            return Ok(output);
        }
        let region = RenderRect {
            x: (left - x) as u32,
            y: (top - y) as u32,
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        };
        let pixels = self.decode_region(page, (width, height), region, turns)?;
        for (row, source) in pixels.chunks_exact(region.width as usize).enumerate() {
            let start = (top as usize + row) * request.width as usize + left as usize;
            output[start..start + region.width as usize].copy_from_slice(source);
        }
        Ok(output)
    }

    fn decode_region(
        &self,
        page: &Page<'_>,
        size: (f32, f32),
        region: RenderRect,
        turns: u8,
    ) -> Result<Vec<u8>, DjvuError> {
        let mut options = page.options_for_size(size.0 as u32, size.1 as u32);
        options.rotation = [
            UserRotation::None,
            UserRotation::Cw90,
            UserRotation::Rot180,
            UserRotation::Ccw90,
        ][turns as usize];
        let result = catch_unwind(AssertUnwindSafe(|| {
            page.render_request(&DecodeRequest::new(options).region(region))
        }));
        self.document
            .inner()
            .enforce_cache_budget(MAX_RENDER_CACHE_BYTES, &[]);
        let raster = result
            .map_err(|_| DjvuError::RenderFailed)?
            .map_err(|_| DjvuError::RenderFailed)?;
        if raster.width != region.width
            || raster.height != region.height
            || raster.data.len() != (region.width * region.height * 4) as usize
        {
            return Err(DjvuError::RenderFailed);
        }
        Ok(raster
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|rgba| {
                ((54 * u16::from(rgba[0])
                    + 183 * u16::from(rgba[1])
                    + 19 * u16::from(rgba[2])
                    + 128)
                    >> 8) as u8
            })
            .collect())
    }

    /// The decoder's four-bit scale step drifts from the text transform at
    /// fractional zoom. Decode native source patches and sample them with the
    /// same inverse transform as text, including fit, rotation and deskew.
    fn render_projected(
        &self,
        page: &Page<'_>,
        request: RenderRequest,
        size: (f32, f32),
        transform: Affine,
    ) -> Result<Vec<u8>, DjvuError> {
        let inverse = transform.inverse();
        let step = inverse.as_coeffs();
        if !step.into_iter().all(f64::is_finite) {
            return Err(DjvuError::InvalidViewport);
        }
        // Limit the source rectangle to about 900 pixels per side, including
        // when rotation or deskew makes the projected tile wider or taller.
        const TILE: f64 = 900.0;
        let source_span = (step[0].abs() + step[2].abs()).max(step[1].abs() + step[3].abs());
        let tile = (TILE / source_span).clamp(1.0, TILE) as usize;
        let source_width = size.0 as i32;
        let source_height = size.1 as i32;
        let source_bounds = Rect::new(0.0, 0.0, f64::from(source_width), f64::from(source_height));
        let width = request.width as usize;
        let height = request.height as usize;
        let mut result = vec![255; width * height];
        for top in (0..height).step_by(tile) {
            for left in (0..width).step_by(tile) {
                let right = (left + tile).min(width);
                let bottom = (top + tile).min(height);
                let patch = inverse.transform_rect_bbox(Rect::new(
                    left as f64 + 0.5,
                    top as f64 + 0.5,
                    right as f64 - 0.5,
                    bottom as f64 - 0.5,
                ));
                // Bilinear sampling needs one neighboring native pixel.
                let x0 = (patch.x0.floor() as i32).saturating_sub(1).max(0);
                let y0 = (patch.y0.floor() as i32).saturating_sub(1).max(0);
                let x1 = (patch.x1.ceil() as i32).saturating_add(1).min(source_width);
                let y1 = (patch.y1.ceil() as i32)
                    .saturating_add(1)
                    .min(source_height);
                if x0 >= x1 || y0 >= y1 {
                    continue;
                }
                let w = (x1 - x0) as usize;
                let h = (y1 - y0) as usize;
                let pixels = self.decode_region(
                    page,
                    size,
                    RenderRect {
                        x: x0 as u32,
                        y: y0 as u32,
                        width: w as u32,
                        height: h as u32,
                    },
                    0,
                )?;
                for y in top..bottom {
                    let mut point = inverse * Point::new(left as f64 + 0.5, y as f64 + 0.5);
                    for pixel in &mut result[y * width + left..y * width + right] {
                        if source_bounds.contains(point) {
                            let sx = (point.x - f64::from(x0) - 0.5).clamp(0.0, (w - 1) as f64);
                            let sy = (point.y - f64::from(y0) - 0.5).clamp(0.0, (h - 1) as f64);
                            let a = sx as usize;
                            let b = (a + 1).min(w - 1);
                            let upper = sy as usize * w;
                            let lower = ((sy as usize + 1).min(h - 1)) * w;
                            let blend = |i| {
                                f64::from(pixels[i + a]) * (1.0 - sx.fract())
                                    + f64::from(pixels[i + b]) * sx.fract()
                            };
                            *pixel = (blend(upper) * (1.0 - sy.fract()) + blend(lower) * sy.fract())
                                .round() as u8;
                        }
                        point.x += step[0];
                        point.y += step[1];
                    }
                }
            }
        }
        Ok(result)
    }

    /// Read existing text zones in scan order with normalized display bounds.
    pub fn page_text(&self, index: usize) -> Result<PdfPageText, DjvuError> {
        let page = self.page(index)?;
        display_size(&page)?;
        catch_unwind(AssertUnwindSafe(|| read_text(&self.document, &page)))
            .map_err(|_| DjvuError::TextExtractionFailed)?
    }

    fn page(&self, index: usize) -> Result<Page<'_>, DjvuError> {
        if index >= self.page_count() {
            return Err(DjvuError::MissingPage);
        }
        self.document
            .page(index)
            .map_err(|_| DjvuError::UnsupportedOrDamaged)
    }

    fn validate_wavelet_planes(&self, index: usize) -> Result<(), DjvuError> {
        let page = self
            .document
            .inner()
            .page(index)
            .map_err(|_| DjvuError::UnsupportedOrDamaged)?;
        let mut total = 0;
        for id in [b"BG44", b"FG44", b"BM44", b"PM44"] {
            if let Some(header) = page.raw_chunk(id) {
                total += wavelet_coefficients(header)?;
            }
        }
        if total > MAX_WAVELET_COEFFICIENT_BYTES {
            return Err(DjvuError::InvalidPageSize);
        }
        Ok(())
    }
}

/// Parse the bounded FGbz palette and its optional per-blit color-index table.
/// `djvu-rs`'s public helper reserves from the untrusted 24-bit entry count
/// before checking decoded payload length, so Reader validates the count
/// against the decoder's bounded output before allocating the index vector.
fn decode_fgbz_palette(bytes: &[u8]) -> Result<(Vec<[u8; 3]>, Vec<i16>), DjvuError> {
    if bytes.len() < 3 || bytes[0] & 0x7f != 0 {
        return Err(DjvuError::RenderFailed);
    }
    let has_indices = bytes[0] & 0x80 != 0;
    let color_count = u16::from_be_bytes([bytes[1], bytes[2]]) as usize;
    let color_bytes = color_count.checked_mul(3).ok_or(DjvuError::RenderFailed)?;
    let colors_end = 3usize
        .checked_add(color_bytes)
        .ok_or(DjvuError::RenderFailed)?;
    if color_count == 0 || colors_end > bytes.len() {
        return Err(DjvuError::RenderFailed);
    }
    let colors = bytes[3..colors_end]
        .chunks_exact(3)
        .map(|bgr| [bgr[2], bgr[1], bgr[0]])
        .collect();
    if !has_indices {
        return Ok((colors, Vec::new()));
    }
    let header_end = colors_end.checked_add(3).ok_or(DjvuError::RenderFailed)?;
    let header = bytes
        .get(colors_end..header_end)
        .ok_or(DjvuError::RenderFailed)?;
    let index_count =
        (usize::from(header[0]) << 16) | (usize::from(header[1]) << 8) | usize::from(header[2]);
    if index_count > MAX_FGBZ_PIXELS as usize {
        return Err(DjvuError::InvalidPageSize);
    }
    let compressed = bytes.get(header_end..).ok_or(DjvuError::RenderFailed)?;
    let decoded = djvu_bzz::bzz_decode(compressed).map_err(|_| DjvuError::RenderFailed)?;
    let decoded_bytes = index_count.checked_mul(2).ok_or(DjvuError::RenderFailed)?;
    if decoded.len() < decoded_bytes {
        return Err(DjvuError::RenderFailed);
    }
    let indices = decoded[..decoded_bytes]
        .chunks_exact(2)
        .map(|pair| i16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    Ok((colors, indices))
}

/// Read the Sjbz image dimensions before calling the decoder that allocates a
/// four-byte blit ID per pixel. The INFO dimensions alone are insufficient:
/// a malformed Sjbz stream can declare a larger bitmap than its page header.
fn jb2_image_dimensions(bytes: &[u8]) -> Result<(u32, u32), DjvuError> {
    let mut decoder = ZpDecoder::new(bytes).map_err(|_| DjvuError::RenderFailed)?;
    let mut record_type = DjvuNumberContext::new();
    let mut kind = decode_jb2_number(&mut decoder, &mut record_type, 0, 11);
    if kind == 9 {
        let mut inherited = DjvuNumberContext::new();
        let _ = decode_jb2_number(&mut decoder, &mut inherited, 0, 262_142);
        kind = decode_jb2_number(&mut decoder, &mut record_type, 0, 11);
    }
    if kind != 0 {
        return Err(DjvuError::RenderFailed);
    }
    let mut image_size = DjvuNumberContext::new();
    let width = decode_jb2_number(&mut decoder, &mut image_size, 0, 262_142);
    let height = decode_jb2_number(&mut decoder, &mut image_size, 0, 262_142);
    let width = if width == 0 { 200 } else { width as u32 };
    let height = if height == 0 { 200 } else { height as u32 };
    Ok((width, height))
}

// Small adaptive binary-tree context used only to inspect the first three
// JB2 integers. Adapted from djvu-jb2's bounded integer decoder (MIT; see
// docs/licenses/THIRD-PARTY.txt); the full image decode remains in djvu-jb2.
struct DjvuNumberContext {
    probability: Vec<u8>,
    left: Vec<u32>,
    right: Vec<u32>,
}

impl DjvuNumberContext {
    fn new() -> Self {
        Self {
            probability: vec![0, 0],
            left: vec![0, 0],
            right: vec![0, 0],
        }
    }

    fn child(&mut self, node: usize, right: bool) -> usize {
        let current = if right {
            self.right[node]
        } else {
            self.left[node]
        };
        if current == 0 {
            let index = self.probability.len() as u32;
            self.probability.push(0);
            self.left.push(0);
            self.right.push(0);
            if right {
                self.right[node] = index;
            } else {
                self.left[node] = index;
            }
            index as usize
        } else {
            current as usize
        }
    }
}

fn decode_jb2_number(
    decoder: &mut ZpDecoder<'_>,
    context: &mut DjvuNumberContext,
    mut low: i32,
    mut high: i32,
) -> i32 {
    let mut negative = false;
    let mut cutoff = 0i32;
    let mut phase = 1u32;
    let mut range = u32::MAX;
    let mut node = 1usize;
    while range != 1 {
        let decision = if low >= cutoff {
            true
        } else if high >= cutoff {
            decoder.decode_bit(&mut context.probability[node])
        } else {
            false
        };
        node = context.child(node, decision);
        match phase {
            1 => {
                negative = !decision;
                if negative {
                    let temp = -low - 1;
                    low = -high - 1;
                    high = temp;
                }
                phase = 2;
                cutoff = 1;
            }
            2 => {
                if !decision {
                    phase = 3;
                    range = ((cutoff + 1) / 2) as u32;
                    if range == 1 {
                        cutoff = 0;
                    } else {
                        cutoff -= (range / 2) as i32;
                    }
                } else {
                    cutoff = cutoff * 2 + 1;
                }
            }
            _ => {
                range /= 2;
                if range == 0 {
                    range = 1;
                }
                if range != 1 {
                    if decision {
                        cutoff += (range / 2) as i32;
                    } else {
                        cutoff -= (range / 2) as i32;
                    }
                } else if !decision {
                    cutoff -= 1;
                }
            }
        }
    }
    if negative { -cutoff - 1 } else { cutoff }
}

fn sample_fgbz_color(
    colors: &[[u8; 3]],
    indices: &[i16],
    bitmap: &djvu_rs::Bitmap,
    blit_map: &[i32],
    x: u32,
    y: u32,
    page_width: u32,
    page_height: u32,
) -> [u8; 3] {
    let fallback = colors.first().copied().unwrap_or([0, 0, 0]);
    if bitmap.width == 0 || bitmap.height == 0 || page_width == 0 || page_height == 0 {
        return fallback;
    }
    let mx = (((u64::from(x) * 2 + 1) * u64::from(bitmap.width)) / (u64::from(page_width) * 2))
        .min(u64::from(bitmap.width - 1)) as usize;
    let my = (((u64::from(y) * 2 + 1) * u64::from(bitmap.height)) / (u64::from(page_height) * 2))
        .min(u64::from(bitmap.height - 1)) as usize;
    let Some(&blit_index) = blit_map.get(my.saturating_mul(bitmap.width as usize) + mx) else {
        return fallback;
    };
    if blit_index < 0 {
        return fallback;
    }
    let blit_index = blit_index as usize;
    let color_index = if indices.is_empty() {
        blit_index
    } else {
        match indices.get(blit_index).copied() {
            Some(color_index) if color_index >= 0 => color_index as usize,
            _ => return fallback,
        }
    };
    colors.get(color_index).copied().unwrap_or(fallback)
}

fn display_to_native(
    x: u32,
    y: u32,
    page_width: u32,
    page_height: u32,
    rotation: Rotation,
) -> (u32, u32) {
    match rotation {
        Rotation::None => (x, y),
        Rotation::Rot180 => (
            page_width.saturating_sub(1).saturating_sub(x),
            page_height.saturating_sub(1).saturating_sub(y),
        ),
        Rotation::Cw90 => (y, page_height.saturating_sub(1).saturating_sub(x)),
        Rotation::Ccw90 => (page_width.saturating_sub(1).saturating_sub(y), x),
    }
}

fn sample_mask(
    bitmap: &djvu_rs::Bitmap,
    x: u32,
    y: u32,
    page_width: u32,
    page_height: u32,
) -> bool {
    if bitmap.width == 0 || bitmap.height == 0 || page_width == 0 || page_height == 0 {
        return false;
    }
    let sx = (((u64::from(x) * 2 + 1) * u64::from(bitmap.width)) / (u64::from(page_width) * 2))
        .min(u64::from(bitmap.width - 1)) as u32;
    let sy = (((u64::from(y) * 2 + 1) * u64::from(bitmap.height)) / (u64::from(page_height) * 2))
        .min(u64::from(bitmap.height - 1)) as u32;
    bitmap.get(sx, sy)
}

fn sample_pixmap_gray(
    pixmap: &djvu_rs::Pixmap,
    x: u32,
    y: u32,
    page_width: u32,
    page_height: u32,
) -> u8 {
    if pixmap.width == 0 || pixmap.height == 0 || page_width == 0 || page_height == 0 {
        return 255;
    }
    let fx = ((f64::from(x) + 0.5) * f64::from(pixmap.width) / f64::from(page_width) - 0.5)
        .clamp(0.0, f64::from(pixmap.width - 1));
    let fy = ((f64::from(y) + 0.5) * f64::from(pixmap.height) / f64::from(page_height) - 0.5)
        .clamp(0.0, f64::from(pixmap.height - 1));
    let x0 = fx.floor() as u32;
    let y0 = fy.floor() as u32;
    let x1 = (x0 + 1).min(pixmap.width - 1);
    let y1 = (y0 + 1).min(pixmap.height - 1);
    let luma = |px: u32, py: u32| {
        let offset = ((py * pixmap.width + px) * 4) as usize;
        let rgba = &pixmap.data[offset..offset + 4];
        f64::from(grayscale([rgba[0], rgba[1], rgba[2]]))
    };
    let top = luma(x0, y0) * (1.0 - fx.fract()) + luma(x1, y0) * fx.fract();
    let bottom = luma(x0, y1) * (1.0 - fx.fract()) + luma(x1, y1) * fx.fract();
    (top * (1.0 - fy.fract()) + bottom * fy.fract()).round() as u8
}

fn decode_jpeg_layer(bytes: &[u8]) -> Result<djvu_rs::Pixmap, DjvuError> {
    if bytes.len() > MAX_DJVU_BYTES {
        return Err(DjvuError::TooLarge);
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg);
    let mut limits = Limits::default();
    limits.max_image_width = Some(crate::comic::MAX_IMAGE_SIDE);
    limits.max_image_height = Some(crate::comic::MAX_IMAGE_SIDE);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|_| DjvuError::RenderFailed)?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if !crate::comic::image_dimensions_valid(width, height)
        || pixels > MAX_PAGE_PIXELS
        || decoder.total_bytes() > 32 * 1024 * 1024
    {
        return Err(DjvuError::InvalidPageSize);
    }
    let rgba = DynamicImage::from_decoder(decoder)
        .map_err(|_| DjvuError::RenderFailed)?
        .to_rgba8();
    let expected = usize::try_from(pixels)
        .ok()
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(DjvuError::InvalidPageSize)?;
    if rgba.as_raw().len() != expected {
        return Err(DjvuError::RenderFailed);
    }
    Ok(djvu_rs::Pixmap {
        width,
        height,
        data: rgba.into_raw(),
    })
}

fn pixmap_has_valid_storage(pixmap: &djvu_rs::Pixmap) -> bool {
    usize::try_from(pixmap.width)
        .ok()
        .and_then(|width| {
            usize::try_from(pixmap.height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(4))
        .is_some_and(|expected| expected == pixmap.data.len())
}

fn grayscale(rgb: [u8; 3]) -> u8 {
    ((54 * u16::from(rgb[0]) + 183 * u16::from(rgb[1]) + 19 * u16::from(rgb[2]) + 128) >> 8) as u8
}

fn project_grayscale(
    source: &[u8],
    (source_width, source_height): (f32, f32),
    request: RenderRequest,
    transform: Affine,
) -> Result<Vec<u8>, DjvuError> {
    let width = request.width as usize;
    let height = request.height as usize;
    let Some(output_len) = width.checked_mul(height) else {
        return Err(DjvuError::InvalidViewport);
    };
    if output_len > MAX_VIEWPORT_PIXELS as usize {
        return Err(DjvuError::InvalidViewport);
    }
    let source_width = source_width as usize;
    let source_height = source_height as usize;
    if source.len() != source_width.saturating_mul(source_height) {
        return Err(DjvuError::InvalidPageSize);
    }
    let inverse = transform.inverse();
    let step = inverse.as_coeffs();
    if !step.into_iter().all(f64::is_finite) {
        return Err(DjvuError::InvalidViewport);
    }
    let bounds = Rect::new(0.0, 0.0, source_width as f64, source_height as f64);
    let mut output = vec![255; output_len];
    for y in 0..height {
        let mut point = inverse * Point::new(0.5, y as f64 + 0.5);
        for pixel in &mut output[y * width..(y + 1) * width] {
            if bounds.contains(point) {
                let sx = (point.x - 0.5).clamp(0.0, source_width.saturating_sub(1) as f64);
                let sy = (point.y - 0.5).clamp(0.0, source_height.saturating_sub(1) as f64);
                let x0 = sx as usize;
                let y0 = sy as usize;
                let x1 = (x0 + 1).min(source_width - 1);
                let y1 = (y0 + 1).min(source_height - 1);
                let top = f64::from(source[y0 * source_width + x0]) * (1.0 - sx.fract())
                    + f64::from(source[y0 * source_width + x1]) * sx.fract();
                let bottom = f64::from(source[y1 * source_width + x0]) * (1.0 - sx.fract())
                    + f64::from(source[y1 * source_width + x1]) * sx.fract();
                *pixel = (top * (1.0 - sy.fract()) + bottom * sy.fract()).round() as u8;
            }
            point.x += step[0];
            point.y += step[1];
        }
    }
    Ok(output)
}

fn wavelet_coefficients(header: &[u8]) -> Result<u64, DjvuError> {
    let [0, _, major, _, w0, w1, h0, h1, _, ..] = header else {
        return Err(DjvuError::UnsupportedOrDamaged);
    };
    let width = u64::from(u16::from_be_bytes([*w0, *w1]));
    let height = u64::from(u16::from_be_bytes([*h0, *h1]));
    if width == 0 || height == 0 {
        return Err(DjvuError::InvalidPageSize);
    }
    // IW44 allocates one 32 × 32 block of i16 coefficients per plane.
    let planes = if major & 0x80 == 0 { 3 } else { 1 };
    Ok(width.div_ceil(32) * height.div_ceil(32) * 1024 * 2 * planes)
}

fn validate_iff_chunks(mut bytes: &[u8], depth: usize, count: &mut usize) -> Result<(), DjvuError> {
    if depth > MAX_IFF_DEPTH {
        return Err(DjvuError::UnsupportedOrDamaged);
    }
    while !bytes.is_empty() {
        let [a, b, c, d, l0, l1, l2, l3, ..] = bytes else {
            return Err(DjvuError::UnsupportedOrDamaged);
        };
        *count += 1;
        if *count > MAX_IFF_CHUNKS {
            return Err(DjvuError::UnsupportedOrDamaged);
        }
        let size = u32::from_be_bytes([*l0, *l1, *l2, *l3]) as usize;
        let end = 8_usize
            .checked_add(size)
            .ok_or(DjvuError::UnsupportedOrDamaged)?;
        let payload = bytes.get(8..end).ok_or(DjvuError::UnsupportedOrDamaged)?;
        if matches!(&[*a, *b, *c, *d], b"FORM" | b"LIST" | b"CAT " | b"PROP") {
            let children = payload.get(4..).ok_or(DjvuError::UnsupportedOrDamaged)?;
            validate_iff_chunks(children, depth + 1, count)?;
        }
        if end == bytes.len() {
            break;
        }
        bytes = bytes
            .get(end + size % 2..)
            .ok_or(DjvuError::UnsupportedOrDamaged)?;
    }
    Ok(())
}

fn display_size(page: &Page<'_>) -> Result<(f32, f32), DjvuError> {
    let (width, height) = (page.display_width(), page.display_height());
    if width == 0 || height == 0 {
        return Err(DjvuError::InvalidPageSize);
    }
    Ok((width as f32, height as f32))
}

fn read_text(document: &Document, page: &Page<'_>) -> Result<PdfPageText, DjvuError> {
    let inner = document
        .inner()
        .page(page.index())
        .map_err(|_| DjvuError::TextExtractionFailed)?;
    let truncated = || PdfPageText {
        truncated: true,
        ..PdfPageText::default()
    };
    if [b"TXTz", b"TXTa"].into_iter().any(|id| {
        inner
            .raw_chunk(id)
            .is_some_and(|data| data.len() > MAX_TEXT_LAYER_BYTES)
    }) {
        return Ok(truncated());
    }
    // djvu-bzz applies its own decoded-output limit before this text-specific check.
    let Some(payload) = inner
        .chunk_payload(b"TXTz", b"TXTa")
        .map_err(|_| DjvuError::TextExtractionFailed)?
    else {
        return Ok(PdfPageText::default());
    };
    if !text_layer_within_budget(&payload)? {
        return Ok(truncated());
    }
    let mut layer = djvu_rs::text::parse_text_layer(&payload, page.height())
        .map_err(|_| DjvuError::TextExtractionFailed)?;
    let (width, height) = (page.display_width(), page.display_height());
    if page.rotation() != Rotation::None {
        layer = layer.transform(page.width(), page.height(), page.rotation(), width, height);
    }

    let mut text = layer.text;
    let cut = text.floor_char_boundary(MAX_TEXT_BYTES);
    let is_truncated = cut != text.len();
    text.truncate(cut);
    let mut result = PdfPageText {
        text,
        truncated: is_truncated,
        ..PdfPageText::default()
    };
    let mut lines = SpanCursor::default();
    let mut words = SpanCursor::default();
    let mut pending: Vec<&TextZone> = layer.zones.iter().rev().collect();
    while let Some(zone) = pending.pop() {
        let (cursor, spans) = match zone.kind {
            TextZoneKind::Line => (&mut lines, &mut result.lines),
            TextZoneKind::Word | TextZoneKind::Character => (&mut words, &mut result.words),
            _ => {
                pending.extend(zone.children.iter().rev());
                continue;
            }
        };
        let content = zone
            .text
            .trim_matches(|ch: char| ch.is_whitespace() || ch.is_ascii_control());
        if let Some(bytes) = cursor.next(&result.text, content)
            && let Some(bounds) = zone_bounds(zone, width, height)
        {
            spans.push(PdfTextSpan { bytes, bounds });
        }
        if zone.kind == TextZoneKind::Line {
            pending.extend(zone.children.iter().rev());
        }
    }
    // DjVu paragraph and region separators are single-byte controls. Preserve range offsets.
    result.text = result
        .text
        .chars()
        .map(|ch| match ch {
            '\0' | '\u{b}' | '\u{1d}' | '\u{1f}' => '\n',
            ch if ch.is_ascii_control() && ch != '\n' && ch != '\t' => ' ',
            ch => ch,
        })
        .collect();
    Ok(result)
}

fn text_layer_within_budget(payload: &[u8]) -> Result<bool, DjvuError> {
    let length = payload
        .first_chunk::<3>()
        .ok_or(DjvuError::TextExtractionFailed)?;
    let text_len = u24(length);
    let text_end = 3 + text_len;
    if text_end > payload.len() {
        return Err(DjvuError::TextExtractionFailed);
    }
    if payload.len() > MAX_TEXT_LAYER_BYTES || text_len > MAX_TEXT_BYTES {
        return Ok(false);
    }
    // A zone record has a signed text length at byte 11. The upstream parser
    // copies each zone's slice, so bound duplicate claims before it allocates.
    let records = payload.get(text_end + 1..).unwrap_or_default();
    let mut claims = 0usize;
    for record in records.as_chunks::<ZONE_BYTES>().0 {
        if record[11] & 0x80 == 0 {
            claims += u24(&record[11..14]);
            if claims > MAX_ZONE_TEXT_BYTES {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn u24(bytes: &[u8]) -> usize {
    usize::from(bytes[0]) << 16 | usize::from(bytes[1]) << 8 | usize::from(bytes[2])
}

struct SpanCursor {
    offset: usize,
    budget: usize,
}

impl Default for SpanCursor {
    fn default() -> Self {
        Self {
            offset: 0,
            budget: MAX_TEXT_BYTES * 2,
        }
    }
}

impl SpanCursor {
    fn next(&mut self, text: &str, zone: &str) -> Option<Range<usize>> {
        if zone.is_empty() {
            return None;
        }
        let remaining = &text[self.offset..];
        let search = &remaining[..remaining.floor_char_boundary(self.budget)];
        let Some(index) = search.find(zone) else {
            self.budget -= search.len();
            return None;
        };
        let start = self.offset + index;
        self.offset = start + zone.len();
        self.budget -= index + zone.len();
        Some(start..self.offset)
    }
}

fn zone_bounds(zone: &TextZone, width: u32, height: u32) -> Option<PdfTextRect> {
    let rect = &zone.rect;
    let x1 = rect.x.saturating_add(rect.width).min(width);
    let y1 = rect.y.saturating_add(rect.height).min(height);
    (x1 > rect.x && y1 > rect.y).then(|| PdfTextRect {
        x0: rect.x as f32 / width as f32,
        y0: rect.y as f32 / height as f32,
        x1: x1 as f32 / width as f32,
        y1: y1 as f32 / height as f32,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn estimates_wavelet_planes_before_rendering() {
        let small = [0, 1, 0x81, 2, 0, 33, 0, 1, 0];
        assert_eq!(wavelet_coefficients(&small), Ok(2 * 1024 * 2));
        let oversized = [0, 1, 1, 2, 0xff, 0xff, 0xff, 0xff, 0];
        assert!(wavelet_coefficients(&oversized).unwrap() > MAX_WAVELET_COEFFICIENT_BYTES);
        assert!(wavelet_coefficients(&[0, 1, 1]).is_err());
    }

    #[test]
    fn checks_iff_chunk_lengths_nesting_and_count_before_decoding() {
        let empty_chunk = b"INFO\0\0\0\0";
        assert!(validate_iff_chunks(empty_chunk, MAX_IFF_DEPTH, &mut 0).is_ok());
        assert!(validate_iff_chunks(empty_chunk, MAX_IFF_DEPTH + 1, &mut 0).is_err());
        let mut count = MAX_IFF_CHUNKS;
        assert!(validate_iff_chunks(empty_chunk, 0, &mut count).is_err());
        assert!(validate_iff_chunks(b"INFO\xff\xff\xff\xff", 0, &mut 0).is_err());
    }
    use djvu_rs::Bitmap;
    use djvu_rs::TextLayer;
    use djvu_rs::text::Rect;

    fn chunk(output: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        output.extend_from_slice(id);
        output.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        output.extend_from_slice(payload);
        if !payload.len().is_multiple_of(2) {
            output.push(0);
        }
    }

    #[cfg(feature = "kindle")]
    #[test]
    fn arbitrary_djvu_rotation_places_ink_under_transformed_word() {
        use hayro::kurbo::{Affine, Point};
        let book = Djvu::open(document(0, false)).unwrap();
        let size = book.page_size(0).unwrap();
        let word = book.page_text(0).unwrap().words[0].bounds;
        let center = Point::new(
            f64::from((word.x0 + word.x1) * size.0 / 2.0),
            f64::from((word.y0 + word.y1) * size.1 / 2.0),
        );
        let correction = Affine::translate((32.0, 20.0))
            * Affine::rotate(13.0_f64.to_radians())
            * Affine::translate((-32.0, -20.0));
        for turns in 0..4 {
            let request = RenderRequest {
                width: 1050,
                height: 1070,
                scale: 14.0,
                x: 90.0,
                y: 210.0,
                turns,
            };
            let target = request.page_to_viewport(size).unwrap() * correction * center;
            let pixels = book.render_transformed(0, request, correction).unwrap();
            assert!(pixels[target.y as usize * 1050 + target.x as usize] < 64);
        }
    }

    pub(crate) fn document(rotation: u8, compressed_text: bool) -> Vec<u8> {
        document_with_background(rotation, compressed_text, false)
    }

    pub(crate) fn grayscale_document() -> Vec<u8> {
        document_with_background(1, true, true)
    }

    fn document_with_background(rotation: u8, compressed_text: bool, grayscale: bool) -> Vec<u8> {
        // Original synthetic page with a dark region under a two-word text layer.
        let (width, height) = (64, 40);
        let mut bitmap = Bitmap::new(width, height);
        for y in 8..15 {
            for x in 12..25 {
                bitmap.set_black(x, y);
            }
        }
        let word = |text: &str, x| TextZone {
            kind: TextZoneKind::Word,
            rect: Rect {
                x,
                y: 8,
                width: 13,
                height: 7,
            },
            text: text.to_owned(),
            children: Vec::new(),
        };
        let line = TextZone {
            kind: TextZoneKind::Line,
            rect: Rect {
                x: 12,
                y: 8,
                width: 32,
                height: 7,
            },
            text: "Tide café".to_owned(),
            children: vec![word("Tide", 12), word("café", 31)],
        };
        let layer = TextLayer {
            text: line.text.clone(),
            zones: vec![TextZone {
                kind: TextZoneKind::Page,
                rect: Rect {
                    x: 0,
                    y: 0,
                    width,
                    height,
                },
                text: line.text.clone(),
                children: vec![line],
            }],
        };
        let text = djvu_rs::text_encode::encode_text_layer(&layer, height);
        let mask = djvu_rs::jb2_encode::encode_jb2(&bitmap);
        let mut form = b"DJVU".to_vec();
        chunk(
            &mut form,
            b"INFO",
            &[0, width as u8, 0, height as u8, 24, 0, 44, 1, 22, rotation],
        );
        chunk(&mut form, b"Sjbz", &mask);
        if grayscale {
            use djvu_rs::{GrayPixmap, iw44_encode};
            let gradient = GrayPixmap {
                width,
                height,
                data: (0..height)
                    .flat_map(|y| (0..width).map(move |x| (80 + 2 * x + y) as u8))
                    .collect(),
            };
            for patch in iw44_encode::encode_iw44_gray(&gradient, &Default::default()) {
                chunk(&mut form, b"BG44", &patch);
            }
        }
        if compressed_text {
            chunk(&mut form, b"TXTz", &djvu_rs::bzz_encode::bzz_encode(&text));
        } else {
            chunk(&mut form, b"TXTa", &text);
        }
        let mut output = b"AT&T".to_vec();
        chunk(&mut output, b"FORM", &form);
        output
    }

    fn solid_jpeg(rgb: [u8; 3]) -> Vec<u8> {
        use image::ImageEncoder;
        let (width, height) = (64, 40);
        let pixels = rgb.repeat((width * height) as usize);
        let mut output = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut output)
            .write_image(&pixels, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
        output
    }

    fn jpeg_layer_document() -> Vec<u8> {
        let (width, height) = (64, 40);
        let mut bitmap = Bitmap::new(width, height);
        for y in 8..15 {
            for x in 12..25 {
                bitmap.set_black(x, y);
            }
        }
        let mut form = b"DJVU".to_vec();
        chunk(
            &mut form,
            b"INFO",
            &[0, width as u8, 0, height as u8, 24, 0, 44, 1, 22, 1],
        );
        chunk(
            &mut form,
            b"Sjbz",
            &djvu_rs::jb2_encode::encode_jb2(&bitmap),
        );
        chunk(&mut form, b"BGjp", &solid_jpeg([60, 80, 100]));
        chunk(&mut form, b"FGjp", &solid_jpeg([200, 10, 20]));
        let mut output = b"AT&T".to_vec();
        chunk(&mut output, b"FORM", &form);
        output
    }

    fn palette_layer_document() -> Vec<u8> {
        let (width, height) = (64, 40);
        let mut bitmap = Bitmap::new(width, height);
        for y in 8..15 {
            for x in 12..25 {
                bitmap.set_black(x, y);
            }
        }
        let mut form = b"DJVU".to_vec();
        chunk(
            &mut form,
            b"INFO",
            &[0, width as u8, 0, height as u8, 24, 0, 44, 1, 22, 1],
        );
        chunk(
            &mut form,
            b"Sjbz",
            &djvu_rs::jb2_encode::encode_jb2(&bitmap),
        );
        let fgbz = djvu_rs::fgbz_encode::encode_fgbz(
            &[djvu_rs::fgbz_encode::FgbzColor {
                r: 220,
                g: 20,
                b: 40,
            }],
            None,
        )
        .unwrap();
        chunk(&mut form, b"FGbz", &fgbz);
        let mut output = b"AT&T".to_vec();
        chunk(&mut output, b"FORM", &form);
        output
    }

    #[test]
    fn djvu_layer_modes_render_the_selected_layer_and_reject_missing_layers() {
        let request = RenderRequest {
            width: 64,
            height: 40,
            scale: 1.0,
            x: 0.0,
            y: 0.0,
            turns: 0,
        };
        let bitonal = Djvu::open(document(1, true)).unwrap();
        let mask = bitonal
            .render_transformed_mode(0, request, Affine::IDENTITY, DjvuRenderMode::MaskOnly)
            .unwrap();
        assert_eq!(mask[8 * 64 + 12], 0);
        assert_eq!(mask[0], 255);
        assert_eq!(
            bitonal.render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::BlackAndWhite,
            ),
            Ok(mask)
        );
        assert_eq!(
            bitonal.render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::ColorOnly,
            ),
            Err(DjvuError::RenderFailed)
        );
        assert_eq!(
            bitonal.render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::ColorBackground,
            ),
            Err(DjvuError::RenderFailed)
        );

        let color = Djvu::open(grayscale_document()).unwrap();
        let composite = color.render(0, request).unwrap();
        assert_eq!(
            color
                .render_transformed_mode(0, request, Affine::IDENTITY, DjvuRenderMode::ColorOnly,)
                .unwrap(),
            composite
        );
        assert_eq!(
            color
                .render_transformed_mode(
                    0,
                    request,
                    Affine::IDENTITY,
                    DjvuRenderMode::BlackAndWhite,
                )
                .unwrap(),
            composite
        );
        let background = color
            .render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::ColorBackground,
            )
            .unwrap();
        assert_ne!(background, composite);
        assert_ne!(background[0], 255);
        assert_eq!(
            color.render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::ColorForeground,
            ),
            Err(DjvuError::RenderFailed)
        );

        let jpeg_layers = Djvu::open(jpeg_layer_document()).unwrap();
        let jpeg_background = jpeg_layers
            .render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::ColorBackground,
            )
            .unwrap();
        assert!(jpeg_background[0] < 200);
        let jpeg_foreground = jpeg_layers
            .render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::ColorForeground,
            )
            .unwrap();
        assert!(jpeg_foreground[8 * 64 + 12] < 255);
        assert_eq!(jpeg_foreground[0], 255);

        let palette_layers = Djvu::open(palette_layer_document()).unwrap();
        let palette_foreground = palette_layers
            .render_transformed_mode(
                0,
                request,
                Affine::IDENTITY,
                DjvuRenderMode::ColorForeground,
            )
            .unwrap();
        assert!(palette_foreground[8 * 64 + 12] < 120);
        assert_eq!(palette_foreground[0], 255);

        let rotated = Djvu::open(document(5, true)).unwrap();
        let size = rotated.page_size(0).unwrap();
        let word = rotated.page_text(0).unwrap().words[0].bounds;
        let point = Point::new(
            f64::from((word.x0 + word.x1) * size.0 / 2.0),
            f64::from((word.y0 + word.y1) * size.1 / 2.0),
        );
        let rotated_request = RenderRequest {
            width: 80,
            height: 100,
            scale: 1.0,
            x: 9.0,
            y: 11.0,
            turns: 0,
        };
        let target = rotated_request.page_to_viewport(size).unwrap() * point;
        let rotated_mask = rotated
            .render_transformed_mode(
                0,
                rotated_request,
                Affine::IDENTITY,
                DjvuRenderMode::MaskOnly,
            )
            .unwrap();
        assert!(rotated_mask[target.y as usize * 80 + target.x as usize] < 64);
    }

    #[test]
    fn fgbz_palette_parser_bounds_untrusted_index_counts_before_decompression() {
        // One palette color (three bytes), then a 24-bit index count far above the limit.
        let oversized = [0x80, 0, 1, 0, 0, 0, 0xff, 0xff, 0xff];
        assert_eq!(
            decode_fgbz_palette(&oversized),
            Err(DjvuError::InvalidPageSize)
        );
        assert_eq!(
            decode_fgbz_palette(&[0, 0, 1, 0]),
            Err(DjvuError::RenderFailed)
        );
    }

    #[test]
    fn jb2_dimension_probe_reads_the_header_and_rejects_large_palette_maps_early() {
        let normal = djvu_rs::jb2_encode::encode_jb2(&Bitmap::new(64, 40));
        assert_eq!(jb2_image_dimensions(&normal), Ok((64, 40)));

        let oversized = djvu_rs::jb2_encode::encode_jb2(&Bitmap::new(2049, 2049));
        let (width, height) = jb2_image_dimensions(&oversized).unwrap();
        assert!(u64::from(width) * u64::from(height) > MAX_FGBZ_PIXELS);
    }

    #[test]
    fn maps_text_geometry_to_the_same_panned_rotated_raster() {
        let normal = Djvu::open(document(1, true)).unwrap();
        let rotated = Djvu::open(document(5, false)).unwrap();
        assert_eq!(normal.page_count(), 1);
        assert_eq!(normal.page_size(0).unwrap(), (64.0, 40.0));
        assert_eq!(rotated.page_size(0).unwrap(), (40.0, 64.0));
        let mut frames = Vec::new();
        for (document, turns) in [(&normal, 1), (&rotated, 0)] {
            let request = RenderRequest {
                width: 53,
                height: 66,
                scale: 1.0,
                x: 4.0,
                y: -6.0,
                turns,
            };
            let text = document.page_text(0).unwrap();
            assert_eq!(text.text, "Tide café");
            assert_eq!(text.lines[0].bytes, 0..10);
            assert_eq!(
                text.words
                    .iter()
                    .map(|span| &text.text[span.bytes.clone()])
                    .collect::<Vec<_>>(),
                ["Tide", "café"]
            );
            let area = text.words[0]
                .bounds
                .in_viewport(document.page_size(0).unwrap(), request)
                .unwrap();
            let frame = document.render(0, request).unwrap();
            let width = request.width as usize;
            assert_eq!(frame.len(), width * request.height as usize);
            assert!(
                (area.y0.ceil() as usize..area.y1.floor() as usize).any(|y| {
                    (area.x0.ceil() as usize..area.x1.floor() as usize)
                        .any(|x| frame[y * width + x] < 64)
                })
            );
            assert!(frame.chunks_exact(width).all(|row| row[0] == 255));
            frames.push(frame);
        }
        assert_eq!(frames[0], frames[1]);
    }

    #[test]
    fn validates_viewport_and_bounds_duplicate_text_slices() {
        let doc = Djvu::open(document(1, false)).unwrap();
        assert_eq!(doc.page_text(1), Err(DjvuError::MissingPage));
        let request = RenderRequest {
            width: 80,
            height: 80,
            scale: 1.0,
            x: 100.0,
            y: 100.0,
            turns: 2,
        };
        assert_eq!(doc.render(0, request), Ok(vec![255; 80 * 80]));
        assert_eq!(
            doc.render(
                0,
                RenderRequest {
                    width: u32::MAX,
                    ..request
                }
            ),
            Err(DjvuError::InvalidViewport)
        );
        let mut oversized_zone = vec![0u8; 4 + ZONE_BYTES];
        oversized_zone[4 + 11] = 0x20;
        assert_eq!(text_layer_within_budget(&oversized_zone), Ok(false));
        assert_eq!(
            text_layer_within_budget(b"\0\0\x09"),
            Err(DjvuError::TextExtractionFailed)
        );
    }
}
