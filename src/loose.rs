//! Bounded imports of standalone reading documents.
//!
//! The FictionBook 2 subset covers title and author metadata, headed and unheaded
//! sections, textual paragraphs, common inline formatting, lists, tables, note
//! and return links, and bounded embedded images. Unsupported tags and active
//! content fail closed. The package tests exercise the normal file entry point;
//! unit tests cover source anchors, reading order, TOC IDs, imported structures,
//! and malformed-input rejection. Plain, ZIP, and gzip FB2 entries share the
//! same reading adapter, and image assets are confined to each publication.
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

mod css_resources;
pub(crate) mod generic_zip;

use base64::{Engine as _, engine::general_purpose::STANDARD_PAD_INDIFFERENT};
use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use flate2::read::MultiGzDecoder;
use image::ImageFormat;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag};
use roxmltree::{Document as Xml, Node, ParsingOptions};
use zip::{CompressionMethod, ZipArchive};

use crate::Result;
use crate::epub::{
    Book, BookCover, CoverKind, Destination, TocEntry, check_zip_directory, is_archive_path,
};

pub(crate) const CHAPTER_PATH: &str = "document.xhtml";
pub(crate) const MAX_INPUT: usize = 512 * 1024;
pub(crate) const MAX_TEXT_INPUT: usize = 2 * 1024 * 1024;
const MAX_LARGE_TEXT_OUTPUT: usize = 4 * 1024 * 1024;
pub(crate) const MAX_FB2_INPUT: usize = 8 * 1024 * 1024;
pub(crate) const MAX_HTMLZ_INPUT: usize = 16 * 1024 * 1024;
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_HTMLZ_ENTRIES: usize = 256;
const MAX_HTMLZ_PATH: usize = 512;
const MAX_HTMLZ_RESOURCES: usize = 8 * 1024 * 1024;
const MAX_HTMLZ_IMAGE: usize = 2 * 1024 * 1024;
const MAX_HTMLZ_CSS: usize = 256 * 1024;
const MAX_HTMLZ_METADATA: usize = 64 * 1024;
const MAX_HTMLZ_HEADINGS: usize = 512;
const TEXT_ENCODING_SAMPLE_BYTES: usize = 0x20000;
const MAX_FB2_ZIP_ENTRIES: usize = 64;
const MAX_FB2_IMAGES: usize = 32;
const MAX_FB2_IMAGE: usize = 1024 * 1024;
const MAX_FB2_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_FB2_IMAGE_PIXELS: usize = 8 * 1024 * 1024;
const FB2_NS: &str = "http://www.gribuser.ru/xml/fictionbook/2.0";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const MAX_FB2_DEPTH: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Text,
    Html,
    Htmlz,
    Archive,
    Doc,
    Docx,
    Docm,
    Pptx,
    Xlsx,
    Xps,
    Odt,
    Chm,
    Markdown,
    Mobi,
    Rtf,
    Tcr,
    Fb2,
    Fb3,
}

impl Format {
    pub(crate) fn for_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "txt" | "log" | "pml" => Some(Self::Text),
            "htm" | "html" | "xht" | "xhtml" | "xml" => Some(Self::Html),
            "htmlz" => Some(Self::Htmlz),
            "doc" => Some(Self::Doc),
            "docx" => Some(Self::Docx),
            "docm" => Some(Self::Docm),
            "pptx" => Some(Self::Pptx),
            "xlsx" => Some(Self::Xlsx),
            "xps" | "oxps" => Some(Self::Xps),
            "odt" => Some(Self::Odt),
            "chm" => Some(Self::Chm),
            "md" | "markdown" => Some(Self::Markdown),
            "mobi" | "prc" | "azw" | "azw3" | "pdb" => Some(Self::Mobi),
            "rtf" => Some(Self::Rtf),
            "tcr" => Some(Self::Tcr),
            "fb2" | "fbz" => Some(Self::Fb2),
            "fb3" => Some(Self::Fb3),
            "gz" | "zip"
                if path
                    .file_stem()
                    .is_some_and(|name| has_extension(Path::new(name), "fb2")) =>
            {
                Some(Self::Fb2)
            }
            "zip"
                if path
                    .file_stem()
                    .is_some_and(|name| has_extension(Path::new(name), "rtf")) =>
            {
                Some(Self::Rtf)
            }
            "zip" => {
                let stem = Path::new(path.file_stem()?);
                if has_extension(stem, "txt")
                    || has_extension(stem, "log")
                    || has_extension(stem, "pml")
                {
                    Some(Self::Text)
                } else if has_extension(stem, "md") {
                    Some(Self::Markdown)
                } else if has_extension(stem, "html") || has_extension(stem, "htm") {
                    Some(Self::Htmlz)
                } else {
                    Some(Self::Archive)
                }
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fb2NoteKind {
    Footnote,
    Endnote,
}

impl Fb2NoteKind {
    fn from_body_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("notes") {
            Some(Self::Footnote)
        } else if name.eq_ignore_ascii_case("comments") {
            Some(Self::Endnote)
        } else {
            None
        }
    }
}

pub(crate) struct Document {
    pub(crate) metadata: crate::publication_metadata::Metadata,
    pub(crate) title: String,
    pub(crate) author: Option<String>,
    pub(crate) cover: Option<BookCover>,
    pub(crate) chapter_path: String,
    pub(crate) xhtml: String,
    pub(crate) toc: Vec<TocEntry>,
    pub(crate) resources: BTreeMap<String, Vec<u8>>,
    /// Generated list labels live beside the XHTML so they never change its
    /// byte revision or source-addressed reading positions.
    pub(crate) generated_list_markers: Vec<crate::list_marker::GeneratedMarker>,
    /// Word paragraph layout metadata stays beside the XHTML for the same reason.
    pub(crate) generated_paragraph_styles: Vec<crate::word_paragraph::GeneratedStyle>,
    pub(crate) fb2_note_sections: BTreeMap<String, Fb2NoteKind>,
    pub(crate) text_layout_detected: bool,
    pub(crate) text_paragraph_start_breaks: BTreeSet<usize>,
    /// Alternate Reader-authored markup selected by the per-book TXT Auto-detect option.
    pub(crate) auto_text_xhtml: Option<String>,
}

impl Document {
    /// Open the selected file with any supported resources contained inside it.
    #[cfg(test)]
    pub(crate) fn open(path: &Path, format: Format) -> Result<Self> {
        Self::open_classified(path, format).map(|(document, _, _)| document)
    }

    /// Keep the path-derived format for identity, but return the content format
    /// separately when an XML document was successfully decoded as FictionBook.
    pub(crate) fn open_classified(path: &Path, format: Format) -> Result<(Self, Format, bool)> {
        let mut effective_format = format;
        let mut large_text = false;
        let document = Self::open_inner(path, format, &mut effective_format, &mut large_text)?;
        Ok((document, effective_format, large_text))
    }

    fn open_inner(
        path: &Path,
        format: Format,
        effective_format: &mut Format,
        large_text: &mut bool,
    ) -> Result<Self> {
        let metadata = fs::metadata(path)?;
        let limit = match format {
            Format::Fb2 => MAX_FB2_INPUT,
            Format::Htmlz => MAX_HTMLZ_INPUT,
            Format::Archive => MAX_HTMLZ_INPUT,
            Format::Doc => crate::word_doc::MAX_INPUT,
            Format::Docx | Format::Docm => crate::docx::MAX_INPUT,
            Format::Pptx => crate::pptx::MAX_INPUT,
            Format::Xlsx => crate::xlsx::MAX_INPUT,
            Format::Xps => crate::xps::MAX_INPUT,
            Format::Odt => crate::odt::MAX_INPUT,
            Format::Rtf => crate::rtf::MAX_INPUT,
            Format::Tcr => crate::tcr::MAX_INPUT,
            Format::Text => MAX_TEXT_INPUT,
            _ => MAX_INPUT,
        };
        if !metadata.is_file() || metadata.len() > limit as u64 {
            return Err(format!(
                "The document is not a regular file or exceeds the {} KiB input limit",
                limit / 1024
            )
            .into());
        }
        let file = File::open(path)?;
        let fallback_title = fallback_title(path);
        if format == Format::Archive {
            let (document, actual_format) =
                generic_zip::open(file, metadata.len(), fallback_title)?;
            *effective_format = actual_format;
            return Ok(document);
        }
        if format == Format::Htmlz {
            return read_htmlz(file, metadata.len(), fallback_title);
        }
        if format == Format::Doc {
            let bytes = read_bounded(file, limit)?;
            let xhtml = crate::word_doc::convert(&bytes)?;
            let mut document = html_document(&xhtml, fallback_title)?;
            add_word_contents(&mut document)?;
            return Ok(document);
        }
        if format == Format::Docx {
            return crate::docx::open(BufReader::new(file), metadata.len(), fallback_title);
        }
        if format == Format::Docm {
            return crate::docx::open_docm(BufReader::new(file), metadata.len(), fallback_title);
        }
        if format == Format::Pptx {
            return crate::pptx::open(BufReader::new(file), metadata.len(), fallback_title);
        }
        if format == Format::Xlsx {
            return crate::xlsx::open(BufReader::new(file), metadata.len(), fallback_title);
        }
        if format == Format::Xps {
            return crate::xps::open(BufReader::new(file), metadata.len(), fallback_title);
        }
        if format == Format::Odt {
            return crate::odt::open(BufReader::new(file), metadata.len(), fallback_title);
        }
        if format == Format::Markdown && has_extension(path, "zip") {
            return read_markdown_zip(file, metadata.len(), fallback_title);
        }
        let bytes = if has_extension(path, "gz") {
            read_bounded(MultiGzDecoder::new(file), limit)?
        } else if has_extension(path, "zip") && format == Format::Rtf {
            read_rtf_zip(file, metadata.len())?
        } else if has_extension(path, "zip") && matches!(format, Format::Text | Format::Markdown) {
            let stem = Path::new(path.file_stem().ok_or("The text ZIP has no name")?);
            let extension = stem
                .extension()
                .and_then(|name| name.to_str())
                .ok_or("The text ZIP has no document extension")?;
            read_text_zip(file, metadata.len(), extension, limit)?
        } else if has_extension(path, "zip") || has_extension(path, "fbz") {
            read_fb2_zip(file, metadata.len())?
        } else {
            read_bounded(file, limit)?
        };
        *large_text = format == Format::Text
            && (metadata.len() > MAX_INPUT as u64 || bytes.len() > MAX_INPUT);
        if format == Format::Rtf {
            return rtf_document(&bytes, fallback_title);
        }
        let (bytes, format) = if format == Format::Tcr {
            (crate::tcr::decode(&bytes)?, Format::Text)
        } else {
            (bytes, format)
        };
        let input = decode_document(&bytes, format)?;
        let input = input.trim_start_matches('\u{feff}');
        if *effective_format == Format::Text
            && !*large_text
            && input.len() > MAX_INPUT
            && !text_starts_with_html(&strip_terminal_colors(input))
        {
            // Some single-byte text expands when decoded to UTF-8. Use the
            // same verified section path as larger encoded plain-text books.
            *large_text = true;
        }
        match format {
            Format::Text => text_document_limited(input, fallback_title, *large_text),
            Format::Html => {
                if has_extension(path, "xml") {
                    let root = Xml::parse_with_options(
                        input,
                        ParsingOptions {
                            nodes_limit: 80_000,
                            ..ParsingOptions::default()
                        },
                    )
                    .ok()
                    .map(|xml| xml.root_element().tag_name().name().to_owned());
                    if root.as_deref() == Some("FictionBook") {
                        // fb2_document checks the exact FictionBook namespace as
                        // well as document validity before this affects behavior.
                        let document = fb2_document(input, fallback_title)?;
                        *effective_format = Format::Fb2;
                        return Ok(document);
                    }
                    if root.as_deref() != Some("html") {
                        // Generic XML has no universal document stylesheet. Preserve
                        // its original markup visibly instead of discarding content.
                        return text_document(input, fallback_title);
                    }
                }
                let mut document = if has_extension(path, "xml") {
                    html_document(input, fallback_title)?
                } else {
                    html_document_with_text_fallback(input, fallback_title)?
                };
                load_local_html_resources(path, &mut document);
                Ok(document)
            }
            Format::Markdown => {
                let mut document = markdown_document(input, fallback_title)?;
                // A ZIP member has its own archive namespace and must not
                // acquire files from the directory containing the archive.
                if !has_extension(path, "zip") {
                    load_local_html_resources(path, &mut document);
                }
                Ok(document)
            }
            Format::Fb2 => fb2_document(input, fallback_title),
            Format::Htmlz
            | Format::Archive
            | Format::Doc
            | Format::Docx
            | Format::Docm
            | Format::Pptx
            | Format::Xlsx
            | Format::Xps
            | Format::Odt
            | Format::Fb3
            | Format::Chm
            | Format::Mobi
            | Format::Rtf
            | Format::Tcr => {
                unreachable!()
            }
        }
    }
}

fn rtf_document(bytes: &[u8], title: &str) -> Result<Document> {
    match crate::rtf::decode(bytes) {
        Ok(xhtml) => html_document(&xhtml, title),
        Err(error) if error.is::<crate::rtf::NoReadableText>() => {
            let pictures = crate::rtf::image_only(bytes)?;
            let mut xhtml =
                String::from("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head></head><body>");
            let mut resources = BTreeMap::new();
            for (index, picture) in pictures.into_iter().enumerate() {
                let path = format!("rtf-image-{index}.{}", picture.extension);
                xhtml.push_str(&format!("<p><img src=\"{path}\" /></p>"));
                resources.insert(path, picture.bytes);
            }
            xhtml.push_str("</body></html>");
            let mut document = html_document(&xhtml, title)?;
            document.resources = resources;
            Ok(document)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn fallback_title(path: &Path) -> &str {
    path.file_stem()
        .map(|name| {
            let stem = Path::new(name);
            if (has_extension(path, "zip") || has_extension(path, "gz"))
                && (has_extension(stem, "fb2")
                    || has_extension(stem, "rtf")
                    || has_extension(stem, "txt")
                    || has_extension(stem, "log")
                    || has_extension(stem, "pml")
                    || has_extension(stem, "md")
                    || has_extension(stem, "html")
                    || has_extension(stem, "htm"))
            {
                stem.file_stem().unwrap_or(name)
            } else {
                name
            }
        })
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Untitled document")
}

fn decode_document(bytes: &[u8], format: Format) -> Result<Cow<'_, str>> {
    // Check four-byte BOMs before encoding_rs sees the UTF-16LE prefix.
    // These documents previously failed the binary-character check.
    let utf32 = if bytes.starts_with(&[0xff, 0xfe, 0x00, 0x00]) {
        Some((true, 4, false))
    } else if bytes.starts_with(&[0x00, 0x00, 0xfe, 0xff]) {
        Some((false, 4, false))
    } else if matches!(format, Format::Html | Format::Fb2)
        && bytes.starts_with(b"<\0\0\0?\0\0\0x\0\0\0")
    {
        Some((true, 0, true))
    } else if matches!(format, Format::Html | Format::Fb2)
        && bytes.starts_with(b"\0\0\0<\0\0\0?\0\0\0x")
    {
        Some((false, 0, true))
    } else {
        None
    };
    if let Some((little_endian, offset, requires_declaration)) = utf32 {
        let encoded = &bytes[offset..];
        if encoded.len() % 4 != 0 {
            return Err("The document has an incomplete UTF-32 character".into());
        }
        // UTF-8 never uses more bytes than UTF-32 for a Unicode scalar, so
        // the decoded string remains bounded by the existing input limit.
        let mut decoded = String::with_capacity(encoded.len());
        for chunk in encoded.chunks_exact(4) {
            let value = [chunk[0], chunk[1], chunk[2], chunk[3]];
            let value = if little_endian {
                u32::from_le_bytes(value)
            } else {
                u32::from_be_bytes(value)
            };
            let character =
                char::from_u32(value).ok_or("The document contains an invalid UTF-32 character")?;
            if character == '\0' {
                return Err("The document contains binary characters".into());
            }
            decoded.push(character);
        }
        if requires_declaration {
            if !(decoded.starts_with("<?xml")
                && decoded
                    .as_bytes()
                    .get(5)
                    .is_some_and(u8::is_ascii_whitespace))
            {
                return Err("The document requires a UTF-32 XML declaration".into());
            }
            let end = decoded
                .find("?>")
                .ok_or("The XML declaration is incomplete")?
                + 2;
            if end > 1024 {
                return Err("The XML declaration is too long".into());
            }
            let declaration = &decoded[..end];
            Xml::parse(&format!("{declaration}<html/>"))
                .map_err(|_| "The XML declaration is invalid")?;
            let endian_label = if little_endian {
                "utf-32le"
            } else {
                "utf-32be"
            };
            if let Some(label) = declared_encoding(declaration.as_bytes(), format)
                && label != "utf-32"
                && label != endian_label
            {
                return Err("The XML encoding conflicts with its UTF-32 byte order".into());
            }
        }
        return Ok(Cow::Owned(decoded));
    }
    // CREngine recognizes this XML declaration signature without a BOM.
    // These byte sequences previously reached the NUL-character rejection;
    // leave already readable input and all plain-text detection untouched.
    if matches!(format, Format::Html | Format::Fb2) {
        let utf16 = if bytes.starts_with(b"<\0?\0x\0") {
            Some((encoding_rs::UTF_16LE, "utf-16le"))
        } else if bytes.starts_with(b"\0<\0?\0x") {
            Some((encoding_rs::UTF_16BE, "utf-16be"))
        } else {
            None
        };
        if let Some((encoding, endian_label)) = utf16 {
            let decoded = encoding
                .decode_without_bom_handling_and_without_replacement(bytes)
                .ok_or("The document contains invalid UTF-16")?;
            if decoded.contains('\0') {
                return Err("The document contains binary characters".into());
            }
            let end = decoded
                .find("?>")
                .ok_or("The XML declaration is incomplete")?;
            if end + 2 > 1024 || !decoded.starts_with("<?xml") {
                return Err("The XML declaration is invalid or too long".into());
            }
            let declaration = &decoded[..end + 2];
            Xml::parse(&format!("{declaration}<html/>"))
                .map_err(|_| "The XML declaration is invalid")?;
            let declaration_lower = declaration.to_ascii_lowercase();
            if let Some(label) = attribute_value(&declaration_lower[5..], "encoding")
                && label != "utf-16"
                && label != endian_label
            {
                return Err("The XML encoding conflicts with its UTF-16 byte order".into());
            }
            return Ok(Cow::Owned(decoded.into_owned()));
        }
    }
    // Only consult the HTML tokenizer when the old decoding path would fail;
    // successful documents retain their existing text and saved identities.
    let html_fallback = || {
        if format != Format::Html {
            return None;
        }
        let prefix = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
        if prefix.trim_start().starts_with("<?xml") {
            return None;
        }
        crate::chm::html_encoding(bytes)
    };
    let (encoding, offset) = if let Some(bom) = Encoding::for_bom(bytes) {
        bom
    } else if let Some(label) = declared_encoding(bytes, format) {
        (
            Encoding::for_label(label.as_bytes())
                .or_else(html_fallback)
                .ok_or("The document declares an unknown encoding")?,
            0,
        )
    } else if format == Format::Text && std::str::from_utf8(bytes).is_err() {
        (detect_text_encoding(bytes), 0)
    } else if format == Format::Html && std::str::from_utf8(bytes).is_err() {
        (html_fallback().unwrap_or(UTF_8), 0)
    } else {
        (UTF_8, 0)
    };
    let text = encoding
        .decode_without_bom_handling_and_without_replacement(&bytes[offset..])
        .ok_or("The document does not match its text encoding")?;
    if text.contains('\0') {
        return Err("The document contains binary characters".into());
    }
    Ok(text)
}

fn detect_text_encoding(bytes: &[u8]) -> &'static Encoding {
    let sample = &bytes[..bytes.len().min(TEXT_ENCODING_SAMPLE_BYTES)];
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(sample, sample.len() == bytes.len());
    let guess = detector.guess(None, Utf8Detection::Deny);
    if guess
        .decode_without_bom_handling_and_without_replacement(bytes)
        .is_some()
    {
        guess
    } else {
        WINDOWS_1252
    }
}

pub(crate) fn declared_encoding(bytes: &[u8], format: Format) -> Option<String> {
    if format == Format::Text {
        return None;
    }
    let header = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    if let Some(xml) = header.trim_start().strip_prefix("<?xml")
        && let Some((declaration, _)) = xml.split_once("?>")
        && let Some(label) = attribute_value(declaration, "encoding")
    {
        return Some(label);
    }
    if format == Format::Html {
        for tag in header.split('<').filter_map(|tag| tag.strip_prefix("meta")) {
            if tag.starts_with(char::is_whitespace)
                && let Some((tag, _)) = tag.split_once('>')
                && let Some(label) = attribute_value(tag, "charset")
            {
                return Some(label);
            }
        }
    }
    None
}

fn attribute_value(tag: &str, attribute: &str) -> Option<String> {
    let (prefix, tail) = tag.split_once(attribute)?;
    if !prefix.ends_with(char::is_whitespace) {
        return None;
    }
    let tail = tail.trim_start().strip_prefix('=')?.trim_start();
    let value = if let Some(quote @ ('\'' | '"')) = tail.chars().next() {
        tail[1..].split_once(quote)?.0
    } else {
        tail.split(|ch: char| ch.is_whitespace() || ch == '/')
            .next()?
    };
    (!value.is_empty()).then(|| value.into())
}

fn has_extension(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(expected))
}

pub(crate) fn read_bounded(input: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(format!(
            "The decoded document exceeds the {} KiB input limit",
            limit / 1024
        )
        .into());
    }
    Ok(bytes)
}

