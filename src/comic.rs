//! Native CBZ, USTAR/GNU-long-name CBT, bounded CBR, and standalone raster
//! pages. File handles are short-lived so Reader can release its USB lease.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, Pixel, metadata::Orientation,
};
use zip::{CompressionMethod, ZipArchive};

use crate::Result;
use crate::cbr::Cbr;
use crate::epub::{check_zip_directory, is_archive_path};
use crate::fixed::{MAX_VIEWPORT_PIXELS, MAX_VIEWPORT_SIDE, RenderRequest};

pub const MAX_COMIC_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_WEBP_BYTES: u64 = 4 * 1024 * 1024;
const MAX_COMIC_MEMBERS: usize = 8192;
pub(crate) const MAX_IMAGE_SIDE: u32 = 4096;
pub(crate) const MAX_IMAGE_PIXELS: u64 = 8 * 1024 * 1024;
const MAX_DECODE_BYTES: u64 = 32 * 1024 * 1024;
// One full Oasis-class display page, with room for 4:4:4 color planes.
const MAX_JPEG_XR_PIXELS: u64 = 2_200_000;
const MAX_JPEG_XR_WORK: u64 = MAX_JPEG_XR_PIXELS * 3;
const MAX_WEBP_PIXELS: u64 = 4 * 1024 * 1024;
const MAX_PROJECTED_SIDE: f32 = 32_768.0;
const MAX_MEMBER_NAME: usize = 512;
const TAR_BLOCK_BYTES: usize = 512;
const MAX_TAR_TRAILER_BYTES: u64 = 1024 * 1024;

type Archive = ZipArchive<BufReader<File>>;

/// Optional, bounded ComicInfo.xml properties used by the bookmark browser.
/// The archive and its pages remain unmodified.
#[derive(Default)]
pub(crate) struct ComicInfo {
    pub(crate) series: Option<String>,
    pub(crate) language: Option<String>,
    pub(crate) keywords: Vec<String>,
    pub(crate) description: Option<String>,
}

pub(crate) fn cbz_info(path: &Path) -> Result<Option<ComicInfo>> {
    const LIMIT: u64 = 256 * 1024;
    const NODES: usize = 4096;
    let mut archive = open_archive(path)?;
    let mut found = None;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        if entry.name().eq_ignore_ascii_case("ComicInfo.xml") {
            // Refuse ambiguous metadata and avoid choosing between duplicates.
            if found.is_some() {
                return Ok(None);
            }
            if !entry.is_file()
                || entry.encrypted()
                || entry.size() > LIMIT
                || !matches!(
                    entry.compression(),
                    CompressionMethod::Stored | CompressionMethod::Deflated
                )
            {
                return Ok(None);
            }
            found = Some((index, entry.size()));
        }
    }
    let Some((index, size)) = found else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    archive
        .by_index(index)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size || bytes.len() as u64 > LIMIT {
        return Ok(None);
    }
    let xml = if let Some(data) = bytes.strip_prefix(&[0xff, 0xfe]) {
        if data.len() % 2 != 0 {
            return Ok(None);
        }
        let units: Vec<_> = data
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        let Ok(text) = String::from_utf16(&units) else {
            return Ok(None);
        };
        Cow::Owned(text)
    } else if let Some(data) = bytes.strip_prefix(&[0xfe, 0xff]) {
        if data.len() % 2 != 0 {
            return Ok(None);
        }
        let units: Vec<_> = data
            .chunks_exact(2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
            .collect();
        let Ok(text) = String::from_utf16(&units) else {
            return Ok(None);
        };
        Cow::Owned(text)
    } else {
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(None);
        };
        Cow::Borrowed(text.trim_start_matches('\u{feff}'))
    };
    let Ok(document) = roxmltree::Document::parse(&xml) else {
        return Ok(None);
    };
    let root = document.root_element();
    if root.tag_name().name() != "ComicInfo"
        || document.descendants().take(NODES + 1).count() > NODES
    {
        return Ok(None);
    }
    let field = |name: &str| {
        root.children()
            .find(|node| node.is_element() && node.tag_name().name() == name)
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let keywords = [field("Genre"), field("Tags")]
        .into_iter()
        .flatten()
        .flat_map(|text| {
            text.split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .take(128)
        .collect();
    Ok(Some(ComicInfo {
        series: field("Series"),
        language: field("LanguageISO"),
        keywords,
        description: field("Summary"),
    }))
}

pub struct Comic {
    source: ComicSource,
}

enum ComicSource {
    ZipOrTar { path: PathBuf, pages: Vec<Member> },
    Rar(Cbr),
}

struct Member {
    name: String,
    size: u64,
    location: MemberLocation,
}

#[derive(Clone, Copy)]
enum MemberLocation {
    Zip {
        index: usize,
        crc: u32,
    },
    Tar {
        header: u64,
        length: u64,
        modified: Option<SystemTime>,
        extension: Option<TarExtension>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TarExtensionKind {
    GnuLongName,
    Pax,
}

#[derive(Clone, Copy)]
struct TarExtension {
    header: u64,
    kind: TarExtensionKind,
    has_path: bool,
}

impl Comic {
    pub fn open(path: &Path) -> Result<Self> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        if extension.eq_ignore_ascii_case("cbr") {
            return Ok(Self {
                source: ComicSource::Rar(Cbr::open(path)?),
            });
        }
        let mut pages = if extension.eq_ignore_ascii_case("cbt") {
            tar_pages(path, false)?
        } else {
            zip_pages(path, false)?
        };
        if pages.is_empty() {
            // Preserve the exact page list of every previously openable comic.
            // Only archives without raster pages use the SVG-only fallback.
            pages = if extension.eq_ignore_ascii_case("cbt") {
                tar_pages(path, true)?
            } else {
                zip_pages(path, true)?
            };
        };
        if pages.is_empty() {
            return Err("This comic archive contains no supported image pages".into());
        }
        pages.sort_by(|left, right| natural_cmp(&left.name, &right.name));
        Ok(Self {
            source: ComicSource::ZipOrTar {
                path: path.to_owned(),
                pages,
            },
        })
    }

    pub fn page_count(&self) -> usize {
        match &self.source {
            ComicSource::ZipOrTar { pages, .. } => pages.len(),
            ComicSource::Rar(comic) => comic.page_count(),
        }
    }

    pub fn page_name(&self, page: usize) -> Option<&str> {
        match &self.source {
            ComicSource::ZipOrTar { pages, .. } => {
                pages.get(page).map(|member| member.name.as_str())
            }
            ComicSource::Rar(comic) => comic.page_name(page),
        }
    }

    pub fn decode_page(&self, page: usize) -> Result<ImagePage> {
        let (path, pages) = match &self.source {
            ComicSource::ZipOrTar { path, pages } => (path, pages),
            ComicSource::Rar(comic) => {
                let name = comic
                    .page_name(page)
                    .ok_or("That page is outside this comic archive")?;
                return ImagePage::decode_named(&comic.read_page(page)?, Path::new(name));
            }
        };
        let member = pages
            .get(page)
            .ok_or("That page is outside this comic archive")?;
        let bytes = match member.location {
            MemberLocation::Zip { index, crc } => zip_image(path, member, index, crc)?,
            MemberLocation::Tar {
                header,
                length,
                modified,
                extension,
            } => tar_image(path, member, header, length, modified, extension)?,
        };
        if svg_page_name(&member.name) {
            ImagePage::decode_svg(&bytes)
        } else {
            ImagePage::decode_named(&bytes, Path::new(&member.name))
        }
    }
}

fn zip_pages(path: &Path, svg_only: bool) -> Result<Vec<Member>> {
    let mut archive = open_archive(path)?;
    let mut pages = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let selected = if svg_only {
            svg_page_name(entry.name())
        } else {
            page_name(entry.name())
        };
        if selected && entry.is_file() {
            pages.push(Member {
                name: entry.name().to_owned(),
                size: entry.size(),
                location: MemberLocation::Zip {
                    index,
                    crc: entry.crc32(),
                },
            });
        }
    }
    Ok(pages)
}

fn zip_image(path: &Path, member: &Member, index: usize, crc: u32) -> Result<Vec<u8>> {
    if member.size > raster_input_limit(Path::new(&member.name)) {
        return Err("This image page exceeds Reader's input size limit or is empty".into());
    }
    let mut archive = open_archive(path)?;
    {
        let header = archive.by_index_raw(index)?;
        if header.name() != member.name
            || header.size() != member.size
            || header.crc32() != crc
            || !header.is_file()
        {
            return Err("This CBZ changed after it was opened".into());
        }
        if header.encrypted() {
            return Err("This CBZ page is password-protected".into());
        }
        if !matches!(
            header.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        ) {
            return Err("This CBZ page uses an unsupported compression method".into());
        }
    }
    read_image(archive.by_index(index)?, member.size)
}

fn open_archive(path: &Path) -> Result<Archive> {
    let (file, size) = open_regular(path, MAX_COMIC_BYTES)?;
    let mut input = BufReader::new(file);
    let entry_count = check_zip_directory(&mut input, size)
        .map_err(|_| "This CBZ has an invalid or oversized ZIP directory")?;
    if entry_count > MAX_COMIC_MEMBERS {
        return Err("This CBZ has too many entries".into());
    }
    let archive = ZipArchive::new(input)?;
    if archive.len() != entry_count {
        return Err("This CBZ has duplicate or inconsistent entries".into());
    }
    Ok(archive)
}

struct TarHeader {
    name: String,
    size: u64,
    directory: bool,
    extension: Option<TarExtensionKind>,
}

fn tar_pages(path: &Path, svg_only: bool) -> Result<Vec<Member>> {
    let (file, length) = open_regular(path, MAX_COMIC_BYTES)?;
    let block_bytes = TAR_BLOCK_BYTES as u64;
    if length < block_bytes * 2 || !length.is_multiple_of(block_bytes) {
        return Err("The CBT length is invalid for a USTAR archive".into());
    }
    let modified = file.metadata()?.modified().ok();
    let mut input = BufReader::new(file);
    let mut offset = 0;
    let mut names = HashSet::new();
    let mut pages = Vec::new();
    let mut pending_name: Option<(Option<String>, TarExtension)> = None;
    let mut block = [0; TAR_BLOCK_BYTES];
    for count in 0..=MAX_COMIC_MEMBERS {
        input.read_exact(&mut block)?;
        if block.iter().all(|&byte| byte == 0) {
            if pending_name.is_some() {
                return Err("The CBT ends after an extended header".into());
            }
            check_tar_trailer(&mut input, length - offset - block_bytes)?;
            return Ok(pages);
        }
        if count == MAX_COMIC_MEMBERS {
            return Err("The CBT has too many entries".into());
        }
        let header = parse_tar_header(
            &block,
            pending_name
                .as_ref()
                .is_some_and(|(name, _)| name.is_some()),
        )?;
        let next = tar_next_header(offset, header.size, length)?;
        if let Some(kind) = header.extension {
            if pending_name.is_some() {
                return Err("The CBT has consecutive extended headers".into());
            }
            let name = match kind {
                TarExtensionKind::GnuLongName => Some(tar_long_name(&mut input, header.size)?),
                TarExtensionKind::Pax => tar_pax_name(&mut input, header.size)?,
            };
            let extension = TarExtension {
                header: offset,
                kind,
                has_path: name.is_some(),
            };
            pending_name = Some((name, extension));
            input.seek_relative(i64::try_from(next - offset - block_bytes - header.size)?)?;
            offset = next;
            continue;
        }
        let (name, extension) = match pending_name.take() {
            Some((Some(name), extension)) => {
                (tar_checked_name(&name, header.directory)?, Some(extension))
            }
            Some((None, extension)) => (header.name, Some(extension)),
            None => (header.name, None),
        };
        if !names.insert(name.clone()) {
            return Err("The CBT has duplicate entry names".into());
        }
        let selected = if svg_only {
            svg_page_name(&name)
        } else {
            page_name(&name)
        };
        if !header.directory && selected {
            if !(1..=raster_input_limit(Path::new(&name))).contains(&header.size) {
                return Err("A CBT page is empty or exceeds the image size limit".into());
            }
            pages.push(Member {
                name,
                size: header.size,
                location: MemberLocation::Tar {
                    header: offset,
                    length,
                    modified,
                    extension,
                },
            });
        }
        input.seek_relative(i64::try_from(next - offset - block_bytes)?)?;
        offset = next;
    }
    Err("The CBT has no archive trailer".into())
}

fn tar_image(
    path: &Path,
    member: &Member,
    offset: u64,
    archive_length: u64,
    modified: Option<SystemTime>,
    extension: Option<TarExtension>,
) -> Result<Vec<u8>> {
    let (mut file, length) = open_regular(path, MAX_COMIC_BYTES)?;
    if length != archive_length
        || modified.is_some() && file.metadata()?.modified().ok() != modified
    {
        return Err("This CBT changed after it was opened".into());
    }
    tar_next_header(offset, member.size, length)?;
    let mut block = [0; TAR_BLOCK_BYTES];
    if let Some(extension) = extension {
        file.seek(SeekFrom::Start(extension.header))?;
        file.read_exact(&mut block)?;
        let extended_header = parse_tar_header(&block, false)?;
        if extended_header.extension != Some(extension.kind)
            || tar_next_header(extension.header, extended_header.size, length)? != offset
        {
            return Err("This CBT changed after it was opened".into());
        }
        let name = match extension.kind {
            TarExtensionKind::GnuLongName => Some(tar_long_name(&mut file, extended_header.size)?),
            TarExtensionKind::Pax => tar_pax_name(&mut file, extended_header.size)?,
        };
        if name.is_some() != extension.has_path
            || name.as_ref().is_some_and(|name| {
                tar_checked_name(name, false).ok().as_deref() != Some(member.name.as_str())
            })
        {
            return Err("This CBT changed after it was opened".into());
        }
    }
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut block)?;
    let header = parse_tar_header(&block, extension.is_some_and(|ext| ext.has_path))?;
    if header.directory
        || header.extension.is_some()
        || !extension.is_some_and(|ext| ext.has_path) && header.name != member.name
        || header.size != member.size
    {
        return Err("This CBT changed after it was opened".into());
    }
    read_image(file.take(member.size), member.size)
}

fn tar_next_header(offset: u64, size: u64, length: u64) -> Result<u64> {
    let block_bytes = TAR_BLOCK_BYTES as u64;
    size.checked_next_multiple_of(block_bytes)
        .and_then(|padded| offset.checked_add(block_bytes)?.checked_add(padded))
        .filter(|&next| next <= length.saturating_sub(2 * block_bytes))
        .ok_or_else(|| "A CBT entry exceeds the archive length".into())
}

fn check_tar_trailer(input: &mut impl Read, mut remaining: u64) -> Result<()> {
    if !(TAR_BLOCK_BYTES as u64..=MAX_TAR_TRAILER_BYTES).contains(&remaining) {
        return Err("The CBT has an invalid USTAR trailer length".into());
    }
    let mut buffer = [0; 4096];
    while remaining > 0 {
        let count = remaining.min(buffer.len() as u64) as usize;
        input.read_exact(&mut buffer[..count])?;
        if buffer[..count].iter().any(|&byte| byte != 0) {
            return Err("The CBT has data after its archive trailer".into());
        }
        remaining -= count as u64;
    }
    Ok(())
}

fn parse_tar_header(block: &[u8; TAR_BLOCK_BYTES], overridden: bool) -> Result<TarHeader> {
    let gnu = &block[257..265] == b"ustar  \0";
    if !gnu && &block[257..265] != b"ustar\0\x30\x30" {
        return Err("The CBT uses an unsupported TAR format".into());
    }
    let checksum = block[..148]
        .iter()
        .chain(&block[156..])
        .map(|&byte| u64::from(byte))
        .sum::<u64>()
        + (u64::from(b' ') * 8);
    if tar_octal(&block[148..156]) != Some(checksum) {
        return Err("A CBT entry has an invalid USTAR checksum".into());
    }
    let size = tar_octal(&block[124..136]).ok_or("A CBT entry has an invalid USTAR size")?;
    let directory = match block[156] {
        b'0' | 0 => false,
        b'5' if size == 0 => true,
        b'L' if !overridden => {
            if !(2..=(MAX_MEMBER_NAME as u64 + 1)).contains(&size) {
                return Err("The CBT has an invalid GNU long-name size".into());
            }
            return Ok(TarHeader {
                name: String::new(),
                size,
                directory: false,
                extension: Some(TarExtensionKind::GnuLongName),
            });
        }
        b'x' if !overridden => {
            if !(1..=16 * 1024).contains(&size) || block[157..257].iter().any(|&byte| byte != 0) {
                return Err("The CBT has an invalid PAX header".into());
            }
            return Ok(TarHeader {
                name: String::new(),
                size,
                directory: false,
                extension: Some(TarExtensionKind::Pax),
            });
        }
        _ => return Err("The CBT has a link, special file, or unsupported TAR extension".into()),
    };
    if block[157..257].iter().any(|&byte| byte != 0) {
        return Err("A CBT entry has a link name".into());
    }
    if overridden {
        // GNU's truncated 100-byte fallback may end inside a UTF-8 code point.
        return Ok(TarHeader {
            name: String::new(),
            size,
            directory,
            extension: None,
        });
    }
    let prefix = if gnu {
        ""
    } else {
        tar_string(&block[345..500])?
    };
    let name = tar_string(&block[..100])?;
    if name.is_empty() {
        return Err("A CBT entry has an empty USTAR name".into());
    }
    let joined = if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    };
    Ok(TarHeader {
        name: tar_checked_name(&joined, directory)?,
        size,
        directory,
        extension: None,
    })
}

