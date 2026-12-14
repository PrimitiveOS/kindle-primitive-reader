//! Bounded generic ZIP reading and explicit, bounded extraction of readable members.
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::Path;

use zip::{CompressionMethod, ZipArchive};

use super::{Document, Format, ParsingOptions, Xml};
use crate::Result;
use crate::library::DocumentFormat;

#[derive(Clone, Debug)]
pub(crate) struct DocumentEntry {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) format: DocumentFormat,
    pub(crate) size: u64,
    pub(crate) too_large: bool,
}

/// List every standalone Reader format in a mixed-content ZIP. The caller
/// controls whether nested generic ZIP entries are exposed according to the
/// active archive depth. Every central-directory entry is validated before
/// any member is exposed.
pub(crate) fn document_entries(
    file: File,
    length: u64,
    include_nested_zip: bool,
) -> Result<Vec<DocumentEntry>> {
    let mut archive = checked_archive(file, length)?;
    let mut names = BTreeSet::new();
    let mut documents = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        validate_entry(&entry)?;
        let name = entry.name().to_owned();
        if !names.insert(name.clone()) {
            return Err("The ZIP contains duplicate entry names".into());
        }
        if !entry.is_file() {
            continue;
        }
        let Some(format) = DocumentFormat::for_path(Path::new(&name)) else {
            continue;
        };
        if format == DocumentFormat::RarArchive
            || (format == DocumentFormat::Archive && !include_nested_zip)
        {
            continue;
        }
        documents.push(DocumentEntry {
            index,
            name,
            format,
            size: entry.size(),
            too_large: entry.size() > format.max_bytes(),
        });
    }
    Ok(documents)
}

/// Copy one previously listed supported member to a caller-owned, bounded sink.
/// Reading to EOF makes `zip` verify the member's CRC before the caller commits it.
pub(crate) fn copy_document_entry(
    file: File,
    length: u64,
    selected: &DocumentEntry,
    output: &mut impl Write,
) -> Result<u64> {
    let mut archive = checked_archive(file, length)?;
    let mut names = BTreeSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        validate_entry(&entry)?;
        if !names.insert(entry.name().to_owned()) {
            return Err("The ZIP contains duplicate entry names".into());
        }
    }
    let mut entry = archive.by_index(selected.index)?;
    if entry.name() != selected.name
        || entry.size() != selected.size
        || !entry.is_file()
        || DocumentFormat::for_path(Path::new(&selected.name)) != Some(selected.format)
        || selected.format == DocumentFormat::RarArchive
        || selected.size > selected.format.max_bytes()
    {
        return Err("The selected ZIP document changed or exceeds Reader's size limit".into());
    }
    let mut copied = 0_u64;
    let mut buffer = [0_u8; 32 * 1024];
    loop {
        let read = entry.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        copied = copied
            .checked_add(read as u64)
            .filter(|size| *size <= selected.format.max_bytes())
            .ok_or("The ZIP document exceeds Reader's size limit")?;
        output.write_all(&buffer[..read])?;
    }
    if copied != selected.size {
        return Err("The selected ZIP document was truncated".into());
    }
    Ok(copied)
}

fn checked_archive(file: File, length: u64) -> Result<ZipArchive<BufReader<File>>> {
    if length > super::MAX_HTMLZ_INPUT as u64 || file.metadata()?.len() != length {
        return Err("The ZIP exceeds its size limit or changed while opening".into());
    }
    let mut input = BufReader::new(file);
    let count = super::check_zip_directory(&mut input, length)
        .map_err(|_| "The ZIP directory is invalid or exceeds Reader's limits")?;
    if count > super::MAX_FB2_ZIP_ENTRIES {
        return Err("The ZIP has too many entries".into());
    }
    let archive = ZipArchive::new(input)?;
    if archive.len() != count {
        return Err("The ZIP has ambiguous or duplicate entries".into());
    }
    Ok(archive)
}