fn read_fb2_zip(file: File, length: u64) -> Result<Vec<u8>> {
    let mut input = BufReader::new(file);
    let count = check_zip_directory(&mut input, length)
        .map_err(|_| "The FictionBook ZIP directory is invalid or exceeds the reader limits")?;
    if count > MAX_FB2_ZIP_ENTRIES {
        return Err("The FictionBook ZIP has too many entries".into());
    }
    let mut archive = ZipArchive::new(input)?;
    if archive.len() != count {
        return Err("The FictionBook ZIP has ambiguous or duplicate entries".into());
    }
    let mut book = None;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let is_book = entry.is_file()
            && entry
                .enclosed_name()
                .is_some_and(|name| has_extension(&name, "fb2"));
        if is_book && book.replace(index).is_some() {
            return Err("The FictionBook ZIP contains more than one .fb2 file".into());
        }
    }
    let entry =
        archive.by_index(book.ok_or("The FictionBook ZIP contains no readable .fb2 file")?)?;
    if entry.size() > MAX_FB2_INPUT as u64 {
        return Err("The FictionBook ZIP's .fb2 file exceeds the input limit".into());
    }
    read_bounded(entry, MAX_FB2_INPUT)
}

fn read_rtf_zip(file: File, length: u64) -> Result<Vec<u8>> {
    let mut input = BufReader::new(file);
    let count = check_zip_directory(&mut input, length)
        .map_err(|_| "The RTF ZIP directory is invalid or exceeds Reader's limits")?;
    if count > MAX_FB2_ZIP_ENTRIES {
        return Err("The RTF ZIP has too many entries".into());
    }
    let mut archive = ZipArchive::new(input)?;
    if archive.len() != count {
        return Err("The RTF ZIP has ambiguous or duplicate entries".into());
    }
    let mut document = None;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let is_document = entry.is_file()
            && entry
                .enclosed_name()
                .is_some_and(|name| has_extension(&name, "rtf"));
        if is_document {
            if entry.encrypted()
                || entry.is_symlink()
                || !matches!(
                    entry.compression(),
                    CompressionMethod::Stored | CompressionMethod::Deflated
                )
            {
                return Err(
                    "The RTF ZIP contains an encrypted, linked or unsupported document".into(),
                );
            }
            if document.replace(index).is_some() {
                return Err("The RTF ZIP contains more than one .rtf file".into());
            }
        }
    }
    let entry = archive.by_index(document.ok_or("The RTF ZIP contains no readable .rtf file")?)?;
    if entry.size() > crate::rtf::MAX_INPUT as u64 {
        return Err("The RTF ZIP's document exceeds Reader's input limit".into());
    }
    read_bounded(entry, crate::rtf::MAX_INPUT)
}

fn open_text_zip(
    file: File,
    length: u64,
    extension: &str,
) -> Result<(ZipArchive<BufReader<File>>, usize, String)> {
    let mut input = BufReader::new(file);
    let count = check_zip_directory(&mut input, length)
        .map_err(|_| "The text ZIP directory is invalid or exceeds Reader's limits")?;
    if count > MAX_FB2_ZIP_ENTRIES {
        return Err("The text ZIP has too many entries".into());
    }
    let mut archive = ZipArchive::new(input)?;
    if archive.len() != count {
        return Err("The text ZIP has ambiguous or duplicate entries".into());
    }
    let mut document = None;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let path = entry
            .enclosed_name()
            .ok_or("The text ZIP has an unsafe entry path")?;
        if entry.is_symlink()
            || entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err("The text ZIP contains an encrypted, linked or unsupported entry".into());
        }
        if entry.is_file() && has_extension(&path, extension) {
            if document.replace((index, entry.name().to_owned())).is_some() {
                return Err("The text ZIP contains more than one matching document".into());
            }
        }
    }
    let (index, name) = document.ok_or("The text ZIP contains no matching readable document")?;
    Ok((archive, index, name))
}

fn read_text_zip(file: File, length: u64, extension: &str, limit: usize) -> Result<Vec<u8>> {
    let (mut archive, index, _) = open_text_zip(file, length, extension)?;
    let entry = archive.by_index(index)?;
    if entry.size() > limit as u64 {
        return Err("The text ZIP's document exceeds Reader's input limit".into());
    }
    read_bounded(entry, limit)
}

fn read_markdown_zip(file: File, length: u64, title: &str) -> Result<Document> {
    let (archive, index, name) = open_text_zip(file, length, "md")?;
    read_markdown_archive(archive, index, name, title)
}

fn read_markdown_archive(
    mut archive: ZipArchive<BufReader<File>>,
    index: usize,
    name: String,
    title: &str,
) -> Result<Document> {
    let bytes = {
        let entry = archive.by_index(index)?;
        if entry.size() > MAX_INPUT as u64 {
            return Err("The text ZIP's document exceeds Reader's input limit".into());
        }
        read_bounded(entry, MAX_INPUT)?
    };
    let input = decode_document(&bytes, Format::Markdown)?;
    let mut document = markdown_document(input.trim_start_matches('\u{feff}'), title)?;
    if !is_archive_path(&name) || name.len() > MAX_HTMLZ_PATH {
        return Ok(document);
    }
    let parent = name.rsplit_once('/').map_or("", |(parent, _)| parent);
    let xml = Xml::parse_with_options(
        &document.xhtml,
        ParsingOptions {
            nodes_limit: 80_000,
            ..ParsingOptions::default()
        },
    )?;
    let mut wanted = BTreeMap::new();
    for node in xml.descendants().filter(|node| node.has_tag_name("img")) {
        let Some(reference) = node.attribute("src") else {
            continue;
        };
        let Ok(relative) = Book::resolve(CHAPTER_PATH, reference) else {
            continue;
        };
        if relative.len() > MAX_HTMLZ_PATH
            || local_html_resource_limit(&relative) != Some(MAX_HTMLZ_IMAGE)
        {
            continue;
        }
        let member = if parent.is_empty() {
            relative.clone()
        } else {
            format!("{parent}/{relative}")
        };
        if member.len() <= MAX_HTMLZ_PATH && is_archive_path(&member) {
            wanted.insert(member, relative);
        }
        if wanted.len() == 64 {
            break;
        }
    }
    drop(xml);
    let mut members = BTreeMap::<String, Option<usize>>::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let name = entry.name();
        if entry.is_file() && wanted.contains_key(name) {
            members
                .entry(name.to_owned())
                .and_modify(|value| *value = None)
                .or_insert(Some(index));
        }
    }
    let mut remaining = MAX_HTMLZ_RESOURCES;
    for (name, relative) in wanted {
        let Some(Some(index)) = members.get(&name).copied() else {
            continue;
        };
        let limit = MAX_HTMLZ_IMAGE.min(remaining);
        let Ok(bytes) = read_htmlz_member(&mut archive, index, limit) else {
            continue;
        };
        let Some((bytes, charged)) = reflow_resource(&relative, bytes, limit) else {
            continue;
        };
        remaining -= charged;
        document.resources.insert(relative, bytes);
    }
    Ok(document)
}

fn read_htmlz(file: File, length: u64, fallback: &str) -> Result<Document> {
    let mut input = BufReader::new(file);
    let count = check_zip_directory(&mut input, length)
        .map_err(|_| "The HTMLZ has an invalid ZIP directory")?;
    if count > MAX_HTMLZ_ENTRIES {
        return Err("The HTMLZ ZIP has too many entries".into());
    }
    let archive = ZipArchive::new(input)?;
    read_htmlz_archive(archive, count, fallback)
}

fn read_htmlz_archive(
    mut archive: ZipArchive<BufReader<File>>,
    count: usize,
    fallback: &str,
) -> Result<Document> {
    if archive.len() != count {
        return Err("The HTMLZ ZIP has ambiguous or duplicate entries".into());
    }
    let mut top_level_chapters = Vec::new();
    let mut nested_chapters = Vec::new();
    let mut chapter_names = BTreeSet::new();
    let mut duplicate_chapters = false;
    let mut metadata = None;
    let mut resources = Vec::new();
    // New optional resource types are indexed here, but only read if
    // referenced and within the remaining budget. An unrelated large asset
    // must not make a previously readable archive fail to open.
    let mut supplemental = BTreeMap::new();
    let mut remaining = MAX_HTMLZ_RESOURCES as u64;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let name = entry.name();
        let path = if entry.is_dir() {
            name.strip_suffix('/').unwrap_or(name)
        } else {
            name
        };
        if path.len() > MAX_HTMLZ_PATH || !is_archive_path(path) || entry.is_symlink() {
            return Err("The HTMLZ ZIP has an unsafe entry path".into());
        }
        if entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err("The HTMLZ ZIP contains an encrypted or unsupported entry".into());
        }
        if !entry.is_file() {
            continue;
        }
        match path
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .as_deref()
        {
            Some("htm" | "html" | "xht" | "xhtml") => {
                duplicate_chapters |= !chapter_names.insert(path.to_owned());
                let chapters = if path.contains('/') {
                    &mut nested_chapters
                } else {
                    &mut top_level_chapters
                };
                chapters.push((index, path.to_owned()));
            }
            Some("opf") if path.eq_ignore_ascii_case("metadata.opf") => {
                if metadata.replace(index).is_some() {
                    return Err("The HTMLZ ZIP has more than one metadata entry".into());
                }
            }
            Some(extension @ ("css" | "jpeg" | "jpg" | "png" | "gif" | "svg")) => {
                let limit = if extension == "css" {
                    MAX_HTMLZ_CSS
                } else {
                    MAX_HTMLZ_IMAGE
                };
                if entry.size() > limit as u64 {
                    return Err("An HTMLZ resource exceeds its size limit".into());
                }
                remaining = remaining
                    .checked_sub(entry.size())
                    .ok_or("The HTMLZ exceeds its total resource limit")?;
                resources.push((index, path.to_owned(), limit));
            }
            Some(
                "bmp" | "pnm" | "pbm" | "pgm" | "ppm" | "pam" | "webp" | "ttf" | "otf" | "woff"
                | "woff2",
            ) => {
                match supplemental.entry(path.to_owned()) {
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        slot.insert(Some((index, entry.size())));
                    }
                    std::collections::btree_map::Entry::Occupied(mut slot) => {
                        // Never pick one of several indistinguishable members.
                        slot.insert(None);
                    }
                }
            }
            _ => {}
        }
    }
    // Keep the exact prior choice for every archive with one root document.
    // For previously rejected archives, accept only an unambiguous default
    // (or one nested document); never pick between duplicate candidates.
    let unique_default = |chapters: &[(usize, String)]| {
        let mut defaults = chapters.iter().filter(|(_, path)| {
            path.rsplit('/')
                .next()
                .and_then(|name| name.rsplit_once('.'))
                .is_some_and(|(stem, _)| {
                    stem.eq_ignore_ascii_case("index") || stem.eq_ignore_ascii_case("default")
                })
        });
        let chosen = defaults.next();
        if defaults.next().is_some() {
            None
        } else {
            chosen.cloned()
        }
    };
    let (index, chapter_path) = match top_level_chapters.as_slice() {
        [only] => only.clone(),
        _ if duplicate_chapters => {
            return Err("The HTMLZ ZIP has duplicate HTML document paths".into());
        }
        [] => match nested_chapters.as_slice() {
            [only] => only.clone(),
            [] => return Err("The HTMLZ ZIP has no HTML document".into()),
            many => unique_default(many).ok_or("The HTMLZ ZIP has ambiguous HTML documents")?,
        },
        many => unique_default(many).ok_or("The HTMLZ ZIP has ambiguous HTML documents")?,
    };
    let bytes = read_htmlz_member(&mut archive, index, MAX_INPUT)?;
    let input = decode_document(&bytes, Format::Html)?;
    // Calibre may emit named HTML entities in otherwise XML-compatible markup.
    let input = input
        .replace("&shy;", "\u{ad}")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&nbsp;", "\u{a0}");
    check_output(&input)?;
    let mut document = html_document_with_text_fallback(&input, fallback)?;
    document.chapter_path = chapter_path;
    add_htmlz_contents(&mut document)?;
    if let Some(index) = metadata
        && let Some((title, author, metadata)) =
            htmlz_metadata(&read_htmlz_member(&mut archive, index, MAX_HTMLZ_METADATA)?)
    {
        if let Some(title) = title {
            document.title = title;
        }
        if let Some(author) = author {
            document.author = Some(author);
        }
        document.metadata = metadata;
    }
    for (index, name, limit) in resources {
        let bytes = read_htmlz_member(&mut archive, index, limit)?;
        document.resources.insert(name, bytes);
    }
    let references = htmlz_supplemental_references(&document);
    for path in references {
        let Some(Some((index, size))) = supplemental.get(&path).copied() else {
            continue;
        };
        if size > MAX_HTMLZ_IMAGE as u64 || size > remaining {
            continue;
        }
        let limit = MAX_HTMLZ_IMAGE.min(remaining as usize);
        let Ok(bytes) = read_htmlz_member(&mut archive, index, limit) else {
            continue;
        };
        let Some((bytes, charged)) = reflow_resource(&path, bytes, limit) else {
            continue;
        };
        remaining -= charged as u64;
        document.resources.insert(path, bytes);
    }
    Ok(document)
}

fn htmlz_supplemental_references(document: &Document) -> BTreeSet<String> {
    const MAX_REFERENCES: usize = 64;
    let mut references = BTreeSet::new();
    if let Ok(xml) = Xml::parse_with_options(
        &document.xhtml,
        ParsingOptions {
            nodes_limit: 80_000,
            ..ParsingOptions::default()
        },
    ) {
        for node in xml.descendants().filter(Node::is_element) {
            if let Some(css) = node.attribute("style") {
                css_resources::collect(
                    css,
                    &document.chapter_path,
                    &mut references,
                    MAX_REFERENCES,
                );
            }
            let tag = node.tag_name().name();
            if tag == "style" {
                for text in node.children().filter_map(|child| child.text()) {
                    css_resources::collect(
                        text,
                        &document.chapter_path,
                        &mut references,
                        MAX_REFERENCES,
                    );
                }
            }
            if references.len() >= MAX_REFERENCES {
                break;
            }
            let value = if tag == "img" {
                node.attribute("src")
            } else if tag == "image"
                && node.tag_name().namespace() == Some("http://www.w3.org/2000/svg")
            {
                node.attribute("href")
                    .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
            } else {
                None
            };
            if let Some(value) = value
                && let Ok(path) = Book::resolve(&document.chapter_path, value)
                && local_html_resource_limit(&path).is_some()
            {
                references.insert(path);
            }
        }
    }
    // Existing HTMLZ handling has already loaded bounded CSS resources; scan
    // them using their own archive paths so relative font/image URLs resolve.
    for (path, bytes) in &document.resources {
        if references.len() >= MAX_REFERENCES {
            break;
        }
        if path
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("css"))
            && let Ok(css) = std::str::from_utf8(bytes)
        {
            css_resources::collect(css, path, &mut references, MAX_REFERENCES);
        }
    }
    references
}