fn tar_checked_name(joined: &str, directory: bool) -> Result<String> {
    let name = joined.strip_prefix("./").unwrap_or(joined);
    let name = if directory {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    if directory && (joined == "./" || joined == ".") {
        return Ok(String::from("."));
    }
    if name.len() > MAX_MEMBER_NAME || !is_archive_path(name) {
        return Err("The CBT has an unsafe or overlong entry path".into());
    }
    Ok(name.to_owned())
}

fn tar_long_name(input: &mut impl Read, size: u64) -> Result<String> {
    if !(2..=(MAX_MEMBER_NAME as u64 + 1)).contains(&size) {
        return Err("The CBT has an invalid GNU long-name size".into());
    }
    let mut bytes = vec![0; size as usize];
    input.read_exact(&mut bytes)?;
    if bytes.pop() != Some(0) || bytes.contains(&0) {
        return Err("The CBT has an invalid GNU long-name record".into());
    }
    Ok(String::from_utf8(bytes)?)
}

/// Read only local PAX path and timestamp records. Values that could change
/// file size, link targets, sparse layout or other semantics are rejected.
fn tar_pax_name(input: &mut impl Read, size: u64) -> Result<Option<String>> {
    const MAX_PAX_BYTES: u64 = 16 * 1024;
    const MAX_RECORDS: usize = 64;
    if !(1..=MAX_PAX_BYTES).contains(&size) {
        return Err("The CBT has an invalid PAX record size".into());
    }
    let mut bytes = vec![0; size as usize];
    input.read_exact(&mut bytes)?;
    let mut at = 0usize;
    let mut keys = HashSet::new();
    let mut path = None;
    let mut count = 0usize;
    while at < bytes.len() {
        count += 1;
        if count > MAX_RECORDS {
            return Err("The CBT has too many PAX records".into());
        }
        let rest = &bytes[at..];
        let space = rest
            .iter()
            .position(|&byte| byte == b' ')
            .ok_or("The CBT has a malformed PAX record")?;
        if space == 0 || space > 5 || !rest[..space].iter().all(u8::is_ascii_digit) {
            return Err("The CBT has a malformed PAX record length".into());
        }
        let length: usize = std::str::from_utf8(&rest[..space])?.parse()?;
        let end = at
            .checked_add(length)
            .filter(|&end| end <= bytes.len())
            .ok_or("The CBT PAX record exceeds its header")?;
        if length <= space + 2 || bytes[end - 1] != b'\n' {
            return Err("The CBT has a malformed PAX record".into());
        }
        let record = std::str::from_utf8(&bytes[at + space + 1..end - 1])?;
        let (key, value) = record
            .split_once('=')
            .ok_or("The CBT has a malformed PAX field")?;
        if !keys.insert(key) {
            return Err("The CBT has duplicate PAX fields".into());
        }
        match key {
            "path" if !value.is_empty() && value.len() <= MAX_MEMBER_NAME => {
                path = Some(value.to_owned())
            }
            "mtime" | "atime" | "ctime" if valid_pax_timestamp(value) => (),
            _ => return Err("The CBT uses an unsupported PAX field".into()),
        }
        at = end;
    }
    Ok(path)
}

fn valid_pax_timestamp(value: &str) -> bool {
    if value.len() > 64 {
        return false;
    }
    let value = value.strip_prefix('-').unwrap_or(value);
    let mut parts = value.split('.');
    let Some(seconds) = parts.next() else {
        return false;
    };
    !seconds.is_empty()
        && seconds.bytes().all(|byte| byte.is_ascii_digit())
        && parts.next().is_none_or(|fraction| {
            !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
        && parts.next().is_none()
}

fn tar_string(field: &[u8]) -> Result<&str> {
    let end = field
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(field.len());
    if field[end..].iter().any(|&byte| byte != 0) {
        return Err("A CBT entry has invalid USTAR name padding".into());
    }
    Ok(std::str::from_utf8(&field[..end])?)
}

fn tar_octal(field: &[u8]) -> Option<u64> {
    let start = field.iter().position(|&byte| byte != b' ')?;
    let field = &field[start..];
    let end = field
        .iter()
        .take_while(|&&byte| matches!(byte, b'0'..=b'7'))
        .count();
    if end == 0 || field[end..].iter().any(|&byte| !matches!(byte, 0 | b' ')) {
        return None;
    }
    u64::from_str_radix(std::str::from_utf8(&field[..end]).ok()?, 8).ok()
}

fn valid_page_path(name: &str) -> bool {
    if name.len() > MAX_MEMBER_NAME
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
        || name
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.') || part == "__MACOSX")
    {
        return false;
    }
    true
}

pub(crate) fn page_name(name: &str) -> bool {
    if !valid_page_path(name) {
        return false;
    }
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        crate::library::DocumentFormat::raster_for_extension(extension).is_some()
    })
}

fn svg_page_name(name: &str) -> bool {
    valid_page_path(name)
        && name
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("svg"))
}

