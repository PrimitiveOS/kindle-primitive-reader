//! User-provided fonts in the Reader data directory.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use primitive_app::with_storage;
use skrifa::{FontRef, MetadataProvider, string::StringId};

const MAX_FONT_BYTES: u64 = 12 * 1024 * 1024;
const MAX_FONT_ENTRIES: usize = 256;
const MAX_FONT_DEPTH: usize = 8;
const MAX_COLLECTION_FACES: u32 = 256;
const MAX_EXTRACTED_FACE_BYTES: usize = 64 * 1024 * 1024;
const FACE_MARKER: &str = "#face=";

/// Stable identifier used by saved gesture and multiswipe font arguments.
/// The input is a validated relative font reference, including a TTC face index.
pub(crate) fn dispatcher_binding_id(reference: &str) -> u64 {
    reference.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

/// Validate a stored relative name without inspecting the filesystem. This is
/// shared with document-default/profile validation for fonts not installed yet.
pub(crate) fn valid_name(name: &str) -> bool {
    let path = Path::new(name);
    !name.is_empty()
        && name.len() <= 255
        && !name.chars().any(|c| c.is_control() || c == '\\')
        && !name.contains(FACE_MARKER)
        && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && path.components().count() <= MAX_FONT_DEPTH
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("ttf")
                    || ext.eq_ignore_ascii_case("otf")
                    || ext.eq_ignore_ascii_case("ttc")
            })
}

/// Validate a saved chooser selection, including a specific TTC face.
pub(crate) fn valid_reference(reference: &str) -> bool {
    split_reference(reference).is_some_and(|(name, _)| valid_name(name))
}

/// Parse a chooser identity. TTC selections persist as `relative/path.ttc#face=N`;
/// ordinary TTF/OTF selections keep their historical relative path unchanged.
fn split_reference(reference: &str) -> Option<(&str, Option<u32>)> {
    if let Some((name, index)) = reference.rsplit_once(FACE_MARKER) {
        let index = index.parse::<u32>().ok()?;
        if !name
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("ttc"))
        {
            return None;
        }
        Some((name, Some(index)))
    } else if reference.contains(FACE_MARKER) {
        None
    } else {
        Some((reference, None))
    }
}

pub(crate) fn face_index(reference: &str) -> Option<u32> {
    split_reference(reference)?.1
}

pub(crate) fn display_name(directory: &Path, reference: &str) -> Option<String> {
    let path = resolve(directory, reference).ok()?;
    let bytes = with_storage(|| fs::read(path)).ok()?;
    let index = face_index(reference).unwrap_or(0);
    let face = FontRef::from_index(&bytes, index).ok()?;
    face.localized_strings(StringId::FULL_NAME)
        .english_or_first()
        .map(|name| {
            name.to_string()
                .chars()
                .filter(|ch| !ch.is_control())
                .take(128)
                .collect::<String>()
        })
        .filter(|name| !name.trim().is_empty())
}

pub(crate) fn label(directory: &Path, reference: &str) -> String {
    display_name(directory, reference).unwrap_or_else(|| reference.to_owned())
}

/// Let renderers that accept only a path preview the exact selected TTC face.
/// The temporary single-face file is removed on every return path.
pub(crate) fn with_render_file<T>(
    directory: &Path,
    reference: &str,
    render: impl FnOnce(&Path) -> T,
) -> io::Result<T> {
    let path = resolve(directory, reference)?;
    let Some(index) = face_index(reference) else {
        return Ok(render(&path));
    };
    let bytes = with_storage(|| fs::read(&path))?;
    let face = extract_collection_face(&bytes, index)?;
    let key = reference
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        });
    let preview_path = std::env::temp_dir().join(format!(
        "primitiveos-reader-face-{}-{key:016x}.otf",
        std::process::id()
    ));
    let mut file = with_storage(|| {
        match fs::remove_file(&preview_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&preview_path)
    })?;
    let cleanup = TemporaryFile(preview_path.clone());
    with_storage(|| file.write_all(&face))?;
    drop(file);
    let result = render(&preview_path);
    drop(cleanup);
    Ok(result)
}

