//! Static SVG illustrations with optional bounded raster resources from the open book.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{GrayImage, ImageDecoder};
use resvg::{tiny_skia, usvg};
use roxmltree::{Document, ParsingOptions};

use crate::Result;

pub(crate) const MAX_SVG_BYTES: usize = 256 * 1024;
pub(crate) const MAX_SVG_SIDE: u32 = 2_048;
pub(crate) const MAX_SVG_PIXELS: usize = 2 * 1024 * 1024;
const MAX_XML_NODES: u32 = 4_096;
const MAX_DEPTH: u32 = 32;
const MAX_VECTOR_BYTES: usize = 128 * 1024;
const MAX_INTRINSIC_SIDE: f64 = 32_768.0;
const MAX_PAINT_PIXELS: usize = 64 * 1024 * 1024;
const MAX_IMAGE_METADATA_CHUNKS: usize = 65_536;
const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";
const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";

pub(crate) fn is_package_svg(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("svg"))
}

/// Read bounded natural dimensions for a package SVG without rasterizing it.
/// The same static subset and XML limits used by the renderer reject external
/// resources, document types, and unsupported vector content before usvg sees
/// the tree.
pub(crate) fn intrinsic_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() > MAX_SVG_BYTES || bytes.starts_with(&[0x1f, 0x8b]) {
        return Err("SVG must be uncompressed UTF-8 within 256 KiB".into());
    }
    let xml = std::str::from_utf8(bytes)?;
    if xml.contains("<!DOCTYPE") {
        return Err("SVG document type declarations are unsupported".into());
    }
    let document = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: MAX_XML_NODES,
            ..Default::default()
        },
    )?;
    validate(document.root_element(), false)?;
    let options = usvg::Options {
        max_depth: MAX_DEPTH,
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&document, &options)?;
    let width = f64::from(tree.size().width());
    let height = f64::from(tree.size().height());
    if !width.is_finite()
        || !height.is_finite()
        || !(1.0..=MAX_INTRINSIC_SIDE).contains(&width)
        || !(1.0..=MAX_INTRINSIC_SIDE).contains(&height)
    {
        return Err("SVG viewport dimensions are outside the supported range".into());
    }
    let dimensions = (width.ceil() as u32, height.ceil() as u32);
    if !crate::comic::image_dimensions_valid(dimensions.0, dimensions.1) {
        return Err("SVG natural dimensions exceed Reader's image limit".into());
    }
    Ok(dimensions)
}

pub(crate) fn rasterize(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    available_pixels: usize,
) -> Result<GrayImage> {
    rasterize_with_size(bytes, max_width, max_height, available_pixels, None)
}

/// Rasterize a generated static SVG with bounded images supplied by the
/// enclosing document package. Resource names are opaque renderer-local keys;
/// the SVG parser never resolves them as filesystem or network paths.
pub(crate) fn rasterize_with_resources(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    available_pixels: usize,
    resources: &HashMap<String, Vec<u8>>,
) -> Result<GrayImage> {
    let xml = std::str::from_utf8(bytes)?;
    let (viewport, _) = pixmap_with_images(
        None,
        "",
        xml,
        max_width,
        max_height,
        available_pixels,
        None,
        Some(resources),
    )?;
    grayscale_pixmap(viewport)
}

pub(crate) fn rasterize_with_size(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    available_pixels: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
) -> Result<GrayImage> {
    let viewport = standalone_pixmap(bytes, max_width, max_height, available_pixels, css_size)?;
    grayscale_pixmap(viewport)
}

pub(crate) fn rasterize_with_background(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    available_pixels: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
    background: u8,
) -> Result<GrayImage> {
    let viewport = standalone_pixmap(bytes, max_width, max_height, available_pixels, css_size)?;
    grayscale_pixmap_on(viewport, background)
}

// Preserve vector-only rendering exactly. Only previously rejected standalone
// documents may take the self-contained data-image fallback.
fn standalone_pixmap(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    available_pixels: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
) -> Result<tiny_skia::Pixmap> {
    match render_pixmap(
        bytes,
        max_width,
        max_height,
        available_pixels,
        css_size,
        None,
    ) {
        Ok(viewport) => Ok(viewport),
        Err(original) => {
            let fallback = std::str::from_utf8(bytes).ok().and_then(|xml| {
                pixmap_with_images(
                    None,
                    "",
                    xml,
                    max_width,
                    max_height,
                    available_pixels,
                    css_size,
                    None,
                )
                .ok()
            });
            fallback.map(|(viewport, _)| viewport).ok_or(original)
        }
    }
}

fn grayscale_pixmap(viewport: tiny_skia::Pixmap) -> Result<GrayImage> {
    grayscale_pixmap_on(viewport, 255)
}

fn grayscale_pixmap_on(viewport: tiny_skia::Pixmap, background: u8) -> Result<GrayImage> {
    GrayImage::from_raw(
        viewport.width(),
        viewport.height(),
        crate::grayscale_on(viewport.data(), background).collect(),
    )
    .ok_or_else(|| "SVG pixels have unexpected dimensions".into())
}

/// Detach a supported graphic from its XHTML without losing inherited XML
/// namespace bindings. Prefixes on descendants continue to resolve normally.
pub(crate) fn inline_source(node: roxmltree::Node<'_, '_>, xhtml: &str) -> Option<String> {
    if node.range().len() > MAX_SVG_BYTES
        || node.descendants().take(MAX_XML_NODES as usize + 1).count() > MAX_XML_NODES as usize
    {
        return None;
    }
    let escape = |value: &str| {
        value
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
    };
    let mut xml = format!("<svg xmlns=\"{SVG_NAMESPACE}\"");
    for namespace in node.namespaces() {
        if let Some(prefix) = namespace.name()
            && prefix != "xml"
        {
            write!(xml, " xmlns:{prefix}=\"{}\"", escape(namespace.uri())).ok()?;
        }
    }
    for attribute in node.attributes() {
        if attribute.namespace().is_none() && attribute.name() == "style" {
            let style = static_presentation_style(attribute.value())?;
            if !style.is_empty() {
                write!(xml, " style=\"{}\"", escape(&style)).ok()?;
            }
            continue;
        }
        write!(
            xml,
            " {}=\"{}\"",
            attribute.name(),
            escape(attribute.value())
        )
        .ok()?;
    }
    xml.push('>');
    if let (Some(first), Some(last)) = (node.first_child(), node.last_child()) {
        xml.push_str(&xhtml[first.range().start..last.range().end]);
    }
    xml.push_str("</svg>");
    if xml.len() > MAX_SVG_BYTES {
        return None;
    }
    let detached = roxmltree::Document::parse(&xml).ok()?;
    validate(detached.root_element(), true).ok()?;
    Some(xml)
}

pub(crate) fn original_package_image(
    book: &mut crate::epub::Book,
    path: &str,
    bytes: &[u8],
) -> Result<crate::comic::ImagePage> {
    let (gray, _) = render_inline(
        book,
        path,
        std::str::from_utf8(bytes)?,
        MAX_SVG_SIDE,
        MAX_SVG_SIDE,
        8 * 1024 * 1024,
        None,
    )?;
    crate::comic::ImagePage::from_grayscale(gray.width(), gray.height(), gray.into_raw())
}

pub(crate) fn render_inline(
    book: &mut crate::epub::Book,
    chapter: &str,
    xml: &str,
    width: u32,
    height: u32,
    budget: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
) -> Result<(GrayImage, usize)> {
    let (viewport, cost) = inline_pixmap(book, chapter, xml, width, height, budget, css_size)?;
    Ok((grayscale_pixmap(viewport)?, cost))
}

pub(crate) fn render_inline_with_background(
    book: &mut crate::epub::Book,
    chapter: &str,
    xml: &str,
    width: u32,
    height: u32,
    budget: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
    background: u8,
) -> Result<(GrayImage, usize)> {
    let (viewport, cost) = inline_pixmap(book, chapter, xml, width, height, budget, css_size)?;
    Ok((grayscale_pixmap_on(viewport, background)?, cost))
}

pub(crate) fn inline_png_resource(
    book: &mut crate::epub::Book,
    chapter: &str,
    xml: &str,
    budget: usize,
) -> Result<(Vec<u8>, usize)> {
    let (viewport, cost) =
        inline_pixmap(book, chapter, xml, MAX_SVG_SIDE, MAX_SVG_SIDE, budget, None)?;
    Ok((viewport.encode_png()?, cost))
}

fn inline_pixmap(
    book: &mut crate::epub::Book,
    chapter: &str,
    xml: &str,
    width: u32,
    height: u32,
    budget: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
) -> Result<(tiny_skia::Pixmap, usize)> {
    pixmap_with_images(
        Some(book),
        chapter,
        xml,
        width,
        height,
        budget,
        css_size,
        None,
    )
}