/// Compare digit groups by numeric value without converting them to integers.
/// Break equal natural order by the whole name so the order is stable.
pub(crate) fn natural_cmp(left: &str, right: &str) -> Ordering {
    let (mut a, mut b) = (left.as_bytes(), right.as_bytes());
    while let (Some(&l), Some(&r)) = (a.first(), b.first()) {
        let order = if l.is_ascii_digit() && r.is_ascii_digit() {
            let left_end = a
                .iter()
                .position(|byte| !byte.is_ascii_digit())
                .unwrap_or(a.len());
            let right_end = b
                .iter()
                .position(|byte| !byte.is_ascii_digit())
                .unwrap_or(b.len());
            let left_digits = significant_digits(&a[..left_end]);
            let right_digits = significant_digits(&b[..right_end]);
            a = &a[left_end..];
            b = &b[right_end..];
            left_digits
                .len()
                .cmp(&right_digits.len())
                .then_with(|| left_digits.cmp(right_digits))
        } else {
            a = &a[1..];
            b = &b[1..];
            l.to_ascii_lowercase().cmp(&r.to_ascii_lowercase())
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len()).then_with(|| left.cmp(right))
}

fn significant_digits(digits: &[u8]) -> &[u8] {
    &digits[digits
        .iter()
        .position(|&digit| digit != b'0')
        .unwrap_or(digits.len())..]
}

pub struct ImagePage {
    width: u32,
    height: u32,
    gray: Vec<u8>,
}

impl ImagePage {
    pub(crate) fn from_grayscale(width: u32, height: u32, gray: Vec<u8>) -> Result<Self> {
        if !image_dimensions_valid(width, height)
            || gray.len() as u64 != u64::from(width) * u64::from(height)
        {
            return Err("The grayscale page exceeds Reader's image limits".into());
        }
        Ok(Self {
            width,
            height,
            gray,
        })
    }

    pub fn open(path: &Path) -> Result<Self> {
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
        {
            let (file, length) = open_regular(path, crate::svg_image::MAX_SVG_BYTES as u64)?;
            let bytes = read_image(file, length)?;
            return Self::decode_svg(&bytes);
        }
        let (file, size) = open_regular(path, raster_input_limit(path))?;
        let bytes = read_image(file, size)?;
        Self::decode_named(&bytes, path)
    }

    fn decode_svg(bytes: &[u8]) -> Result<Self> {
        let image = crate::svg_image::rasterize(
            bytes,
            crate::svg_image::MAX_SVG_SIDE,
            crate::svg_image::MAX_SVG_SIDE,
            crate::svg_image::MAX_SVG_PIXELS,
        )?;
        Self::from_grayscale(image.width(), image.height(), image.into_raw())
    }

    fn decode_jpeg_xr(bytes: &[u8]) -> Result<Self> {
        let limits = jpeg_xr::Limits {
            max_pixels: MAX_JPEG_XR_PIXELS,
            max_work: MAX_JPEG_XR_WORK,
        };
        let info = jpeg_xr::probe_with(bytes, &limits).map_err(std::io::Error::other)?;
        if !image_dimensions_valid(info.width, info.height) {
            return Err("This JPEG XR image exceeds Reader's decoded image limit".into());
        }
        let decoded = jpeg_xr::decode(bytes, &limits).map_err(std::io::Error::other)?;
        let pixels = usize::try_from(u64::from(decoded.width) * u64::from(decoded.height))
            .map_err(|_| "This JPEG XR image exceeds Reader's decoded image limit")?;
        let channels = decoded.layout.channels();
        let expected = pixels
            .checked_mul(channels)
            .ok_or("This JPEG XR image exceeds Reader's decoded image limit")?;
        if decoded.data.len() != expected
            || decoded.width != info.width
            || decoded.height != info.height
        {
            return Err("The JPEG XR decoder returned inconsistent image data".into());
        }

        let jpeg_xr::Image {
            width,
            height,
            layout,
            premultiplied,
            mut data,
            ..
        } = decoded;
        match layout {
            jpeg_xr::Layout::Gray8 => (),
            jpeg_xr::Layout::Rgb8 | jpeg_xr::Layout::Rgba8 => {
                for index in 0..pixels {
                    let at = index * channels;
                    let luma = image::Rgb([data[at], data[at + 1], data[at + 2]])
                        .to_luma()
                        .0[0];
                    data[index] = if channels == 4 {
                        let alpha = u32::from(data[at + 3]);
                        let value = u32::from(luma);
                        if premultiplied {
                            ((value + 255 * (255 - alpha) + 127) / 255) as u8
                        } else {
                            ((value * alpha + 255 * (255 - alpha) + 127) / 255) as u8
                        }
                    } else {
                        luma
                    };
                }
                data.truncate(pixels);
            }
        }

        let mut gray = image::GrayImage::from_raw(width, height, data)
            .ok_or("The JPEG XR decoder returned an invalid grayscale image")?;
        if let Some(orientation) = Orientation::from_exif(info.orientation)
            && orientation != Orientation::NoTransforms
        {
            let mut oriented = DynamicImage::ImageLuma8(gray);
            oriented.apply_orientation(orientation);
            gray = oriented.into_luma8();
        }
        Self::from_grayscale(gray.width(), gray.height(), gray.into_raw())
    }

    fn decode_named(bytes: &[u8], path: &Path) -> Result<Self> {
        let format = match path.extension().and_then(|extension| extension.to_str()) {
            Some(extension) if extension.eq_ignore_ascii_case("tga") => Some(ImageFormat::Tga),
            Some(extension) if extension.eq_ignore_ascii_case("ff") => Some(ImageFormat::Farbfeld),
            Some(extension) if extension.eq_ignore_ascii_case("ico") => Some(ImageFormat::Ico),
            Some(extension) if extension.eq_ignore_ascii_case("qoi") => Some(ImageFormat::Qoi),
            _ => None,
        };
        match format {
            Some(format) => {
                let reader = ImageReader::with_format(Cursor::new(bytes), format);
                Self::decode_raster(reader, bytes)
            }
            None => Self::decode(bytes),
        }
    }

    /// EPUB's normal image stack is intentionally small. Convert formats that
    /// Reader already decodes for standalone pages to a bounded grayscale PNG
    /// so the publication layout can use the same pixels without retaining a
    /// second full-color decode buffer.
    pub(crate) fn additional_raster_as_png(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>> {
        use image::ImageEncoder;

        let path = Path::new(name);
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let recognized = has_jpeg_xr_signature(bytes)
            || crate::jpeg2000::has_signature(bytes)
            || matches!(
                extension.as_str(),
                "tga" | "jxr" | "wdp" | "hdp" | "jp2" | "j2k"
            )
            || bytes.starts_with(b"farbfeld")
            || bytes.starts_with(b"qoif")
            || bytes.starts_with(&[0, 0, 1, 0]);
        if !recognized {
            return Ok(None);
        }
        let page = Self::decode_named(bytes, path)?;
        let mut output = CappedImageOutput {
            bytes: Vec::new(),
            limit: MAX_IMAGE_BYTES as usize,
        };
        image::codecs::png::PngEncoder::new(&mut output).write_image(
            &page.gray,
            page.width,
            page.height,
            image::ExtendedColorType::L8,
        )?;
        Ok(Some(output.bytes))
    }

    pub fn page_size(&self) -> (f32, f32) {
        (self.width as f32, self.height as f32)
    }

    pub fn fit(&self, width: u32, height: u32, turns: u8) -> Result<Vec<u8>> {
        let (page_width, page_height) = self.rotated_size(turns);
        let scale = (width as f32 / page_width).min(height as f32 / page_height);
        self.render(RenderRequest {
            width,
            height,
            scale,
            x: (width as f32 - page_width * scale).max(0.0) / 2.0,
            y: (height as f32 - page_height * scale).max(0.0) / 2.0,
            turns,
        })
    }

    /// Draw an aspect-preserving view into a bounded grayscale viewport.
    /// Only visible destination pixels are sampled, including when zoomed.
    pub fn render(&self, request: RenderRequest) -> Result<Vec<u8>> {
        let count = request
            .width
            .checked_mul(request.height)
            .ok_or("This image view is too large")?;
        let (page_width, page_height) = self.rotated_size(request.turns);
        if request.width == 0
            || request.height == 0
            || count > MAX_VIEWPORT_PIXELS
            || request.width > MAX_VIEWPORT_SIDE
            || request.height > MAX_VIEWPORT_SIDE
            || !request.scale.is_finite()
            || request.scale <= 0.0
            || page_width.max(page_height) * request.scale > MAX_PROJECTED_SIDE
            || !request.x.is_finite()
            || !request.y.is_finite()
            || request.x.abs().max(request.y.abs()) > MAX_PROJECTED_SIDE
        {
            return Err("This image view exceeds Reader's viewport limits".into());
        }

        let mut frame = vec![255; count as usize];
        let turns = request.turns % 4;
        let (w, h) = ((self.width - 1) as f32, (self.height - 1) as f32);
        let scale = request.scale;
        let start_x = first_pixel(request.x, request.width);
        let end_x = first_pixel(request.x + page_width * scale, request.width);
        let start_y = first_pixel(request.y, request.height);
        let end_y = first_pixel(request.y + page_height * scale, request.height);
        let stride = request.width as usize;
        for y in start_y..end_y {
            let sy = (y as f32 + 0.5 - request.y) / scale - 0.5;
            let target = &mut frame[y * stride + start_x..y * stride + end_x];
            for (x, pixel) in (start_x..end_x).zip(target) {
                let sx = (x as f32 + 0.5 - request.x) / scale - 0.5;
                let (sx, sy) = match turns {
                    0 => (sx, sy),
                    1 => (sy, h - sx),
                    2 => (w - sx, h - sy),
                    _ => (w - sy, sx),
                };
                *pixel = self.sample(sx, sy);
            }
        }
        Ok(frame)
    }

    fn rotated_size(&self, turns: u8) -> (f32, f32) {
        if turns.is_multiple_of(2) {
            self.page_size()
        } else {
            (self.height as f32, self.width as f32)
        }
    }

    fn sample(&self, x: f32, y: f32) -> u8 {
        let x = x.clamp(0.0, (self.width - 1) as f32);
        let y = y.clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let stride = self.width as usize;
        let x1 = (x0 + 1).min(stride - 1);
        let y1 = (y0 + 1).min(self.height as usize - 1);
        let fx = x - x0 as f32;
        let fy = y - y0 as f32;
        let a = f32::from(self.gray[y0 * stride + x0]);
        let b = f32::from(self.gray[y0 * stride + x1]);
        let c = f32::from(self.gray[y1 * stride + x0]);
        let d = f32::from(self.gray[y1 * stride + x1]);
        let top = a + (b - a) * fx;
        let bottom = c + (d - c) * fx;
        (top + (bottom - top) * fy + 0.5) as u8
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self> {
        if has_jpeg_xr_signature(bytes) {
            return Self::decode_jpeg_xr(bytes);
        }
        if crate::jpeg2000::has_signature(bytes) {
            let gray = crate::jpeg2000::decode(bytes)?;
            return Self::from_grayscale(gray.width(), gray.height(), gray.into_raw());
        }
        let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        Self::decode_raster(reader, bytes)
    }

    fn decode_raster(mut reader: ImageReader<Cursor<&[u8]>>, bytes: &[u8]) -> Result<Self> {
        match reader.format() {
            Some(ImageFormat::Gif) => return Self::decode_gif(bytes),
            Some(ImageFormat::WebP) => return Self::decode_webp(bytes),
            Some(ImageFormat::Tiff) => {
                let image = crate::tiff_image::decode(bytes)?;
                return Self::from_grayscale(image.width(), image.height(), image.into_raw());
            }
            Some(
                ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::Bmp
                | ImageFormat::Farbfeld
                | ImageFormat::Ico
                | ImageFormat::Pnm
                | ImageFormat::Qoi
                | ImageFormat::Tga,
            ) => (),
            _ => return Err("This image page uses an unsupported format".into()),
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_IMAGE_SIDE);
        limits.max_image_height = Some(MAX_IMAGE_SIDE);
        limits.max_alloc = Some(MAX_DECODE_BYTES);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let (width, height) = decoder.dimensions();
        if !image_dimensions_valid(width, height) || decoder.total_bytes() > MAX_DECODE_BYTES {
            return Err("This image exceeds Reader's decoded image limit".into());
        }
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let decoded = DynamicImage::from_decoder(decoder)?;
        let mut gray = grayscale(decoded);
        if orientation != Orientation::NoTransforms {
            let mut rotated = DynamicImage::ImageLuma8(gray);
            rotated.apply_orientation(orientation);
            gray = rotated.into_luma8();
        }
        Ok(Self {
            width: gray.width(),
            height: gray.height(),
            gray: gray.into_raw(),
        })
    }

    fn decode_webp(bytes: &[u8]) -> Result<Self> {
        if bytes.get(8..16) == Some(b"WEBPVP8L") {
            return Self::decode_lossless_webp(bytes);
        }
        let (width, height) = simple_webp_dimensions(bytes)?;
        let rgb_bytes = u64::from(width) * u64::from(height) * 3;
        let rgb = std::panic::catch_unwind(|| -> Result<Vec<u8>> {
            let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))?;
            if decoder.dimensions() != (width, height)
                || decoder.color_type() != image::ColorType::Rgb8
                || decoder.total_bytes() != rgb_bytes
                || decoder.has_animation()
            {
                return Err("The WebP decoder reports an unsupported image format".into());
            }
            let mut pixels = vec![0; rgb_bytes as usize];
            decoder.read_image(&mut pixels)?;
            Ok(pixels)
        })
        .map_err(|_| "The WebP frame could not be decoded")??;
        let gray = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&pixel| image::Rgb(pixel).to_luma().0[0])
            .collect();
        Self::from_grayscale(width, height, gray)
    }

    fn decode_lossless_webp(bytes: &[u8]) -> Result<Self> {
        let (width, height, alpha) = simple_lossless_webp_dimensions(bytes)?;
        let channels = if alpha { 4usize } else { 3usize };
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(channels))
            .ok_or("The lossless WebP output is too large")?;
        let pixels = std::panic::catch_unwind(|| -> Result<Vec<u8>> {
            let mut decoder = reader_image_webp::WebPDecoder::new(Cursor::new(bytes))?;
            decoder.set_memory_limit(MAX_DECODE_BYTES as usize);
            if decoder.dimensions() != (width, height)
                || decoder.has_alpha() != alpha
                || decoder.is_animated()
                || decoder.output_buffer_size() != Some(expected)
            {
                return Err("The lossless WebP decoder reports an unsupported image".into());
            }
            let mut output = vec![0; expected];
            decoder.read_image(&mut output)?;
            Ok(output)
        })
        .map_err(|_| "The lossless WebP frame could not be decoded")??;
        let gray = pixels
            .chunks_exact(channels)
            .map(|pixel| {
                let luma = u32::from(image::Rgb([pixel[0], pixel[1], pixel[2]]).to_luma().0[0]);
                if alpha {
                    let opacity = u32::from(pixel[3]);
                    ((luma * opacity + 255 * (255 - opacity) + 127) / 255) as u8
                } else {
                    luma as u8
                }
            })
            .collect();
        Self::from_grayscale(width, height, gray)
    }

    pub(crate) fn gif_as_png(bytes: &[u8]) -> Result<Vec<u8>> {
        use image::ImageEncoder;
        let image = Self::decode_gif(bytes)?;
        let mut output = Vec::new();
        image::codecs::png::PngEncoder::new(&mut output).write_image(
            &image.gray,
            image.width,
            image.height,
            image::ExtendedColorType::L8,
        )?;
        Ok(output)
    }

    /// Convert an already bounded supported WebP to the grayscale PNG subset
    /// used by reflowable FB3 illustrations, without changing their source key.
    pub(crate) fn webp_as_png(bytes: &[u8]) -> Result<Vec<u8>> {
        use image::ImageEncoder;
        let image = Self::decode_webp(bytes)?;
        let mut output = Vec::new();
        image::codecs::png::PngEncoder::new(&mut output).write_image(
            &image.gray,
            image.width,
            image.height,
            image::ExtendedColorType::L8,
        )?;
        Ok(output)
    }

    pub(crate) fn decode_gif(bytes: &[u8]) -> Result<Self> {
        let gray = crate::gif_image::gray(bytes)?;
        Self::from_grayscale(gray.width(), gray.height(), gray.into_raw())
    }
}