fn validate_entry<R: Read>(entry: &zip::read::ZipFile<'_, R>) -> Result<()> {
    let raw = entry.name();
    let path = if entry.is_dir() {
        raw.strip_suffix('/').unwrap_or(raw)
    } else {
        raw
    };
    if path.len() > super::MAX_HTMLZ_PATH
        || !super::is_archive_path(path)
        || entry.enclosed_name().is_none()
        || entry.is_symlink()
        || entry.encrypted()
        || !matches!(
            entry.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        )
    {
        return Err("The ZIP contains an unsafe, encrypted, linked or unsupported entry".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Kind {
    Text,
    Markdown,
    Rtf,
    Fb2,
    Html,
    Xml,
}

/// The caller limits the archive and fingerprints its original bytes. The
/// central directory and selected member are read through the same handle.
pub(super) fn open(file: File, length: u64, title: &str) -> Result<(Document, Format)> {
    if length > super::MAX_HTMLZ_INPUT as u64 || file.metadata()?.len() != length {
        return Err("The ZIP exceeds its size limit or changed while opening".into());
    }
    let mut input = BufReader::new(file);
    let count = super::check_zip_directory(&mut input, length)
        .map_err(|_| "The ZIP directory is invalid or exceeds Reader's limits")?;
    if count > super::MAX_FB2_ZIP_ENTRIES {
        return Err("The ZIP has too many entries".into());
    }
    let mut archive = ZipArchive::new(input)?;
    if archive.len() != count {
        return Err("The ZIP has ambiguous or duplicate entries".into());
    }
    let mut candidates = Vec::new();
    let mut unsupported_document = false;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let raw = entry.name();
        let path = if entry.is_dir() {
            raw.strip_suffix('/').unwrap_or(raw)
        } else {
            raw
        };
        if path.len() > super::MAX_HTMLZ_PATH
            || !super::is_archive_path(path)
            || entry.enclosed_name().is_none()
            || entry.is_symlink()
            || entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err(
                "The ZIP contains an unsafe, encrypted, linked or unsupported entry".into(),
            );
        }
        if !entry.is_file() {
            continue;
        }
        let extension = Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let kind = match extension.as_str() {
            "txt" | "log" | "pml" => Some(Kind::Text),
            "md" => Some(Kind::Markdown),
            "rtf" => Some(Kind::Rtf),
            "fb2" => Some(Kind::Fb2),
            "html" | "htm" | "xhtml" | "xht" => Some(Kind::Html),
            "xml" => Some(Kind::Xml),
            "pdf" | "epub" | "epub3" | "mobi" | "azw" | "azw3" | "fb3" | "docx" | "docm"
            | "odt" | "chm" | "djvu" | "djv" | "xps" | "oxps" => {
                unsupported_document = true;
                None
            }
            _ => None,
        };
        if let Some(kind) = kind {
            candidates.push((index, path.to_owned(), kind));
        }
    }
    if unsupported_document {
        return Err(
            "The ZIP contains a document format not supported inside a generic archive".into(),
        );
    }
    let (index, name, kind) = if candidates.len() == 1 {
        candidates.pop().unwrap()
    } else if candidates.is_empty() {
        return Err("The ZIP has no supported readable document".into());
    } else {
        // Only recover a unique root default HTML document. XML and duplicate
        // candidates remain ambiguous, and no existing single-document path
        // changes its selected member or publication identity.
        let mut names = BTreeSet::new();
        if candidates
            .iter()
            .any(|(_, name, kind)| matches!(kind, Kind::Xml) || !names.insert(name.as_str()))
        {
            return Err("The ZIP contains ambiguous readable documents".into());
        }
        let mut defaults = candidates.iter().filter(|(_, name, kind)| {
            matches!(kind, Kind::Html)
                && !name.contains('/')
                && name.rsplit_once('.').is_some_and(|(stem, ext)| {
                    (stem.eq_ignore_ascii_case("index") || stem.eq_ignore_ascii_case("default"))
                        && (ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
                })
        });
        let chosen = defaults.next().cloned();
        if defaults.next().is_some() {
            return Err("The ZIP has more than one default HTML document".into());
        }
        chosen.ok_or("The ZIP contains more than one readable document")?
    };
    match kind {
        Kind::Html => Ok((
            super::read_htmlz_archive(archive, count, title)?,
            Format::Htmlz,
        )),
        Kind::Markdown => Ok((
            super::read_markdown_archive(archive, index, name, title)?,
            Format::Markdown,
        )),
        Kind::Text | Kind::Rtf | Kind::Fb2 | Kind::Xml => {
            let limit = match kind {
                Kind::Text => super::MAX_INPUT,
                Kind::Rtf => crate::rtf::MAX_INPUT,
                Kind::Fb2 => super::MAX_FB2_INPUT,
                Kind::Xml => super::MAX_INPUT,
                _ => unreachable!(),
            };
            let bytes = super::read_htmlz_member(&mut archive, index, limit)?;
            match kind {
                Kind::Text => {
                    let text = super::decode_document(&bytes, Format::Text)?;
                    if text.len() > super::MAX_INPUT {
                        return Err("The decoded ZIP text exceeds the single-section limit".into());
                    }
                    Ok((
                        super::text_document_limited(
                            text.trim_start_matches('\u{feff}'),
                            title,
                            false,
                        )?,
                        Format::Text,
                    ))
                }
                Kind::Rtf => Ok((super::rtf_document(&bytes, title)?, Format::Rtf)),
                Kind::Fb2 => {
                    let text = super::decode_document(&bytes, Format::Fb2)?;
                    Ok((
                        super::fb2_document(text.trim_start_matches('\u{feff}'), title)?,
                        Format::Fb2,
                    ))
                }
                Kind::Xml => {
                    let text = super::decode_document(&bytes, Format::Html)?;
                    let text = text.trim_start_matches('\u{feff}');
                    if text.len() > super::MAX_INPUT {
                        return Err("The decoded ZIP XML exceeds the single-section limit".into());
                    }
                    let root = Xml::parse_with_options(
                        text,
                        ParsingOptions {
                            nodes_limit: 80_000,
                            ..ParsingOptions::default()
                        },
                    )
                    .ok()
                    .map(|xml| xml.root_element().tag_name().name().to_owned());
                    match root.as_deref() {
                        Some("FictionBook") => Ok((super::fb2_document(text, title)?, Format::Fb2)),
                        Some("html") => Ok((super::html_document(text, title)?, Format::Html)),
                        _ => Ok((super::text_document(text, title)?, Format::Html)),
                    }
                }
                _ => unreachable!(),
            }
        }
    }
}