fn pixmap_with_images(
    mut book: Option<&mut crate::epub::Book>,
    chapter: &str,
    xml: &str,
    width: u32,
    height: u32,
    budget: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
    package_resources: Option<&HashMap<String, Vec<u8>>>,
) -> Result<(tiny_skia::Pixmap, usize)> {
    let standalone = book.is_none() && package_resources.is_none();
    if xml.len() > MAX_SVG_BYTES || xml.contains("<!DOCTYPE") {
        return Err("The SVG must be static UTF-8 within 256 KiB".into());
    }
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: MAX_XML_NODES,
            ..Default::default()
        },
    )?;
    validate(doc.root_element(), true)?;
    let mut images = HashMap::new();
    let mut image_metrics = HashMap::new();
    let mut image_attribute_edits = Vec::new();
    let mut source_pixels = 0usize;
    let mut source_bytes = 0usize;
    for node in doc
        .descendants()
        .filter(|node| node.has_tag_name((SVG_NAMESPACE, "image")))
    {
        let href = node
            .attribute("href")
            .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
            .ok_or("The SVG image reference is missing")?;
        if !images.contains_key(href) {
            if images.len() >= 8 {
                return Err("The inline SVG has too many image resources".into());
            }
            let remaining = (8 * 1024 * 1024usize).saturating_sub(source_bytes);
            let data = if href.starts_with("data:") {
                svg_data_image(href, remaining)?
            } else if let Some(resources) = package_resources {
                resources
                    .get(href)
                    .cloned()
                    .ok_or("The SVG references a missing package image")?
            } else {
                let path = crate::epub::Book::resolve(chapter, href)?;
                book.as_deref_mut()
                    .ok_or("Standalone SVG images must use embedded data")?
                    .resource_limited(&path, remaining)?
            };
            source_bytes = source_bytes
                .checked_add(data.len())
                .ok_or("The SVG raster resource budget overflowed")?;
            let (w, h) = crate::comic::bounded_raster_dimensions(&data)?;
            let dpi = image_resolution_dpi(&data)?;
            image_metrics.insert(href.to_owned(), (w, h, dpi.0, dpi.1));
            source_pixels = source_pixels
                .checked_add(w as usize * h as usize)
                .ok_or("The inline SVG image budget overflowed")?;
            if source_pixels > budget {
                return Err("The inline SVG exceeds its image budget".into());
            }
            let kind = if crate::tiff_image::has_signature(&data)
                || crate::comic::has_jpeg_xr_signature(&data)
            {
                let gray = crate::comic::decode_bounded_grayscale(&data)?;
                let remaining = (8 * 1024 * 1024usize)
                    .checked_sub(source_bytes)
                    .ok_or("The SVG exceeds its raster resource budget")?;
                let png = grayscale_png_resource(&gray, remaining)?;
                source_bytes = source_bytes
                    .checked_add(png.len())
                    .ok_or("The SVG raster resource budget overflowed")?;
                if source_bytes > 8 * 1024 * 1024 {
                    return Err("The SVG exceeds its raster resource budget".into());
                }
                usvg::ImageKind::PNG(Arc::new(png))
            } else if crate::gif_image::has_signature(&data) {
                let png = crate::gif_image::transparent_png(&data)?;
                source_bytes += png.len();
                if source_bytes > 8 * 1024 * 1024 {
                    return Err("The SVG exceeds its raster resource budget".into());
                }
                usvg::ImageKind::PNG(Arc::new(png))
            } else {
                let reader = crate::image_reader(&data)?;
                let format = reader.format();
                let decoded_bytes = reader.into_decoder()?.total_bytes();
                if decoded_bytes > 24 * 1024 * 1024 {
                    return Err("The inline SVG image is too large to decode".into());
                }
                match format {
                    Some(image::ImageFormat::Png) => usvg::ImageKind::PNG(Arc::new(data)),
                    Some(image::ImageFormat::Jpeg) => usvg::ImageKind::JPEG(Arc::new(data)),
                    Some(image::ImageFormat::Bmp | image::ImageFormat::Pnm) => {
                        let remaining = (8 * 1024 * 1024usize)
                            .checked_sub(source_bytes)
                            .ok_or("The SVG exceeds its raster resource budget")?;
                        let rgba = usize::try_from(u64::from(w) * u64::from(h) * 4)
                            .map_err(|_| "The SVG image dimensions are too large")?;
                        let declared = usize::try_from(decoded_bytes)
                            .map_err(|_| "The SVG image is too large to decode")?;
                        let combined = source_bytes
                            .checked_add(declared)
                            .and_then(|value| value.checked_add(rgba))
                            // Allow for growth of the capped PNG Vec as it encodes.
                            .and_then(|value| value.checked_add(remaining.checked_mul(2)?))
                            .ok_or("The SVG image memory budget overflowed")?;
                        if combined > 32 * 1024 * 1024 {
                            return Err("The SVG image exceeds its conversion memory budget".into());
                        }
                        let png = svg_extra_raster_png(&data, remaining)?;
                        source_bytes = source_bytes
                            .checked_add(png.len())
                            .ok_or("The SVG raster resource budget overflowed")?;
                        usvg::ImageKind::PNG(Arc::new(png))
                    }
                    _ => return Err("The SVG image format is unsupported".into()),
                }
            };
            images.insert(href.to_owned(), kind);
        }
        if let Some(value) = node.attribute("data-xps-viewbox") {
            if package_resources.is_none() {
                return Err("An XPS ImageBrush Viewbox is valid only for a package image".into());
            }
            let (pixel_width, pixel_height, dpi_x, dpi_y) = *image_metrics
                .get(href)
                .ok_or("The XPS ImageBrush image metrics are missing")?;
            let viewbox = parse_xps_quad(value)?;
            let viewport = ["x", "y", "width", "height"]
                .map(|name| image_attribute_number(node, name))
                .into_iter()
                .collect::<Result<Vec<_>>>()?;
            let viewport: [f64; 4] = viewport
                .try_into()
                .map_err(|_| "The XPS ImageBrush Viewport is invalid")?;
            let placement = xps_image_source_placement(
                (pixel_width, pixel_height),
                (dpi_x, dpi_y),
                viewbox,
                viewport,
            )?;
            for (name, value) in ["x", "y", "width", "height"].into_iter().zip(placement) {
                let attribute = node
                    .attributes()
                    .find(|attribute| attribute.namespace().is_none() && attribute.name() == name)
                    .ok_or("The generated XPS image has incomplete geometry")?;
                image_attribute_edits.push((attribute.range_value(), value.to_string()));
            }
        }
    }
    image_attribute_edits.sort_by(|left, right| right.0.start.cmp(&left.0.start));
    let render_xml = if image_attribute_edits.is_empty() {
        None
    } else {
        let mut normalized = xml.to_owned();
        for (range, replacement) in image_attribute_edits {
            normalized.replace_range(range, &replacement);
        }
        Some(normalized)
    };
    let render_xml = render_xml.as_deref().unwrap_or(xml);
    if standalone && images.is_empty() {
        return Err("The SVG has no embedded images".into());
    }
    let viewport = render_pixmap(
        render_xml.as_bytes(),
        width,
        height,
        budget,
        css_size,
        Some(&images),
    )?;
    let cost = source_pixels.max(viewport.width() as usize * viewport.height() as usize);
    Ok((viewport, cost))
}

// Restrict embedded images to canonical base64 of the three existing raster
// types. The same image and aggregate budgets apply as for local book paths.
pub(crate) fn svg_data_image(href: &str, limit: usize) -> Result<Vec<u8>> {
    let (mime, encoded) = href
        .strip_prefix("data:")
        .and_then(|value| value.split_once(";base64,"))
        .ok_or("The SVG data image must use canonical base64")?;
    if !matches!(mime, "image/png" | "image/jpeg" | "image/gif") || encoded.len() > MAX_SVG_BYTES {
        return Err("The SVG data image type or size is unsupported".into());
    }
    let bytes = STANDARD.decode(encoded)?;
    if bytes.len() > limit || STANDARD.encode(&bytes) != encoded {
        return Err("The SVG data image is noncanonical or exceeds its resource budget".into());
    }
    let valid_signature = match mime {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "image/gif" => crate::gif_image::has_signature(&bytes),
        _ => false,
    };
    if !valid_signature {
        return Err("The SVG data image does not match its declared type".into());
    }
    Ok(bytes)
}

/// Decode a bounded self-contained SVG data URI; the normal standalone SVG
/// validator and renderer must still inspect the returned bytes.
pub(crate) fn svg_data_document(href: &str) -> Result<Vec<u8>> {
    let suffix = href
        .strip_prefix("data:image/svg+xml")
        .ok_or("The SVG data image type is unsupported")?;
    let bytes = if let Some(encoded) = suffix.strip_prefix(";base64,") {
        if encoded.len() > MAX_SVG_BYTES {
            return Err("The SVG data image exceeds its encoded size limit".into());
        }
        let bytes = STANDARD.decode(encoded)?;
        if STANDARD.encode(&bytes) != encoded {
            return Err("The SVG data image is not canonical base64".into());
        }
        bytes
    } else if let Some(encoded) = suffix.strip_prefix(',') {
        if encoded.len() > MAX_SVG_BYTES || encoded.contains('#') {
            return Err("The SVG data image exceeds its limit or has a fragment".into());
        }
        let raw = encoded.as_bytes();
        let mut offset = 0;
        while offset < raw.len() {
            if raw[offset] == b'%' {
                if !raw.get(offset + 1).is_some_and(u8::is_ascii_hexdigit)
                    || !raw.get(offset + 2).is_some_and(u8::is_ascii_hexdigit)
                {
                    return Err("The SVG data image has invalid percent encoding".into());
                }
                offset += 3;
            } else {
                offset += 1;
            }
        }
        percent_encoding::percent_decode_str(encoded).collect()
    } else {
        return Err("The SVG data image encoding is unsupported".into());
    };
    if bytes.len() > MAX_SVG_BYTES || std::str::from_utf8(&bytes).is_err() {
        return Err("The SVG data image is not bounded UTF-8".into());
    }
    Ok(bytes)
}

/// Use a bounded identity in per-illustration records, avoiding a copy of a
/// potentially large data URI for every repeated image on the page.
pub(crate) fn data_image_key(href: &str) -> Option<String> {
    use std::fmt::Write as _;
    if !href.starts_with("data:") || href.len() > MAX_SVG_BYTES + 64 {
        return None;
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, href.as_bytes());
    let mut key = String::from("data-image-sha256:");
    for byte in digest.as_ref() {
        write!(&mut key, "{byte:02x}").ok()?;
    }
    Some(key)
}

// Limit PNG output while encoding, rather than allocating an unbounded result
// and checking only after it has already been produced.
struct CappedPng {
    bytes: Vec<u8>,
    limit: usize,
}