struct CappedImageOutput {
    bytes: Vec<u8>,
    limit: usize,
}

impl std::io::Write for CappedImageOutput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(std::io::Error::other(
                "The converted image exceeds Reader's size limit",
            ));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn has_jpeg_xr_signature(bytes: &[u8]) -> bool {
    bytes.starts_with(b"WMPHOTO\0") || bytes.starts_with(&[0x49, 0x49, 0xBC])
}

/// Decode bounded raster resources through the same orientation, alpha and
/// grayscale handling used by comic pages. Static SVG package images use this
/// for image formats that the SVG renderer cannot consume directly.
pub(crate) fn decode_bounded_grayscale(bytes: &[u8]) -> Result<image::GrayImage> {
    let page = ImagePage::decode(bytes)?;
    image::GrayImage::from_raw(page.width, page.height, page.gray)
        .ok_or_else(|| "The raster decoder returned an invalid grayscale image".into())
}

/// Preflight orientation-adjusted embedded-raster dimensions before decoding
/// them for a bounded SVG.
pub(crate) fn bounded_raster_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    if has_jpeg_xr_signature(bytes) {
        let limits = jpeg_xr::Limits {
            max_pixels: MAX_JPEG_XR_PIXELS,
            max_work: MAX_JPEG_XR_WORK,
        };
        let info = jpeg_xr::probe_with(bytes, &limits).map_err(std::io::Error::other)?;
        if !image_dimensions_valid(info.width, info.height) {
            return Err("This JPEG XR image exceeds Reader's decoded image limit".into());
        }
        return if matches!(info.orientation, 5..=8) {
            Ok((info.height, info.width))
        } else {
            Ok((info.width, info.height))
        };
    }
    if crate::tiff_image::has_signature(bytes) {
        return crate::tiff_image::dimensions(bytes).map_err(Into::into);
    }
    if crate::jpeg2000::has_signature(bytes) {
        return crate::jpeg2000::dimensions(bytes);
    }
    if bytes.get(8..12) == Some(b"WEBP") {
        return if bytes.get(12..16) == Some(b"VP8L") {
            simple_lossless_webp_dimensions(bytes).map(|(width, height, _)| (width, height))
        } else {
            simple_webp_dimensions(bytes)
        };
    }
    crate::epub_raster_dimensions(bytes)
}