struct TemporaryFile(PathBuf);

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = with_storage(|| fs::remove_file(&self.0));
    }
}

/// Extract one face from a TrueType/OpenType collection as a standalone SFNT.
/// Fontique otherwise merges TTC faces that share a family name, which makes a
/// user's `#face=N` choice ambiguous once the face is registered for shaping.
pub(crate) fn extract_collection_face(bytes: &[u8], face_index: u32) -> io::Result<Vec<u8>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid font collection face");
    if bytes.get(..4) != Some(b"ttcf") {
        return Err(invalid());
    }
    let collection_version = be_u32(bytes, 4).ok_or_else(invalid)?;
    if !matches!(collection_version, 0x0001_0000 | 0x0002_0000) {
        return Err(invalid());
    }
    let face_count = be_u32(bytes, 8).ok_or_else(invalid)?;
    if face_index >= face_count || face_count > MAX_COLLECTION_FACES {
        return Err(invalid());
    }
    let offsets_start = 12_usize;
    let offsets_end = offsets_start
        .checked_add((face_count as usize).checked_mul(4).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if offsets_end > bytes.len() {
        return Err(invalid());
    }
    let sfnt_offset = be_u32(bytes, offsets_start + face_index as usize * 4)
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or_else(invalid)?;
    let scaler = be_u32(bytes, sfnt_offset).ok_or_else(invalid)?;
    if !matches!(
        scaler,
        0x0001_0000 | 0x4f54_544f | 0x7472_7565 | 0x7479_7031
    ) {
        return Err(invalid());
    }
    let table_count_offset = sfnt_offset.checked_add(4).ok_or_else(invalid)?;
    let table_count = be_u16(bytes, table_count_offset).ok_or_else(invalid)? as usize;
    if table_count == 0 || table_count > 4095 {
        return Err(invalid());
    }
    let source_records = sfnt_offset.checked_add(12).ok_or_else(invalid)?;
    let source_records_end = source_records
        .checked_add(table_count.checked_mul(16).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if source_records_end > bytes.len() {
        return Err(invalid());
    }

    let header_len = 12_usize
        .checked_add(table_count.checked_mul(16).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if header_len > MAX_EXTRACTED_FACE_BYTES {
        return Err(invalid());
    }
    let mut extracted = vec![0_u8; header_len];
    extracted[..4].copy_from_slice(&scaler.to_be_bytes());
    extracted[4..6].copy_from_slice(&(table_count as u16).to_be_bytes());
    let largest_power = 1_usize << (usize::BITS - 1 - table_count.leading_zeros());
    extracted[6..8].copy_from_slice(&((largest_power * 16) as u16).to_be_bytes());
    let entry_selector = usize::BITS - 1 - table_count.leading_zeros();
    extracted[8..10].copy_from_slice(&(entry_selector as u16).to_be_bytes());
    extracted[10..12]
        .copy_from_slice(&((table_count * 16 - largest_power * 16) as u16).to_be_bytes());

    let mut head_adjustment = None;
    for index in 0..table_count {
        let source_record = source_records + index * 16;
        let destination_record = 12 + index * 16;
        let tag = bytes[source_record..source_record + 4].to_vec();
        let checksum = be_u32(bytes, source_record + 4).ok_or_else(invalid)?;
        let source_offset = be_u32(bytes, source_record + 8)
            .and_then(|offset| usize::try_from(offset).ok())
            .ok_or_else(invalid)?;
        let table_len = be_u32(bytes, source_record + 12)
            .and_then(|len| usize::try_from(len).ok())
            .ok_or_else(invalid)?;
        let source_end = source_offset.checked_add(table_len).ok_or_else(invalid)?;
        if source_end > bytes.len() {
            return Err(invalid());
        }
        while extracted.len() % 4 != 0 {
            extracted.push(0);
        }
        let destination_offset = extracted.len();
        let destination_end = destination_offset
            .checked_add(table_len)
            .filter(|end| *end <= MAX_EXTRACTED_FACE_BYTES)
            .ok_or_else(invalid)?;
        extracted.extend_from_slice(&bytes[source_offset..source_end]);
        extracted[destination_record..destination_record + 4].copy_from_slice(&tag);
        extracted[destination_record + 4..destination_record + 8]
            .copy_from_slice(&checksum.to_be_bytes());
        extracted[destination_record + 8..destination_record + 12]
            .copy_from_slice(&(destination_offset as u32).to_be_bytes());
        extracted[destination_record + 12..destination_record + 16]
            .copy_from_slice(&(table_len as u32).to_be_bytes());
        if tag == b"head" && table_len >= 12 {
            head_adjustment = Some(destination_offset + 8);
        }
        debug_assert_eq!(extracted.len(), destination_end);
    }

    if let Some(adjustment) = head_adjustment {
        extracted[adjustment..adjustment + 4].fill(0);
        let head_record = (0..table_count)
            .map(|index| 12 + index * 16)
            .find(|record| &extracted[*record..*record + 4] == b"head")
            .ok_or_else(invalid)?;
        let head_offset = be_u32(&extracted, head_record + 8)
            .and_then(|offset| usize::try_from(offset).ok())
            .ok_or_else(invalid)?;
        let head_len = be_u32(&extracted, head_record + 12)
            .and_then(|len| usize::try_from(len).ok())
            .ok_or_else(invalid)?;
        let checksum = table_checksum(&extracted[head_offset..head_offset + head_len]);
        extracted[head_record + 4..head_record + 8].copy_from_slice(&checksum.to_be_bytes());
        let adjustment_value = 0xb1b0_afba_u32.wrapping_sub(table_checksum(&extracted));
        extracted[adjustment..adjustment + 4].copy_from_slice(&adjustment_value.to_be_bytes());
    }
    Ok(extracted)
}

fn be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn table_checksum(bytes: &[u8]) -> u32 {
    bytes
        .chunks(4)
        .map(|chunk| {
            let mut word = [0_u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            u32::from_be_bytes(word)
        })
        .fold(0_u32, u32::wrapping_add)
}

#[cfg(test)]
pub(crate) fn test_collection(fonts: &[Vec<u8>]) -> Vec<u8> {
    let header_len = 12 + fonts.len() * 4;
    let mut collection = Vec::with_capacity(
        header_len + fonts.iter().map(Vec::len).sum::<usize>() + fonts.len() * 4,
    );
    collection.extend_from_slice(b"ttcf");
    collection.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
    collection.extend_from_slice(&(fonts.len() as u32).to_be_bytes());
    collection.resize(header_len, 0);

    for (face, font) in fonts.iter().enumerate() {
        while collection.len() % 4 != 0 {
            collection.push(0);
        }
        let base = collection.len();
        let offset_position = 12 + face * 4;
        collection[offset_position..offset_position + 4]
            .copy_from_slice(&(base as u32).to_be_bytes());
        collection.extend_from_slice(font);

        let table_count = u16::from_be_bytes([font[4], font[5]]) as usize;
        for table in 0..table_count {
            let record = base + 12 + table * 16;
            let offset =
                u32::from_be_bytes(collection[record + 8..record + 12].try_into().unwrap());
            collection[record + 8..record + 12]
                .copy_from_slice(&(offset + base as u32).to_be_bytes());
        }
    }
    collection
}

pub(crate) fn available(directory: &Path) -> io::Result<Vec<String>> {
    with_storage(|| {
        match fs::symlink_metadata(directory) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Ok(Vec::new()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        }
        let mut pending = vec![PathBuf::new()];
        let mut visited = 0usize;
        let mut fonts = Vec::new();
        while let Some(relative) = pending.pop() {
            if visited >= MAX_FONT_ENTRIES {
                break;
            }
            // Check every ancestor again before descending; never deliberately
            // traverse a link introduced since it was discovered.
            let mut checked = directory.to_owned();
            let mut safe = fs::symlink_metadata(&checked).is_ok_and(|m| m.is_dir());
            for component in relative.components() {
                checked.push(component.as_os_str());
                if !fs::symlink_metadata(&checked).is_ok_and(|m| m.is_dir()) {
                    safe = false;
                    break;
                }
            }
            if !safe {
                continue;
            }
            let entries = match fs::read_dir(&checked) {
                Ok(entries) => entries,
                Err(error) if relative.as_os_str().is_empty() => return Err(error),
                Err(_) => continue,
            };
            let mut entries = entries
                .take(MAX_FONT_ENTRIES - visited)
                .filter_map(Result::ok)
                .collect::<Vec<_>>();
            entries.sort_unstable_by_key(|entry| entry.file_name());
            let mut children = Vec::new();
            for entry in entries {
                visited += 1;
                let path = relative.join(entry.file_name());
                let Some(name) = path.to_str() else { continue };
                if name.len() > 255 || name.chars().any(|c| c.is_control() || c == '\\') {
                    continue;
                }
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() && path.components().count() < MAX_FONT_DEPTH {
                    children.push(path);
                } else if kind.is_file() && valid_name(name) && font_file(directory, name).is_ok() {
                    if name
                        .rsplit_once('.')
                        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("ttc"))
                    {
                        let path = directory.join(&path);
                        let faces = fs::read(&path)
                            .ok()
                            .map(|bytes| {
                                (0..MAX_COLLECTION_FACES)
                                    .take_while(|index| FontRef::from_index(&bytes, *index).is_ok())
                                    .map(|index| format!("{name}{FACE_MARKER}{index}"))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        if faces.is_empty() {
                            // Keep malformed files visible so the chooser can report that
                            // their preview is unavailable, as it does for TTF and OTF.
                            fonts.push(name.to_owned());
                        } else {
                            fonts.extend(faces);
                        }
                    } else {
                        fonts.push(name.to_owned());
                    }
                }
            }
            pending.extend(children.into_iter().rev());
        }
        fonts.sort_unstable_by(|a, b| {
            let (a_name, a_face) = split_reference(a).unwrap_or((a, None));
            let (b_name, b_face) = split_reference(b).unwrap_or((b, None));
            a_name
                .to_lowercase()
                .cmp(&b_name.to_lowercase())
                .then_with(|| a_face.cmp(&b_face))
                .then_with(|| a.cmp(b))
        });
        Ok(fonts)
    })
}

/// Installed faces KOReader permits for its generic monospace role.
/// TTC collections are listed by face above, so each selected face is checked
/// independently. The same collection bytes are reused across sibling faces.
pub(crate) fn available_monospace(directory: &Path) -> io::Result<Vec<String>> {
    use skrifa::{instance::Size, metrics::Metrics};

    let mut bytes_by_file = HashMap::<String, Option<Vec<u8>>>::new();
    let mut monospace = Vec::new();
    for reference in available(directory)? {
        let Some((filename, face_index)) = split_reference(&reference) else {
            continue;
        };
        if !bytes_by_file.contains_key(filename) {
            let bytes = font_file(directory, filename)
                .and_then(|path| with_storage(|| fs::read(path)))
                .ok();
            bytes_by_file.insert(filename.to_owned(), bytes);
        }
        let Some(Some(bytes)) = bytes_by_file.get(filename) else {
            continue;
        };
        let Some(face) = FontRef::from_index(bytes, face_index.unwrap_or(0)).ok() else {
            continue;
        };
        let location = face.axes().location(std::iter::empty::<(&str, f32)>());
        if Metrics::new(&face, Size::new(1000.0), &location).is_monospace {
            monospace.push(reference);
        }
    }
    Ok(monospace)
}

pub(crate) fn resolve(directory: &Path, name: &str) -> io::Result<PathBuf> {
    let (file, face) = split_reference(name).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Invalid font face selection")
    })?;
    let path = with_storage(|| font_file(directory, file))?;
    if let Some(index) = face {
        with_storage(|| {
            let bytes = fs::read(&path)?;
            FontRef::from_index(&bytes, index).map_err(io::Error::other)?;
            Ok::<_, io::Error>(())
        })?;
    }
    Ok(path)
}

fn font_file(directory: &Path, name: &str) -> io::Result<PathBuf> {
    if !valid_name(name) || !fs::symlink_metadata(directory)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose a TTF, OTF or TTC inside Reader's font folder",
        ));
    }
    let mut path = directory.to_owned();
    let components = Path::new(name).components().collect::<Vec<_>>();
    for (index, part) in components.iter().enumerate() {
        path.push(part.as_os_str());
        let metadata = fs::symlink_metadata(&path)?;
        if index + 1 < components.len() {
            if !metadata.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "A font folder is unavailable",
                ));
            }
        } else if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_FONT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Reader's font must be a regular file up to 12 MB",
            ));
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "reader-font-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn relative_names_reject_escape_and_allow_nested_faces() {
        for name in ["Book.ttf", "Serif/Family/Book.OTF", "one/Two.TTC"] {
            assert!(valid_name(name), "{name}");
        }
        assert_eq!(
            split_reference("one/Two.TTC#face=17"),
            Some(("one/Two.TTC", Some(17)))
        );
        assert!(valid_reference("one/Two.TTC#face=17"));
        assert!(!valid_reference("../Two.TTC#face=17"));
        assert!(!valid_reference("one/Two.ttf#face=17"));
        assert!(!valid_reference("one/Two.TTC#face=bad"));
        assert_eq!(split_reference("Book.ttf#face=1"), None);
        assert_eq!(split_reference("Book.ttc#face=bad"), None);
        for name in [
            "",
            "/Book.ttf",
            "../Book.ttf",
            "x/../Book.ttf",
            "x/./Book.ttf",
            "x//Book.ttf",
            "x\\Book.ttf",
            "x/",
            "Book.txt",
            "a/b/c/d/e/f/g/h/Book.ttf",
        ] {
            assert!(!valid_name(name), "{name}");
        }
    }

    #[test]
    fn discovers_and_resolves_bounded_nested_regular_files() {
        let root = TempDir::new();
        fs::create_dir_all(root.0.join("Families/Serif")).unwrap();
        fs::write(root.0.join("Root.ttf"), b"font").unwrap();
        fs::write(root.0.join("Families/Serif/Book.TTC"), b"font").unwrap();
        fs::write(root.0.join("Families/Empty.ttf"), b"").unwrap();
        assert_eq!(
            available(&root.0).unwrap(),
            vec!["Families/Serif/Book.TTC", "Root.ttf"]
        );
        assert_eq!(
            resolve(&root.0, "Families/Serif/Book.TTC").unwrap(),
            root.0.join("Families/Serif/Book.TTC")
        );
        assert!(resolve(&root.0, "Families/Empty.ttf").is_err());
        assert!(resolve(&root.0, "../Root.ttf").is_err());
    }

    #[test]
    fn ttc_choices_name_and_resolve_each_collection_face() {
        let root = TempDir::new();
        let regular = fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
        let bold = fs::read(crate::test_fixture("fonts/NotoSans-Bold.ttf")).unwrap();
        fs::write(
            root.0.join("Collection.ttc"),
            test_collection(&[regular, bold]),
        )
        .unwrap();

        let choices = available(&root.0).unwrap();
        assert_eq!(choices, ["Collection.ttc#face=0", "Collection.ttc#face=1"]);
        assert_eq!(face_index(&choices[0]), Some(0));
        assert_eq!(face_index(&choices[1]), Some(1));
        assert_eq!(
            resolve(&root.0, &choices[1]).unwrap(),
            root.0.join("Collection.ttc")
        );
        let first = display_name(&root.0, &choices[0]).unwrap();
        let second = display_name(&root.0, &choices[1]).unwrap();
        assert_ne!(first, second);
        assert!(resolve(&root.0, "Collection.ttc#face=2").is_err());
    }

    #[test]
    fn monospace_choices_include_only_fixed_pitch_faces_from_fonts_and_collections() {
        let root = TempDir::new();
        let proportional = fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
        let fixed_pitch = fs::read(crate::test_fixture("fonts/DroidSansMono.ttf")).unwrap();
        fs::write(root.0.join("Proportional.ttf"), &proportional).unwrap();
        fs::write(root.0.join("DroidSansMono.ttf"), &fixed_pitch).unwrap();
        fs::write(
            root.0.join("Mixed.ttc"),
            test_collection(&[proportional, fixed_pitch]),
        )
        .unwrap();

        assert_eq!(
            available_monospace(&root.0).unwrap(),
            ["DroidSansMono.ttf", "Mixed.ttc#face=1"]
        );
    }

    #[test]
    fn extracted_collection_face_is_a_valid_single_face_sfnt() {
        let face = fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
        let collection = test_collection(&[face.clone(), face]);
        let extracted = extract_collection_face(&collection, 1).unwrap();

        assert_ne!(&extracted[..4], b"ttcf");
        assert!(FontRef::from_index(&extracted, 0).is_ok());
        assert!(FontRef::from_index(&extracted, 1).is_err());
        assert_eq!(table_checksum(&extracted), 0xb1b0_afba);
        assert!(extract_collection_face(&collection, 2).is_err());
        assert!(extract_collection_face(&collection[0..15], 0).is_err());
    }

    fn test_collection(fonts: &[Vec<u8>]) -> Vec<u8> {
        let header_len = 12 + fonts.len() * 4;
        let mut collection = Vec::with_capacity(
            header_len + fonts.iter().map(Vec::len).sum::<usize>() + fonts.len() * 4,
        );
        collection.extend_from_slice(b"ttcf");
        collection.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
        collection.extend_from_slice(&(fonts.len() as u32).to_be_bytes());
        collection.resize(header_len, 0);

        for (face, font) in fonts.iter().enumerate() {
            while collection.len() % 4 != 0 {
                collection.push(0);
            }
            let base = collection.len();
            let offset_position = 12 + face * 4;
            collection[offset_position..offset_position + 4]
                .copy_from_slice(&(base as u32).to_be_bytes());
            collection.extend_from_slice(font);

            let table_count = u16::from_be_bytes([font[4], font[5]]) as usize;
            for table in 0..table_count {
                let record = base + 12 + table * 16;
                let offset =
                    u32::from_be_bytes(collection[record + 8..record + 12].try_into().unwrap());
                collection[record + 8..record + 12]
                    .copy_from_slice(&(offset + base as u32).to_be_bytes());
            }
        }
        collection
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_fonts_and_folders_are_not_followed() {
        use std::os::unix::fs::symlink;
        let root = TempDir::new();
        let outside = TempDir::new();
        fs::write(outside.0.join("Outside.ttf"), b"font").unwrap();
        symlink(&outside.0, root.0.join("linked-directory")).unwrap();
        symlink(outside.0.join("Outside.ttf"), root.0.join("linked.ttf")).unwrap();
        assert!(available(&root.0).unwrap().is_empty());
        assert!(resolve(&root.0, "linked-directory/Outside.ttf").is_err());
        assert!(resolve(&root.0, "linked.ttf").is_err());
    }
}