impl std::io::Write for CappedPng {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if data.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(std::io::Error::other(
                "The SVG PNG conversion exceeds its resource budget",
            ));
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn svg_extra_raster_png(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    use image::ImageEncoder;
    let image = crate::image_reader(data)?.decode()?.into_rgba8();
    let mut output = CappedPng {
        bytes: Vec::new(),
        limit,
    };
    image::codecs::png::PngEncoder::new(&mut output).write_image(
        &image,
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(output.bytes)
}

fn grayscale_png_resource(image: &GrayImage, limit: usize) -> Result<Vec<u8>> {
    use image::ImageEncoder;
    let mut output = CappedPng {
        bytes: Vec::new(),
        limit,
    };
    image::codecs::png::PngEncoder::new(&mut output).write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::L8,
    )?;
    Ok(output.bytes)
}

fn image_resolution_dpi(bytes: &[u8]) -> Result<(f64, f64)> {
    if crate::tiff_image::has_signature(bytes) || crate::comic::has_jpeg_xr_signature(bytes) {
        return crate::comic::bounded_raster_resolution(bytes);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png_resolution_dpi(bytes);
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return jpeg_resolution_dpi(bytes);
    }
    if bytes.starts_with(b"BM") && bytes.len() >= 46 {
        let header_size = u32::from_le_bytes(bytes[14..18].try_into()?);
        if header_size >= 40 {
            let x = i32::from_le_bytes(bytes[38..42].try_into()?);
            let y = i32::from_le_bytes(bytes[42..46].try_into()?);
            return checked_dpi(
                if x > 0 { f64::from(x) * 0.0254 } else { 96.0 },
                if y > 0 { f64::from(y) * 0.0254 } else { 96.0 },
            );
        }
    }
    Ok((96.0, 96.0))
}

fn png_resolution_dpi(bytes: &[u8]) -> Result<(f64, f64)> {
    let mut position = 8usize;
    for _ in 0..MAX_IMAGE_METADATA_CHUNKS {
        let length = u32::from_be_bytes(
            bytes
                .get(position..position + 4)
                .ok_or("The PNG metadata is truncated")?
                .try_into()?,
        ) as usize;
        let kind = bytes
            .get(position + 4..position + 8)
            .ok_or("The PNG metadata is truncated")?;
        let data_start = position + 8;
        let data_end = data_start
            .checked_add(length)
            .ok_or("The PNG metadata size overflows")?;
        let chunk_end = data_end
            .checked_add(4)
            .ok_or("The PNG metadata size overflows")?;
        let data = bytes
            .get(data_start..data_end)
            .ok_or("The PNG metadata is truncated")?;
        if kind == b"pHYs" {
            if data.len() != 9 {
                return Err("The PNG resolution metadata is malformed".into());
            }
            if data[8] == 1 {
                let x = u32::from_be_bytes(data[..4].try_into()?);
                let y = u32::from_be_bytes(data[4..8].try_into()?);
                if x == 0 || y == 0 {
                    return Err("The PNG resolution metadata is invalid".into());
                }
                return checked_dpi(f64::from(x) * 0.0254, f64::from(y) * 0.0254);
            }
            if data[8] == 0 {
                return Ok((96.0, 96.0));
            }
            return Err("The PNG resolution unit is invalid".into());
        }
        if kind == b"IEND" {
            return Ok((96.0, 96.0));
        }
        position = chunk_end;
    }
    Err("The PNG has too many metadata chunks".into())
}

fn jpeg_resolution_dpi(bytes: &[u8]) -> Result<(f64, f64)> {
    let mut position = 2usize;
    let mut exif_resolution = None;
    let mut jfif_resolution = None;
    for _ in 0..MAX_IMAGE_METADATA_CHUNKS {
        if position >= bytes.len() {
            return Ok(exif_resolution.or(jfif_resolution).unwrap_or((96.0, 96.0)));
        }
        if bytes[position] != 0xff {
            return Err("The JPEG metadata is malformed".into());
        }
        while bytes.get(position) == Some(&0xff) {
            position += 1;
        }
        let marker = *bytes
            .get(position)
            .ok_or("The JPEG metadata is truncated")?;
        position += 1;
        if marker == 0xda || marker == 0xd9 {
            return Ok(exif_resolution.or(jfif_resolution).unwrap_or((96.0, 96.0)));
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let length = u16::from_be_bytes(
            bytes
                .get(position..position + 2)
                .ok_or("The JPEG metadata is truncated")?
                .try_into()?,
        ) as usize;
        if length < 2 {
            return Err("The JPEG metadata segment is invalid".into());
        }
        let end = position
            .checked_add(length)
            .ok_or("The JPEG metadata size overflows")?;
        let payload = bytes
            .get(position + 2..end)
            .ok_or("The JPEG metadata is truncated")?;
        if marker == 0xe0 && payload.starts_with(b"JFIF\0") {
            if payload.len() < 12 {
                return Err("The JPEG JFIF resolution is truncated".into());
            }
            let unit = payload[7];
            let x = u16::from_be_bytes(payload[8..10].try_into()?);
            let y = u16::from_be_bytes(payload[10..12].try_into()?);
            let factor = match unit {
                0 => {
                    jfif_resolution = Some((96.0, 96.0));
                    position = end;
                    continue;
                }
                1 => 1.0,
                2 => 2.54,
                _ => return Err("The JPEG JFIF resolution unit is invalid".into()),
            };
            if x == 0 || y == 0 {
                return Err("The JPEG JFIF resolution is invalid".into());
            }
            jfif_resolution = Some(checked_dpi(f64::from(x) * factor, f64::from(y) * factor)?);
        }
        if marker == 0xe1 && payload.starts_with(b"Exif\0\0") {
            exif_resolution = exif_resolution_dpi(payload)?;
        }
        position = end;
    }
    if let Some(resolution) = exif_resolution.or(jfif_resolution) {
        Ok(resolution)
    } else {
        Err("The JPEG has too many metadata segments".into())
    }
}

fn checked_dpi(horizontal: f64, vertical: f64) -> Result<(f64, f64)> {
    if [horizontal, vertical]
        .iter()
        .any(|dpi| !dpi.is_finite() || *dpi <= 0.0 || *dpi > 1_000_000.0)
    {
        return Err("The image has invalid resolution metadata".into());
    }
    Ok((horizontal, vertical))
}

fn exif_resolution_dpi(payload: &[u8]) -> Result<Option<(f64, f64)>> {
    let tiff = payload
        .strip_prefix(b"Exif\0\0")
        .ok_or("The JPEG EXIF header is invalid")?;
    let little_endian = match tiff.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return Err("The JPEG EXIF byte order is invalid".into()),
    };
    let read_u16 = |offset: usize| -> Result<u16> {
        let bytes: [u8; 2] = tiff
            .get(offset..offset.saturating_add(2))
            .ok_or("The JPEG EXIF directory is truncated")?
            .try_into()?;
        Ok(if little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let read_u32 = |offset: usize| -> Result<u32> {
        let bytes: [u8; 4] = tiff
            .get(offset..offset.saturating_add(4))
            .ok_or("The JPEG EXIF directory is truncated")?
            .try_into()?;
        Ok(if little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    };
    if read_u16(2)? != 42 {
        return Err("The JPEG EXIF TIFF header is invalid".into());
    }
    let ifd =
        usize::try_from(read_u32(4)?).map_err(|_| "The JPEG EXIF directory exceeds its segment")?;
    let count = usize::from(read_u16(ifd)?);
    if count > 256 {
        return Err("The JPEG EXIF directory exceeds its entry limit".into());
    }
    let entries = ifd
        .checked_add(2)
        .ok_or("The JPEG EXIF directory overflows")?;
    let mut x_resolution = None;
    let mut y_resolution = None;
    let mut unit = 2u16;
    for index in 0..count {
        let at = entries
            .checked_add(
                index
                    .checked_mul(12)
                    .ok_or("The JPEG EXIF directory overflows")?,
            )
            .ok_or("The JPEG EXIF directory overflows")?;
        let tag = read_u16(at)?;
        let kind = read_u16(at + 2)?;
        let values = read_u32(at + 4)?;
        match tag {
            282 | 283 => {
                if kind != 5 || values != 1 {
                    return Err("The JPEG EXIF resolution entry is malformed".into());
                }
                let offset = usize::try_from(read_u32(at + 8)?)
                    .map_err(|_| "The JPEG EXIF rational exceeds its segment")?;
                let numerator = read_u32(offset)?;
                let denominator = read_u32(offset.saturating_add(4))?;
                if denominator == 0 {
                    return Err("The JPEG EXIF resolution is invalid".into());
                }
                let resolution = f64::from(numerator) / f64::from(denominator);
                if tag == 282 {
                    x_resolution = Some(resolution);
                } else {
                    y_resolution = Some(resolution);
                }
            }
            296 => {
                if kind != 3 || values != 1 {
                    return Err("The JPEG EXIF resolution unit is malformed".into());
                }
                unit = read_u16(at + 8)?;
            }
            _ => (),
        }
    }
    if x_resolution.is_none() && y_resolution.is_none() {
        return Ok(None);
    }
    let factor = match unit {
        1 => None,
        2 => Some(1.0),
        3 => Some(2.54),
        _ => return Err("The JPEG EXIF resolution unit is invalid".into()),
    };
    let convert = |resolution: Option<f64>| -> Result<f64> {
        let Some(resolution) = resolution else {
            return Ok(96.0);
        };
        let Some(factor) = factor else {
            return Ok(96.0);
        };
        let dpi = resolution * factor;
        if dpi.is_finite() && dpi > 0.0 && dpi <= 1_000_000.0 {
            Ok(dpi)
        } else {
            Err("The JPEG EXIF resolution is outside Reader's limits".into())
        }
    };
    Ok(Some(checked_dpi(
        convert(x_resolution)?,
        convert(y_resolution)?,
    )?))
}

fn parse_xps_quad(value: &str) -> Result<[f64; 4]> {
    let values = value
        .split(',')
        .map(|value| value.trim().parse::<f64>())
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let values: [f64; 4] = values
        .try_into()
        .map_err(|_| "An XPS ImageBrush Viewbox needs four coordinates")?;
    if values
        .iter()
        .any(|value| !value.is_finite() || value.abs() > MAX_INTRINSIC_SIDE)
        || values[2] <= 0.0
        || values[3] <= 0.0
    {
        return Err("An XPS ImageBrush Viewbox exceeds its coordinate limits".into());
    }
    Ok(values)
}

fn image_attribute_number(node: roxmltree::Node<'_, '_>, name: &str) -> Result<f64> {
    node.attribute(name)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && value.abs() <= MAX_INTRINSIC_SIDE)
        .ok_or_else(|| "An XPS ImageBrush has invalid tile coordinates".into())
}

fn xps_image_source_placement(
    pixel_size: (u32, u32),
    dpi: (f64, f64),
    viewbox: [f64; 4],
    viewport: [f64; 4],
) -> Result<[f64; 4]> {
    let [view_x, view_y, view_width, view_height] = viewbox;
    let [tile_x, tile_y, tile_width, tile_height] = viewport;
    if view_width <= 0.0
        || view_height <= 0.0
        || tile_width <= 0.0
        || tile_height <= 0.0
        || !dpi.0.is_finite()
        || !dpi.1.is_finite()
        || dpi.0 <= 0.0
        || dpi.1 <= 0.0
    {
        return Err("An XPS ImageBrush Viewbox and Viewport need positive dimensions".into());
    }
    let scale_x = tile_width / view_width;
    let scale_y = tile_height / view_height;
    let source_width = f64::from(pixel_size.0) * 96.0 / dpi.0;
    let source_height = f64::from(pixel_size.1) * 96.0 / dpi.1;
    let placement = [
        tile_x - view_x * scale_x,
        tile_y - view_y * scale_y,
        source_width * scale_x,
        source_height * scale_y,
    ];
    if placement
        .iter()
        .any(|value| !value.is_finite() || value.abs() > MAX_INTRINSIC_SIDE)
        || placement[2] <= 0.0
        || placement[3] <= 0.0
        || (placement[0] + placement[2]).abs() > MAX_INTRINSIC_SIDE
        || (placement[1] + placement[3]).abs() > MAX_INTRINSIC_SIDE
    {
        return Err("An XPS ImageBrush Viewbox mapping exceeds the coordinate limit".into());
    }
    Ok(placement)
}

pub(crate) fn png_resource(bytes: &[u8], available_pixels: usize) -> Result<(Vec<u8>, usize)> {
    let viewport = standalone_pixmap(bytes, MAX_SVG_SIDE, MAX_SVG_SIDE, available_pixels, None)?;
    let pixels = viewport.width() as usize * viewport.height() as usize;
    Ok((viewport.encode_png()?, pixels))
}

fn render_pixmap(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    available_pixels: usize,
    css_size: Option<&dyn Fn(u32, u32) -> (u32, u32)>,
    images: Option<&HashMap<String, usvg::ImageKind>>,
) -> Result<tiny_skia::Pixmap> {
    if bytes.len() > MAX_SVG_BYTES || bytes.starts_with(&[0x1f, 0x8b]) {
        return Err("SVG must be uncompressed UTF-8 within 256 KiB".into());
    }
    let xml = std::str::from_utf8(bytes)?;
    if xml.contains("<!DOCTYPE") {
        return Err("SVG document type declarations are unsupported".into());
    }
    let document = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: MAX_XML_NODES,
            ..Default::default()
        },
    )?;
    validate(document.root_element(), images.is_some())?;
    let options = usvg::Options {
        max_depth: MAX_DEPTH,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|mime, data, _| {
                // usvg decodes data URLs itself; allow only the exact canonical
                // URL already parsed, budgeted and validated by inline_pixmap.
                if data.len() > MAX_SVG_BYTES
                    || !matches!(mime, "image/png" | "image/jpeg" | "image/gif")
                {
                    return None;
                }
                let key = format!("data:{mime};base64,{}", STANDARD.encode(data.as_ref()));
                images.and_then(|images| images.get(&key).cloned())
            }),
            resolve_string: Box::new(|href, _| images.and_then(|images| images.get(href).cloned())),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&document, &options)?;
    let natural_width = f64::from(tree.size().width());
    let natural_height = f64::from(tree.size().height());
    let (width, height) = fitted_size(natural_width, natural_height, max_width, max_height)?;
    // Render vectors directly at their final CSS size on the reading page.
    // The natural viewport and the requested drawing retain their own limits.
    let (width, height) = css_size.map_or((width, height), |size| {
        size(natural_width.ceil() as u32, natural_height.ceil() as u32)
    });
    if width == 0
        || height == 0
        || width > max_width.min(MAX_SVG_SIDE)
        || height > max_height.min(MAX_SVG_SIDE)
        || width as usize * height as usize > available_pixels.min(MAX_SVG_PIXELS)
    {
        return Err("The SVG exceeds the chapter image budget".into());
    }
    let scale = (
        f64::from(width) / natural_width,
        f64::from(height) / natural_height,
    );
    let mut remaining_pixels = MAX_PAINT_PIXELS;
    charge_render(tree.root(), scale, (width, height), &mut remaining_pixels)?;
    let mut viewport = tiny_skia::Pixmap::new(width, height).ok_or("Cannot allocate SVG pixels")?;
    let transform = tiny_skia::Transform::from_scale(scale.0 as f32, scale.1 as f32);
    resvg::render(&tree, transform, &mut viewport.as_mut());
    Ok(viewport)
}