/// Read the stored raster DPI, defaulting to OpenXPS's 96-DPI fallback.
pub(crate) fn bounded_raster_resolution(bytes: &[u8]) -> Result<(f64, f64)> {
    if has_jpeg_xr_signature(bytes) {
        let limits = jpeg_xr::Limits {
            max_pixels: MAX_JPEG_XR_PIXELS,
            max_work: MAX_JPEG_XR_WORK,
        };
        let info = jpeg_xr::probe_with(bytes, &limits).map_err(std::io::Error::other)?;
        let (mut horizontal, mut vertical) = info
            .resolution
            .map_or((96.0, 96.0), |(x, y)| (f64::from(x), f64::from(y)));
        if matches!(info.orientation, 5..=8) {
            std::mem::swap(&mut horizontal, &mut vertical);
        }
        if [horizontal, vertical]
            .iter()
            .any(|dpi| !dpi.is_finite() || *dpi <= 0.0 || *dpi > 1_000_000.0)
        {
            return Err("This JPEG XR image has invalid resolution metadata".into());
        }
        return Ok((horizontal, vertical));
    }
    if crate::tiff_image::has_signature(bytes) {
        return crate::tiff_image::resolution(bytes).map_err(Into::into);
    }
    Ok((96.0, 96.0))
}

pub(crate) fn raster_input_limit(path: &Path) -> u64 {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        return crate::svg_image::MAX_SVG_BYTES as u64;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .and_then(crate::library::DocumentFormat::raster_for_extension)
        .map_or(MAX_IMAGE_BYTES, crate::library::DocumentFormat::max_bytes)
}

// Accept one bounded VP8L image only; extended metadata and animation remain
// unsupported. Inspect dimensions before invoking the isolated decoder.
fn simple_lossless_webp_dimensions(bytes: &[u8]) -> Result<(u32, u32, bool)> {
    const HEADER: usize = 20;
    const FRAME_HEADER: usize = 5;
    if bytes.len() as u64 > MAX_WEBP_BYTES {
        return Err("The WebP exceeds Reader's input size limit".into());
    }
    let header = bytes.get(..HEADER).ok_or("The WebP header is incomplete")?;
    if !header.starts_with(b"RIFF") || &header[8..16] != b"WEBPVP8L" {
        return Err("Reader requires one simple lossless WebP image".into());
    }
    let riff_size = u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap()));
    let chunk_size = u64::from(u32::from_le_bytes(header[16..20].try_into().unwrap()));
    let padding = chunk_size % 2;
    if riff_size + 8 != bytes.len() as u64
        || HEADER as u64 + chunk_size + padding != bytes.len() as u64
        || (padding != 0 && bytes.last() != Some(&0))
        || chunk_size < FRAME_HEADER as u64
    {
        return Err("The lossless WebP chunk is incomplete or ambiguous".into());
    }
    let frame = &bytes[HEADER..HEADER + FRAME_HEADER];
    let dimensions = u32::from_le_bytes(frame[1..5].try_into().unwrap());
    if frame[0] != 0x2f || dimensions >> 29 != 0 {
        return Err("The lossless WebP signature or version is unsupported".into());
    }
    let width = (dimensions & 0x3fff) + 1;
    let height = ((dimensions >> 14) & 0x3fff) + 1;
    let pixels = u64::from(width) * u64::from(height);
    if width > 2048 || height > 2048 || pixels > 1_048_576 {
        return Err("The lossless WebP exceeds Reader's decoded image limit".into());
    }
    Ok((width, height, dimensions & (1 << 28) != 0))
}

// Simple lossy WebP contains only RIFF/WEBP and one VP8 key-frame chunk.
// Check the raw VP8 dimensions before the decoder allocates its YUV planes.
fn simple_webp_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    const HEADER_BYTES: usize = 20;
    const FRAME_HEADER_BYTES: usize = 10;
    if bytes.len() as u64 > MAX_WEBP_BYTES {
        return Err("The WebP exceeds Reader's input size limit".into());
    }
    let header = bytes
        .get(..HEADER_BYTES)
        .ok_or("The WebP header is incomplete")?;
    if !header.starts_with(b"RIFF") || &header[8..16] != b"WEBPVP8 " {
        return Err("Reader supports simple lossy WebP with one VP8 image".into());
    }
    let riff_size = u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap()));
    let chunk_size = u64::from(u32::from_le_bytes(header[16..20].try_into().unwrap()));
    let padding = chunk_size % 2;
    if riff_size + 8 != bytes.len() as u64
        || HEADER_BYTES as u64 + chunk_size + padding != bytes.len() as u64
        || padding != 0 && bytes.last() != Some(&0)
        || chunk_size < FRAME_HEADER_BYTES as u64
    {
        return Err("Reader supports one complete VP8 chunk in a simple lossy WebP".into());
    }
    let frame = &bytes[HEADER_BYTES..HEADER_BYTES + FRAME_HEADER_BYTES];
    let tag = u32::from_le_bytes([frame[0], frame[1], frame[2], 0]);
    let version = (tag >> 1) & 7;
    let first_partition = u64::from(tag >> 5);
    if tag & 1 != 0
        || tag & 0x10 == 0
        || version > 3
        || frame[3..6] != [0x9d, 0x01, 0x2a]
        || first_partition == 0
        || first_partition > chunk_size - FRAME_HEADER_BYTES as u64
    {
        return Err("The WebP has an invalid or incomplete VP8 key frame".into());
    }
    let width = u32::from(u16::from_le_bytes([frame[6], frame[7]]) & 0x3fff);
    let height = u32::from(u16::from_le_bytes([frame[8], frame[9]]) & 0x3fff);
    let pixels = u64::from(width) * u64::from(height);
    if !image_dimensions_valid(width, height)
        || pixels > MAX_WEBP_PIXELS
        || pixels * 3 > MAX_DECODE_BYTES
    {
        return Err("The WebP exceeds Reader's decoded image limit".into());
    }
    Ok((width, height))
}

pub(crate) fn image_dimensions_valid(width: u32, height: u32) -> bool {
    (1..=MAX_IMAGE_SIDE).contains(&width)
        && (1..=MAX_IMAGE_SIDE).contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_IMAGE_PIXELS
}

fn grayscale(decoded: DynamicImage) -> image::GrayImage {
    if let DynamicImage::ImageLuma8(image) = decoded {
        return image;
    }
    let gray_alpha = decoded.into_luma_alpha8();
    image::GrayImage::from_fn(gray_alpha.width(), gray_alpha.height(), |x, y| {
        let [gray, alpha] = gray_alpha.get_pixel(x, y).0.map(u16::from);
        image::Luma([((gray * alpha + 255 * (255 - alpha) + 127) / 255) as u8])
    })
}

fn first_pixel(edge: f32, side: u32) -> usize {
    (edge - 0.5).ceil().clamp(0.0, side as f32) as usize
}

fn open_regular(path: &Path, max_bytes: u64) -> Result<(File, u64)> {
    if !fs::metadata(path)?.is_file() {
        return Err("Reader can only open regular image or comic files".into());
    }
    let file = File::open(path)?;
    let info = file.metadata()?;
    if !info.is_file() || info.len() > max_bytes {
        return Err("This image or comic exceeds Reader's file size limit".into());
    }
    Ok((file, info.len()))
}