fn read_htmlz_member(
    archive: &mut ZipArchive<BufReader<File>>,
    index: usize,
    limit: usize,
) -> Result<Vec<u8>> {
    let entry = archive.by_index(index)?;
    let size = usize::try_from(entry.size())?;
    if size > limit {
        return Err("An HTMLZ member exceeds its size limit".into());
    }
    let mut bytes = Vec::with_capacity(size);
    entry.take(size as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() != size {
        return Err("An HTMLZ member's size does not match its ZIP directory".into());
    }
    Ok(bytes)
}

fn htmlz_metadata(
    bytes: &[u8],
) -> Option<(
    Option<String>,
    Option<String>,
    crate::publication_metadata::Metadata,
)> {
    const DC: &str = "http://purl.org/dc/elements/1.1/";
    let xml = decode_document(bytes, Format::Htmlz).ok()?;
    let document = Xml::parse_with_options(
        &xml,
        ParsingOptions {
            nodes_limit: 4_000,
            ..ParsingOptions::default()
        },
    )
    .ok()?;
    let metadata = document
        .root_element()
        .children()
        .find(|node| node.has_tag_name("metadata"))?;
    let value = |tag| {
        metadata
            .children()
            .filter(|node| node.has_tag_name((DC, tag)))
            .filter_map(|node| node.text().map(str::trim))
            .find(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Some((
        value("title"),
        value("creator"),
        crate::publication_metadata::Metadata::opf(metadata),
    ))
}

fn add_htmlz_contents(document: &mut Document) -> Result<()> {
    let xml = Xml::parse_with_options(
        &document.xhtml,
        ParsingOptions {
            nodes_limit: 80_000,
            ..ParsingOptions::default()
        },
    )?;
    let body = xml
        .root_element()
        .children()
        .find(|node| node.has_tag_name("body"))
        .ok_or("The HTMLZ entry has no body")?;
    let ids = body
        .descendants()
        .filter_map(|node| node.attribute("id"))
        .collect::<BTreeSet<_>>();
    let mut next_id = 0;
    let mut generated = Vec::new();
    for node in body.descendants().filter(Node::is_element) {
        if document.toc.len() == MAX_HTMLZ_HEADINGS {
            break;
        }
        let depth = match node.tag_name().name() {
            "h1" => 0,
            "h2" => 1,
            "h3" => 2,
            "h4" => 3,
            "h5" => 4,
            "h6" => 5,
            _ => continue,
        };
        if node.ancestors().any(|node| {
            node.has_attribute("hidden")
                || matches!(
                    node.tag_name().name(),
                    "script" | "style" | "noscript" | "template" | "svg"
                )
        }) {
            continue;
        }
        let label = node
            .descendants()
            .filter(Node::is_text)
            .filter_map(|node| node.text())
            .flat_map(str::split_whitespace)
            .take(25)
            .collect::<Vec<_>>()
            .join(" ");
        if label.is_empty() {
            continue;
        }
        let fragment = if let Some(id) = node.attribute("id") {
            if id.is_empty() || id.chars().any(char::is_control) {
                continue;
            }
            id.to_owned()
        } else {
            let id = loop {
                next_id += 1;
                let id = format!("reader-htmlz-heading-{next_id}");
                if !ids.contains(id.as_str()) {
                    break id;
                }
            };
            let start = node.range().start;
            let offset = start
                + document.xhtml[start..]
                    .find(|ch: char| ch.is_ascii_whitespace() || matches!(ch, '/' | '>'))
                    .ok_or("The HTMLZ entry has an incomplete heading")?;
            generated.push((offset, id.clone()));
            id
        };
        document.toc.push(TocEntry {
            label,
            depth,
            destination: Some(Destination {
                path: document.chapter_path.clone(),
                fragment: Some(fragment),
            }),
        });
    }
    if !generated.is_empty() {
        let mut previous_end = 0;
        let mut output = String::with_capacity(document.xhtml.len());
        for (offset, id) in generated {
            output.push_str(&document.xhtml[previous_end..offset]);
            output.push_str(" id=\"");
            output.push_str(&id);
            output.push('"');
            previous_end = offset;
        }
        output.push_str(&document.xhtml[previous_end..]);
        check_output(&output)?;
        document.xhtml = output;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn text_document_for_tests(input: &str) -> Document {
    text_document(input, "Text").unwrap()
}

fn text_document(input: &str, title: &str) -> Result<Document> {
    text_document_limited(input, title, false)
}

fn text_document_limited(input: &str, title: &str, large: bool) -> Result<Document> {
    let cleaned = strip_terminal_colors(input);
    if text_starts_with_html(&cleaned) {
        if large {
            return Err("Large HTML content in a text file is not supported".into());
        }
        // Some reading material distributed as .txt is an HTML export. Preserve well-formed
        // markup and otherwise use the existing bounded HTML tokenizer for the visible text.
        if let Ok(document) = html_document(&cleaned, title) {
            return Ok(document);
        }
        return html_document(&crate::mobi::html_xhtml(&cleaned)?, title);
    }
    let detection = crate::txt_layout::detect(&cleaned);
    let (text_heading_ids, toc) = text_heading_ids_and_toc(&cleaned, &detection);
    if detection.pml {
        return pml_document(&cleaned, title);
    }
    let (xhtml, text_paragraph_start_breaks) = text_as_xhtml_limited_with_layout(
        &cleaned,
        if large {
            MAX_LARGE_TEXT_OUTPUT
        } else {
            MAX_OUTPUT
        },
        None,
        &detection.paragraph_start_lines,
        &detection.centered_header_lines,
        &detection.text_header_lines,
        &detection.text_header_end_lines,
        &detection.text_import_heading_lines,
        &detection.text_subtitle_lines,
        &text_heading_ids,
        false,
        true,
    )?;
    let auto_text_xhtml = text_as_xhtml_limited_with_layout(
        &cleaned,
        if large {
            MAX_LARGE_TEXT_OUTPUT
        } else {
            MAX_OUTPUT
        },
        None,
        &detection.paragraph_start_lines,
        &detection.centered_header_lines,
        &detection.text_header_lines,
        &detection.text_header_end_lines,
        &detection.text_import_heading_lines,
        &detection.text_subtitle_lines,
        &text_heading_ids,
        true,
        true,
    )?
    .0;
    Ok(Document {
        title: title.to_owned(),
        metadata: Default::default(),
        author: None,
        cover: None,
        chapter_path: CHAPTER_PATH.to_owned(),
        xhtml,
        toc,
        resources: BTreeMap::new(),
        generated_list_markers: Vec::new(),
        generated_paragraph_styles: Vec::new(),
        fb2_note_sections: BTreeMap::new(),
        text_layout_detected: detection.reflow
            || !detection.centered_header_lines.is_empty()
            || !detection.text_header_lines.is_empty()
            || !detection.text_subtitle_lines.is_empty(),
        text_paragraph_start_breaks,
        auto_text_xhtml: Some(auto_text_xhtml),
    })
}

fn pml_document(input: &str, title: &str) -> Result<Document> {
    let (xhtml, toc) = crate::mobi::plain_text_pml(input)?;
    Ok(Document {
        title: title.to_owned(),
        metadata: Default::default(),
        author: None,
        cover: None,
        chapter_path: CHAPTER_PATH.to_owned(),
        xhtml,
        toc,
        resources: BTreeMap::new(),
        generated_list_markers: Vec::new(),
        generated_paragraph_styles: Vec::new(),
        fb2_note_sections: BTreeMap::new(),
        text_layout_detected: false,
        text_paragraph_start_breaks: BTreeSet::new(),
        auto_text_xhtml: None,
    })
}

fn text_starts_with_html(input: &str) -> bool {
    let start = input.trim_start();
    let html_tag = start
        .get(..5)
        .is_some_and(|tag| tag.eq_ignore_ascii_case("<html"))
        && start
            .as_bytes()
            .get(5)
            .is_some_and(|byte| *byte == b'>' || byte.is_ascii_whitespace());
    let html_doctype = start
        .get(..15)
        .is_some_and(|head| head.eq_ignore_ascii_case("<!doctype html>"));
    html_tag || html_doctype
}

fn strip_terminal_colors(input: &str) -> Cow<'_, str> {
    if !input.contains('\x1b') {
        return Cow::Borrowed(input);
    }
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some((text, sequence)) = rest.split_once('\x1b') {
        output.push_str(text);
        if let Some(params) = sequence.strip_prefix('[') {
            let length = params
                .bytes()
                .take_while(|b| b.is_ascii_digit() || matches!(b, b';' | b':'))
                .count();
            if let Some(after) = params[length..].strip_prefix('m') {
                rest = after;
                continue;
            }
        }
        output.push('\x1b');
        rest = sequence;
    }
    output.push_str(rest);
    Cow::Owned(output)
}

pub(crate) fn text_as_xhtml(input: &str) -> Result<String> {
    text_as_xhtml_limited(input, MAX_OUTPUT, None)
}

pub(crate) fn text_as_xhtml_with_direction(
    input: &str,
    direction: crate::library::FixedTextReflowDirection,
) -> Result<String> {
    text_as_xhtml_limited(input, MAX_OUTPUT, Some(direction))
}

fn text_as_xhtml_limited(
    input: &str,
    limit: usize,
    direction: Option<crate::library::FixedTextReflowDirection>,
) -> Result<String> {
    text_as_xhtml_limited_with_paragraph_starts(input, limit, direction, &BTreeSet::new())
        .map(|(xhtml, _)| xhtml)
}

fn text_as_xhtml_limited_with_paragraph_starts(
    input: &str,
    limit: usize,
    direction: Option<crate::library::FixedTextReflowDirection>,
    paragraph_start_lines: &BTreeSet<usize>,
) -> Result<(String, BTreeSet<usize>)> {
    text_as_xhtml_limited_with_layout(
        input,
        limit,
        direction,
        paragraph_start_lines,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeMap::new(),
        false,
        false,
    )
}

fn text_as_xhtml_limited_with_layout(
    input: &str,
    limit: usize,
    direction: Option<crate::library::FixedTextReflowDirection>,
    paragraph_start_lines: &BTreeSet<usize>,
    centered_header_lines: &BTreeSet<usize>,
    text_header_lines: &BTreeSet<usize>,
    text_header_end_lines: &BTreeMap<usize, usize>,
    text_import_heading_lines: &BTreeSet<usize>,
    text_subtitle_lines: &BTreeSet<usize>,
    heading_ids: &BTreeMap<usize, String>,
    auto_layout: bool,
    txt_file: bool,
) -> Result<(String, BTreeSet<usize>)> {
    if input.trim().is_empty() {
        return Err("The text file is empty".into());
    }
    let direction = match direction {
        Some(crate::library::FixedTextReflowDirection::LeftToRight) => " dir=\"ltr\"",
        Some(crate::library::FixedTextReflowDirection::RightToLeft) => " dir=\"rtl\"",
        Some(crate::library::FixedTextReflowDirection::TopToBottomRightToLeft) => {
            " dir=\"rtl\" style=\"writing-mode:vertical-rl\""
        }
        None => "",
    };
    let mut output = String::from("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head>");
    let has_header_styles = !centered_header_lines.is_empty()
        || !text_header_lines.is_empty()
        || !text_subtitle_lines.is_empty();
    if has_header_styles {
        output.push_str("<style>");
        if !centered_header_lines.is_empty() {
            output.push_str("body.txt-auto p.txt-centered { page-break-before: always; page-break-inside: avoid; page-break-after: avoid; text-align: center; text-indent: 0; font-size: 110%; font-weight: bold; hyphenate: none; margin-top: 0.7em; margin-bottom: 0.5em }");
        }
        if !text_header_lines.is_empty() {
            output.push_str("body.txt-auto p.txt-title { page-break-before: always; page-break-inside: avoid; page-break-after: avoid; text-align: center; text-indent: 0; font-size: 110%; font-weight: bold; hyphenate: none; margin-top: 0.7em; margin-bottom: 0.5em }");
        }
        if !text_subtitle_lines.is_empty() {
            output.push_str("body.txt-auto p.txt-subtitle { page-break-inside: avoid; page-break-after: avoid; text-align: center; text-indent: 0; font-weight: bold; font-style: italic; hyphenate: none; margin-top: 0.3em; margin-bottom: 0.3em }");
        }
        output.push_str("</style>");
    }
    if has_header_styles || txt_file {
        // A TXT file's body names its mode: Reader's base stylesheet gives
        // Keep lines CREngine's preformatted look (`book_style.rs`).
        output.push_str(if auto_layout {
            "</head><body class=\"txt-auto\""
        } else {
            "</head><body class=\"txt-keep\""
        });
    } else {
        output.push_str("</head><body");
    }
    output.push_str(direction);
    output.push('>');
    let input = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut in_paragraph = false;
    let mut break_index = 0usize;
    let mut paragraph_start_breaks = BTreeSet::new();
    let text_heading_ends: BTreeSet<_> = text_header_end_lines.values().copied().collect();
    let text_heading_continuation_lines: BTreeSet<_> = text_header_end_lines
        .iter()
        .flat_map(|(&start, &end)| start.saturating_add(1)..=end)
        .collect();
    for (line_index, line) in input.lines().enumerate() {
        if line.trim().is_empty() {
            if in_paragraph {
                output.push_str("</p>");
                in_paragraph = false;
            }
            continue;
        }
        let import_heading = text_import_heading_lines.contains(&line_index);
        if in_paragraph
            && (heading_ids.contains_key(&line_index)
                || text_heading_continuation_lines.contains(&line_index)
                || import_heading)
        {
            output.push_str("</p>");
            in_paragraph = false;
        }
        if in_paragraph {
            if paragraph_start_lines.contains(&line_index) {
                paragraph_start_breaks.insert(break_index);
            }
            break_index = break_index.saturating_add(1);
            output.push_str("<br />");
        } else {
            output.push_str("<p");
            if let Some(id) = heading_ids.get(&line_index) {
                output.push_str(" id=\"");
                output.push_str(id);
                output.push('"');
            }
            if text_subtitle_lines.contains(&line_index) {
                output.push_str(" class=\"txt-subtitle\">");
            } else if centered_header_lines.contains(&line_index) {
                output.push_str(" class=\"txt-centered\">");
            } else if text_header_lines.contains(&line_index)
                || text_heading_continuation_lines.contains(&line_index)
            {
                output.push_str(" class=\"txt-title\">");
            } else if let Some(columns) = txt_file
                .then(|| txt_leading_columns(line))
                .filter(|n| *n > 0)
            {
                // Keep lines shows a group's leading spaces as an indent
                // (`book_style.rs`); the class is the same in both modes.
                output.push_str(" class=\"txt-i");
                output.push_str(&columns.to_string());
                output.push_str("\">");
            } else {
                output.push('>');
            }
        }
        in_paragraph = true;
        if let Some(hyphen) = cre_eol_hyphen_offset(line) {
            xml_text_limited(&mut output, &line[..hyphen], limit)?;
            output.push_str("<span class=\"reader-txt-eol-hyphen\">-</span>");
            xml_text_limited(&mut output, &line[hyphen + 1..], limit)?;
        } else {
            xml_text_limited(&mut output, line, limit)?;
        }
        if text_heading_ends.contains(&line_index)
            || centered_header_lines.contains(&line_index)
            || import_heading
        {
            output.push_str("</p>");
            in_paragraph = false;
        }
    }
    if in_paragraph {
        output.push_str("</p>");
    }
    output.push_str("</body></html>");
    check_output_limited(&output, limit)?;
    Ok((output, paragraph_start_breaks))
}

/// Leading columns of a TXT line (tabs to the next multiple of 8), capped at
/// `TXT_INDENT_COLUMNS`.
fn txt_leading_columns(line: &str) -> usize {
    let mut columns = 0;
    for c in line.chars() {
        match c {
            ' ' | '\u{a0}' => columns += 1,
            '\t' => columns = (columns / 8 + 1) * 8,
            _ => break,
        }
    }
    columns.min(TXT_INDENT_COLUMNS)
}

pub(crate) const TXT_INDENT_COLUMNS: usize = 16;

fn cre_eol_hyphen_offset(line: &str) -> Option<usize> {
    if !line.ends_with('-') {
        return None;
    }
    line[..line.len() - 1]
        .chars()
        .next_back()
        .is_some_and(char::is_alphabetic)
        .then_some(line.len() - 1)
}

fn text_heading_ids_and_toc(
    input: &str,
    detection: &crate::txt_layout::Detection,
) -> (BTreeMap<usize, String>, Vec<TocEntry>) {
    let heading_lines: BTreeSet<_> = detection
        .centered_header_lines
        .union(&detection.text_header_lines)
        .copied()
        .collect();
    let lines = input.lines().collect::<Vec<_>>();
    let mut ids = BTreeMap::new();
    let mut toc = Vec::new();
    for line_index in heading_lines {
        if toc.len() >= 512 {
            break;
        }
        if line_index >= lines.len() {
            continue;
        }
        let label = lines[line_index]
            .split_whitespace()
            .take(25)
            .collect::<Vec<_>>()
            .join(" ");
        if label.is_empty() {
            continue;
        }
        let id = format!("reader-txt-heading-{}", toc.len() + 1);
        ids.insert(line_index, id.clone());
        toc.push(TocEntry {
            label,
            depth: 0,
            destination: Some(Destination {
                path: CHAPTER_PATH.to_owned(),
                fragment: Some(id),
            }),
        });
    }
    (ids, toc)
}

pub(crate) fn xml_text(output: &mut String, text: &str) -> Result<()> {
    xml_text_limited(output, text, MAX_OUTPUT)
}

fn xml_text_limited(output: &mut String, text: &str, limit: usize) -> Result<()> {
    for ch in text.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\r'
            | '\n'
            | '\t'
            | '\u{20}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fffd}'
            | '\u{10000}'..='\u{10ffff}' => {
                output.push(ch);
            }
            _ => return Err("The document contains an unsupported control character".into()),
        }
        check_output_limited(output, limit)?;
    }
    Ok(())
}

pub(crate) fn check_output(output: &str) -> Result<()> {
    check_output_limited(output, MAX_OUTPUT)
}

fn check_output_limited(output: &str, limit: usize) -> Result<()> {
    if output.len() > limit {
        if limit == MAX_OUTPUT {
            return Err("The converted document exceeds the one MiB layout input limit".into());
        }
        return Err(format!(
            "The converted document exceeds the {} KiB layout input limit",
            limit / 1024
        )
        .into());
    }
    Ok(())
}

/// Recover readable text only when the existing XML-compatible path fails.
/// The bounded tokenizer intentionally drops scripts, styles, images and
/// non-fragment links; source identities of previously readable books stay put.
fn html_document_with_text_fallback(input: &str, fallback_title: &str) -> Result<Document> {
    let original_error = match html_document(input, fallback_title) {
        Ok(document) => return Ok(document),
        Err(error) => error,
    };
    let original_start = input.trim_start_matches('\u{feff}').trim_start();
    let Some(mut start) = html_recovery_prolog(original_start) else {
        return Err(original_error);
    };
    let prolog = &original_start[..original_start.len() - start.len()];
    let recovery_input = if start.len() == original_start.len() {
        input
    } else {
        start
    };
    let plain_doctype = start
        .get(..15)
        .is_some_and(|value| value.eq_ignore_ascii_case("<!doctype html>"));
    if plain_doctype {
        start = start[15..].trim_start();
    }
    let html_root = start
        .get(..5)
        .is_some_and(|value| value.eq_ignore_ascii_case("<html"))
        && start
            .as_bytes()
            .get(5)
            .is_some_and(|byte| *byte == b'>' || byte.is_ascii_whitespace());
    if !html_root && !plain_doctype && !html_recovery_fragment(start) {
        return Err(original_error);
    }
    // Do not silently recover XML entity declarations or external doctypes.
    if prolog
        .as_bytes()
        .windows(9)
        .any(|window| window.eq_ignore_ascii_case(b"<!doctype"))
        || prolog
            .as_bytes()
            .windows(8)
            .any(|window| window.eq_ignore_ascii_case(b"<!entity"))
        || start
            .as_bytes()
            .windows(9)
            .any(|window| window.eq_ignore_ascii_case(b"<!doctype"))
        || start
            .as_bytes()
            .windows(8)
            .any(|window| window.eq_ignore_ascii_case(b"<!entity"))
    {
        return Err(original_error);
    }
    let xhtml = crate::mobi::html_xhtml(recovery_input)?;
    check_output(&xhtml)?;
    html_document(&xhtml, fallback_title)
}

/// A conservative subset of common HTML fragment containers. Checking the
/// complete tag boundary avoids accepting similarly prefixed unknown tags.
fn html_recovery_fragment(input: &str) -> bool {
    const TAGS: &[&str] = &[
        "<p", "<div", "<ul", "<ol", "<h1", "<h2", "<h3", "<h4", "<h5", "<h6", "<section",
        "<article", "<body",
    ];
    TAGS.iter().any(|tag| {
        input
            .get(..tag.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(tag))
            && input
                .as_bytes()
                .get(tag.len())
                .is_some_and(|byte| matches!(*byte, b'>' | b'/') || byte.is_ascii_whitespace())
    })
}

/// Recognize only a short, well-formed XML declaration and HTML comments.
/// The original XML-compatible conversion runs first; this is only a gate for
/// the text-only recovery of otherwise rejected documents.
fn html_recovery_prolog(input: &str) -> Option<&str> {
    const MAX_PROLOG: usize = 2_048;
    let mut start = input;
    if start.starts_with("<?xml") {
        if !start
            .as_bytes()
            .get(5)
            .is_some_and(|byte| byte.is_ascii_whitespace())
        {
            return None;
        }
        let end = html_prolog_prefix(start, MAX_PROLOG)
            .find("?>")?
            .checked_add(2)?;
        if end > MAX_PROLOG {
            return None;
        }
        let declaration = &start[..end];
        let probe = format!("{declaration}<html/>");
        Xml::parse(&probe).ok()?;
        start = start[end..].trim_start();
    }
    while start.starts_with("<!--") {
        let remaining = MAX_PROLOG.checked_sub(input.len() - start.len())?;
        let end = html_prolog_prefix(start, remaining).find("-->")?;
        if end < 4 {
            return None;
        }
        let comment = &start[4..end];
        if comment.contains("--") || comment.ends_with('-') {
            return None;
        }
        start = start[end + 3..].trim_start();
        if input.len() - start.len() > MAX_PROLOG {
            return None;
        }
    }
    if input.len() - start.len() > MAX_PROLOG {
        return None;
    }
    Some(start)
}

fn html_prolog_prefix(input: &str, limit: usize) -> &str {
    let mut end = input.len().min(limit);
    while !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

pub(crate) fn html_document(input: &str, fallback_title: &str) -> Result<Document> {
    let xhtml = without_plain_html_doctype(input);
    let document = Xml::parse_with_options(
        &xhtml,
        ParsingOptions {
            nodes_limit: 80_000,
            ..ParsingOptions::default()
        },
    )
    .map_err(|error| {
        format!("Reader requires well-formed XHTML or XML-compatible HTML: {error}")
    })?;
    let html = document.root_element();
    if !html.has_tag_name("html") || !html.children().any(|node| node.has_tag_name("body")) {
        return Err("The HTML document must contain an html element with a body".into());
    }
    let head = html.children().find(|node| node.has_tag_name("head"));
    let title = head
        .and_then(|head| head.children().find(|node| node.has_tag_name("title")))
        .and_then(|title| title.text())
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or(fallback_title)
        .to_owned();
    let author = head.and_then(|head| {
        head.children()
            .filter(|node| {
                node.has_tag_name("meta")
                    && node
                        .attribute("name")
                        .is_some_and(|name| name.eq_ignore_ascii_case("author"))
            })
            .filter_map(|node| node.attribute("content").map(str::trim))
            .find(|name| !name.is_empty())
            .map(str::to_owned)
    });
    Ok(Document {
        title,
        author,
        cover: None,
        metadata: crate::publication_metadata::Metadata::html(html),
        chapter_path: CHAPTER_PATH.to_owned(),
        xhtml: xhtml.into_owned(),
        toc: Vec::new(),
        resources: BTreeMap::new(),
        generated_list_markers: Vec::new(),
        generated_paragraph_styles: Vec::new(),
        fb2_note_sections: BTreeMap::new(),
        text_layout_detected: false,
        text_paragraph_start_breaks: Default::default(),
        auto_text_xhtml: None,
    })
}

/// Add Contents entries only for stable anchors emitted by the bounded Word
/// converter. Ordinary HTML headings retain their existing importer behavior.
fn add_word_contents(document: &mut Document) -> Result<()> {
    let xml = Xml::parse_with_options(
        &document.xhtml,
        ParsingOptions {
            nodes_limit: 80_000,
            ..ParsingOptions::default()
        },
    )?;
    for node in xml.descendants().filter(Node::is_element) {
        let html_level = match node.tag_name().name() {
            "h1" => 1,
            "h2" => 2,
            "h3" => 3,
            "h4" => 4,
            "h5" => 5,
            "h6" => 6,
            _ => continue,
        };
        let level = node
            .attribute("data-primitiveos-word-outline-level")
            .and_then(|level| level.parse::<u8>().ok())
            .filter(|level| (7..=9).contains(level))
            .map_or(html_level, |level| level);
        let Some(id) = node
            .attribute("id")
            .filter(|id| id.starts_with("reader-word-heading-"))
        else {
            continue;
        };
        let label = node
            .descendants()
            .filter(Node::is_text)
            .filter_map(|text| text.text())
            .flat_map(str::split_whitespace)
            .take(25)
            .collect::<Vec<_>>()
            .join(" ");
        if label.is_empty() {
            continue;
        }
        if document.toc.len() >= 512 {
            break;
        }
        document.toc.push(TocEntry {
            depth: usize::from(level - 1),
            label,
            destination: Some(Destination {
                path: CHAPTER_PATH.into(),
                fragment: Some(id.into()),
            }),
        });
    }
    Ok(())
}

/// Snapshot bounded local assets without changing XHTML or its source revision.
/// Failure to load an optional asset leaves text readable.
fn load_local_html_resources(path: &Path, document: &mut Document) {
    const MAX_REFERENCES: usize = 64;
    let references = {
        let Ok(xml) = Xml::parse_with_options(
            &document.xhtml,
            ParsingOptions {
                nodes_limit: 80_000,
                ..ParsingOptions::default()
            },
        ) else {
            return;
        };
        let mut found = BTreeSet::new();
        for node in xml.descendants().filter(Node::is_element) {
            let tag = node.tag_name().name();
            if let Some(css) = node.attribute("style") {
                css_resources::collect(css, CHAPTER_PATH, &mut found, MAX_REFERENCES);
            }
            if tag == "style" {
                for text in node.children().filter_map(|child| child.text()) {
                    css_resources::collect(text, CHAPTER_PATH, &mut found, MAX_REFERENCES);
                }
            }
            if found.len() >= MAX_REFERENCES {
                break;
            }
            let value = if tag == "img" {
                node.attribute("src")
            } else if tag == "image"
                && node.tag_name().namespace() == Some("http://www.w3.org/2000/svg")
            {
                node.attribute("href")
                    .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
            } else if tag == "link"
                && node.attribute("rel").is_some_and(|rel| {
                    rel.split_ascii_whitespace()
                        .any(|token| token.eq_ignore_ascii_case("stylesheet"))
                })
            {
                node.attribute("href")
            } else {
                None
            };
            if let Some(value) = value
                && let Ok(relative) = Book::resolve(CHAPTER_PATH, value)
                && local_html_resource_limit(&relative).is_some()
            {
                found.insert(relative);
                if found.len() >= MAX_REFERENCES {
                    break;
                }
            }
        }
        found
    };
    let Some(parent) = path.parent() else { return };
    let Ok(root) = parent.canonicalize() else {
        return;
    };
    let Some(root) = open_local_html_root(&root) else {
        return;
    };
    let mut remaining = MAX_HTMLZ_RESOURCES;
    let mut pending = references;
    let mut seen = BTreeSet::new();
    while let Some(relative) = pending.pop_first() {
        if !seen.insert(relative.clone()) {
            continue;
        }
        let Some(limit) = local_html_resource_limit(&relative) else {
            continue;
        };
        let Some(file) = open_local_html_resource(&root, &relative) else {
            continue;
        };
        let Ok(meta) = file.metadata() else { continue };
        let limit = limit.min(remaining);
        if !meta.is_file() || meta.len() > limit as u64 {
            continue;
        }
        let Ok(bytes) = read_bounded(file, limit) else {
            continue;
        };
        let Some((bytes, charged)) = reflow_resource(&relative, bytes, limit) else {
            continue;
        };
        remaining -= charged;
        if relative
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("css"))
            && let Ok(css) = std::str::from_utf8(&bytes)
        {
            let mut nested = BTreeSet::new();
            css_resources::collect(css, &relative, &mut nested, MAX_REFERENCES);
            for path in nested {
                if seen.len() + pending.len() >= MAX_REFERENCES {
                    break;
                }
                if !seen.contains(&path) {
                    pending.insert(path);
                }
            }
        }
        document.resources.insert(relative, bytes);
    }
}

fn local_html_resource_limit(path: &str) -> Option<usize> {
    let extension = path.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "css" => Some(MAX_HTMLZ_CSS),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "bmp" | "pnm" | "pbm" | "pgm" | "ppm" | "pam"
        | "webp" | "ttf" | "otf" | "woff" | "woff2" => Some(MAX_HTMLZ_IMAGE),
        _ => None,
    }
}

// The reflow renderer consumes PNG rather than WebP. Keep the authored path
// and charge the larger encoded representation to the existing budget.
fn reflow_resource(path: &str, bytes: Vec<u8>, limit: usize) -> Option<(Vec<u8>, usize)> {
    let size = bytes.len();
    if path
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("webp"))
    {
        let converted = crate::comic::ImagePage::webp_as_png(&bytes).ok()?;
        let charged = size.max(converted.len());
        (charged <= limit).then_some((converted, charged))
    } else {
        (size <= limit).then_some((bytes, size))
    }
}