fn fitted_size(
    natural_width: f64,
    natural_height: f64,
    width: u32,
    height: u32,
) -> Result<(u32, u32)> {
    if width == 0
        || height == 0
        || !(1.0..=MAX_INTRINSIC_SIDE).contains(&natural_width)
        || !(1.0..=MAX_INTRINSIC_SIDE).contains(&natural_height)
    {
        return Err("SVG viewport dimensions are outside the supported range".into());
    }
    let scale = 1.0_f64
        .min(f64::from(width.min(MAX_SVG_SIDE)) / natural_width)
        .min(f64::from(height.min(MAX_SVG_SIDE)) / natural_height)
        .min((MAX_SVG_PIXELS as f64 / (natural_width * natural_height)).sqrt());
    let width = (natural_width * scale).floor().max(1.0) as u32;
    let height = (natural_height * scale).floor().max(1.0) as u32;
    Ok((width, height))
}

fn validate(root: roxmltree::Node<'_, '_>, local_images: bool) -> Result<()> {
    if root.tag_name().name() != "svg" || root.tag_name().namespace() != Some(SVG_NAMESPACE) {
        return Err("The illustration needs a standalone SVG root".into());
    }
    validate_local_uses(root)?;
    validate_local_patterns(root, local_images)?;
    validate_local_clips(root)?;
    validate_local_masks(root)?;
    let mut vector_bytes = 0;
    for node in root.descendants().filter(roxmltree::Node::is_element) {
        if node
            .ancestors()
            .take_while(|ancestor| *ancestor != root)
            .take(MAX_DEPTH as usize + 1)
            .count()
            > MAX_DEPTH as usize
        {
            return Err("The SVG exceeds the nesting limit".into());
        }
        let element = node.tag_name();
        if element.namespace() != Some(SVG_NAMESPACE)
            || (node != root
                && !(local_images && element.name() == "image")
                && !matches!(
                    element.name(),
                    "g" | "defs"
                        | "path"
                        | "rect"
                        | "circle"
                        | "ellipse"
                        | "polygon"
                        | "polyline"
                        | "line"
                        | "linearGradient"
                        | "radialGradient"
                        | "clipPath"
                        | "mask"
                        | "pattern"
                        | "stop"
                        | "use"
                        | "title"
                        | "desc"
                ))
        {
            return Err(format!(
                "SVG element {} is outside the static illustration subset",
                element.name()
            )
            .into());
        }
        for attribute in node.attributes() {
            let name = attribute.name();
            let value = attribute.value();
            if local_images
                && element.name() == "image"
                && name == "data-xps-viewbox"
                && attribute.namespace().is_none()
            {
                continue;
            }
            if element.name() == "use"
                && name == "href"
                && matches!(attribute.namespace(), None | Some(XLINK_NAMESPACE))
            {
                // The local target and uniqueness were verified before usvg
                // can resolve and expand this reference.
                continue;
            }
            if name == "style" && attribute.namespace().is_none() {
                if !static_inline_style(value) {
                    return Err("The SVG inline style is outside the static subset".into());
                }
                continue;
            }
            if local_images
                && element.name() == "image"
                && name == "href"
                && matches!(
                    attribute.namespace(),
                    None | Some("http://www.w3.org/1999/xlink")
                )
            {
                continue;
            }
            if attribute.namespace().is_some() || !is_static_attribute(name) {
                return Err(format!(
                    "SVG attribute {name} is outside the static illustration subset"
                )
                .into());
            }
            if matches!(name, "fill" | "stroke") && !local_paint(value) {
                return Err("SVG paint must use an inline color or local gradient".into());
            }
            if name == "clip-path"
                && value != "none"
                && !(value.starts_with("url(#") && local_paint(value))
            {
                return Err("SVG clipping must use a local clip path".into());
            }
            if name == "mask"
                && value != "none"
                && !(value.starts_with("url(#") && local_paint(value))
            {
                return Err("SVG masking must use a local mask".into());
            }
            if matches!(name, "d" | "points") {
                vector_bytes += value.len();
                if vector_bytes > MAX_VECTOR_BYTES {
                    return Err("The SVG exceeds the path and point data limit".into());
                }
            }
        }
    }
    Ok(())
}

fn validate_image_tile(image: roxmltree::Node<'_, '_>) -> Result<()> {
    if image.children().any(|node| node.is_element())
        || image.attribute("href").is_none() && image.attribute((XLINK_NAMESPACE, "href")).is_none()
    {
        return Err("An SVG image tile must reference one declared local image".into());
    }
    for dimension in ["x", "y", "width", "height"] {
        let Some(value) = image
            .attribute(dimension)
            .and_then(|value| value.parse::<f64>().ok())
        else {
            return Err("An SVG image tile has invalid bounds".into());
        };
        if !value.is_finite()
            || value.abs() > MAX_INTRINSIC_SIDE
            || matches!(dimension, "width" | "height") && value <= 0.0
        {
            return Err("An SVG image tile exceeds its bounds".into());
        }
    }
    if image.attribute("transform").is_some_and(|value| {
        let Some(values) = value
            .strip_prefix("matrix(")
            .and_then(|value| value.strip_suffix(')'))
        else {
            return true;
        };
        let values = values
            .split(|character: char| character == ',' || character.is_ascii_whitespace())
            .filter(|part| !part.is_empty())
            .map(str::parse::<f64>)
            .collect::<std::result::Result<Vec<_>, _>>();
        match values {
            Err(_) => true,
            Ok(values) => {
                values.len() != 6
                    || values
                        .iter()
                        .any(|value| !value.is_finite() || value.abs() > MAX_INTRINSIC_SIDE)
            }
        }
    }) {
        return Err("An SVG image tile transform exceeds its bounded matrix subset".into());
    }
    Ok(())
}