fn read_image(reader: impl Read, size: u64) -> Result<Vec<u8>> {
    if !(1..=MAX_IMAGE_BYTES).contains(&size) {
        return Err("This image page exceeds Reader's input size limit or is empty".into());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    reader.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err("This image page's size changed or its data is incomplete".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use image::{GrayImage, Luma, Rgba, RgbaImage};
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    // cwebp 1.6.0, quality 90, encoded two 8×8 grayscale blocks from an original PPM.
    const SIMPLE_LOSSY_WEBP: &[u8] = &[
        0x52, 0x49, 0x46, 0x46, 0x28, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38,
        0x20, 0x1c, 0x00, 0x00, 0x00, 0x30, 0x01, 0x00, 0x9d, 0x01, 0x2a, 0x10, 0x00, 0x08, 0x00,
        0x00, 0xc0, 0x12, 0x25, 0xa4, 0x00, 0x03, 0x70, 0x00, 0xfe, 0xe7, 0xcf, 0xff, 0xff, 0xa6,
        0xea, 0x00, 0x00,
    ];

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(ext: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            Self(std::env::temp_dir().join(format!(
                "reader-comic-{}-{}.{ext}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            )))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn opens_static_svg_files_with_the_image_viewport_limits() {
        let fixture = Fixture::new("SVG");
        fs::write(&fixture.0, br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="20" height="20" fill="black"/></svg>"#).unwrap();
        let image = ImagePage::open(&fixture.0).unwrap();
        assert_eq!(image.page_size(), (40.0, 20.0));
        let fitted = image.fit(80, 40, 0).unwrap();
        assert_eq!(fitted[80 * 20 + 5], 0);
        assert_eq!(fitted[80 * 20 + 75], 255);
        fs::write(&fixture.0, br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><image href="file:///tmp/picture.png"/></svg>"#).unwrap();
        assert!(ImagePage::open(&fixture.0).is_err());
    }

    fn png(image: DynamicImage) -> Vec<u8> {
        let mut data = Cursor::new(Vec::new());
        image.write_to(&mut data, ImageFormat::Png).unwrap();
        data.into_inner()
    }

    fn ico_png(png: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; 22];
        bytes[2..4].copy_from_slice(&1_u16.to_le_bytes());
        bytes[4..6].copy_from_slice(&1_u16.to_le_bytes());
        bytes[6] = 2;
        bytes[7] = 2;
        bytes[10..12].copy_from_slice(&1_u16.to_le_bytes());
        bytes[12..14].copy_from_slice(&32_u16.to_le_bytes());
        bytes[14..18].copy_from_slice(&(png.len() as u32).to_le_bytes());
        bytes[18..22].copy_from_slice(&22_u32.to_le_bytes());
        bytes.extend_from_slice(png);
        bytes
    }

    fn comic(path: &Path, pages: &[(&str, &[u8])]) {
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        for &(name, data) in pages {
            writer
                .start_file(
                    name,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
                )
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    /// The bare codestream of a JPEG XR file: IFD tags 0xBCC0 (offset) and 0xBCC1 (length).
    fn jpeg_xr_codestream(container: &[u8]) -> &[u8] {
        let u16_at = |at: usize| u16::from_le_bytes([container[at], container[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes(container[at..at + 4].try_into().unwrap());
        let ifd = u32_at(4) as usize;
        let (mut offset, mut length) = (None, None);
        for entry in 0..usize::from(u16_at(ifd)) {
            let at = ifd + 2 + entry * 12;
            let value = if u16_at(at + 2) == 3 {
                u32::from(u16_at(at + 8))
            } else {
                u32_at(at + 8)
            } as usize;
            match u16_at(at) {
                0xBCC0 => offset = Some(value),
                0xBCC1 => length = Some(value),
                _ => {}
            }
        }
        let start = offset.expect("JPEG XR image offset");
        &container[start..start + length.expect("JPEG XR image byte count")]
    }

    fn jpeg_xr_container_with_transform(codestream: &[u8], transform: u32) -> Vec<u8> {
        let ifd_offset = 8u32;
        let image_offset = 8 + 2 + 3 * 12;
        let mut bytes = Vec::with_capacity(image_offset + codestream.len());
        bytes.extend_from_slice(b"II\xBC\x01");
        bytes.extend_from_slice(&ifd_offset.to_le_bytes());
        bytes.extend_from_slice(&3u16.to_le_bytes());
        for (tag, value) in [
            (0xBC02u16, transform),
            (0xBCC0u16, image_offset as u32),
            (0xBCC1u16, codestream.len() as u32),
        ] {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&4u16.to_le_bytes());
            bytes.extend_from_slice(&1u32.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(codestream);
        bytes
    }

    fn ustar_header(name: &str, prefix: &str, kind: u8, size: u64) -> [u8; TAR_BLOCK_BYTES] {
        let mut header = [0; TAR_BLOCK_BYTES];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        header[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[156] = kind;
        header[257..265].copy_from_slice(b"ustar\0\x30\x30");
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
        header[148..156].fill(b' ');
        let checksum: u32 = header.iter().map(|&byte| u32::from(byte)).sum();
        header[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
        header
    }

    fn tar_entry(archive: &mut Vec<u8>, name: &str, prefix: &str, kind: u8, bytes: &[u8]) {
        archive.extend(ustar_header(name, prefix, kind, bytes.len() as u64));
        archive.extend(bytes);
        archive.resize(archive.len().next_multiple_of(TAR_BLOCK_BYTES), 0);
    }

    fn tar_fixture(mut bytes: Vec<u8>) -> Fixture {
        bytes.resize(bytes.len() + 2 * TAR_BLOCK_BYTES, 0);
        let fixture = Fixture::new("CBT");
        fs::write(&fixture.0, bytes).unwrap();
        fixture
    }

    #[test]
    fn ustar_comic_indexes_natural_order_and_decodes_pages_by_offset() {
        let black = png(GrayImage::from_pixel(3, 2, Luma([0])).into());
        let white = png(GrayImage::from_pixel(3, 2, Luma([255])).into());
        let mut bytes = Vec::new();
        tar_entry(&mut bytes, "./", "", b'5', b"");
        tar_entry(&mut bytes, "./pages/", "", b'5', b"");
        tar_entry(&mut bytes, "10.png", "./pages", b'0', &white);
        tar_entry(&mut bytes, "./readme.txt", "", b'0', b"Comic fixture");
        tar_entry(&mut bytes, "./pages/2.PNG", "", 0, &black);
        let fixture = tar_fixture(bytes);
        let document = Comic::open(&fixture.0).unwrap();
        assert_eq!(document.page_count(), 2);
        assert_eq!(document.page_name(0), Some("pages/2.PNG"));
        assert_eq!(document.page_name(1), Some("pages/10.png"));
        assert_eq!(
            document.decode_page(1).unwrap().fit(3, 2, 0).unwrap(),
            [255; 6]
        );
        assert_eq!(
            document.decode_page(0).unwrap().fit(2, 3, 1).unwrap(),
            [0; 6]
        );
        assert!(document.decode_page(2).is_err());
        let mut changed = fs::OpenOptions::new()
            .append(true)
            .open(&fixture.0)
            .unwrap();
        changed.write_all(&[0; TAR_BLOCK_BYTES]).unwrap();
        assert!(document.decode_page(0).is_err());
    }

    // GNU TAR stores a long UTF-8 pathname in an L record immediately
    // preceding the regular page header. The truncated fallback can even end
    // inside a multibyte character, so only the L record is the real name.
    fn gnu_long_entry(archive: &mut Vec<u8>, name: &[u8], kind: u8, data: &[u8]) {
        let mut long = name.to_vec();
        long.push(0);
        tar_entry(archive, "././@LongLink", "", b'L', &long);
        let mut header = ustar_header("fallback.png", "", kind, data.len() as u64);
        header[..100].fill(0);
        let fallback_len = name.len().min(100);
        header[..fallback_len].copy_from_slice(&name[..fallback_len]);
        header[257..265].copy_from_slice(b"ustar  \0");
        header[148..156].fill(b' ');
        let checksum: u32 = header.iter().map(|&byte| u32::from(byte)).sum();
        header[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
        archive.extend(header);
        archive.extend(data);
        archive.resize(archive.len().next_multiple_of(TAR_BLOCK_BYTES), 0);
    }

    #[test]
    fn gnu_long_name_cbt_keeps_natural_order_and_reopens_page_offsets() {
        let prefix = format!("{}/{}/", "manga".repeat(12), "越".repeat(17));
        let name2 = format!("{prefix}2.png");
        let name10 = format!("{prefix}10.png");
        let black = png(GrayImage::from_pixel(2, 2, Luma([0])).into());
        let white = png(GrayImage::from_pixel(2, 2, Luma([255])).into());
        let mut bytes = Vec::new();
        gnu_long_entry(&mut bytes, name10.as_bytes(), b'0', &white);
        gnu_long_entry(&mut bytes, name2.as_bytes(), b'0', &black);
        let fixture = tar_fixture(bytes);
        let document = Comic::open(&fixture.0).unwrap();
        assert_eq!(document.page_count(), 2);
        assert_eq!(document.page_name(0), Some(name2.as_str()));
        assert_eq!(document.page_name(1), Some(name10.as_str()));
        assert_eq!(
            document.decode_page(0).unwrap().fit(2, 2, 0).unwrap(),
            [0; 4]
        );
        assert_eq!(
            document.decode_page(1).unwrap().fit(2, 2, 0).unwrap(),
            [255; 4]
        );
    }

    #[test]
    fn gnu_long_name_cbt_rejects_unsafe_missing_and_duplicate_paths() {
        for name in [
            "../outside.png",
            "/absolute.png",
            "pages/../outside.png",
            "pages/\n.png",
        ] {
            let mut bytes = Vec::new();
            gnu_long_entry(&mut bytes, name.as_bytes(), b'0', b"P5\n1 1\n255\n\0");
            assert!(Comic::open(&tar_fixture(bytes).0).is_err(), "{name:?}");
        }
        let mut bytes = Vec::new();
        gnu_long_entry(&mut bytes, b"pages/1.png", b'0', b"P5\n1 1\n255\n\0");
        tar_entry(&mut bytes, "pages/1.png", "", b'0', b"P5\n1 1\n255\n\0");
        assert!(Comic::open(&tar_fixture(bytes).0).is_err());
        let mut dangling = Vec::new();
        tar_entry(&mut dangling, "././@LongLink", "", b'L', b"page.png\0");
        assert!(Comic::open(&tar_fixture(dangling).0).is_err());
        let mut unterminated = Vec::new();
        tar_entry(&mut unterminated, "././@LongLink", "", b'L', b"page.png");
        tar_entry(&mut unterminated, "page.png", "", b'0', b"P5\n1 1\n255\n\0");
        assert!(Comic::open(&tar_fixture(unterminated).0).is_err());
        let mut links = Vec::new();
        gnu_long_entry(&mut links, b"pages/symlink.png", b'2', b"");
        assert!(Comic::open(&tar_fixture(links).0).is_err());
    }

    #[test]
    fn ustar_comic_rejects_traversal_extensions_and_duplicate_paths() {
        for (name, prefix, kind) in [
            ("../outside.png", "", b'0'),
            ("absolute.png", "/outside", b'0'),
            ("PaxHeader", "", b'x'),
            ("LongName", "", b'L'),
            ("Sparse", "", b'S'),
            ("link.png", "", b'2'),
        ] {
            let mut bytes = Vec::new();
            tar_entry(&mut bytes, name, prefix, kind, b"fixture");
            assert!(Comic::open(&tar_fixture(bytes).0).is_err(), "{name}");
        }
        let mut bytes = Vec::new();
        tar_entry(&mut bytes, "page.pgm", "", b'0', b"P5\n1 1\n255\n\0");
        tar_entry(&mut bytes, "./page.pgm", "", b'0', b"P5\n1 1\n255\n\0");
        assert!(Comic::open(&tar_fixture(bytes).0).is_err());
    }

    #[test]
    fn ustar_comic_checks_header_size_checksum_entry_count_and_empty_trailer() {
        let image = b"P5\n1 1\n255\n\0";
        let mut bytes = Vec::new();
        tar_entry(&mut bytes, "page.pgm", "", b'0', image);
        let mut corrupt = bytes.clone();
        corrupt[0] = b'X';
        assert!(Comic::open(&tar_fixture(corrupt).0).is_err());
        let invalid_size = ustar_header("page.pgm", "", b'0', 0o77777777777);
        assert!(Comic::open(&tar_fixture(invalid_size.to_vec()).0).is_err());
        assert!(tar_next_header(0, u64::MAX, MAX_COMIC_BYTES).is_err());
        let mut unexpected_tail = bytes.clone();
        unexpected_tail.extend([0; TAR_BLOCK_BYTES]);
        unexpected_tail.extend(ustar_header("extra.pgm", "", b'0', image.len() as u64));
        assert!(Comic::open(&tar_fixture(unexpected_tail).0).is_err());
        for index in 0..MAX_COMIC_MEMBERS {
            tar_entry(&mut bytes, &format!("dir{index}"), "", b'5', b"");
        }
        assert!(Comic::open(&tar_fixture(bytes).0).is_err());
    }

    fn gif_bytes(width: u16, height: u16, frames: &[gif::Frame<'_>]) -> Vec<u8> {
        let mut data = Vec::new();
        let mut encoder =
            gif::Encoder::new(&mut data, width, height, &[0, 0, 0, 255, 255, 255]).unwrap();
        for frame in frames {
            encoder.write_frame(frame).unwrap();
        }
        drop(encoder);
        data
    }

    #[test]
    fn simple_lossy_webp_renders_as_a_standalone_image_and_comic_page() {
        let fixture = Fixture::new("WEBP");
        fs::write(&fixture.0, SIMPLE_LOSSY_WEBP).unwrap();
        assert_eq!(
            bounded_raster_dimensions(SIMPLE_LOSSY_WEBP).unwrap(),
            (16, 8)
        );
        assert_eq!(
            crate::library::DocumentFormat::raster_for_extension("WebP"),
            Some(crate::library::DocumentFormat::WebP)
        );
        let page = ImagePage::open(&fixture.0).unwrap();
        assert_eq!(page.page_size(), (16.0, 8.0));
        let raster = page.fit(16, 8, 0).unwrap();
        assert!(raster[16 * 4 + 3] < 40);
        assert!(raster[16 * 4 + 12] > 190);

        let zip = Fixture::new("cbz");
        comic(&zip.0, &[("pages/1.WebP", SIMPLE_LOSSY_WEBP)]);
        let cbz = Comic::open(&zip.0).unwrap();
        assert_eq!(cbz.decode_page(0).unwrap().fit(16, 8, 0).unwrap(), raster);
        let mut bytes = Vec::new();
        tar_entry(&mut bytes, "pages/1.webp", "", b'0', SIMPLE_LOSSY_WEBP);
        let tar = tar_fixture(bytes);
        let cbt = Comic::open(&tar.0).unwrap();
        assert_eq!(cbt.decode_page(0).unwrap().fit(16, 8, 0).unwrap(), raster);
    }

    #[test]
    fn jpeg_xr_renders_as_a_standalone_image_and_comic_page() {
        const GRAY_LOSSLESS: &[u8] = include_bytes!("../tests/fixtures/jpeg-xr-gray-lossless.jxr");
        const RGB_LOSSLESS: &[u8] = include_bytes!("../tests/fixtures/jpeg-xr-rgb-lossless.jxr");
        const ALPHA_PLANAR: &[u8] = include_bytes!("../tests/fixtures/jpeg-xr-alpha-planar.jxr");

        for extension in ["JXR", "WDP", "HDP"] {
            assert_eq!(
                crate::library::DocumentFormat::raster_for_extension(extension),
                Some(crate::library::DocumentFormat::JpegXr)
            );
        }
        let standalone = Fixture::new("jxr");
        fs::write(&standalone.0, GRAY_LOSSLESS).unwrap();
        let page = ImagePage::open(&standalone.0).unwrap();
        assert_eq!(page.page_size(), (47.0, 39.0));
        let expected = page.fit(47, 39, 0).unwrap();
        for transform in 0..8 {
            let oriented =
                ImagePage::decode(&jpeg_xr_container_with_transform(
                    jpeg_xr_codestream(GRAY_LOSSLESS),
                    transform,
                ))
                    .unwrap();
            let expected_size = if transform < 4 {
                (47.0, 39.0)
            } else {
                (39.0, 47.0)
            };
            assert_eq!(oriented.page_size(), expected_size);
        }

        for bytes in [RGB_LOSSLESS, ALPHA_PLANAR] {
            let decoded = jpeg_xr::decode(bytes, &jpeg_xr::Limits::default()).unwrap();
            let expected_gray = match decoded.layout {
                jpeg_xr::Layout::Gray8 => decoded.data.clone(),
                jpeg_xr::Layout::Rgb8 => decoded
                    .data
                    .chunks_exact(3)
                    .map(|pixel| image::Rgb([pixel[0], pixel[1], pixel[2]]).to_luma().0[0])
                    .collect(),
                jpeg_xr::Layout::Rgba8 => decoded
                    .data
                    .chunks_exact(4)
                    .map(|pixel| {
                        let luma =
                            u32::from(image::Rgb([pixel[0], pixel[1], pixel[2]]).to_luma().0[0]);
                        let alpha = u32::from(pixel[3]);
                        if decoded.premultiplied {
                            ((luma + 255 * (255 - alpha) + 127) / 255) as u8
                        } else {
                            ((luma * alpha + 255 * (255 - alpha) + 127) / 255) as u8
                        }
                    })
                    .collect(),
            };
            let page = ImagePage::decode(bytes).unwrap();
            assert_eq!(
                page.page_size(),
                (decoded.width as f32, decoded.height as f32)
            );
            assert_eq!(page.gray, expected_gray);
        }

        let zip = Fixture::new("cbz");
        comic(&zip.0, &[("pages/1.WDP", GRAY_LOSSLESS)]);
        let cbz = Comic::open(&zip.0).unwrap();
        assert_eq!(
            cbz.decode_page(0).unwrap().fit(47, 39, 0).unwrap(),
            expected
        );

        let mut bytes = Vec::new();
        tar_entry(&mut bytes, "pages/1.HDP", "", b'0', GRAY_LOSSLESS);
        let tar = tar_fixture(bytes);
        let cbt = Comic::open(&tar.0).unwrap();
        assert_eq!(
            cbt.decode_page(0).unwrap().fit(47, 39, 0).unwrap(),
            expected
        );

        assert!(ImagePage::decode(b"II\xBC\x01").is_err());
    }

    #[test]
    fn tga_renders_as_a_standalone_image_and_comic_page() {
        const TGA: &[u8] = &[
            0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 24, 0, 0, 0, 0, 255, 255, 255,
        ];
        assert_eq!(
            crate::library::DocumentFormat::raster_for_extension("TGA"),
            Some(crate::library::DocumentFormat::Tga)
        );

        let standalone = Fixture::new("TGA");
        fs::write(&standalone.0, TGA).unwrap();
        let page = ImagePage::open(&standalone.0).unwrap();
        assert_eq!(page.page_size(), (2.0, 1.0));
        assert_eq!(page.gray, [0, 255]);

        let zip = Fixture::new("cbz");
        comic(&zip.0, &[("pages/1.tga", TGA)]);
        let cbz = Comic::open(&zip.0).unwrap();
        assert_eq!(cbz.decode_page(0).unwrap().gray, page.gray);

        let mut bytes = Vec::new();
        tar_entry(&mut bytes, "pages/1.tga", "", b'0', TGA);
        let tar = tar_fixture(bytes);
        let cbt = Comic::open(&tar.0).unwrap();
        assert_eq!(cbt.decode_page(0).unwrap().gray, page.gray);

        let converted = ImagePage::additional_raster_as_png(TGA, "page.tga")
            .unwrap()
            .unwrap();
        let epub_page = ImagePage::decode(&converted).unwrap();
        assert_eq!(epub_page.page_size(), page.page_size());
        assert_eq!(epub_page.gray, page.gray);
    }

    #[test]
    fn ico_qoi_and_farbfeld_render_as_standalone_images_and_comic_pages() {
        const FARBFELD: &[u8] = &[
            b'f', b'a', b'r', b'b', b'f', b'e', b'l', b'd', 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0,
            0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
        ];
        const QOI: &[u8] = &[
            b'q', b'o', b'i', b'f', 0, 0, 0, 2, 0, 0, 0, 1, 3, 0, 0xfe, 0, 0, 0, 0xfe, 255, 255,
            255, 0, 0, 0, 0, 0, 0, 0, 1,
        ];
        let icon_png = png(DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            2,
            2,
            Rgba([255, 255, 255, 255]),
        )));
        let ico = ico_png(&icon_png);
        for (extension, expected) in [
            ("ICO", crate::library::DocumentFormat::Ico),
            ("QOI", crate::library::DocumentFormat::Qoi),
            ("FF", crate::library::DocumentFormat::Farbfeld),
        ] {
            assert_eq!(
                crate::library::DocumentFormat::raster_for_extension(extension),
                Some(expected)
            );
        }

        let icon_file = Fixture::new("ico");
        fs::write(&icon_file.0, &ico).unwrap();
        let icon_page = ImagePage::open(&icon_file.0).unwrap();
        assert_eq!(icon_page.page_size(), (2.0, 2.0));
        assert_eq!(icon_page.gray, [255; 4]);

        let qoi_file = Fixture::new("QOI");
        fs::write(&qoi_file.0, QOI).unwrap();
        let qoi_page = ImagePage::open(&qoi_file.0).unwrap();
        assert_eq!(qoi_page.page_size(), (2.0, 1.0));
        assert_eq!(qoi_page.gray, [0, 255]);
        assert_eq!(ImagePage::decode(QOI).unwrap().gray, qoi_page.gray);

        let farbfeld_file = Fixture::new("FF");
        fs::write(&farbfeld_file.0, FARBFELD).unwrap();
        let farbfeld_page = ImagePage::open(&farbfeld_file.0).unwrap();
        assert_eq!(farbfeld_page.page_size(), (2.0, 1.0));
        assert_eq!(farbfeld_page.gray, [0, 255]);
        assert_eq!(
            ImagePage::decode(FARBFELD).unwrap().gray,
            farbfeld_page.gray
        );

        let zip = Fixture::new("cbz");
        comic(
            &zip.0,
            &[
                ("pages/1.ico", &ico),
                ("pages/2.qoi", QOI),
                ("pages/3.ff", FARBFELD),
            ],
        );
        let cbz = Comic::open(&zip.0).unwrap();
        assert_eq!(cbz.page_count(), 3);
        assert_eq!(cbz.decode_page(0).unwrap().gray, icon_page.gray);
        assert_eq!(cbz.decode_page(1).unwrap().gray, qoi_page.gray);
        assert_eq!(cbz.decode_page(2).unwrap().gray, farbfeld_page.gray);

        let mut bytes = Vec::new();
        tar_entry(&mut bytes, "pages/1.ico", "", b'0', &ico);
        tar_entry(&mut bytes, "pages/2.qoi", "", b'0', QOI);
        tar_entry(&mut bytes, "pages/3.ff", "", b'0', FARBFELD);
        let tar = tar_fixture(bytes);
        let cbt = Comic::open(&tar.0).unwrap();
        assert_eq!(cbt.page_count(), 3);
        assert_eq!(cbt.decode_page(0).unwrap().gray, icon_page.gray);
        assert_eq!(cbt.decode_page(1).unwrap().gray, qoi_page.gray);
        assert_eq!(cbt.decode_page(2).unwrap().gray, farbfeld_page.gray);

        assert!(ImagePage::decode_named(b"\0\0\x01\0\x01\0", Path::new("broken.ico")).is_err());
        assert!(ImagePage::decode_named(b"qoif", Path::new("broken.qoi")).is_err());
        assert!(ImagePage::decode_named(b"farbfeld", Path::new("broken.ff")).is_err());
        assert!(ImagePage::decode_named(&FARBFELD[..24], Path::new("truncated.ff")).is_err());
        let mut oversized_qoi = QOI.to_vec();
        oversized_qoi[4..8].copy_from_slice(&5000_u32.to_be_bytes());
        assert!(ImagePage::decode_named(&oversized_qoi, Path::new("oversized.qoi")).is_err());
        let mut oversized_farbfeld = FARBFELD.to_vec();
        oversized_farbfeld[8..12].copy_from_slice(&5000_u32.to_be_bytes());
        assert!(ImagePage::decode_named(&oversized_farbfeld, Path::new("oversized.ff")).is_err());
    }

    #[test]
    fn webp_preflight_rejects_extended_or_inconsistent_riff_chunks() {
        for chunk in [b"VP8X", b"VP8L", b"ALPH", b"ANIM"] {
            let mut unsupported = SIMPLE_LOSSY_WEBP.to_vec();
            unsupported[12..16].copy_from_slice(chunk);
            assert!(ImagePage::decode(&unsupported).is_err());
        }
        assert!(simple_webp_dimensions(&SIMPLE_LOSSY_WEBP[..SIMPLE_LOSSY_WEBP.len() - 1]).is_err());
        let mut additional = SIMPLE_LOSSY_WEBP.to_vec();
        additional[4..8].copy_from_slice(&48_u32.to_le_bytes());
        additional.extend(b"EXIF\0\0\0\0");
        assert!(simple_webp_dimensions(&additional).is_err());

        let mut odd = SIMPLE_LOSSY_WEBP.to_vec();
        odd[4..8].copy_from_slice(&42_u32.to_le_bytes());
        odd[16..20].copy_from_slice(&29_u32.to_le_bytes());
        odd.extend([0, 0]);
        assert_eq!(simple_webp_dimensions(&odd).unwrap(), (16, 8));
        odd[49] = 1;
        assert!(simple_webp_dimensions(&odd).is_err());
    }

    #[test]
    fn webp_preflight_checks_keyframe_partitions_dimensions_and_file_cap() {
        for (width, height) in [(0_u16, 16_u16), (4097, 16), (4096, 2048)] {
            let mut oversized = SIMPLE_LOSSY_WEBP.to_vec();
            oversized[26..28].copy_from_slice(&width.to_le_bytes());
            oversized[28..30].copy_from_slice(&height.to_le_bytes());
            assert!(simple_webp_dimensions(&oversized).is_err());
        }
        let mut malformed = SIMPLE_LOSSY_WEBP.to_vec();
        malformed[20] |= 1;
        assert!(simple_webp_dimensions(&malformed).is_err());
        let tag = (1000_u32 << 5) | 0x10;
        malformed[20..23].copy_from_slice(&tag.to_le_bytes()[..3]);
        assert!(simple_webp_dimensions(&malformed).is_err());
        malformed[20..23].copy_from_slice(&SIMPLE_LOSSY_WEBP[20..23]);
        malformed[23] ^= 1;
        assert!(simple_webp_dimensions(&malformed).is_err());

        let fixture = Fixture::new("webp");
        File::create(&fixture.0)
            .unwrap()
            .set_len(MAX_WEBP_BYTES + 1)
            .unwrap();
        assert!(
            ImagePage::open(&fixture.0)
                .err()
                .unwrap()
                .to_string()
                .contains("file size limit")
        );
    }

    #[test]
    fn uses_only_the_gif_first_frame_with_local_palette_and_transparency() {
        let mut first =
            gif::Frame::from_palette_pixels(2, 1, [1, 0], [255, 0, 0, 0, 0, 0], Some(0));
        first.left = 1;
        first.top = 1;
        let second = gif::Frame::from_indexed_pixels(3, 2, [0; 6], None);
        let bytes = gif_bytes(3, 2, &[first, second]);
        let fixture = Fixture::new("gif");
        fs::write(&fixture.0, bytes).unwrap();
        let page = ImagePage::open(&fixture.0).unwrap();
        assert_eq!(page.page_size(), (3.0, 2.0));
        assert_eq!(page.fit(3, 2, 0).unwrap(), [255, 255, 255, 255, 0, 255]);
    }

    #[test]
    fn rejects_gif_oversized_canvas_and_frames_outside_it() {
        let pixel = gif::Frame::from_indexed_pixels(1, 1, [0], None);
        for (width, height) in [(4097, 1), (3000, 3000), (0, 1)] {
            assert!(
                ImagePage::decode(&gif_bytes(width, height, std::slice::from_ref(&pixel))).is_err()
            );
        }
        let mut outside = pixel;
        outside.left = 2;
        assert!(ImagePage::decode(&gif_bytes(2, 1, &[outside])).is_err());
        assert!(ImagePage::decode(&gif_bytes(2, 1, &[])).is_err());
    }

    #[test]
    fn decodes_bmp_and_portable_anymaps_standalone_and_in_cbz() {
        let mut bmp = Cursor::new(Vec::new());
        DynamicImage::ImageLuma8(GrayImage::from_raw(2, 1, vec![0, 255]).unwrap())
            .write_to(&mut bmp, ImageFormat::Bmp)
            .unwrap();
        let first = gif::Frame::from_indexed_pixels(2, 1, [0, 1], None);
        let gif = gif_bytes(2, 1, &[first]);
        let pages: &[(&str, &[u8])] = &[
            ("1.BMP", bmp.get_ref()),
            ("2.PBM", b"P1\n2 1\n1 0\n"),
            ("3.PGM", b"P5\n2 1\n255\n\x00\xff"),
            ("4.PPM", b"P3\n2 1\n255\n0 0 0 255 255 255\n"),
            ("5.PAM", b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n\x00\x00\x00\xff\x00\x00\x00\x00"),
            ("6.PNM", b"P2\n2 1\n255\n0 255\n"),
            ("7.GIF", &gif),
        ];
        for (_, data) in pages {
            assert_eq!(
                ImagePage::decode(data).unwrap().fit(2, 1, 0).unwrap(),
                [0, 255]
            );
        }
        let fixture = Fixture::new("cbz");
        comic(&fixture.0, pages);
        let document = Comic::open(&fixture.0).unwrap();
        assert_eq!(document.page_count(), pages.len());
        for index in 0..pages.len() {
            assert_eq!(
                document.decode_page(index).unwrap().fit(2, 1, 0).unwrap(),
                [0, 255]
            );
        }
        assert!(ImagePage::decode(b"P5\n4097 1\n255\n\x00").is_err());
    }

    #[test]
    fn sorts_numbered_pages_and_skips_unsafe_or_nonimage_entries() {
        let fixture = Fixture::new("cbz");
        let black = png(GrayImage::from_pixel(2, 2, Luma([0])).into());
        let white = png(GrayImage::from_pixel(2, 2, Luma([255])).into());
        comic(
            &fixture.0,
            &[
                ("pages/10.png", &white),
                ("README.txt", b"Fixture"),
                ("pages/2.png", &white),
                ("__MACOSX/0.png", &white),
                ("pages/1.PNG", &black),
                ("../outside.png", &white),
            ],
        );
        let document = Comic::open(&fixture.0).unwrap();
        assert_eq!(document.page_count(), 3);
        assert_eq!(document.page_name(0), Some("pages/1.PNG"));
        assert_eq!(document.page_name(1), Some("pages/2.png"));
        assert_eq!(document.page_name(2), Some("pages/10.png"));
        assert_eq!(
            document.decode_page(0).unwrap().fit(4, 4, 0).unwrap(),
            vec![0; 16]
        );
        assert!(document.decode_page(3).is_err());
        comic(
            &fixture.0,
            &[
                ("pages/10.png", &white),
                ("pages/2.png", &white),
                ("pages/1.PNG", &white),
            ],
        );
        assert!(document.decode_page(0).is_err());
    }

    #[test]
    fn renders_alpha_pan_and_quarter_turns_in_a_bounded_view() {
        let fixture = Fixture::new("png");
        let image = RgbaImage::from_fn(2, 2, |x, y| {
            if x == 0 && y == 0 {
                Rgba([0, 0, 0, 255])
            } else if x == 1 && y == 0 {
                Rgba([30, 30, 30, 0])
            } else {
                Rgba([0, 0, 0, 128])
            }
        });
        fs::write(&fixture.0, png(image.into())).unwrap();
        let page = ImagePage::open(&fixture.0).unwrap();
        assert_eq!(page.page_size(), (2.0, 2.0));
        assert_eq!(page.fit(2, 2, 0).unwrap(), [0, 255, 127, 127]);
        assert_eq!(page.fit(2, 2, 1).unwrap(), [127, 0, 127, 255]);
        let view = RenderRequest {
            width: 2,
            height: 2,
            scale: 1.0,
            x: 1.0,
            y: 0.0,
            turns: 0,
        };
        assert_eq!(page.render(view).unwrap(), [255, 0, 255, 127]);
        assert!(
            page.render(RenderRequest {
                width: 4096,
                ..view
            })
            .is_err()
        );
    }

    #[test]
    fn opens_jpeg_with_exif_orientation_and_rejects_oversized_images() {
        let fixture = Fixture::new("jpg");
        let pixels = GrayImage::from_pixel(3, 2, Luma([40]));
        let mut jpeg = Cursor::new(Vec::new());
        DynamicImage::ImageLuma8(pixels)
            .write_to(&mut jpeg, ImageFormat::Jpeg)
            .unwrap();
        let mut bytes = jpeg.into_inner();
        let exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut segment = vec![0xff, 0xe1];
        segment.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        segment.extend_from_slice(exif);
        bytes.splice(2..2, segment);
        fs::write(&fixture.0, bytes).unwrap();
        assert_eq!(ImagePage::open(&fixture.0).unwrap().page_size(), (2.0, 3.0));

        let fixture = Fixture::new("png");
        let wide = GrayImage::from_pixel(MAX_IMAGE_SIDE + 1, 1, Luma([0]));
        fs::write(&fixture.0, png(wide.into())).unwrap();
        assert!(ImagePage::open(&fixture.0).is_err());
    }
}