#[cfg(unix)]
fn open_local_html_root(path: &Path) -> Option<File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .ok()
}

#[cfg(unix)]
fn open_local_html_resource(root: &File, relative: &str) -> Option<File> {
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd};
    if !is_archive_path(relative)
        || relative.len() > MAX_HTMLZ_PATH
        || relative.split('/').count() > 32
    {
        return None;
    }
    let mut current = root.try_clone().ok()?;
    let mut components = relative.split('/').peekable();
    while let Some(component) = components.next() {
        let name = CString::new(component).ok()?;
        let mut flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
        if components.peek().is_some() {
            flags |= libc::O_DIRECTORY;
        }
        // Each component is opened relative to the already-open directory, so
        // replacing an ancestor with a symlink cannot escape the selected root.
        // SAFETY: current owns a live directory descriptor and name is NUL-terminated.
        let fd = unsafe { libc::openat(current.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return None;
        }
        // SAFETY: openat returned a new owned file descriptor.
        current = unsafe { File::from_raw_fd(fd) };
    }
    Some(current)
}

#[cfg(not(unix))]
fn open_local_html_root(_path: &Path) -> Option<File> {
    None
}

#[cfg(not(unix))]
fn open_local_html_resource(_root: &File, _relative: &str) -> Option<File> {
    None
}

fn markdown_document(input: &str, fallback_title: &str) -> Result<Document> {
    let mut xhtml =
        String::from("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head></head><body>");
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_HEADING_ATTRIBUTES;
    let mut heading = 0;
    let events = Parser::new_ext(input, options).map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Event::Text(text),
        Event::Start(Tag::Heading {
            level,
            id,
            classes,
            attrs,
        }) => {
            heading += 1;
            Event::Start(Tag::Heading {
                level,
                id: id.or_else(|| Some(format!("reader-heading-{heading}").into())),
                classes,
                attrs,
            })
        }
        event => event,
    });
    pulldown_cmark::html::push_html(&mut xhtml, events);
    xhtml.push_str("</body></html>");
    if xhtml.len() > MAX_OUTPUT {
        return Err("The Markdown document exceeds the reading layout limit".into());
    }
    let mut document = html_document(&xhtml, fallback_title)?;
    let xml = Xml::parse(&xhtml)?;
    for node in xml.descendants().filter(Node::is_element) {
        let level = match node.tag_name().name() {
            "h1" => HeadingLevel::H1,
            "h2" => HeadingLevel::H2,
            "h3" => HeadingLevel::H3,
            "h4" => HeadingLevel::H4,
            "h5" => HeadingLevel::H5,
            "h6" => HeadingLevel::H6,
            _ => continue,
        };
        let label = node
            .descendants()
            .filter(Node::is_text)
            .filter_map(|text| text.text())
            .flat_map(str::split_whitespace)
            .take(25)
            .collect::<Vec<_>>()
            .join(" ");
        if label.is_empty() || document.toc.len() >= 512 {
            continue;
        }
        document.toc.push(TocEntry {
            depth: level as usize - 1,
            label,
            destination: node.attribute("id").map(|id| Destination {
                path: CHAPTER_PATH.into(),
                fragment: Some(id.into()),
            }),
        });
    }
    Ok(document)
}

/// Permit only the short HTML5 declaration. XML parsing keeps DTD processing disabled.
pub(crate) fn without_plain_html_doctype(input: &str) -> Cow<'_, str> {
    let input = input.trim_start();
    if let Some(range) = html_doctype(input) {
        let mut xhtml = input.to_owned();
        xhtml.replace_range(range, "");
        Cow::Owned(xhtml)
    } else {
        Cow::Borrowed(input)
    }
}

fn html_doctype(input: &str) -> Option<std::ops::Range<usize>> {
    const HTML_DOCTYPE: &str = "<!DOCTYPE html>";
    let after_declaration = if input.starts_with("<?xml ") {
        input.find("?>")? + 2
    } else {
        0
    };
    let remainder = input[after_declaration..].trim_start();
    let start = input.len() - remainder.len();
    let end = start + HTML_DOCTYPE.len();
    input
        .get(start..end)?
        .eq_ignore_ascii_case(HTML_DOCTYPE)
        .then_some(start..end)
}

// FictionBook 2 schema: https://github.com/gribuser/fb2/blob/master/FictionBook.xsd
fn fb2_document(input: &str, fallback_title: &str) -> Result<Document> {
    let book = Xml::parse_with_options(
        input,
        ParsingOptions {
            nodes_limit: 80_000,
            ..ParsingOptions::default()
        },
    )
    .map_err(|error| {
        format!("Reader requires a well-formed UTF-8 FictionBook 2 document: {error}")
    })?;
    let root = book.root_element();
    if !root.has_tag_name((FB2_NS, "FictionBook")) {
        return Err("The file has no FictionBook 2 root with the required namespace".into());
    }
    let info = fb2_child(root, "description").and_then(|item| fb2_child(item, "title-info"));
    let book_title = info
        .and_then(|item| fb2_child(item, "book-title"))
        .and_then(fb2_text);
    let title = book_title.unwrap_or(fallback_title).to_owned();

    let mut xhtml = String::from("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>");
    // Keep fallback filenames out of the layout input so its revision survives rename.
    xml_text(&mut xhtml, book_title.unwrap_or_default())?;
    xhtml.push_str("</title>");
    let mut authors = Vec::new();
    if let Some(info) = info {
        for author in info
            .children()
            .filter(|item| item.has_tag_name((FB2_NS, "author")))
        {
            let name = ["first-name", "middle-name", "last-name"]
                .into_iter()
                .filter_map(|part| fb2_child(author, part).and_then(fb2_text))
                .collect::<Vec<_>>()
                .join(" ");
            let name = if name.is_empty() {
                fb2_child(author, "nickname")
                    .and_then(fb2_text)
                    .unwrap_or_default()
            } else {
                &name
            };
            if !name.is_empty() {
                xhtml.push_str("<meta name=\"author\" content=\"");
                xml_text(&mut xhtml, name)?;
                xhtml.push_str("\" />");
                authors.push(name.to_owned());
            }
        }
    }
    xhtml.push_str("</head><body>");
    let mut bodies = root
        .children()
        .filter(|item| item.has_tag_name((FB2_NS, "body")))
        .peekable();
    if bodies.peek().is_none() {
        return Err("The FictionBook has no reading body".into());
    }
    let mut authored_ids = BTreeSet::new();
    let mut note_sections = BTreeMap::new();
    for item in root
        .descendants()
        .filter(|item| item.is_element() && item.tag_name().namespace() == Some(FB2_NS))
    {
        let Some(id) = item.attribute("id").filter(|id| !id.is_empty()) else {
            continue;
        };
        // A duplicate destination is ambiguous, even if only one occurrence
        // belongs to a note. Leave ordinary link handling in charge.
        if !authored_ids.insert(id) {
            note_sections.remove(id);
        } else if item.has_tag_name((FB2_NS, "section"))
            && let Some(kind) = item
                .ancestors()
                .skip(1)
                .find(|parent| parent.has_tag_name((FB2_NS, "body")))
                .and_then(|body| body.attribute("name"))
                .and_then(Fb2NoteKind::from_body_name)
        {
            note_sections.insert(id.to_owned(), kind);
        }
    }
    let mut output = Fb2Output {
        xhtml,
        toc: Vec::new(),
        images: fb2_images(root),
        image_placements: 0,
        authored_ids,
        section_id: 0,
    };
    let primary_cover = info.and_then(|item| fb2_child(item, "coverpage"));
    let mut extra_cover_resource = None;
    let cover = info
        .and_then(|item| fb2_child(item, "coverpage"))
        .and_then(|item| fb2_child(item, "image"))
        .and_then(fb2_image_id)
        .and_then(|id| output.images.get(id.as_str()))
        .and_then(|image| {
            let kind = if image.path.ends_with(".png") {
                CoverKind::Png
            } else if image.path.ends_with(".jpg") {
                CoverKind::Jpeg
            } else {
                return None;
            };
            Some(BookCover {
                path: image.path.clone(),
                kind,
            })
        })
        .or_else(|| {
            let coverpage = primary_cover.or_else(|| {
                fb2_child(root, "description")
                    .and_then(|description| fb2_child(description, "src-title-info"))
                    .and_then(|source| fb2_child(source, "coverpage"))
            })?;
            let id = fb2_child(coverpage, "image").and_then(fb2_image_id)?;
            let mut binaries = root.children().filter(|item| {
                item.has_tag_name((FB2_NS, "binary")) && item.attribute("id") == Some(id.as_str())
            });
            let binary = binaries.next()?;
            if binaries.next().is_some() {
                return None;
            }
            if let Some(image) = output.images.get(id.as_str()) {
                let kind = if image.path.ends_with(".png") {
                    CoverKind::Png
                } else if image.path.ends_with(".jpg") {
                    CoverKind::Jpeg
                } else {
                    return None;
                };
                return Some(BookCover {
                    path: image.path.clone(),
                    kind,
                });
            }
            let bytes = fb2_gif_cover(binary, &output.images)?;
            let path = "fb2-cover/cover.gif".to_owned();
            extra_cover_resource = Some((path.clone(), bytes));
            Some(BookCover {
                path,
                kind: CoverKind::Gif,
            })
        });
    if let Some(cover) = primary_cover.and_then(|item| fb2_child(item, "image")) {
        // CREngine shows the coverpage on its own page, scaled to fit it.
        output.xhtml.push_str("<div class=\"fb2-cover\">");
        output.write_image(cover)?;
        output.xhtml.push_str("</div>");
    }
    for body in bodies {
        output.write(body, 0)?;
    }
    output.xhtml.push_str("</body></html>");
    check_output(&output.xhtml)?;
    let mut resources: BTreeMap<_, _> = output
        .images
        .into_values()
        .map(|image| (image.path, image.bytes))
        .collect();
    if let Some((path, bytes)) = extra_cover_resource {
        resources.insert(path, bytes);
    }
    Ok(Document {
        title,
        author: (!authors.is_empty()).then(|| authors.join(", ")),
        cover,
        metadata: info
            .map(|info| crate::publication_metadata::Metadata::fb2(info, input))
            .unwrap_or_default(),
        chapter_path: CHAPTER_PATH.to_owned(),
        xhtml: output.xhtml,
        toc: output.toc,
        fb2_note_sections: note_sections,
        resources,
        generated_list_markers: Vec::new(),
        generated_paragraph_styles: Vec::new(),
        text_layout_detected: false,
        text_paragraph_start_breaks: Default::default(),
        auto_text_xhtml: None,
    })
}