/// Patterns admit bounded package-image tiles, optionally clipped per tile, or
/// bounded vector tiles. This is sufficient for generated XPS ImageBrush and
/// VisualBrush output without admitting recursive paint servers or external
/// content.
fn validate_local_patterns(root: roxmltree::Node<'_, '_>, local_images: bool) -> Result<()> {
    let patterns = root
        .descendants()
        .filter(|node| node.has_tag_name((SVG_NAMESPACE, "pattern")))
        .collect::<Vec<_>>();
    if patterns.len() > 8 {
        return Err("The SVG has too many local image brushes".into());
    }
    for pattern in patterns {
        if pattern.attribute("patternUnits") != Some("userSpaceOnUse")
            || pattern.attribute("patternContentUnits") != Some("userSpaceOnUse")
        {
            return Err("SVG patterns must use bounded user-space units".into());
        }
        let number = |name: &str| {
            pattern
                .attribute(name)
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite())
        };
        if number("x").is_none_or(|value| value.abs() > MAX_INTRINSIC_SIDE)
            || number("y").is_none_or(|value| value.abs() > MAX_INTRINSIC_SIDE)
            || number("width")
                .is_none_or(|value| !(0.0..=MAX_INTRINSIC_SIDE).contains(&value) || value == 0.0)
            || number("height")
                .is_none_or(|value| !(0.0..=MAX_INTRINSIC_SIDE).contains(&value) || value == 0.0)
        {
            return Err("An SVG image brush exceeds its tile dimensions".into());
        }
        if pattern.attribute("patternTransform").is_some_and(|value| {
            let Some(values) = value
                .strip_prefix("matrix(")
                .and_then(|value| value.strip_suffix(')'))
            else {
                return true;
            };
            let values = values
                .split(|character: char| character == ',' || character.is_ascii_whitespace())
                .filter(|part| !part.is_empty())
                .map(str::parse::<f64>)
                .collect::<std::result::Result<Vec<_>, _>>();
            match values {
                Err(_) => true,
                Ok(values) => {
                    values.len() != 6
                        || values
                            .iter()
                            .any(|value| !value.is_finite() || value.abs() > MAX_INTRINSIC_SIDE)
                }
            }
        }) {
            return Err("An SVG brush transform exceeds its bounded matrix subset".into());
        }
        let children = pattern
            .children()
            .filter(|node| node.is_element())
            .collect::<Vec<_>>();
        if children.len() == 1 && children[0].has_tag_name((SVG_NAMESPACE, "image")) {
            let image = children[0];
            if !local_images {
                return Err("An SVG image brush must contain one declared local image".into());
            }
            validate_image_tile(image)?;
            continue;
        }
        if children
            .iter()
            .all(|node| node.has_tag_name((SVG_NAMESPACE, "image")))
        {
            if !local_images || !(2..=4).contains(&children.len()) {
                return Err("An SVG image brush must contain one to four local image tiles".into());
            }
            for image in children {
                validate_image_tile(image)?;
            }
            continue;
        }
        let definitions = children
            .iter()
            .filter(|node| node.has_tag_name((SVG_NAMESPACE, "defs")))
            .count();
        let groups = children
            .iter()
            .filter(|node| node.has_tag_name((SVG_NAMESPACE, "g")))
            .count();
        let clipped_image_groups = children
            .iter()
            .filter(|node| node.has_tag_name((SVG_NAMESPACE, "g")))
            .copied()
            .collect::<Vec<_>>();
        let clipped_image_group_shape = local_images
            && definitions == 1
            && (1..=4).contains(&groups)
            && children.len() == definitions + groups
            && pattern
                .descendants()
                .filter(|node| node.is_element())
                .all(|node| {
                    matches!(
                        node.tag_name().name(),
                        "pattern" | "defs" | "clipPath" | "path" | "g" | "image"
                    )
                })
            && children
                .iter()
                .filter(|node| node.has_tag_name((SVG_NAMESPACE, "defs")))
                .all(|defs| {
                    let definitions = defs
                        .children()
                        .filter(|node| node.is_element())
                        .collect::<Vec<_>>();
                    definitions.len() == 1
                        && definitions[0].has_tag_name((SVG_NAMESPACE, "clipPath"))
                        && definitions[0]
                            .children()
                            .filter(|node| node.is_element())
                            .count()
                            == 1
                });
        if clipped_image_group_shape {
            let mut clip_reference = None;
            for group in clipped_image_groups {
                let images = group
                    .children()
                    .filter(|node| node.is_element())
                    .collect::<Vec<_>>();
                let reference = group.attribute("clip-path");
                if images.len() != 1
                    || !images[0].has_tag_name((SVG_NAMESPACE, "image"))
                    || group.attributes().any(|attribute| {
                        attribute.namespace().is_some() || attribute.name() != "clip-path"
                    })
                    || reference
                        .is_none_or(|value| !value.starts_with("url(#") || !value.ends_with(')'))
                    || clip_reference.is_some_and(|previous| Some(previous) != reference)
                {
                    return Err("An SVG image tile clip is outside the local subset".into());
                }
                clip_reference = reference;
                validate_image_tile(images[0])?;
            }
            continue;
        }
        let shape_count = children
            .iter()
            .filter(|node| node.has_tag_name((SVG_NAMESPACE, "g")))
            .map(|group| {
                group
                    .descendants()
                    .filter(|node| node.has_tag_name((SVG_NAMESPACE, "path")))
                    .count()
            })
            .sum::<usize>();
        let unsupported_content = pattern.descendants().any(|node| {
            node.is_element()
                && !["pattern", "defs", "clipPath", "g", "path"].contains(&node.tag_name().name())
        });
        if children.len() != definitions + groups
            || definitions > 1
            || !(1..=4).contains(&groups)
            || !(1..=512).contains(&shape_count)
            || unsupported_content
            || pattern
                .descendants()
                .filter(|node| node.is_element() && node.has_tag_name((SVG_NAMESPACE, "g")))
                .count()
                > 1024
        {
            return Err("An SVG vector brush must contain bounded local path tiles".into());
        }
        for group in pattern
            .descendants()
            .filter(|node| node.has_tag_name((SVG_NAMESPACE, "g")))
        {
            if group.attribute("transform").is_some_and(|value| {
                let Some(values) = value
                    .strip_prefix("matrix(")
                    .and_then(|value| value.strip_suffix(')'))
                else {
                    return true;
                };
                let values = values
                    .split(|character: char| character == ',' || character.is_ascii_whitespace())
                    .filter(|part| !part.is_empty())
                    .map(str::parse::<f64>)
                    .collect::<std::result::Result<Vec<_>, _>>();
                match values {
                    Err(_) => true,
                    Ok(values) => {
                        values.len() != 6
                            || values
                                .iter()
                                .any(|value| !value.is_finite() || value.abs() > MAX_INTRINSIC_SIDE)
                    }
                }
            }) {
                return Err(
                    "An SVG vector brush transform exceeds its bounded matrix subset".into(),
                );
            }
        }
    }
    Ok(())
}

fn validate_local_clips(root: roxmltree::Node<'_, '_>) -> Result<()> {
    let nodes = || root.descendants().filter(|node| node.is_element());
    let mut ids = HashMap::new();
    for node in nodes() {
        if let Some(id) = node.attribute("id") {
            ids.entry(id)
                .and_modify(|value| *value = None)
                .or_insert(Some(node));
        }
    }
    let mut count = 0;
    for clip in nodes().filter(|node| node.has_tag_name((SVG_NAMESPACE, "clipPath"))) {
        count += 1;
        if count > 64
            || clip.attribute("clipPathUnits") != Some("userSpaceOnUse")
            || clip.attributes().any(|attribute| {
                attribute.namespace().is_some()
                    || !matches!(attribute.name(), "id" | "clipPathUnits")
            })
        {
            return Err("The SVG clip path exceeds the local static subset".into());
        }
        let id = clip
            .attribute("id")
            .filter(|id| {
                !id.is_empty()
                    && id.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                    })
            })
            .ok_or("An SVG clip path has an invalid id")?;
        if ids.get(id).copied().flatten() != Some(clip) {
            return Err("An SVG clip path id is missing or duplicated".into());
        }
        let children = clip
            .children()
            .filter(|node| node.is_element())
            .collect::<Vec<_>>();
        if children.len() > 1
            || children.first().is_some_and(|path| {
                !path.has_tag_name((SVG_NAMESPACE, "path"))
                    || path.children().any(|child| child.is_element())
                    || path.attribute("clip-path").is_some()
            })
        {
            return Err("An SVG clip path must contain at most one non-recursive path".into());
        }
    }
    for node in nodes() {
        let Some(reference) = node.attribute("clip-path") else {
            continue;
        };
        if reference == "none" {
            continue;
        }
        let id = reference
            .strip_prefix("url(#")
            .and_then(|value| value.strip_suffix(')'))
            .filter(|id| {
                !id.is_empty()
                    && id.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                    })
            })
            .ok_or("An SVG clip reference must be local")?;
        let target = ids
            .get(id)
            .copied()
            .flatten()
            .ok_or("An SVG clip reference is missing or ambiguous")?;
        if !target.has_tag_name((SVG_NAMESPACE, "clipPath")) {
            return Err("An SVG clip reference targets a non-clip element".into());
        }
    }
    Ok(())
}