fn fb2_child<'a, 'input>(parent: Node<'a, 'input>, tag: &str) -> Option<Node<'a, 'input>> {
    parent
        .children()
        .find(|item| item.has_tag_name((FB2_NS, tag)))
}

fn fb2_text<'a, 'input>(item: Node<'a, 'input>) -> Option<&'a str> {
    item.text().map(str::trim).filter(|text| !text.is_empty())
}

fn bounded_fb2_percent_width(value: &str) -> bool {
    if value.len() > 16 {
        return false;
    }
    let Some(number) = value.trim().strip_suffix('%') else {
        return false;
    };
    number
        .trim()
        .parse::<f32>()
        .is_ok_and(|percent| percent.is_finite() && (0.0 < percent && percent <= 100.0))
}

struct Fb2Output<'a> {
    xhtml: String,
    toc: Vec<TocEntry>,
    authored_ids: BTreeSet<&'a str>,
    section_id: usize,
    images: BTreeMap<&'a str, Fb2Image>,
    image_placements: usize,
}

impl Fb2Output<'_> {
    fn next_section_id(&mut self) -> String {
        loop {
            self.section_id += 1;
            let id = format!("primitiveos-fb2-section-{}", self.section_id);
            if !self.authored_ids.contains(id.as_str()) {
                return id;
            }
        }
    }

    fn write(&mut self, item: Node<'_, '_>, depth: usize) -> Result<()> {
        if depth > MAX_FB2_DEPTH {
            return Err("The FictionBook exceeds the section nesting limit".into());
        }
        if item.is_text() {
            return xml_text(&mut self.xhtml, item.text().unwrap_or_default());
        }
        if !item.is_element() || item.tag_name().namespace() != Some(FB2_NS) {
            return Ok(());
        }
        if item.has_tag_name((FB2_NS, "image")) {
            return self.write_image(item);
        }
        let tag = match item.tag_name().name() {
            "body" if item.attribute("name") == Some("notes") => "aside",
            "body" => "article",
            "section" => "section",
            "annotation" | "title" | "poem" | "stanza" => "div",
            "cite" | "epigraph" => "blockquote",
            "p" if item
                .parent()
                .is_some_and(|parent| parent.has_tag_name((FB2_NS, "title"))) =>
            {
                let section_depth = item
                    .ancestors()
                    .filter(|node| node.has_tag_name((FB2_NS, "section")))
                    .count();
                ["h1", "h2", "h3", "h4", "h5", "h6"][section_depth.min(5)]
            }
            "p" | "v" | "date" | "text-author" => "p",
            "subtitle" => "h3",
            "strong" => "strong",
            "b" => "b",
            "i" => "i",
            "em" => "em",
            "dfn" => "dfn",
            "var" => "var",
            "q" => "q",
            "emphasis" => "em",
            "u" | "underline" => "u",
            "del" | "s" | "strike" => "s",
            "strikethrough" => "s",
            "sub" => "sub",
            "sup" => "sup",
            "small" => "small",
            "big" => "big",
            "acronym" => "acronym",
            "tt" => "tt",
            "samp" => "samp",
            "kbd" => "kbd",
            "code" => "code",
            "pre" => "pre",
            "nobr" => "nobr",
            "ol" | "ul" | "li" | "dl" | "dt" | "dd" => item.tag_name().name(),
            "style" => "span",
            "spacing" => "span",
            "span" => "span",
            "br" => "br",
            "table" | "colgroup" | "col" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td"
            | "caption" => item.tag_name().name(),
            "a" => "a",
            "empty-line" => {
                // Keep the spacer out of searchable text. Source retains this
                // marked empty block for Reader's one-em layout path; ordinary
                // empty XHTML paragraphs remain discarded.
                self.xhtml
                    .push_str("<p class=\"reader-fb2-empty-line\"></p>");
                return check_output(&self.xhtml);
            }
            _ => return Ok(()),
        };
        let id = item
            .attribute("id")
            .filter(|id| !id.is_empty())
            .map(Cow::Borrowed)
            .or_else(|| (tag == "section").then(|| Cow::Owned(self.next_section_id())));
        if tag == "section"
            && let Some(label) = fb2_section_title(item)
        {
            let depth = item
                .ancestors()
                .skip(1)
                .filter(|node| node.has_tag_name((FB2_NS, "section")))
                .count();
            self.toc.push(TocEntry {
                label,
                depth,
                destination: Some(Destination {
                    path: CHAPTER_PATH.to_owned(),
                    fragment: id.as_deref().map(str::to_owned),
                }),
            });
        }
        if tag == "br" {
            self.xhtml.push_str("<br");
            if let Some(id) = id {
                self.xhtml.push_str(" id=\"");
                xml_text(&mut self.xhtml, &id)?;
                self.xhtml.push('"');
            }
            self.xhtml.push_str(" />");
            return check_output(&self.xhtml);
        }
        self.xhtml.push('<');
        self.xhtml.push_str(tag);
        if let Some(id) = id {
            self.xhtml.push_str(" id=\"");
            xml_text(&mut self.xhtml, &id)?;
            self.xhtml.push('"');
        }
        let class = match item.tag_name().name() {
            "p" if item
                .parent()
                .is_some_and(|parent| parent.has_tag_name((FB2_NS, "title"))) =>
            {
                Some("fb2-title")
            }
            "poem" => Some("fb2-poem"),
            "stanza" => Some("fb2-stanza"),
            "annotation" => Some("fb2-annotation"),
            "epigraph" => Some("fb2-epigraph"),
            "cite" => Some("fb2-cite"),
            "v" => Some("fb2-verse"),
            "text-author" => Some("fb2-text-author"),
            "date" => Some("fb2-date"),
            "subtitle" => Some("fb2-subtitle"),
            "spacing" => Some("fb2-spacing"),
            "a" if item.attribute("type") == Some("note") => Some("fb2-note"),
            _ => None,
        };
        if let Some(class) = class {
            self.xhtml.push_str(" class=\"");
            self.xhtml.push_str(class);
            self.xhtml.push('\"');
        }
        if tag == "a"
            && let Some(href) = item
                .attribute((XLINK_NS, "href"))
                .filter(|href| href.starts_with('#') && href.len() > 1)
        {
            self.xhtml.push_str(" href=\"");
            xml_text(&mut self.xhtml, href)?;
            self.xhtml.push('"');
        }
        if matches!(tag, "td" | "th") {
            for attribute in ["rowspan", "colspan"] {
                if let Some(value) = item
                    .attribute(attribute)
                    .filter(|value| value.parse::<u16>().is_ok_and(|n| (1..=64).contains(&n)))
                {
                    self.xhtml.push(' ');
                    self.xhtml.push_str(attribute);
                    self.xhtml.push_str("=\"");
                    xml_text(&mut self.xhtml, value)?;
                    self.xhtml.push('"');
                }
            }
        }
        if matches!(tag, "col" | "colgroup") {
            if let Some(span) = item.attribute("span").filter(|value| {
                value
                    .parse::<u8>()
                    .is_ok_and(|number| (1..=64).contains(&number))
            }) {
                self.xhtml.push_str(" span=\"");
                xml_text(&mut self.xhtml, span)?;
                self.xhtml.push('"');
            }
            if let Some(width) = item
                .attribute("width")
                .filter(|width| bounded_fb2_percent_width(width))
            {
                self.xhtml.push_str(" width=\"");
                xml_text(&mut self.xhtml, width)?;
                self.xhtml.push('"');
            }
        }
        if matches!(tag, "ol" | "li") {
            let attribute = if tag == "ol" { "start" } else { "value" };
            if let Some(value) = item.attribute(attribute).filter(|value| {
                value
                    .parse::<i32>()
                    .is_ok_and(|number| (-1_000_000..=1_000_000).contains(&number))
            }) {
                self.xhtml.push(' ');
                self.xhtml.push_str(attribute);
                self.xhtml.push_str("=\"");
                xml_text(&mut self.xhtml, value)?;
                self.xhtml.push('"');
            }
        }
        if tag == "ol" && item.has_attribute("reversed") {
            self.xhtml.push_str(" reversed=\"reversed\"");
        }
        if tag == "col" {
            self.xhtml.push_str(" />");
            return check_output(&self.xhtml);
        }
        self.xhtml.push('>');
        if tag == "aside" && fb2_child(item, "title").is_none() {
            self.xhtml.push_str("<h1>Notes</h1>");
        }
        for child in item.children() {
            self.write(child, depth + 1)?;
        }
        self.xhtml.push_str("</");
        self.xhtml.push_str(tag);
        self.xhtml.push('>');
        check_output(&self.xhtml)
    }

    fn write_image(&mut self, image: Node<'_, '_>) -> Result<()> {
        let inline = image.ancestors().skip(1).any(|node| {
            node.is_element()
                && node.tag_name().namespace() == Some(FB2_NS)
                && matches!(
                    node.tag_name().name(),
                    "p" | "v" | "subtitle" | "text-author"
                )
        });
        let alt = image.attribute("alt").unwrap_or_default();
        let id = fb2_image_id(image);
        if self.image_placements < MAX_FB2_IMAGES
            && let Some(asset) = id.as_deref().and_then(|id| self.images.get(id))
        {
            self.image_placements += 1;
            if !inline {
                self.xhtml.push_str("<figure>");
            }
            self.xhtml.push_str("<img src=\"");
            xml_text(&mut self.xhtml, &asset.path)?;
            self.xhtml.push_str("\" alt=\"");
            xml_text(&mut self.xhtml, alt)?;
            self.xhtml.push_str("\" />");
            if !inline {
                self.xhtml.push_str("</figure>");
            }
        } else if !alt.trim().is_empty() {
            if !inline {
                self.xhtml.push_str("<p>");
            }
            xml_text(&mut self.xhtml, alt)?;
            if !inline {
                self.xhtml.push_str("</p>");
            }
        }
        check_output(&self.xhtml)
    }
}

struct Fb2Image {
    path: String,
    bytes: Vec<u8>,
}

fn fb2_image_id(image: Node<'_, '_>) -> Option<String> {
    let href = image
        .attribute((XLINK_NS, "href"))
        .filter(|href| href.starts_with('#'))?;
    Book::resolve_link(CHAPTER_PATH, href).ok()?.fragment
}

fn fb2_images<'a, 'input>(root: Node<'a, 'input>) -> BTreeMap<&'a str, Fb2Image> {
    let wanted: BTreeSet<_> = root
        .descendants()
        .filter(|item| item.has_tag_name((FB2_NS, "image")))
        .filter_map(fb2_image_id)
        .take(MAX_FB2_IMAGES * 2)
        .collect();
    let mut images = BTreeMap::new();
    let mut bytes_left = MAX_FB2_IMAGE_BYTES;
    let mut pixels_left = MAX_FB2_IMAGE_PIXELS;
    for binary in root
        .children()
        .filter(|item| item.has_tag_name((FB2_NS, "binary")))
    {
        if images.len() == MAX_FB2_IMAGES || bytes_left == 0 || pixels_left == 0 {
            break;
        }
        let Some(id) = binary
            .attribute("id")
            .filter(|id| wanted.contains(*id) && !images.contains_key(*id))
        else {
            continue;
        };
        let Some((bytes, extension, pixels)) =
            fb2_image_bytes(binary, bytes_left.min(MAX_FB2_IMAGE))
        else {
            continue;
        };
        if pixels > pixels_left {
            continue;
        }
        bytes_left -= bytes.len();
        pixels_left -= pixels;
        images.insert(
            id,
            Fb2Image {
                path: format!("fb2-images/{}.{}", images.len() + 1, extension),
                bytes,
            },
        );
    }
    images
}

fn fb2_image_bytes(
    binary: Node<'_, '_>,
    max_bytes: usize,
) -> Option<(Vec<u8>, &'static str, usize)> {
    let (format, extension) = match binary.attribute("content-type")? {
        "image/png" => (ImageFormat::Png, "png"),
        "image/jpeg" | "image/jpg" => (ImageFormat::Jpeg, "jpg"),
        _ => return None,
    };
    let max_encoded = max_bytes.div_ceil(3) * 4;
    let encoded: Vec<u8> = binary
        .children()
        .filter(Node::is_text)
        .filter_map(|item| item.text())
        .flat_map(str::bytes)
        .filter(|byte| !byte.is_ascii_whitespace())
        .take(max_encoded + 1)
        .collect();
    if encoded.len() > max_encoded {
        return None;
    }
    let bytes = STANDARD_PAD_INDIFFERENT.decode(encoded).ok()?;
    if bytes.len() > max_bytes {
        return None;
    }
    let reader = crate::image_reader(&bytes).ok()?;
    if reader.format() != Some(format) {
        return None;
    }
    let (width, height) = reader.into_dimensions().ok()?;
    if !(1..=2048).contains(&width) || !(1..=2048).contains(&height) {
        return None;
    }
    Some((bytes, extension, (width * height) as usize))
}

/// A cover-only GIF does not enter the XHTML or its image numbering. Charge it
/// against the same FB2 resource and pixel budgets as ordinary illustrations.
fn fb2_gif_cover(binary: Node<'_, '_>, images: &BTreeMap<&str, Fb2Image>) -> Option<Vec<u8>> {
    if binary.attribute("content-type")? != "image/gif" || images.len() >= MAX_FB2_IMAGES {
        return None;
    }
    let (used_bytes, used_pixels) =
        images
            .values()
            .try_fold((0usize, 0usize), |(bytes, pixels), image| {
                let (width, height) = crate::image_reader(&image.bytes)
                    .ok()?
                    .into_dimensions()
                    .ok()?;
                Some((
                    bytes.checked_add(image.bytes.len())?,
                    pixels.checked_add((width as usize).checked_mul(height as usize)?)?,
                ))
            })?;
    let limit = MAX_FB2_IMAGE.min(MAX_FB2_IMAGE_BYTES.checked_sub(used_bytes)?);
    let max_encoded = limit.div_ceil(3).checked_mul(4)?;
    let encoded: Vec<u8> = binary
        .children()
        .filter(Node::is_text)
        .filter_map(|item| item.text())
        .flat_map(str::bytes)
        .filter(|byte| !byte.is_ascii_whitespace())
        .take(max_encoded + 1)
        .collect();
    if encoded.len() > max_encoded {
        return None;
    }
    let bytes = STANDARD_PAD_INDIFFERENT.decode(encoded).ok()?;
    if bytes.len() > limit {
        return None;
    }
    let (width, height) = crate::gif_image::dimensions(&bytes).ok()?;
    if !(1..=2048).contains(&width)
        || !(1..=2048).contains(&height)
        || used_pixels.checked_add((width as usize).checked_mul(height as usize)?)?
            > MAX_FB2_IMAGE_PIXELS
    {
        return None;
    }
    // Validate the first frame now; the normal cover path decodes it again.
    crate::gif_image::gray(&bytes).ok()?;
    Some(bytes)
}

fn fb2_section_title(section: Node<'_, '_>) -> Option<String> {
    let title = fb2_child(section, "title")?;
    let mut label = String::new();
    for paragraph in title
        .children()
        .filter(|item| item.has_tag_name((FB2_NS, "p")))
    {
        let text: String = paragraph
            .descendants()
            .filter(Node::is_text)
            .filter(|item| {
                item.ancestors()
                    .skip(1)
                    .take(MAX_FB2_DEPTH)
                    .take_while(|parent| *parent != paragraph)
                    .all(|parent| parent.tag_name().namespace() == Some(FB2_NS))
            })
            .filter_map(|item| item.text())
            .collect();
        for word in text.split_whitespace() {
            if !label.is_empty() {
                label.push(' ');
            }
            label.push_str(word);
        }
    }
    (!label.is_empty()).then_some(label)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;
    use crate::source::Source;

    #[test]
    fn markdown_has_section_anchors_footnotes_and_literal_raw_html() {
        let input = "# Title\n\nA note[^entry].\n\n## Scope {#scope}\n\n<script>ignored()</script>\n\n[^entry]: At dusk.";
        let document = super::markdown_document(input, "Field notes").unwrap();
        assert_eq!(document.toc.len(), 2);
        assert_eq!(
            document.toc[0]
                .destination
                .as_ref()
                .unwrap()
                .fragment
                .as_deref(),
            Some("reader-heading-1")
        );
        assert_eq!(
            document.toc[1]
                .destination
                .as_ref()
                .unwrap()
                .fragment
                .as_deref(),
            Some("scope")
        );
        assert!(document.xhtml.contains("At dusk."));
        assert!(document.xhtml.contains("&lt;script&gt;"));
    }

    #[test]
    fn word_contents_uses_only_generated_heading_anchors() {
        let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head></head><body>
            <h1 id="reader-word-heading-1">Opening <em>chapter</em></h1>
            <h2 id="reader-word-heading-2">Night Watch</h2>
            <h6 id="reader-word-heading-3" data-primitiveos-word-outline-level="9">Deep section</h6>
            <h1 id="publisher-heading">Unrelated HTML heading</h1>
        </body></html>"#;
        let mut document = super::html_document(xhtml, "Field notes").unwrap();
        super::add_word_contents(&mut document).unwrap();
        assert_eq!(document.toc.len(), 3);
        assert_eq!(document.toc[0].label, "Opening chapter");
        assert_eq!(document.toc[0].depth, 0);
        assert_eq!(
            document.toc[0]
                .destination
                .as_ref()
                .unwrap()
                .fragment
                .as_deref(),
            Some("reader-word-heading-1")
        );
        assert_eq!(document.toc[1].depth, 1);
        assert_eq!(document.toc[2].depth, 8);
    }

    #[test]
    fn reads_bom_marked_text_and_declared_legacy_fictionbook() {
        let mut text = vec![0xff, 0xfe];
        text.extend("Bến nước".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(
            super::decode_document(&text, super::Format::Text).unwrap(),
            "Bến nước"
        );
        let mut xml = br#"<?xml version="1.0" encoding="windows-1251"?>"#.to_vec();
        xml.extend_from_slice(b"<p>\xcf\xf0\xe8\xe2\xe5\xf2</p>");
        let word = super::decode_document(&xml, super::Format::Fb2).unwrap();
        assert!(word.ends_with("<p>Привет</p>"));
        assert!(super::decode_document(b"a\0b", super::Format::Text).is_err());
    }

    #[test]
    fn detects_common_legacy_text_encodings_without_boms() {
        let cases = [
            (
                encoding_rs::SHIFT_JIS,
                "今日は図書館で日本語の本を読んで、難しい言葉の意味を調べました。",
            ),
            (
                encoding_rs::GBK,
                "今天我在图书馆阅读中文书籍，并查找生词的意思。",
            ),
            (
                encoding_rs::WINDOWS_1251,
                "Сегодня я читаю русскую книгу и записываю новые слова в тетрадь.",
            ),
        ];
        for (encoding, expected) in cases {
            let (encoded, _, had_errors) = encoding.encode(expected);
            assert!(!had_errors);
            assert_eq!(
                super::decode_document(encoded.as_ref(), super::Format::Text).unwrap(),
                expected
            );
        }
    }

    struct HtmlzFixture(PathBuf);

    impl HtmlzFixture {
        fn new(write: impl FnOnce(&mut ZipWriter<File>)) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "reader-htmlz-{}-{}.HTMLZ",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let output = File::options()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            let mut zip = ZipWriter::new(output);
            write(&mut zip);
            zip.finish().unwrap();
            Self(path)
        }
    }

    impl Drop for HtmlzFixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn htmlz_member(zip: &mut ZipWriter<File>, name: &str, contents: &[u8]) {
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(contents).unwrap();
    }

    #[test]
    fn htmlz_book_preserves_local_styles_images_navigation_and_metadata() {
        let mut image = Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(3, 2, image::Luma([80])))
            .write_to(&mut image, ImageFormat::Png)
            .unwrap();
        let css = b"h2 { font-style: italic; }";
        let fixture = HtmlzFixture::new(|zip| {
            htmlz_member(zip, "Field Notes.html", br##"<html><head><title>Note</title>
                <link rel="stylesheet" href="style.css" /></head><body>
                <h1 id="tide-a">Shore&nbsp;Watch</h1><h2>Night &mdash; Tide</h2>
                <p id="reader-htmlz-heading-1">Back to <a href="Field%20Notes.html#tide%2Da">the shore</a>.</p>
                <p><img src="images/shore%20view.png" /></p></body></html>"##);
            htmlz_member(zip, "metadata.opf", br#"<package xmlns:dc="http://purl.org/dc/elements/1.1/">
                <metadata><dc:title>Field Notes</dc:title><dc:creator>Linh</dc:creator></metadata></package>"#);
            zip.add_directory("images/", SimpleFileOptions::default())
                .unwrap();
            htmlz_member(zip, "images/shore view.png", image.get_ref());
            htmlz_member(zip, "style.css", css);
        });
        assert_eq!(
            crate::library::DocumentFormat::for_path(&fixture.0),
            Some(crate::library::DocumentFormat::Htmlz)
        );
        let mut book = Book::open(&fixture.0).unwrap();
        assert_eq!(book.title, "Field Notes");
        assert_eq!(book.author.as_deref(), Some("Linh"));
        assert_eq!(book.chapters.len(), 1);
        let path = book.chapters[0].href.clone();
        assert_eq!(path, "Field Notes.html");
        let xhtml = book.chapter(0).unwrap();
        assert!(xhtml.contains("Shore\u{a0}Watch"));
        assert!(xhtml.contains("Night — Tide"));
        let source = Source::parse(&xhtml).unwrap();
        assert_eq!(book.toc().len(), 2);
        assert_eq!(book.toc()[1].label, "Night — Tide");
        let generated = book.toc()[1].destination.as_ref().unwrap();
        assert_eq!(generated.path, path);
        assert_eq!(
            generated.fragment.as_deref(),
            Some("reader-htmlz-heading-2")
        );
        assert!(
            source
                .fragments
                .contains_key(generated.fragment.as_ref().unwrap())
        );
        let link = source
            .blocks
            .iter()
            .flat_map(|block| &block.links)
            .next()
            .unwrap();
        let target = Book::resolve_link(&path, &link.href).unwrap();
        assert_eq!(book.chapter_index(&target.path), Some(0));
        assert_eq!(target.fragment.as_deref(), Some("tide-a"));
        assert!(Book::resolve_link(&path, "../outside.html#tide-a").is_err());
        assert!(Book::resolve_link(&path, "https://example.invalid/#tide-a").is_err());
        let image_href = source
            .blocks
            .iter()
            .flat_map(|block| &block.images)
            .next()
            .unwrap();
        assert_eq!(
            book.resource(&Book::resolve(&path, &image_href.href).unwrap())
                .unwrap(),
            *image.get_ref()
        );
        assert_eq!(book.resource("style.css").unwrap(), css);
        assert!(book.resource("metadata.opf").is_err());
    }

    #[test]
    fn htmlz_rejects_unsafe_ambiguous_or_oversized_archives() {
        let chapter = b"<html><body><p>Only one document</p></body></html>";
        for unsafe_entry in ["../outside.png", "/absolute.png", "folder/./same.png"] {
            let fixture = HtmlzFixture::new(|zip| {
                htmlz_member(zip, "index.html", chapter);
                htmlz_member(zip, unsafe_entry, b"data");
            });
            assert!(
                Book::open(&fixture.0)
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("unsafe entry")
            );
        }
        let fixture = HtmlzFixture::new(|zip| {
            htmlz_member(zip, "index.html", chapter);
            zip.add_symlink("cover.png", "../outside.png", SimpleFileOptions::default())
                .unwrap();
        });
        assert!(
            Book::open(&fixture.0)
                .err()
                .unwrap()
                .to_string()
                .contains("unsafe entry")
        );
        // A top-level `index` or `default` file would break this tie, so neither
        // candidate is named that way.
        let fixture = HtmlzFixture::new(|zip| {
            htmlz_member(zip, "one.html", chapter);
            htmlz_member(zip, "another.xhtml", chapter);
        });
        let ambiguous = Book::open(&fixture.0).err().unwrap().to_string();
        assert!(
            ambiguous.contains("ambiguous HTML documents"),
            "{ambiguous}"
        );
        let fixture = HtmlzFixture::new(|zip| {
            htmlz_member(zip, "index.html", chapter);
            let image = vec![0; MAX_HTMLZ_IMAGE];
            for entry in 0..=MAX_HTMLZ_RESOURCES / MAX_HTMLZ_IMAGE {
                htmlz_member(zip, &format!("images/{entry}.png"), &image);
            }
        });
        assert!(
            Book::open(&fixture.0)
                .err()
                .unwrap()
                .to_string()
                .contains("total resource limit")
        );
    }

    #[test]
    fn tag_soup_html_keeps_its_styles_classes_tables_and_pictures() {
        // Not well-formed XML (unclosed meta, hr, img): read through recovery.
        let input = r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Harbour notes</title>
<style>.note { font-size: 90% } p > b { color: #555 }</style>
<link rel="stylesheet" href="site.css"><script>var x = "<p>no</p>";</script></head>
<body><center>Centred</center><p class="note" style="text-indent: 0">A note<br>
<img src="pics/gull.png" alt="A gull" width="40"></p><hr>
<table border="1" cellpadding="4"><caption>Boats</caption><tr><th colspan="2">Boat</th></tr></table>
<p><font color="gray" size="2">Small</font> <big>big</big></p></body></html>"#;
        let document = html_document_with_text_fallback(input, "Fallback").unwrap();
        let xhtml = &document.xhtml;
        assert_eq!(document.title, "Harbour notes");
        assert!(
            xhtml.contains("<style>.note { font-size: 90% } p &gt; b { color: #555 }</style>"),
            "{xhtml}"
        );
        assert!(xhtml.contains("<link rel=\"stylesheet\" type=\"text/css\" href=\"site.css\" />"));
        assert!(!xhtml.contains("no</p>"));
        assert!(xhtml.contains("<center>Centred</center>"));
        assert!(xhtml.contains("<p class=\"note\" style=\"text-indent: 0\">"));
        assert!(xhtml.contains("<img src=\"pics/gull.png\" alt=\"A gull\" width=\"40\" />"));
        assert!(xhtml.contains("<table border=\"1\" cellpadding=\"4\"><caption>Boats</caption>"));
        assert!(xhtml.contains("<th colspan=\"2\">"));
        assert!(xhtml.contains("<font color=\"gray\" size=\"2\">Small</font> <big>big</big>"));
        let source = Source::parse(xhtml).unwrap();
        assert!(source.stylesheets.len() >= 2);
    }

    #[test]
    fn text_import_preserves_lines_paragraphs_unicode_and_literals() {
        let input = "Chữ & <literal> > test\r\nNext line\r\n\r\nSecond paragraph\rEnd";
        let xhtml = text_as_xhtml(input).unwrap();
        let source = Source::parse(&xhtml).unwrap();
        assert_eq!(source.blocks.len(), 2);
        assert_eq!(source.blocks[0].text, "Chữ & <literal> > test\nNext line");
        assert_eq!(source.blocks[1].text, "Second paragraph\nEnd");
        assert!(text_as_xhtml("  \n\t ").is_err());
        assert!(text_as_xhtml("bad\0").is_err());
        assert!(text_as_xhtml(&"&".repeat(MAX_INPUT)).is_err());
    }

    #[test]
    fn standalone_txt_pml_imports_supported_formatting_without_showing_commands() {
        let input = (0..11)
            .map(|index| format!(r"\bEmphasis {index}\b"))
            .collect::<Vec<_>>()
            .join("\n");
        let document = text_document(&input, "PML notes").unwrap();
        assert!(!document.text_layout_detected);
        assert!(document.xhtml.contains("<strong>Emphasis 0</strong>"));
        assert!(!document.xhtml.contains(r"\b"));
        let source = Source::parse(&document.xhtml).unwrap();
        assert!(source.blocks[0].emphasis.iter().any(|(range, emphasis)| {
            emphasis.bold && &source.blocks[0].text[range.clone()] == "Emphasis 0"
        }));

        let command_corpus = format!(
            "{input}\n{}",
            [
                r"\xCommand corpus\x",
                r"Literal \\ slash and soft\-hyphen.",
                r"CP1252 \a065 and \a128; Unicode \U2665.",
                r"\BUppercase bold\B, \uunderlined\u, \ostruck\o.",
                r"\d\n\s\l leave this sentence visible.",
            ]
            .join("\n")
        );
        let document = text_document(&command_corpus, "PML command corpus").unwrap();
        assert!(document.xhtml.contains("<strong>Uppercase bold</strong>"));
        assert!(document.xhtml.contains("<u>underlined</u>"));
        assert!(document.xhtml.contains("<s>struck</s>"));
        let source = Source::parse(&document.xhtml).unwrap();
        let visible = source
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(visible.contains(r"Literal \ slash and soft­hyphen."));
        assert!(visible.contains("CP1252 A and €; Unicode ♥."));
        assert!(visible.contains("leave this sentence visible."));

        let unknown = format!(
            "{input}\nUnknown commands stay visible: \\k, malformed \\aXYZ and \\UZZZZ, trailing \\"
        );
        let document = text_document(&unknown, "PML unknown commands").unwrap();
        let source = Source::parse(&document.xhtml).unwrap();
        assert!(source.blocks.iter().any(|block| {
            block.text
                == "Unknown commands stay visible: \\k, malformed \\aXYZ and \\UZZZZ, trailing \\"
        }));
    }

    #[test]
    fn standalone_txt_pml_imports_reading_controls_and_navigation_from_cre() {
        let input = include_str!("../tests/fixtures/txt-layout-pml-controls.txt")
            .replace(r#"\C0="Opening section""#, r#"\Cq="Opening section""#)
            .replace(r"\X1", r"\Xq");
        let document = text_document(&input, "PML controls").unwrap();
        assert!(!document.text_layout_detected);
        assert!(document.xhtml.contains("text-align:center"));
        assert!(document.xhtml.contains("text-align:right"));
        assert!(document.xhtml.contains("margin-left:15%"));
        assert!(document.xhtml.contains("page-break-before:always"));
        assert!(document.xhtml.contains("<hr style=\"width:50%\" />"));
        assert!(
            document
                .xhtml
                .contains("Linked text: <a href=\"#pml-anchor-spot\">")
        );
        assert!(
            document
                .xhtml
                .contains("<a href=\"#pml-anchor-spot\">linked across</a>")
        );
        assert!(
            document
                .xhtml
                .contains("<a href=\"#pml-anchor-spot\">physical lines</a> and back to text.")
        );
        assert!(
            document
                .xhtml
                .contains("</em></strong> outer marker closes both styles.")
        );
        assert!(
            !document
                .xhtml
                .contains("This text is hidden by the PML command.")
        );
        assert!(document.xhtml.contains("Visible text follows it."));
        assert!(
            document
                .xhtml
                .contains("© is followed by a Unicode heart: ♥.")
        );
        assert!(
            document
                .xhtml
                .contains("<strong>Bold control line 5</strong>")
        );
        assert!(document.xhtml.contains("id=\"pml-anchor-spot\""));
        assert!(
            !document.xhtml.contains("Opening section"),
            "CRE consumes \\C chapter-list hints without rendering or indexing them"
        );
        let labels: Vec<_> = document
            .toc
            .iter()
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "First chapter",
                "Second-level title",
                "Inline styled chapter title",
                "A multiline title with italics continuation",
            ]
        );
        assert!(document.toc.iter().all(|entry| entry.destination.is_some()));

        let source = Source::parse(&document.xhtml).unwrap();
        let inline_title = source
            .blocks
            .iter()
            .find(|block| block.text == "Inline styled chapter title")
            .expect("inline PML title remains a styled heading block");
        assert!(document.xhtml.contains("<strong>chapter</strong>"));
        assert!(inline_title.emphasis.iter().any(|(range, emphasis)| {
            emphasis.bold && inline_title.text[range.clone()].trim() == "chapter"
        }));
        let multiline_title = source
            .blocks
            .iter()
            .find(|block| {
                block.text.split_whitespace().collect::<Vec<_>>().join(" ")
                    == "A multiline title with italics continuation"
            })
            .expect("multiline PML title remains one navigable heading");
        assert!(multiline_title.emphasis.iter().any(|(range, emphasis)| {
            emphasis.italic && multiline_title.text[range.clone()].trim() == "italics"
        }));
        assert!(source.blocks.iter().any(|block| {
            block.text == "Centered control line"
                && source.elements[block.element]
                    .inline_style
                    .as_deref()
                    .is_some_and(|style| style.contains("text-align:center"))
        }));
        assert!(source.blocks.iter().any(|block| {
            block.text == "Centered inline span."
                && source.elements[block.element]
                    .inline_style
                    .as_deref()
                    .is_some_and(|style| style.contains("text-align:center"))
        }));
        assert!(source.blocks.iter().any(|block| {
            block.text == "Right inline span."
                && source.elements[block.element]
                    .inline_style
                    .as_deref()
                    .is_some_and(|style| style.contains("text-align:right"))
        }));
        assert!(source.blocks.iter().any(|block| {
            block.text == "Ordinary inline tail."
                && source.elements[block.element].inline_style.is_none()
        }));
        assert!(source.blocks.iter().any(|block| {
            block.text == "This paragraph begins after a PML page break."
                && source.elements[block.element]
                    .inline_style
                    .as_deref()
                    .is_some_and(|style| style.contains("page-break-before:always"))
        }));
        let inline_indent = source
            .blocks
            .iter()
            .find(|block| block.text.contains("Indented before an inline toggle."))
            .unwrap();
        assert!(
            inline_indent
                .text
                .contains("Still inside the same paragraph.")
        );
        assert!(
            source.elements[inline_indent.element]
                .inline_style
                .as_deref()
                .is_some_and(|style| style.contains("margin-left:15%"))
        );
        let following_indent = source
            .blocks
            .iter()
            .find(|block| block.text == "The next physical line is no longer indented.")
            .unwrap();
        assert!(
            !source.elements[following_indent.element]
                .inline_style
                .as_deref()
                .is_some_and(|style| style.contains("margin-left:15%"))
        );
        let mixed_visibility = source
            .blocks
            .iter()
            .find(|block| block.text.contains("Visible text before hidden."))
            .unwrap();
        assert!(
            mixed_visibility
                .text
                .contains("Visible text before hidden. Visible text follows it.")
        );
        assert_eq!(mixed_visibility.text.matches('\n').count(), 0);
        let nested_styles = source
            .blocks
            .iter()
            .find(|block| block.text.contains("Nested style:"))
            .unwrap();
        assert!(nested_styles.emphasis.iter().any(|(range, emphasis)| {
            emphasis.bold
                && emphasis.italic
                && nested_styles.text[range.clone()].trim() == "italic text"
        }));
        assert!(nested_styles.emphasis.iter().any(|(range, emphasis)| {
            !emphasis.bold && nested_styles.text[range.clone()].contains("outer marker")
        }));
    }

    #[test]
    fn text_import_maps_detected_indented_paragraph_starts_to_hard_breaks() {
        let input = (0..20)
            .map(|line| {
                if line % 5 == 0 {
                    "        This starts the paragraph."
                } else {
                    "A continued paragraph line stays aligned with the left edge of this page."
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let document = text_document(&input, "Indented prose").unwrap();

        assert!(document.text_layout_detected);
        assert_eq!(
            document.text_paragraph_start_breaks,
            BTreeSet::from([4, 9, 14])
        );
        assert_eq!(document.xhtml.matches("<br />").count(), 19);
    }

    #[test]
    fn text_import_keeps_cre_boundaries_for_mixed_indentation() {
        let input = include_str!("../tests/fixtures/txt-layout-mixed-indentation.txt");
        let document = text_document(input, "Mixed indentation").unwrap();

        assert!(document.text_layout_detected);
        assert_eq!(
            document.text_paragraph_start_breaks,
            BTreeSet::from([2, 6, 11, 15])
        );
        assert_eq!(document.xhtml.matches("<br />").count(), 20);
        assert!(
            document
                .auto_text_xhtml
                .as_deref()
                .unwrap()
                .contains("MIXED HEADER")
        );
    }

    #[test]
    fn text_import_keeps_one_column_shifts_as_cre_paragraph_starts() {
        let input = include_str!("../tests/fixtures/txt-layout-minimal-indent-boundary.txt");
        let document = text_document(input, "Minimal indentation").unwrap();

        assert!(document.text_layout_detected);
        assert_eq!(
            document.text_paragraph_start_breaks,
            BTreeSet::from([1, 3, 6])
        );
        assert_eq!(document.xhtml.matches("<br />").count(), 19);
    }

    #[test]
    fn text_import_starts_a_new_paragraph_after_cre_short_line() {
        let input = include_str!("../tests/fixtures/txt-layout-short-line-boundary.txt");
        let document = text_document(input, "Short-line boundary").unwrap();

        assert!(document.text_layout_detected);
        assert_eq!(document.text_paragraph_start_breaks, BTreeSet::from([3]));
        assert!(document.xhtml.contains("This is a short closing line."));
        assert!(
            document
                .auto_text_xhtml
                .as_deref()
                .unwrap()
                .contains("This is a short closing line.")
        );
    }

    #[test]
    fn text_import_matches_cre_short_line_threshold_edges() {
        let input = include_str!("../tests/fixtures/txt-layout-short-line-thresholds.txt");
        let document = text_document(input, "Short-line thresholds").unwrap();

        assert!(document.text_layout_detected);
        assert_eq!(document.text_paragraph_start_breaks, BTreeSet::from([2]));
        for text in [
            "short-line-boundary-44-",
            "Continuation after the 44-column row",
            "short-line-boundary-45-",
            "Continuation after the exact 45-column row",
            "short-line-boundary-46-",
            "Continuation after the 46-column row",
        ] {
            assert!(document.xhtml.contains(text), "missing source text: {text}");
            assert!(
                document.auto_text_xhtml.as_deref().unwrap().contains(text),
                "missing auto-detected source text: {text}"
            );
        }
    }

    #[test]
    fn text_import_marks_cre_end_of_line_hyphens_for_reader_auto_layout() {
        let input = include_str!("../tests/fixtures/txt-layout-eol-hyphen.txt");
        let document = text_document(input, "End-of-line hyphens").unwrap();

        assert!(document.text_layout_detected);
        assert!(
            document
                .xhtml
                .contains("north<span class=\"reader-txt-eol-hyphen\">-</span><br />facing")
        );
        let auto_xhtml = document.auto_text_xhtml.as_deref().unwrap();
        assert!(
            auto_xhtml.contains("north<span class=\"reader-txt-eol-hyphen\">-</span><br />facing")
        );
        let source = Source::parse_with_typography_and_ruby_and_text_layout(
            auto_xhtml,
            None,
            true,
            &BTreeSet::new(),
            true,
            true,
            &document.text_paragraph_start_breaks,
        )
        .unwrap();
        assert!(
            source
                .blocks
                .iter()
                .any(|block| block.text.contains("north- facing"))
        );
        assert!(
            source
                .stylesheets
                .iter()
                .any(|sheet| { matches!(sheet, crate::source::Stylesheet::ReaderTxtAutoLayout) })
        );
    }

    #[test]
    fn text_import_resumes_cre_short_line_grouping_after_a_heading() {
        let input = include_str!("../tests/fixtures/txt-layout-heading-short-line.txt");
        let document = text_document(input, "Heading and short line").unwrap();

        assert!(document.text_layout_detected);
        assert_eq!(document.text_paragraph_start_breaks, BTreeSet::from([2]));
        assert!(
            document
                .auto_text_xhtml
                .as_deref()
                .unwrap()
                .contains("txt-title")
        );
        assert!(document.xhtml.contains("A brief closing line."));
    }

    #[test]
    fn auto_detect_txt_centers_only_cre_classified_isolated_heading_lines() {
        let mut lines =
            vec!["A long baseline sentence used to establish the left edge.".to_owned()];
        lines.push(String::new());
        lines.push("                       CHAPTER ONE".to_owned());
        lines.push(String::new());
        lines.extend(
            (0..12).map(|_| "A long baseline sentence used to establish the left edge.".to_owned()),
        );
        let input = lines.join("\n");
        let document = text_document(&input, "Centered TXT").unwrap();
        let auto = document.auto_text_xhtml.as_deref().unwrap();
        assert!(document.xhtml.contains("body class=\"txt-keep\""));
        assert!(auto.contains("body class=\"txt-auto\""));
        assert!(auto.contains("body.txt-auto p.txt-centered"));

        let keep_source = Source::parse(&document.xhtml).unwrap();
        let auto_source = Source::parse(auto).unwrap();
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
        );
        let heading = auto_source
            .blocks
            .iter()
            .find(|block| block.text == "CHAPTER ONE")
            .unwrap();
        assert_eq!(
            auto_source.elements[heading.element].classes,
            "txt-centered"
        );
    }

    #[test]
    fn auto_detect_txt_styles_cre_text_heading_patterns_without_changing_identity() {
        let mut lines = vec!["A short introduction ends before the chapter.".to_owned()];
        lines.push(String::new());
        lines.push("Chapter 2".to_owned());
        lines.push(String::new());
        lines.extend((0..10).map(|index| {
            format!("The next prose line has enough text to keep its own source position {index}.")
        }));
        let document = text_document(&lines.join("\n"), "Text heading TXT").unwrap();
        assert!(document.text_layout_detected);
        let chapter = document
            .toc
            .iter()
            .find(|entry| entry.label == "Chapter 2")
            .expect("detected chapter heading is in generated Contents");
        let heading_id = chapter
            .destination
            .as_ref()
            .unwrap()
            .fragment
            .as_deref()
            .unwrap();
        assert!(document.xhtml.contains(&format!("id=\"{heading_id}\"")));
        let auto = document.auto_text_xhtml.as_deref().unwrap();
        assert!(document.xhtml.contains("class=\"txt-title\">"));
        assert!(auto.contains("body.txt-auto p.txt-title"));
        assert!(auto.contains("hyphenate: none"));
        assert!(auto.contains("class=\"txt-title\">"));

        let keep_source = Source::parse(&document.xhtml).unwrap();
        let auto_source = Source::parse(auto).unwrap();
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
        );
        let heading = auto_source
            .blocks
            .iter()
            .find(|block| block.text == "Chapter 2")
            .unwrap();
        assert_eq!(auto_source.elements[heading.element].classes, "txt-title");
    }

    #[test]
    fn explicit_txt_chapter_heading_without_blank_separator_gets_its_own_contents_target() {
        let document = text_document(
            include_str!("../tests/fixtures/txt-layout-heading-without-blank.txt"),
            "Undelimited chapter TXT",
        )
        .unwrap();
        let chapter = document
            .toc
            .iter()
            .find(|entry| entry.label == "Chapter 2")
            .expect("CRE recognizes the chapter prefix without a blank line after it");
        let fragment = chapter
            .destination
            .as_ref()
            .unwrap()
            .fragment
            .as_deref()
            .unwrap();
        assert!(document.xhtml.contains(&format!(
            "<p id=\"{fragment}\" class=\"txt-title\">Chapter 2</p>"
        )));

        let source = Source::parse(document.auto_text_xhtml.as_deref().unwrap()).unwrap();
        let title = source
            .blocks
            .iter()
            .find(|block| block.text == "Chapter 2")
            .expect("the explicit heading remains a separate source block");
        assert_eq!(source.elements[title.element].classes, "txt-title");
        assert!(source.blocks.iter().any(|block| {
            block.text == "Rain crossed the courtyard as the doors opened."
                && block.key != title.key
        }));
        assert!(source.fragments.contains_key(fragment));
    }

    #[test]
    fn auto_detect_txt_splits_long_cre_heading_without_promoting_it_to_contents() {
        let input = include_str!("../tests/fixtures/txt-layout-long-heading-short-line.txt");
        let detection = crate::txt_layout::detect(input);
        assert!(detection.reflow);
        assert_eq!(detection.text_import_heading_lines, [0].into());
        assert!(detection.text_header_lines.is_empty());

        let document = text_document(input, "Long chapter heading TXT").unwrap();
        assert!(document.toc.is_empty());
        let auto = document.auto_text_xhtml.as_deref().unwrap();
        assert!(!auto.contains("txt-title"));
        let source = Source::parse(auto).unwrap();
        let heading = source
            .blocks
            .iter()
            .find(|block| {
                block.text
                    == "Chapter: A Chapter Title That Deliberately Exceeds Forty Eight Characters"
            })
            .expect("the long chapter prefix is a standalone import paragraph");
        assert!(source.elements[heading.element].classes.is_empty());
        assert!(source.blocks.iter().any(|block| {
            block
                .text
                .contains("Morning clouds gathered above the western breakwater")
                && block.key != heading.key
        }));
        assert!(source.blocks.iter().any(|block| {
            block
                .text
                .contains("The signal keeper answered from the tower")
                && block.key != heading.key
        }));

        let within_paragraph = input
            .replacen(
                "Chapter: A Chapter Title That Deliberately Exceeds Forty Eight Characters",
                "An ordinary opening line has enough width to stay within this prose paragraph.",
                1,
            )
            .replacen(
                "Morning clouds gathered above the western breakwater as the forecast shifted.",
                "Chapter: A Chapter Title That Deliberately Exceeds Forty Eight Characters",
                1,
            );
        let document = text_document(&within_paragraph, "Embedded heading prefix TXT").unwrap();
        let source = Source::parse(document.auto_text_xhtml.as_deref().unwrap()).unwrap();
        assert!(source.blocks.iter().any(|block| {
            block.text.contains("An ordinary opening line")
                && block.text.contains("Chapter: A Chapter Title")
        }));
    }

    #[test]
    fn auto_detect_txt_styles_double_empty_line_titles_and_links_contents() {
        let input = include_str!("../tests/fixtures/txt-layout-double-empty-headings.txt");
        let document = text_document(input, "Double empty title TXT").unwrap();
        let entry = document
            .toc
            .iter()
            .find(|entry| entry.label == "CHAPTER ONE")
            .expect("double-empty-line chapter is in Contents");
        let fragment = entry
            .destination
            .as_ref()
            .unwrap()
            .fragment
            .as_deref()
            .unwrap();
        assert!(document.xhtml.contains(&format!("id=\"{fragment}\"")));
        let auto = document.auto_text_xhtml.as_deref().unwrap();
        assert!(auto.contains("body.txt-auto p.txt-title"));
        let keep_source = Source::parse(&document.xhtml).unwrap();
        let auto_source = Source::parse(auto).unwrap();
        assert_eq!(
            keep_source.fragments.get(fragment),
            auto_source.fragments.get(fragment)
        );
        let (heading_key, offset) = auto_source.fragments[fragment];
        assert_eq!(offset, 0);
        assert_eq!(
            auto_source
                .blocks
                .iter()
                .find(|block| block.key == heading_key)
                .unwrap()
                .text,
            "CHAPTER ONE"
        );
    }

    #[test]
    fn auto_detect_txt_recognizes_cre_generic_opening_title_without_changing_text() {
        let input = include_str!("../tests/fixtures/txt-layout-generic-headings.txt");
        let document = text_document(input, "Generic heading TXT").unwrap();
        assert!(document.text_layout_detected);
        let title_entry = document
            .toc
            .iter()
            .find(|entry| entry.label == "Prologue")
            .expect("opening title is in generated Contents");
        let auto = document.auto_text_xhtml.as_deref().unwrap();
        let heading_id = title_entry
            .destination
            .as_ref()
            .unwrap()
            .fragment
            .as_deref()
            .unwrap();
        assert!(auto.contains(&format!("id=\"{heading_id}\" class=\"txt-title\">Prologue")));
        let keep_source = Source::parse(&document.xhtml).unwrap();
        let auto_source = Source::parse(auto).unwrap();
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
        );
        let title = auto_source
            .blocks
            .iter()
            .find(|block| block.text == "Prologue")
            .unwrap();
        assert_eq!(auto_source.elements[title.element].classes, "txt-title");
        assert_eq!(auto_source.fragments[heading_id].0, title.key);
    }

    #[test]
    fn auto_detect_txt_matches_cre_generic_titles_across_short_opening_lines() {
        let document = text_document(
            include_str!("../tests/fixtures/txt-layout-generic-wrapped-title.txt"),
            "Wrapped generic titles TXT",
        )
        .unwrap();
        let labels: Vec<_> = document
            .toc
            .iter()
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "A short paragraph begins here.",
                "Another physical line continues it."
            ]
        );
        let source = Source::parse(document.auto_text_xhtml.as_deref().unwrap()).unwrap();
        for label in labels {
            let block = source
                .blocks
                .iter()
                .find(|block| block.text == label)
                .unwrap();
            assert_eq!(source.elements[block.element].classes, "txt-title");
        }
        assert!(source.blocks.iter().any(|block| {
            block.text.contains("A later paragraph")
                && source.elements[block.element].classes != "txt-title"
        }));
    }

    #[test]
    fn auto_detect_txt_counts_a_wrapped_import_paragraph_once_for_generic_titles() {
        let document = text_document(
            include_str!("../tests/fixtures/txt-layout-wrapped-opening-paragraph-title.txt"),
            "Wrapped opening paragraph TXT",
        )
        .unwrap();

        assert_eq!(
            document
                .toc
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            ["A later quiet title"]
        );
        let source = Source::parse(document.auto_text_xhtml.as_deref().unwrap()).unwrap();
        let title = source
            .blocks
            .iter()
            .find(|block| block.text == "A later quiet title")
            .expect("CRE generic title paragraph is linked into Contents");
        assert_eq!(source.elements[title.element].classes, "txt-title");
        assert!(source.blocks.iter().any(|block| {
            block.text.contains("Opening prose continues")
                && source.elements[block.element].classes != "txt-title"
        }));
    }

    #[test]
    fn auto_detect_txt_counts_wrapped_paragraph_once_for_indented_generic_titles() {
        let document = text_document(
            include_str!(
                "../tests/fixtures/txt-layout-indented-wrapped-opening-paragraph-title.txt"
            ),
            "Indented wrapped opening paragraph TXT",
        )
        .unwrap();

        assert_eq!(
            document
                .toc
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            ["A later quiet title"]
        );
        let source = Source::parse(document.auto_text_xhtml.as_deref().unwrap()).unwrap();
        let title = source
            .blocks
            .iter()
            .find(|block| block.text == "A later quiet title")
            .expect("indented importer generic title is linked into Contents");
        assert_eq!(source.elements[title.element].classes, "txt-title");
        assert!(source.blocks.iter().any(|block| {
            block.text.contains("Opening prose continues")
                && source.elements[block.element].classes != "txt-title"
        }));
    }

    #[test]
    fn auto_detect_txt_keeps_isolated_later_titles_in_per_line_import() {
        let document = text_document(
            include_str!("../tests/fixtures/txt-layout-short-wrapped-opening-paragraph.txt"),
            "Short wrapped opening TXT",
        )
        .unwrap();
        let source = Source::parse(document.auto_text_xhtml.as_deref().unwrap()).unwrap();

        for label in ["Short continuation.", "A later quiet title"] {
            let title = source
                .blocks
                .iter()
                .find(|block| block.text == label)
                .unwrap_or_else(|| panic!("isolated CRE title {label:?} is present"));
            assert_eq!(source.elements[title.element].classes, "txt-title");
        }
        assert!(source.blocks.iter().any(|block| {
            block.text.contains("Opening paragraph begins")
                && source.elements[block.element].classes != "txt-title"
        }));
    }

    #[test]
    fn auto_detect_txt_renders_wrapped_title_lines_as_separate_pages_with_one_contents_entry() {
        let document = text_document(
            include_str!("../tests/fixtures/txt-layout-multiline-title.txt"),
            "Multiline generic title TXT",
        )
        .unwrap();

        assert_eq!(
            document
                .toc
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            ["The quiet river"]
        );
        let xhtml = document.auto_text_xhtml.as_deref().unwrap();
        assert!(
            xhtml.contains("id=\"reader-txt-heading-1\" class=\"txt-title\">The quiet river</p>")
        );
        assert!(xhtml.contains("class=\"txt-title\">at dusk</p>"));
        let source = Source::parse(xhtml).unwrap();
        let title = source
            .blocks
            .iter()
            .find(|block| block.text == "The quiet river")
            .expect("the first CRE title row remains a Contents destination");
        assert_eq!(source.elements[title.element].classes, "txt-title");
        let continuation = source
            .blocks
            .iter()
            .find(|block| block.text == "at dusk")
            .expect("the second CRE title row remains a separate title paragraph");
        assert_eq!(source.elements[continuation.element].classes, "txt-title");
    }

    #[test]
    fn auto_detect_txt_styles_cre_symbol_subtitles_without_changing_identity() {
        let input = include_str!("../tests/fixtures/txt-layout-subtitle.txt");
        let document = text_document(input, "Subtitle TXT").unwrap();
        assert!(document.text_layout_detected);
        let auto = document.auto_text_xhtml.as_deref().unwrap();
        assert!(auto.contains("body.txt-auto p.txt-subtitle"));
        let keep_source = Source::parse(&document.xhtml).unwrap();
        let auto_source = Source::parse(auto).unwrap();
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| &block.text)
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            keep_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
            auto_source
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
        );
        let subtitle = auto_source
            .blocks
            .iter()
            .find(|block| block.text == "* * *")
            .unwrap();
        assert_eq!(
            auto_source.elements[subtitle.element].classes,
            "txt-subtitle"
        );
    }

    #[test]
    fn fixed_text_reflow_xhtml_uses_the_selected_ltr_or_rtl_base_direction() {
        let rtl = text_as_xhtml_with_direction(
            "مرحبا world",
            crate::library::FixedTextReflowDirection::RightToLeft,
        )
        .unwrap();
        let rtl = Source::parse(&rtl).unwrap();
        assert_eq!(rtl.blocks[0].direction, parley::BaseDirection::Rtl);

        let ltr = text_as_xhtml_with_direction(
            "مرحبا world",
            crate::library::FixedTextReflowDirection::LeftToRight,
        )
        .unwrap();
        let ltr = Source::parse(&ltr).unwrap();
        assert_eq!(ltr.blocks[0].direction, parley::BaseDirection::Ltr);

        let vertical = text_as_xhtml_with_direction(
            "縦書きの本文",
            crate::library::FixedTextReflowDirection::TopToBottomRightToLeft,
        )
        .unwrap();
        assert!(vertical.contains("dir=\"rtl\" style=\"writing-mode:vertical-rl\""));
        let vertical = Source::parse(&vertical).unwrap();
        assert_eq!(vertical.blocks[0].direction, parley::BaseDirection::Rtl);
    }

    #[test]
    fn html_import_preserves_content_and_annotations_without_expanding_dtds() {
        let input = "<?xml version=\"1.0\"?>\n<!doctype html>\n<html><head><title> Field notes </title></head><body><p id=\"first\">Reading <em>the shore</em>.<br /><a href=\"#first\">Back</a></p></body></html>";
        let imported = html_document(input, "Untitled").unwrap();
        let source = Source::parse(&imported.xhtml).unwrap();
        assert_eq!(imported.title, "Field notes");
        assert_eq!(source.blocks[0].text, "Reading the shore.\nBack");
        assert_eq!(source.blocks[0].links[0].href, "#first");
        assert!(source.fragments.contains_key("first"));
        assert!(html_document("<html><body><p>missing end tag</body></html>", "Untitled").is_err());
        assert!(html_document("<!DOCTYPE html SYSTEM \"file:///missing.dtd\"><html><body><p>Content</p></body></html>", "Untitled").is_err());
    }

    #[test]
    fn fictionbook_import_retains_reading_order_and_note_links() {
        let input = r##"<?xml version="1.0"?>
            <fb:FictionBook xmlns:fb="http://www.gribuser.ru/xml/fictionbook/2.0"
                xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:other="urn:other">
                <fb:description><fb:title-info>
                    <fb:author><fb:first-name>Linh</fb:first-name><fb:last-name>Trần</fb:last-name></fb:author>
                    <fb:book-title>Field &amp; Shore</fb:book-title>
                </fb:title-info></fb:description>
                    <fb:body><fb:section id="shore"><fb:title><fb:p>The shore</fb:p></fb:title>
                        <fb:subtitle><fb:p>A quiet cove</fb:p></fb:subtitle>
                    <fb:section id="tide"><fb:title><fb:p>Watching the tide<other:p>Wrong namespace</other:p></fb:p></fb:title>
                        <fb:p>At the <fb:emphasis>shore</fb:emphasis>.<fb:a id="ref" xlink:href="#ghi%2Dchu">[1]</fb:a></fb:p>
                        <fb:p><fb:a xlink:href="https://example.invalid/">A remote reference</fb:a></fb:p>
                        <other:p>Wrong namespace</other:p>
                    </fb:section>
                </fb:section></fb:body>
                <fb:body name="notes"><fb:section id="ghi-chu">
                    <fb:p>The tide was low. <fb:a xlink:href="#ref">Return</fb:a></fb:p>
                </fb:section></fb:body>
                <fb:binary id="unused">aW1hZ2U=</fb:binary>
            </fb:FictionBook>"##;
        let book = fb2_document(input, "Untitled").unwrap();
        assert_eq!(book.title, "Field & Shore");
        assert!(book.xhtml.contains("name=\"author\" content=\"Linh Trần\""));
        assert!(
            book.xhtml
                .contains("<h2 class=\"fb2-title\">The shore</h2>")
        );
        assert!(
            book.xhtml
                .contains("<h3 class=\"fb2-subtitle\"><p>A quiet cove</p></h3>")
        );
        assert!(
            book.xhtml
                .contains("<h3 class=\"fb2-title\">Watching the tide</h3>")
        );
        assert!(!book.xhtml.contains("Wrong namespace"));
        assert!(!book.xhtml.contains("aW1hZ2U="));
        let source = Source::parse(&book.xhtml).unwrap();
        assert_eq!(
            source
                .blocks
                .iter()
                .map(|block| block.text.as_str())
                .collect::<Vec<_>>(),
            [
                "The shore",
                "A quiet cove",
                "Watching the tide",
                "At the shore.[1]",
                "A remote reference",
                "Notes",
                "The tide was low. Return",
            ],
        );
        assert!(source.fragments.contains_key("shore"));
        assert!(source.fragments.contains_key("tide"));
        assert!(source.fragments.contains_key("ref"));
        assert!(source.fragments.contains_key("ghi-chu"));
        assert_eq!(book.toc.len(), 2);
        for (entry, (label, id, depth)) in book
            .toc
            .iter()
            .zip([("The shore", "shore", 0), ("Watching the tide", "tide", 1)])
        {
            let destination = entry.destination.as_ref().unwrap();
            assert_eq!(entry.label, label);
            assert_eq!(entry.depth, depth);
            assert_eq!(destination.path, CHAPTER_PATH);
            assert_eq!(destination.fragment.as_deref(), Some(id));
            assert!(source.fragments.contains_key(id));
        }
        assert_eq!(source.blocks[3].links[0].href, "#ghi%2Dchu");
        assert!(source.blocks[4].links.is_empty());
        assert_eq!(source.blocks[6].links[0].href, "#ref");
    }

    #[test]
    fn fictionbook_empty_line_keeps_spacing_without_adding_searchable_text() {
        let input = format!(
            "<FictionBook xmlns=\"{FB2_NS}\"><body><section><p>Above.</p><empty-line/><p>Below.</p></section></body></FictionBook>"
        );
        let book = fb2_document(&input, "Untitled").unwrap();
        let source = Source::parse(&book.xhtml).unwrap();

        assert!(book.xhtml.contains("class=\"reader-fb2-empty-line\""));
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
    fn fictionbook_import_preserves_bounded_tables_and_spacing_spans() {
        let input = format!(
            r#"<FictionBook xmlns="{FB2_NS}"><body><section>
                <table><tr><th rowspan="2">Station</th><th>Reading</th></tr>
                <tr><td colspan="2">Four fathoms</td></tr></table>
                <table><colgroup><col span="2" width="30%"/><col width="40%"/></colgroup>
                    <tr><td>North</td><td>East</td><td>South</td></tr></table>
                <table><colgroup><col span="65" width="120%"/><col width="12px"/></colgroup>
                    <tr><td>Unsupported widths</td></tr></table>
                <p><spacing>wide letters</spacing></p>
                <ol start="3"><li value="5"><emphasis>First</emphasis><br/>line</li><li>Second</li></ol>
                <ol reversed="reversed"><li>Third</li><li>Fourth</li></ol>
                <ol start="2147483648"><li value="-2147483649">Out of range</li></ol>
                <ul><li><nobr>fixed phrase</nobr></li></ul>
                <dl><dt>Term</dt><dd>Definition</dd></dl>
            </section></body></FictionBook>"#
        );
        let book = fb2_document(&input, "Untitled").unwrap();
        assert!(book.xhtml.contains("<table>"));
        assert!(book.xhtml.contains("<tr>"));
        assert!(book.xhtml.contains("<th rowspan=\"2\">"));
        assert!(book.xhtml.contains("<td colspan=\"2\">"));
        assert!(book.xhtml.contains(
            "<colgroup><col span=\"2\" width=\"30%\" /><col width=\"40%\" /></colgroup>"
        ));
        assert!(book.xhtml.contains("<colgroup><col /><col /></colgroup>"));
        assert!(
            book.xhtml
                .contains("<span class=\"fb2-spacing\">wide letters</span>")
        );
        assert!(book.xhtml.contains("<ol start=\"3\">"));
        assert!(
            book.xhtml
                .contains("<li value=\"5\"><em>First</em><br />line</li>")
        );
        assert!(book.xhtml.contains("<ol reversed=\"reversed\">"));
        assert!(book.xhtml.contains("<ol><li>Out of range</li></ol>"));
        assert!(book.xhtml.contains("<nobr>fixed phrase</nobr>"));
        assert!(book.xhtml.contains("<dt>Term</dt><dd>Definition</dd>"));
        let source = Source::parse(&book.xhtml).unwrap();
        let visible = source
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>();
        assert!(visible.iter().any(|text| text.contains("Station")));
        assert!(visible.iter().any(|text| text.contains("Four fathoms")));
        assert!(visible.iter().any(|text| text.contains("wide letters")));
        let ordinal = |text: &str| {
            source
                .blocks
                .iter()
                .find(|block| block.text.contains(text))
                .and_then(|block| block.list_item)
                .map(|item| item.ordinal)
        };
        assert_eq!(ordinal("First"), Some(5));
        assert_eq!(ordinal("Second"), Some(6));
        assert_eq!(ordinal("Third"), Some(2));
        assert_eq!(ordinal("Fourth"), Some(1));
    }

    #[test]
    fn fictionbook_import_rejects_wrong_namespace_and_excessive_nesting() {
        assert!(fb2_document("<FictionBook><body/></FictionBook>", "Untitled").is_err());
        let depth = MAX_FB2_DEPTH + 1;
        let input = format!(
            "<FictionBook xmlns=\"{FB2_NS}\"><body>{}<p>text</p>{}</body></FictionBook>",
            "<section>".repeat(depth),
            "</section>".repeat(depth),
        );
        assert!(fb2_document(&input, "Untitled").is_err());
    }

    #[test]
    fn format_detection_matches_only_supported_extensions() {
        assert_eq!(Format::for_path(Path::new("Notes.TXT")), Some(Format::Text));
        assert_eq!(Format::for_path(Path::new("Notes.PML")), Some(Format::Text));
        assert_eq!(
            Format::for_path(Path::new("Notes.PML.ZIP")),
            Some(Format::Text)
        );
        for name in [
            "document.htm",
            "document.HTML",
            "document.xhtml",
            "document.xht",
        ] {
            assert_eq!(Format::for_path(Path::new(name)), Some(Format::Html));
        }
        assert_eq!(
            Format::for_path(Path::new("document.md")),
            Some(Format::Markdown)
        );
        assert_eq!(Format::for_path(Path::new("book.azw")), Some(Format::Mobi));
        assert_eq!(Format::for_path(Path::new("book.azw3")), Some(Format::Mobi));
        assert_eq!(Format::for_path(Path::new("book.FB2")), Some(Format::Fb2));
        assert_eq!(
            Format::for_path(Path::new("budget.XLSX")),
            Some(Format::Xlsx)
        );
        assert_eq!(Format::for_path(Path::new("manual.XPS")), Some(Format::Xps));
        assert_eq!(
            Format::for_path(Path::new("manual.OXPS")),
            Some(Format::Xps)
        );
        assert_eq!(Format::for_path(Path::new("budget.xlsm")), None);
    }
}