/// Admit only page-bounded alpha masks emitted by the XPS adapter. A mask has
/// one local rectangle; its paint may be a solid color, a validated gradient,
/// or one bounded package image pattern. This prevents recursive and external
/// compositing inputs from reaching usvg.
fn validate_local_masks(root: roxmltree::Node<'_, '_>) -> Result<()> {
    let nodes = || root.descendants().filter(|node| node.is_element());
    let mut ids = HashMap::new();
    for node in nodes() {
        if let Some(id) = node.attribute("id") {
            ids.entry(id)
                .and_modify(|value| *value = None)
                .or_insert(Some(node));
        }
    }
    let mut count = 0usize;
    for mask in nodes().filter(|node| node.has_tag_name((SVG_NAMESPACE, "mask"))) {
        count += 1;
        if count > 64
            || mask.attribute("maskUnits") != Some("userSpaceOnUse")
            || mask.attribute("maskContentUnits") != Some("userSpaceOnUse")
            || mask.attribute("mask-type") != Some("alpha")
            || mask.attributes().any(|attribute| {
                attribute.namespace().is_some()
                    || !matches!(
                        attribute.name(),
                        "id" | "maskUnits"
                            | "maskContentUnits"
                            | "mask-type"
                            | "x"
                            | "y"
                            | "width"
                            | "height"
                    )
            })
        {
            return Err("The SVG mask exceeds the local alpha-mask subset".into());
        }
        let id = mask
            .attribute("id")
            .filter(|id| {
                !id.is_empty()
                    && id.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                    })
            })
            .ok_or("An SVG mask has an invalid id")?;
        if ids.get(id).copied().flatten() != Some(mask) {
            return Err("An SVG mask id is missing or duplicated".into());
        }
        let number = |name: &str| {
            mask.attribute(name)
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite())
        };
        if number("x").is_none_or(|value| value.abs() > MAX_INTRINSIC_SIDE)
            || number("y").is_none_or(|value| value.abs() > MAX_INTRINSIC_SIDE)
            || number("width")
                .is_none_or(|value| !(0.0..=MAX_INTRINSIC_SIDE).contains(&value) || value == 0.0)
            || number("height")
                .is_none_or(|value| !(0.0..=MAX_INTRINSIC_SIDE).contains(&value) || value == 0.0)
        {
            return Err("An SVG alpha mask exceeds its visible-page bounds".into());
        }
        let children = mask
            .children()
            .filter(|node| node.is_element())
            .collect::<Vec<_>>();
        if children.len() != 1
            || !children[0].has_tag_name((SVG_NAMESPACE, "rect"))
            || children[0].children().any(|child| child.is_element())
            || children[0].attribute("fill").is_none()
            || children[0].attribute("mask").is_some()
            || children[0].attribute("clip-path").is_some()
        {
            return Err("An SVG alpha mask must contain one unmasked local rectangle".into());
        }
    }
    for node in nodes() {
        let Some(reference) = node.attribute("mask") else {
            continue;
        };
        if reference == "none" {
            continue;
        }
        let id = reference
            .strip_prefix("url(#")
            .and_then(|value| value.strip_suffix(')'))
            .filter(|id| {
                !id.is_empty()
                    && id.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                    })
            })
            .ok_or("An SVG mask reference must be local")?;
        let target = ids
            .get(id)
            .copied()
            .flatten()
            .ok_or("An SVG mask reference is missing or ambiguous")?;
        if !target.has_tag_name((SVG_NAMESPACE, "mask")) {
            return Err("An SVG mask reference targets a non-mask element".into());
        }
    }
    Ok(())
}

/// Bound use expansion before the SVG parser can clone referenced geometry.
/// Only unambiguous static primitive leaves or bounded primitive groups in
/// this SVG may be referenced; references cannot chain or contain images.
fn validate_local_uses(root: roxmltree::Node<'_, '_>) -> Result<()> {
    let nodes = || root.descendants().filter(|node| node.is_element());
    if !nodes().any(|node| node.has_tag_name((SVG_NAMESPACE, "use"))) {
        return Ok(());
    }
    let mut ids = HashMap::new();
    for node in nodes() {
        if let Some(id) = node.attribute("id") {
            ids.entry(id)
                .and_modify(|value| *value = None)
                .or_insert(Some(node));
        }
    }
    let mut uses = 0usize;
    let mut expanded = 0usize;
    let mut expanded_elements = 0usize;
    for node in nodes().filter(|node| node.has_tag_name((SVG_NAMESPACE, "use"))) {
        uses += 1;
        if uses > 128
            || node.children().any(|child| {
                child.is_element()
                    || child.is_text() && !child.text().unwrap_or("").trim().is_empty()
            })
        {
            return Err("The SVG use element exceeds the static subset".into());
        }
        let href = match (
            node.attribute("href"),
            node.attribute((XLINK_NAMESPACE, "href")),
        ) {
            (Some(value), None) | (None, Some(value)) => value,
            _ => return Err("The SVG use reference is missing or ambiguous".into()),
        };
        let id = href
            .strip_prefix('#')
            .ok_or("The SVG use must refer to a local primitive")?;
        if id.is_empty()
            || id.len() > 256
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        {
            return Err("The SVG use target ID is unsupported".into());
        }
        let target = ids
            .get(id)
            .copied()
            .flatten()
            .ok_or("The SVG use target is missing or ambiguous")?;
        if target.tag_name().namespace() != Some(SVG_NAMESPACE) {
            return Err("The SVG use target has an unsupported namespace".into());
        }
        let primitive = |name| {
            matches!(
                name,
                "path" | "rect" | "circle" | "ellipse" | "polygon" | "polyline" | "line"
            )
        };
        if primitive(target.tag_name().name()) {
            if target.children().any(|child| {
                child.is_element()
                    || child.is_text() && !child.text().unwrap_or("").trim().is_empty()
            }) {
                return Err("The SVG use target is not a primitive leaf".into());
            }
            expanded_elements = expanded_elements
                .checked_add(1)
                .ok_or("The SVG use element budget overflowed")?;
        } else if target.tag_name().name() == "g" {
            for child in target.descendants() {
                if child.is_text() && !child.text().unwrap_or("").trim().is_empty() {
                    return Err("The SVG use group contains unsupported text".into());
                }
                if child.is_element() {
                    if child.tag_name().namespace() != Some(SVG_NAMESPACE)
                        || !(child.tag_name().name() == "g" || primitive(child.tag_name().name()))
                        || (primitive(child.tag_name().name())
                            && child.children().any(|n| n.is_element()))
                    {
                        return Err("The SVG use group contains unsupported elements".into());
                    }
                    expanded_elements = expanded_elements
                        .checked_add(1)
                        .ok_or("The SVG use element budget overflowed")?;
                    if expanded_elements > 4_096 {
                        return Err("The SVG use exceeds its element budget".into());
                    }
                }
            }
        } else {
            return Err("The SVG use target is not a supported shape or group".into());
        }
        expanded = expanded
            .checked_add(target.range().len())
            .ok_or("The SVG use expansion budget overflowed")?;
        if expanded > 512 * 1024 {
            return Err("The SVG use exceeds its expansion budget".into());
        }
    }
    Ok(())
}

// Accept only presentation declarations whose equivalent SVG attributes are
// already supported. No CSS escapes, comments, imports, quoted strings,
// external resources, effects or arbitrary functions enter the SVG renderer.
fn static_inline_style(value: &str) -> bool {
    if value.len() > 4096 || !value.is_ascii() {
        return false;
    }
    let mut count = 0usize;
    for declaration in value.split(';') {
        let declaration = declaration.trim();
        if declaration.is_empty() {
            continue;
        }
        count += 1;
        if count > 64 {
            return false;
        }
        let Some((property, value)) = declaration.split_once(':') else {
            return false;
        };
        let property = property.trim();
        let value = value.trim();
        if !matches!(
            property,
            "fill"
                | "fill-opacity"
                | "fill-rule"
                | "clip-rule"
                | "stroke"
                | "stroke-opacity"
                | "stroke-width"
                | "stroke-linecap"
                | "stroke-linejoin"
                | "stroke-miterlimit"
                | "stroke-dasharray"
                | "stroke-dashoffset"
                | "stop-color"
                | "stop-opacity"
                | "color"
                | "display"
                | "visibility"
                | "shape-rendering"
        ) || value.is_empty()
            || value.len() > 256
        {
            return false;
        }
        let color = matches!(property, "fill" | "stroke" | "stop-color" | "color");
        if value.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || b.is_ascii_whitespace()
                || matches!(b, b'#' | b',' | b'.' | b'%' | b'+' | b'-')
        }) {
            continue;
        }
        if color
            && matches!(property, "fill" | "stroke")
            && value.starts_with("url(#")
            && local_paint(value)
        {
            continue;
        }
        let valid_color_function = color
            && ["rgb(", "rgba(", "hsl(", "hsla("].iter().any(|prefix| {
                value
                    .strip_prefix(prefix)
                    .and_then(|v| v.strip_suffix(')'))
                    .is_some_and(|v| {
                        !v.is_empty()
                            && v.bytes().all(|b| {
                                b.is_ascii_digit()
                                    || b.is_ascii_whitespace()
                                    || matches!(b, b',' | b'.' | b'%' | b'+' | b'-')
                            })
                    })
            });
        if !valid_color_function {
            return false;
        }
    }
    true
}

/// Keep only presentation declarations when detaching an inline SVG root from
/// XHTML. Layout properties such as `float`, margins, and padding belong to
/// the HTML element's computed style and must not invalidate the vector.
fn static_presentation_style(value: &str) -> Option<String> {
    if value.len() > 4096 || !value.is_ascii() {
        return None;
    }
    let mut kept = Vec::new();
    for declaration in value
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        let property = property.trim().to_ascii_lowercase();
        let value = value.trim();
        if property.is_empty() || value.is_empty() {
            continue;
        }
        let normalized = format!("{property}:{value}");
        if static_inline_style(&normalized) {
            kept.push(normalized);
        }
    }
    let style = kept.join(";");
    (style.len() <= 4096).then_some(style)
}

fn is_static_attribute(name: &str) -> bool {
    // Accessibility metadata never paints; books often label inline SVG.
    if name.starts_with("aria-") || matches!(name, "role" | "focusable") {
        return true;
    }
    matches!(
        name,
        "id" | "version"
            | "viewBox"
            | "preserveAspectRatio"
            | "width"
            | "height"
            | "x"
            | "y"
            | "x1"
            | "x2"
            | "y1"
            | "y2"
            | "cx"
            | "cy"
            | "r"
            | "rx"
            | "ry"
            | "fx"
            | "fy"
            | "fr"
            | "d"
            | "points"
            | "transform"
            | "gradientTransform"
            | "gradientUnits"
            | "spreadMethod"
            | "patternUnits"
            | "patternContentUnits"
            | "patternTransform"
            | "preserveAspectRatio"
            | "offset"
            | "fill"
            | "fill-opacity"
            | "fill-rule"
            | "clip-rule"
            | "clip-path"
            | "clipPathUnits"
            | "mask"
            | "maskUnits"
            | "maskContentUnits"
            | "mask-type"
            | "opacity"
            | "stroke"
            | "stroke-opacity"
            | "stroke-width"
            | "stroke-linecap"
            | "stroke-linejoin"
            | "stroke-miterlimit"
            | "stroke-dasharray"
            | "stroke-dashoffset"
            | "stop-color"
            | "stop-opacity"
            | "color"
            | "display"
            | "visibility"
            | "shape-rendering"
    )
}

fn local_paint(value: &str) -> bool {
    let value = value.trim();
    if !value
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url"))
    {
        return true;
    }
    value
        .strip_prefix("url(#")
        .and_then(|name| name.strip_suffix(')'))
        .is_some_and(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        })
}