#[cfg(test)]
mod exported_text_tests {
    use super::*;

    #[test]
    fn reads_a_text_export_with_html_breaks_and_terminal_colors() {
        let source = "<HTML><HEAD><TITLE>Example</TITLE></HEAD><BODY><h3>Notes</h3><p>One<br>\x1b[32mTwo\x1b[0m</BODY></HTML>";
        let book = text_document(source, "Export").unwrap();
        let tree = Xml::parse(&book.xhtml).unwrap();
        assert!(tree.descendants().any(|node| node.text() == Some("Two")));
        assert!(!book.xhtml.contains('\x1b'));
        assert!(!book.xhtml.contains("&lt;BODY"));
        assert!(
            text_document("Remember <em> and <p> are tags.", "Notes")
                .unwrap()
                .xhtml
                .contains("&lt;em&gt;")
        );
        assert!(text_document("An unsupported control: \x01", "Bad").is_err());
    }

    #[test]
    fn fb2_note_links_keep_their_note_type_as_a_class() {
        let document = fb2_document(
            include_str!("../tests/fixtures/in-page-notes.fb2"),
            "Survey",
        )
        .unwrap();
        assert!(document.xhtml.contains("class=\"fb2-note\""));
    }

    #[test]
    fn fb2_note_section_index_rejects_ambiguous_and_non_section_targets() {
        let input = r#"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0">
            <body><section id="story"><p id="twice">Ordinary passage.</p></section></body>
            <body name="NoTeS">
                <section id="twice"><p>Duplicate location.</p></section>
                <section id="workshop"><p id="note-text">Trusted section text.</p>
                  <section id="nested"><p>Nested note entry.</p></section>
                </section>
                <section><p>Unaddressed section.</p></section>
            </body>
            <body name="COMMENTS"><section id="afterword"><p>Commentary.</p></section></body>
        </FictionBook>"#;
        let book = fb2_document(input, "Workshop").unwrap();
        assert_eq!(
            book.fb2_note_sections,
            BTreeMap::from([
                ("afterword".into(), Fb2NoteKind::Endnote),
                ("nested".into(), Fb2NoteKind::Footnote),
                ("workshop".into(), Fb2NoteKind::Footnote),
            ])
        );
        assert!(book.xhtml.contains("id=\"primitiveos-fb2-section-1\""));
        assert!(!book.xhtml.contains("NoTeS"));
        assert!(!book.xhtml.contains("COMMENTS"));
    }
}