fn charge_render(
    group: &usvg::Group,
    scale: (f64, f64),
    viewport: (u32, u32),
    remaining_pixels: &mut usize,
) -> Result<()> {
    let unsupported = "SVG requires an unsupported image or compositing effect";
    if group.should_isolate() {
        // A plain opacity group is used by OpenXPS Canvas and Path opacity.
        // resvg renders it into a bounded intermediate layer before blending
        // it into its parent. XPS alpha masks use one additional bounded mask
        // layer; account for each bounded clip/mask allocation. Filters,
        // blend modes, and explicit isolation remain outside the static subset.
        if group.isolate()
            || !group.filters().is_empty()
            || group.blend_mode() != usvg::BlendMode::Normal
            || (group.mask().is_none()
                && group.clip_path().is_none()
                && group.opacity() == usvg::Opacity::ONE)
        {
            return Err(unsupported.into());
        }
        if let Some(bounds) = group.abs_layer_bounding_box() {
            let layers =
                1 + usize::from(group.mask().is_some()) + usize::from(group.clip_path().is_some());
            charge_pixels(
                paint_span(bounds.left(), bounds.right(), scale.0, viewport.0),
                paint_span(bounds.top(), bounds.bottom(), scale.1, viewport.1),
                layers,
                remaining_pixels,
            )?;
        }
    }
    for child in group.children() {
        match child {
            usvg::Node::Group(group) => charge_render(group, scale, viewport, remaining_pixels)?,
            usvg::Node::Path(path) => {
                if let Some(bounds) = path.abs_stroke_bounding_box() {
                    let width = paint_span(bounds.left(), bounds.right(), scale.0, viewport.0);
                    let height = paint_span(bounds.top(), bounds.bottom(), scale.1, viewport.1);
                    let passes =
                        usize::from(path.fill().is_some()) + usize::from(path.stroke().is_some());
                    charge_pixels(width, height, passes, remaining_pixels)?;
                }
            }
            usvg::Node::Image(image) => {
                let bounds = image.abs_bounding_box();
                let width = paint_span(bounds.left(), bounds.right(), scale.0, viewport.0);
                let height = paint_span(bounds.top(), bounds.bottom(), scale.1, viewport.1);
                charge_pixels(width, height, 1, remaining_pixels)?;
            }
            _ => return Err(unsupported.into()),
        }
    }
    Ok(())
}

fn charge_pixels(
    width: usize,
    height: usize,
    passes: usize,
    remaining_pixels: &mut usize,
) -> Result<()> {
    let cost = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(passes))
        .ok_or("The SVG exceeds its paint budget")?;
    *remaining_pixels = remaining_pixels
        .checked_sub(cost)
        .ok_or("The SVG exceeds its paint budget")?;
    Ok(())
}