#[cfg(test)]
mod format_alias_tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zip::{ZipWriter, write::SimpleFileOptions};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "reader-aliases-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn zip(&self, filename: &str, members: &[(&str, &[u8])]) -> PathBuf {
            let path = self.0.join(filename);
            let mut archive = ZipWriter::new(File::create(&path).unwrap());
            for &(name, data) in members {
                archive
                    .start_file(
                        name,
                        SimpleFileOptions::default()
                            .compression_method(CompressionMethod::Deflated),
                    )
                    .unwrap();
                archive.write_all(data).unwrap();
            }
            archive.finish().unwrap();
            path
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn archives_route_matching_entries_and_reject_ambiguity() {
        let scratch = Scratch::new();
        for (archive_name, member, bytes, format) in [
            (
                "notes.LOG.ZIP",
                "inside.log",
                b"A plain log".as_slice(),
                Format::Text,
            ),
            (
                "notes.MD.ZIP",
                "inside.md",
                b"# A heading".as_slice(),
                Format::Markdown,
            ),
            (
                "notes.HTML.ZIP",
                "index.html",
                b"<html><body><p>HTML document</p></body></html>".as_slice(),
                Format::Htmlz,
            ),
            (
                "notes.HTM.ZIP",
                "index.htm",
                b"<html><body><p>HTML document</p></body></html>".as_slice(),
                Format::Htmlz,
            ),
        ] {
            let path = scratch.zip(archive_name, &[(member, bytes)]);
            assert_eq!(Format::for_path(&path), Some(format));
            let document = Document::open(&path, format).unwrap();
            assert!(!document.xhtml.is_empty());
            assert_eq!(document.title, "notes");
        }
        let pml = (0..11)
            .map(|_| r"\bBold PML\b")
            .collect::<Vec<_>>()
            .join("\n");
        let path = scratch.zip("palm.PML.ZIP", &[("inside.pml", pml.as_bytes())]);
        assert_eq!(Format::for_path(&path), Some(Format::Text));
        let document = Document::open(&path, Format::Text).unwrap();
        assert_eq!(document.title, "palm");
        assert!(document.xhtml.contains("<strong>Bold PML</strong>"));
        assert!(!document.xhtml.contains(r"\b"));
        let generic_archive = scratch.zip("mixed.zip", &[("inside.pml", pml.as_bytes())]);
        let (document, effective_format) = generic_zip::open(
            File::open(&generic_archive).unwrap(),
            fs::metadata(&generic_archive).unwrap().len(),
            "mixed",
        )
        .unwrap();
        assert_eq!(effective_format, Format::Text);
        assert!(document.xhtml.contains("<strong>Bold PML</strong>"));
        assert!(!document.xhtml.contains(r"\b"));
        let ambiguous = scratch.zip(
            "ambiguous.md.zip",
            &[("one.md", b"one"), ("two.md", b"two")],
        );
        assert!(Document::open(&ambiguous, Format::Markdown).is_err());
        let wrong = scratch.zip("wrong.log.zip", &[("inside.txt", b"text")]);
        assert!(Document::open(&wrong, Format::Text).is_err());
        let unsafe_zip = scratch.zip("unsafe.log.zip", &[("../inside.log", b"text")]);
        assert!(Document::open(&unsafe_zip, Format::Text).is_err());
    }

    #[test]
    fn xml_alias_renders_xhtml_and_preserves_generic_markup() {
        let scratch = Scratch::new();
        let xhtml = scratch.0.join("book.XML");
        fs::write(&xhtml, b"<html><body><p>Readable passage</p></body></html>").unwrap();
        assert_eq!(Format::for_path(&xhtml), Some(Format::Html));
        assert!(
            Document::open(&xhtml, Format::Html)
                .unwrap()
                .xhtml
                .contains("Readable passage")
        );
        let generic = scratch.0.join("generic.xml");
        fs::write(&generic, b"<catalog><item>Readable value</item></catalog>").unwrap();
        assert!(
            Document::open(&generic, Format::Html)
                .unwrap()
                .xhtml
                .contains("&lt;catalog&gt;")
        );
        let fb2 = scratch.0.join("fiction.xml");
        fs::write(&fb2, br#"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><body><section><p>Fiction passage</p></section></body></FictionBook>"#).unwrap();
        assert!(
            Document::open(&fb2, Format::Html)
                .unwrap()
                .xhtml
                .contains("Fiction passage")
        );
        assert_eq!(Format::for_path(Path::new("trace.LOG")), Some(Format::Text));
    }

    #[test]
    fn standalone_pml_extension_routes_to_the_pml_threshold_importer() {
        let scratch = Scratch::new();
        let path = scratch.0.join("Short.PML");
        let input = (0..11)
            .map(|index| format!(r"\bPassage {index}\b"))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&path, input).unwrap();
        assert_eq!(Format::for_path(&path), Some(Format::Text));
        let document = Document::open(&path, Format::Text).unwrap();
        assert!(document.xhtml.contains("<strong>Passage 0</strong>"));
        assert!(!document.xhtml.contains(r"\b"));
    }
}