fn paint_span(start: f32, end: f32, scale: f64, edge: u32) -> usize {
    let first = (f64::from(start) * scale).floor().max(0.0);
    let last = (f64::from(end) * scale).ceil().min(f64::from(edge));
    (last - first).max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_svg_detachment_strips_html_layout_style_from_the_root() {
        let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><svg xmlns="http://www.w3.org/2000/svg" width="96" height="48" style="float:right;margin:0;padding:0;fill:red;stroke-width:2"><rect width="96" height="48"/></svg></body></html>"#;
        let document = roxmltree::Document::parse(xhtml).unwrap();
        let svg = document
            .descendants()
            .find(|node| node.has_tag_name((SVG_NAMESPACE, "svg")))
            .unwrap();

        let detached = inline_source(svg, xhtml).unwrap();

        assert!(detached.contains("style=\"fill:red;stroke-width:2\""));
        assert!(!detached.contains("float:right"));
        assert!(!detached.contains("margin:0"));
        assert!(!detached.contains("padding:0"));
    }

    #[test]
    fn inline_svg_root_style_keeps_only_supported_presentation_declarations() {
        assert_eq!(
            static_presentation_style(
                "float:right; margin:0; fill:red; stroke-width:2; filter:blur(2px)"
            ),
            Some("fill:red;stroke-width:2".to_owned())
        );
    }

    fn single_pixel_gray_tiff(sample: u8) -> Vec<u8> {
        let entries = [
            (256u16, 3u16, 1u32), // ImageWidth
            (257, 3, 1),          // ImageLength
            (258, 3, 8),          // BitsPerSample
            (259, 3, 1),          // Compression
            (262, 3, 1),          // BlackIsZero
            (273, 4, 122),        // StripOffsets
            (278, 4, 1),          // RowsPerStrip
            (279, 4, 1),          // StripByteCounts
            (284, 3, 1),          // PlanarConfiguration
        ];
        let pixel_offset = 8 + 2 + entries.len() * 12 + 4;
        let mut bytes = vec![0; pixel_offset + 1];
        bytes[..4].copy_from_slice(b"II*\0");
        bytes[4..8].copy_from_slice(&8u32.to_le_bytes());
        bytes[8..10].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        for (index, (tag, kind, value)) in entries.into_iter().enumerate() {
            let at = 10 + index * 12;
            bytes[at..at + 2].copy_from_slice(&tag.to_le_bytes());
            bytes[at + 2..at + 4].copy_from_slice(&kind.to_le_bytes());
            bytes[at + 4..at + 8].copy_from_slice(&1u32.to_le_bytes());
            if kind == 3 {
                bytes[at + 8..at + 10].copy_from_slice(&(value as u16).to_le_bytes());
            } else {
                bytes[at + 8..at + 12].copy_from_slice(&value.to_le_bytes());
            }
        }
        bytes[pixel_offset] = sample;
        bytes
    }

    fn jpeg_segment(jpeg: &mut Vec<u8>, marker: u8, payload: &[u8]) {
        jpeg.extend_from_slice(&[0xff, marker]);
        jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(payload);
    }

    fn exif_resolution(x: u32, y: u32) -> Vec<u8> {
        let mut tiff = b"MM\0*\0\0\0\x08\0\x03".to_vec();
        for (tag, kind, count, value) in
            [(282u16, 5u16, 1u32, 50u32), (283, 5, 1, 58), (296, 3, 1, 2)]
        {
            tiff.extend_from_slice(&tag.to_be_bytes());
            tiff.extend_from_slice(&kind.to_be_bytes());
            tiff.extend_from_slice(&count.to_be_bytes());
            if tag == 296 {
                tiff.extend_from_slice(&(value as u16).to_be_bytes());
                tiff.extend_from_slice(&[0; 2]);
            } else {
                tiff.extend_from_slice(&value.to_be_bytes());
            }
        }
        tiff.extend_from_slice(&0u32.to_be_bytes());
        tiff.extend_from_slice(&x.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&y.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        let mut payload = b"Exif\0\0".to_vec();
        payload.extend_from_slice(&tiff);
        payload
    }

    #[test]
    fn maps_xps_image_viewbox_dips_to_resolution_aware_source_pixels() {
        let placement = xps_image_source_placement(
            (100, 50),
            (50.0, 50.0),
            [24.0, 24.0, 48.0, 48.0],
            [96.0, 96.0, 192.0, 192.0],
        )
        .unwrap();
        assert_eq!(placement, [0.0, 0.0, 768.0, 384.0]);

        let outside = xps_image_source_placement(
            (100, 50),
            (50.0, 100.0),
            [-24.0, 0.0, 48.0, 48.0],
            [96.0, 96.0, 192.0, 192.0],
        )
        .unwrap();
        assert_eq!(outside, [192.0, 96.0, 768.0, 192.0]);
        assert!(
            xps_image_source_placement(
                (100, 50),
                (0.0, 96.0),
                [0.0, 0.0, 48.0, 48.0],
                [0.0, 0.0, 48.0, 48.0],
            )
            .is_err()
        );
    }

    #[test]
    fn reads_bounded_png_bmp_jfif_and_exif_image_resolutions() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&9u32.to_be_bytes());
        png.extend_from_slice(b"pHYs");
        png.extend_from_slice(&19_200u32.to_be_bytes());
        png.extend_from_slice(&9_600u32.to_be_bytes());
        png.push(1);
        png.extend_from_slice(&[0; 4]); // CRC is checked by the raster decoder
        let resolution = png_resolution_dpi(&png).unwrap();
        assert!((resolution.0 - 487.68).abs() < 1e-9);
        assert!((resolution.1 - 243.84).abs() < 1e-9);
        png[24] = 0;
        assert_eq!(png_resolution_dpi(&png).unwrap(), (96.0, 96.0));

        let mut bmp = vec![0u8; 46];
        bmp[..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[38..42].copy_from_slice(&19_200i32.to_le_bytes());
        let resolution = image_resolution_dpi(&bmp).unwrap();
        assert!((resolution.0 - 487.68).abs() < 1e-9);
        assert_eq!(resolution.1, 96.0);
        bmp[42..46].copy_from_slice(&9_600i32.to_le_bytes());
        let resolution = image_resolution_dpi(&bmp).unwrap();
        assert!((resolution.0 - 487.68).abs() < 1e-9);
        assert!((resolution.1 - 243.84).abs() < 1e-9);

        let mut jfif = b"JFIF\0\x01\x02\x01\0\x48\0\x48\0\0".to_vec();
        let mut jpeg = b"\xff\xd8".to_vec();
        jpeg_segment(&mut jpeg, 0xe0, &jfif);
        assert_eq!(jpeg_resolution_dpi(&jpeg).unwrap(), (72.0, 72.0));
        jfif[7] = 0;
        let mut jpeg = b"\xff\xd8".to_vec();
        jpeg_segment(&mut jpeg, 0xe0, &jfif);
        jpeg_segment(&mut jpeg, 0xe1, &exif_resolution(300, 600));
        assert_eq!(jpeg_resolution_dpi(&jpeg).unwrap(), (300.0, 600.0));
    }

    #[test]
    fn renders_non_square_vectors_and_composites_transparency_on_white() {
        let svg =
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 40" width="80" height="40">
            <rect width="40" height="40" fill="black" fill-opacity="0.5"/>
        </svg>"#;
        let image = rasterize(svg, 40, 100, MAX_SVG_PIXELS).unwrap();
        assert_eq!(image.dimensions(), (40, 20));
        assert!((127..=128).contains(&image.get_pixel(4, 4).0[0]));
        assert_eq!(image.get_pixel(35, 15).0[0], 255);
        assert!(rasterize(svg, 40, 100, 799).is_err());
        let size = fitted_size(16_000.0, 16_000.0, 4000, 4000).unwrap();
        assert!(size.0 as usize * size.1 as usize <= MAX_SVG_PIXELS);
    }

    #[test]
    fn reads_intrinsic_dimensions_from_bounded_static_package_svg() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48" viewBox="0 0 96 48"><path d="M0 0H96V48H0Z"/></svg>"#;
        assert_eq!(intrinsic_dimensions(svg).unwrap(), (96, 48));

        let external = br#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48"><image href="https://example.invalid/image.png" width="96" height="48"/></svg>"#;
        assert!(intrinsic_dimensions(external).is_err());
    }

    #[test]
    fn renders_bounded_opacity_groups() {
        let svg =
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" width="40" height="40">
            <g opacity="0.5"><rect width="40" height="40" fill="black"/></g>
        </svg>"#;
        let image = rasterize(svg, 40, 40, MAX_SVG_PIXELS).unwrap();
        assert!((127..=128).contains(&image.get_pixel(20, 20).0[0]));
    }

    #[test]
    fn renders_bounded_local_alpha_masks() {
        let svg = format!(
            r##"<svg xmlns="{SVG_NAMESPACE}" viewBox="0 0 10 10" width="10" height="10">
                <defs><mask id="half" maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse" mask-type="alpha" x="0" y="0" width="10" height="10"><rect x="0" y="0" width="10" height="10" fill="#000000" fill-opacity="0.5"/></mask></defs>
                <g mask="url(#half)"><rect width="10" height="10" fill="black"/></g>
            </svg>"##
        );
        let image = rasterize(svg.as_bytes(), 10, 10, MAX_SVG_PIXELS).unwrap();
        assert!((127..=128).contains(&image.get_pixel(5, 5).0[0]));

        for body in [
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse" mask-type="alpha" x="0" y="0" width="10" height="10"><rect width="10" height="10" fill="black"/></mask></defs><rect width="10" height="10" fill="black" mask="url(https://example.invalid/#m)"/>"##,
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse" mask-type="alpha" x="0" y="0" width="10" height="10"><rect width="10" height="10" fill="black"/></mask></defs><rect width="10" height="10" fill="black" mask="url(#missing)"/>"##,
            r##"<defs><mask id="m" maskUnits="objectBoundingBox" maskContentUnits="userSpaceOnUse" mask-type="alpha" x="0" y="0" width="10" height="10"><rect width="10" height="10" fill="black"/></mask></defs>"##,
            r##"<defs><mask id="m" maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse" mask-type="alpha" x="0" y="0" width="10" height="10"><rect width="10" height="10" fill="black" mask="url(#m)"/></mask></defs>"##,
        ] {
            let svg =
                format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="10" height="10">{body}</svg>"#);
            assert!(
                rasterize(svg.as_bytes(), 10, 10, MAX_SVG_PIXELS).is_err(),
                "{body}"
            );
        }
    }

    #[test]
    fn renders_only_bounded_non_recursive_local_clip_paths() {
        let svg = format!(
            r#"<svg xmlns="{SVG_NAMESPACE}" viewBox="0 0 10 10" width="10" height="10"><defs><clipPath id="left" clipPathUnits="userSpaceOnUse"><path d="M 0 0 H 5 V 10 H 0 Z" clip-rule="evenodd"/></clipPath></defs><rect width="10" height="10" fill="black" clip-path="url(#left)"/></svg>"#
        );
        let image = rasterize(svg.as_bytes(), 10, 10, MAX_SVG_PIXELS).unwrap();
        assert_eq!(image.get_pixel(2, 5).0[0], 0);
        assert_eq!(image.get_pixel(8, 5).0[0], 255);

        for body in [
            r##"<rect width="10" height="10" clip-path="url(https://example.invalid/#clip)"/>"##,
            r##"<rect width="10" height="10" clip-path="url(#missing)"/>"##,
            r##"<defs><clipPath id="clip" clipPathUnits="userSpaceOnUse"><path d="M 0 0 H 1 V 1 Z" clip-path="url(#clip)"/></clipPath></defs>"##,
            r##"<defs><clipPath id="clip" clipPathUnits="objectBoundingBox"><path d="M 0 0 H 1 V 1 Z"/></clipPath></defs>"##,
        ] {
            let svg =
                format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="10" height="10">{body}</svg>"#);
            assert!(
                rasterize(svg.as_bytes(), 10, 10, MAX_SVG_PIXELS).is_err(),
                "{body}"
            );
        }
    }

    #[test]
    fn renders_only_declared_bounded_package_images() {
        use image::ImageEncoder as _;

        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[0, 0, 0, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10">
            <defs><pattern id="p" patternUnits="userSpaceOnUse" patternContentUnits="userSpaceOnUse" patternTransform="matrix(1,0,0,1,0,0)" x="0" y="0" width="10" height="10">
                <image href="package-image-0" x="0" y="0" width="10" height="10" preserveAspectRatio="none"/>
            </pattern></defs><rect width="10" height="10" fill="url(#p)"/>
        </svg>"##;
        let resources = HashMap::from([("package-image-0".to_owned(), png)]);
        let image = rasterize_with_resources(svg, 10, 10, MAX_SVG_PIXELS, &resources).unwrap();
        assert_eq!(image.get_pixel(5, 5).0[0], 0);

        let missing = HashMap::new();
        assert!(rasterize_with_resources(svg, 10, 10, MAX_SVG_PIXELS, &missing).is_err());
        let unbounded = String::from_utf8(svg.to_vec())
            .unwrap()
            .replace("matrix(1,0,0,1,0,0)", "matrix(1e100,0,0,1,0,0)");
        assert!(
            rasterize_with_resources(unbounded.as_bytes(), 10, 10, MAX_SVG_PIXELS, &resources)
                .is_err()
        );
    }

    #[test]
    fn renders_xps_imagebrush_viewbox_crop_and_transparent_outside_area() {
        let ppm = b"P3\n2 1\n255\n0 0 0 255 255 255\n".to_vec();
        let resources = HashMap::from([("package-image-0".to_owned(), ppm)]);
        let cropped = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"><image href="package-image-0" x="0" y="0" width="1" height="1" preserveAspectRatio="none" data-xps-viewbox="1,0,1,1"/></svg>"#;
        let image = rasterize_with_resources(cropped, 1, 1, MAX_SVG_PIXELS, &resources).unwrap();
        assert_eq!(image.get_pixel(0, 0).0[0], 255);

        let outside = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"><image href="package-image-0" x="0" y="0" width="1" height="1" preserveAspectRatio="none" data-xps-viewbox="2,0,1,1"/></svg>"#;
        let image = rasterize_with_resources(outside, 1, 1, MAX_SVG_PIXELS, &resources).unwrap();
        assert_eq!(image.get_pixel(0, 0).0[0], 255);

        assert!(rasterize(cropped, 1, 1, MAX_SVG_PIXELS).is_err());
    }

    #[test]
    fn renders_openxps_tiff_and_jpeg_xr_package_images_with_bounded_decoders() {
        let tiff = single_pixel_gray_tiff(0);
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 1 1"><image href="package-image-0" x="0" y="0" width="1" height="1"/></svg>"#;
        let resources = HashMap::from([("package-image-0".to_owned(), tiff)]);
        let rendered = rasterize_with_resources(svg, 1, 1, MAX_SVG_PIXELS, &resources).unwrap();
        assert_eq!(rendered.get_pixel(0, 0).0[0], 0);

        let jpeg_xr = include_bytes!("../tests/fixtures/jpeg-xr-gray-lossless.jxr").to_vec();
        let expected = crate::comic::decode_bounded_grayscale(&jpeg_xr).unwrap();
        let width = expected.width();
        let height = expected.height();
        let svg = format!(
            r#"<svg xmlns="{SVG_NAMESPACE}" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><image href="package-image-0" x="0" y="0" width="{width}" height="{height}"/></svg>"#
        );
        let resources = HashMap::from([("package-image-0".to_owned(), jpeg_xr)]);
        let rendered =
            rasterize_with_resources(svg.as_bytes(), width, height, MAX_SVG_PIXELS, &resources)
                .unwrap();
        assert_eq!(rendered.dimensions(), (width, height));
        assert_eq!(rendered.as_raw(), expected.as_raw());
    }

    #[test]
    fn rejects_external_resources_dynamic_elements_and_excessive_input() {
        for body in [
            r#"<image href="file:///tmp/picture.png"/>"#,
            r#"<image href="https://example.invalid/picture.png"/>"#,
            r#"<image href="data:image/png;base64,AA=="/>"#,
            r#"<rect fill="url(https://example.invalid/paint.svg#f)"/>"#,
            r#"<rect style="filter: blur(100px)"/>"#,
            r#"<script>void(0)</script>"#,
            r##"<use href="#item"/>"##,
        ] {
            let svg =
                format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="10" height="10">{body}</svg>"#);
            assert!(
                rasterize(svg.as_bytes(), 10, 10, MAX_SVG_PIXELS).is_err(),
                "{body}"
            );
        }
        let excessive = vec![b' '; MAX_SVG_BYTES + 1];
        assert!(rasterize(&excessive, 10, 10, MAX_SVG_PIXELS).is_err());
        let dtd =
            format!(r#"<!DOCTYPE svg []><svg xmlns="{SVG_NAMESPACE}" width="10" height="10"/>"#);
        assert!(rasterize(dtd.as_bytes(), 10, 10, MAX_SVG_PIXELS).is_err());
        let nested = "<g>".repeat(MAX_DEPTH as usize + 1) + &"</g>".repeat(MAX_DEPTH as usize + 1);
        let svg = format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="10" height="10">{nested}</svg>"#);
        assert!(rasterize(svg.as_bytes(), 10, 10, MAX_SVG_PIXELS).is_err());
        let nodes = "<g/>".repeat(MAX_XML_NODES as usize);
        let svg = format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="10" height="10">{nodes}</svg>"#);
        assert!(rasterize(svg.as_bytes(), 10, 10, MAX_SVG_PIXELS).is_err());
    }

    #[test]
    fn rejects_heavy_overlap_before_rasterizing() {
        // Within the size budget (1024 x 1024), 80 full-page shapes paint 80 M
        // pixels, over the 64 M paint budget, so the SVG is refused before drawing.
        let shapes = r#"<rect width="1024" height="1024" fill="black"/>"#.repeat(80);
        let svg =
            format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="1024" height="1024">{shapes}</svg>"#);
        let error = rasterize(svg.as_bytes(), 1024, 1024, MAX_SVG_PIXELS)
            .unwrap_err()
            .to_string();
        assert!(error.contains("paint budget"), "{error}");
    }
}
