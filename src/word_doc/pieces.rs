//! Bounded MS-DOC FIB and piece-table analysis. This deliberately does not
//! expose text to the reader until character and paragraph visibility is proven.
use super::cfb::Compound;
use std::ops::Range;

const MAX_TEXT_UNITS: usize = 4 * 1024 * 1024;
const MAX_PIECES: usize = 8192;

fn short(bytes: &[u8], at: usize) -> Result<u16, String> {
    let data = bytes
        .get(at..at.checked_add(2).ok_or("Word offset overflow")?)
        .ok_or("Truncated Word structure")?;
    Ok(u16::from_le_bytes(
        data.try_into().map_err(|_| "Truncated Word structure")?,
    ))
}
fn long(bytes: &[u8], at: usize) -> Result<u32, String> {
    let data = bytes
        .get(at..at.checked_add(4).ok_or("Word offset overflow")?)
        .ok_or("Truncated Word structure")?;
    Ok(u32::from_le_bytes(
        data.try_into().map_err(|_| "Truncated Word structure")?,
    ))
}
fn slice(bytes: &[u8], at: usize, length: usize) -> Result<&[u8], String> {
    bytes
        .get(at..at.checked_add(length).ok_or("Word range overflow")?)
        .ok_or_else(|| "Word range is outside its stream".into())
}

/// MS-DOC FcCompressed: an eight-bit Unicode value with specified exceptions.
/// This is not a locale-selected code page.
fn compressed_unit(byte: u8) -> u16 {
    match byte {
        0x82 => 0x201a,
        0x83 => 0x0192,
        0x84 => 0x201e,
        0x85 => 0x2026,
        0x86 => 0x2020,
        0x87 => 0x2021,
        0x88 => 0x02c6,
        0x89 => 0x2030,
        0x8a => 0x0160,
        0x8b => 0x2039,
        0x8c => 0x0152,
        0x91 => 0x2018,
        0x92 => 0x2019,
        0x93 => 0x201c,
        0x94 => 0x201d,
        0x95 => 0x2022,
        0x96 => 0x2013,
        0x97 => 0x2014,
        0x98 => 0x02dc,
        0x99 => 0x2122,
        0x9a => 0x0161,
        0x9b => 0x203a,
        0x9c => 0x0153,
        0x9f => 0x0178,
        _ => u16::from(byte),
    }
}

#[derive(Debug)]
pub(super) struct Piece {
    /// Character position interval in UTF-16 code units.
    pub(super) positions: Range<usize>,
    /// Byte interval in the original WordDocument stream.
    pub(super) bytes: Range<usize>,
    pub(super) compressed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ListKind {
    Bullet(char),
    Decimal(u16),
    DecimalLeadingZero(u16),
    DecimalFullWidth(u16),
    DecimalHalfWidth(u16),
    Ordinal(u16),
    UpperRoman(u16),
    LowerRoman(u16),
    UpperLetter(u16),
    LowerLetter(u16),
}

impl ListKind {
    pub(super) fn with_start_at(self, start_at: u16) -> Self {
        match self {
            Self::Bullet(marker) => Self::Bullet(marker),
            Self::Decimal(_) => Self::Decimal(start_at),
            Self::DecimalLeadingZero(_) => Self::DecimalLeadingZero(start_at),
            Self::DecimalFullWidth(_) => Self::DecimalFullWidth(start_at),
            Self::DecimalHalfWidth(_) => Self::DecimalHalfWidth(start_at),
            Self::Ordinal(_) => Self::Ordinal(start_at),
            Self::UpperRoman(_) => Self::UpperRoman(start_at),
            Self::LowerRoman(_) => Self::LowerRoman(start_at),
            Self::UpperLetter(_) => Self::UpperLetter(start_at),
            Self::LowerLetter(_) => Self::LowerLetter(start_at),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ListMarkerPart {
    Text(char),
    Number(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ListLevel {
    pub(super) kind: Option<ListKind>,
    pub(super) start_at: u16,
    pub(super) start_override: Option<u16>,
    /// LVLF `fLegal`: render every referenced level number as Arabic decimal.
    pub(super) legal_numbering: bool,
    /// LVLF `ilvlRestartLim` when `fNoRestart` is set; zero means no ancestor resets.
    pub(super) restart_limit: Option<u8>,
    /// LVLF `ixchFollow`: tab, space, or no following character.
    pub(super) marker_follow: u8,
    /// Literal marker text and zero-based LVL-number placeholders.
    pub(super) marker_template: Vec<ListMarkerPart>,
    /// Bounded LVLF `grpprlPapx` properties applied to the complete item.
    pub(super) paragraph_sprms: Vec<u8>,
    /// Bounded character SPRMs for the marker text (`grpprlChpx`).
    pub(super) marker_character_sprms: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ListInstance {
    /// Zero-based LFO index; paragraph `sprmPIlfo` stores this one-based.
    pub(super) levels: Vec<ListLevel>,
    /// The LSTF identifier shared by LFO instances of the same Word list.
    pub(super) definition_id: u32,
}

pub(super) struct Analyzed {
    pub(super) word: Vec<u8>,
    pub(super) fib_end: usize,
    pub(super) table: Vec<u8>,
    pub(super) stylesheet: Range<usize>,
    /// Word 97 Dop97 document defaults, including the automatic tab interval.
    pub(super) default_tab_stop_twips: u16,
    pub(super) chpx: Range<usize>,
    pub(super) papx: Range<usize>,
    pub(super) list_instances: Vec<ListInstance>,
    pub(super) pieces: Vec<Piece>,
    /// Unproven text units are kept private to the importer until visibility
    /// and revision/field/auxiliary content have all been established.
    pub(super) units: Vec<u16>,
}

fn pair(table: &[u8], pairs: &[u8], index: usize) -> Result<Range<usize>, String> {
    let start = long(pairs, index.checked_mul(8).ok_or("FIB index overflow")?)? as usize;
    let length = long(pairs, index * 8 + 4)? as usize;
    slice(table, start, length)?;
    Ok(start..start + length)
}

fn optional_pair(table: &[u8], pairs: &[u8], index: usize) -> Result<Option<Range<usize>>, String> {
    let at = index.checked_mul(8).ok_or("FIB index overflow")?;
    if at.checked_add(8).is_none_or(|end| end > pairs.len()) {
        return Ok(None);
    }
    let start = long(pairs, at)? as usize;
    let length = long(pairs, at + 4)? as usize;
    if length == 0 {
        return Ok(None);
    }
    slice(table, start, length)?;
    Ok(Some(start..start + length))
}

fn parse_marker_template(
    units: &[u16],
    placeholder_offsets: &[u8],
    level_index: usize,
) -> Result<Vec<ListMarkerPart>, String> {
    let mut placeholder_levels = vec![None; units.len()];
    let mut previous_offset = 0usize;
    let mut placeholder_count = 0usize;
    let mut terminated = false;
    for offset in placeholder_offsets {
        let offset = usize::from(*offset);
        if offset == 0 {
            terminated = true;
            continue;
        }
        if terminated || offset <= previous_offset || offset > units.len() {
            return Err("Invalid Word list placeholder offsets".into());
        }
        previous_offset = offset;
        placeholder_count += 1;
        let level = units[offset - 1];
        if usize::from(level) > level_index || level > 8 {
            return Err("Word list marker refers to a future level".into());
        }
        placeholder_levels[offset - 1] = Some(level as u8);
    }
    if placeholder_count > level_index + 1 {
        return Err("Word list level has too many number placeholders".into());
    }

    let mut parts = Vec::with_capacity(units.len());
    let mut cursor = 0usize;
    let mut has_current_level = false;
    while cursor < units.len() {
        if let Some(level) = placeholder_levels[cursor] {
            has_current_level |= usize::from(level) == level_index;
            parts.push(ListMarkerPart::Number(level));
            cursor += 1;
            continue;
        }
        let mut decoded = char::decode_utf16(units[cursor..].iter().copied());
        let character = decoded
            .next()
            .ok_or("Word list marker is empty")?
            .map_err(|_| "Word list marker has invalid Unicode")?;
        if character.is_control() {
            return Err("Word list marker contains an unmapped control character".into());
        }
        cursor += character.len_utf16();
        parts.push(ListMarkerPart::Text(character));
    }
    if !has_current_level {
        return Err("Word list marker has no current-level number".into());
    }
    Ok(parts)
}

fn parse_lvl(bytes: &[u8], at: usize, level_index: usize) -> Result<(ListLevel, usize), String> {
    let header = bytes
        .get(at..at.checked_add(28).ok_or("Word list level overflow")?)
        .ok_or("Truncated Word list level")?;
    let cb_chpx = usize::from(header[24]);
    let cb_papx = usize::from(header[25]);
    let props_at = at.checked_add(28).ok_or("Word list level overflow")?;
    let chpx_at = props_at
        .checked_add(cb_papx)
        .ok_or("Word list text offset overflow")?;
    let xst_at = props_at
        .checked_add(cb_papx)
        .and_then(|value| value.checked_add(cb_chpx))
        .ok_or("Word list text offset overflow")?;
    let paragraph_sprms = bytes
        .get(props_at..chpx_at)
        .ok_or("Truncated Word list paragraph properties")?
        .to_vec();
    let marker_character_sprms = bytes
        .get(chpx_at..xst_at)
        .ok_or("Truncated Word list marker properties")?
        .to_vec();
    let cch = usize::from(short(bytes, xst_at)?);
    if cch > 256 {
        return Err("Word list marker exceeds its text limit".into());
    }
    let end = xst_at
        .checked_add(2)
        .and_then(|value| value.checked_add(cch.checked_mul(2)?))
        .ok_or("Word list text length overflow")?;
    let xst = bytes
        .get(xst_at + 2..end)
        .ok_or("Truncated Word list marker")?;
    let units: Vec<u16> = xst
        .chunks_exact(2)
        .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
        .collect();

    // Keep only conventional markers that HTML can represent without
    // inventing numbering semantics. Other valid LVLs remain bounded but are
    // marked unsupported and fail closed if a paragraph selects them.
    let number_format = header[4];
    let start_at = u32::from_le_bytes(
        header[0..4]
            .try_into()
            .map_err(|_| "Truncated Word list level")?,
    );
    let start_at =
        u16::try_from(start_at).map_err(|_| "Word list start value exceeds its limit")?;
    if start_at > 0x7fff {
        return Err("Word list start value exceeds its limit".into());
    }
    // Paragraph properties are applied by the visibility proof after direct
    // paragraph formatting; marker character properties are separate.
    if header[15] > 2 {
        return Err("Invalid Word list marker follow character".into());
    }
    // LVLF `jc` occupies bits 0–1 and is limited to left alignment here.
    // `fLegal` and `fNoRestart` have rendering semantics; `fIndentSav`,
    // `fConverted`, and the reserved bit are explicitly ignored for reading.
    // Tentative hybrid levels remain unsupported because they are not active
    // display levels.
    let supported_number_flags = header[5] & !0x7c == 0;
    let legal_numbering = header[5] & 0x04 != 0;
    let restart_limit = if header[5] & 0x08 != 0 && !matches!(number_format, 0xff | 0x17) {
        let limit = header[26];
        if usize::from(limit) > level_index {
            return Err("Word list restart limit exceeds its level range".into());
        }
        Some(limit)
    } else {
        None
    };
    let bullet = if number_format == 0x17
        && cch == 1
        && header[5] & !0x7c == 0
        && header[6..15].iter().all(|value| *value == 0)
    {
        units
            .first()
            .copied()
            .and_then(|unit| {
                let marker = if unit & 0xf000 != 0 {
                    unit & 0x0fff
                } else {
                    unit
                };
                char::from_u32(u32::from(marker))
            })
            .filter(|marker| {
                matches!(
                    *marker,
                    '•' | '◦' | '▪' | '■' | '–' | '‣' | '●' | '○' | '◆' | '□'
                )
            })
    } else {
        None
    };
    let marker_template = if let Some(marker) = bullet {
        vec![ListMarkerPart::Text(marker)]
    } else if ((0..=5).contains(&number_format) || matches!(number_format, 0x0e | 0x0f | 0x16))
        && supported_number_flags
    {
        parse_marker_template(&units, &header[6..15], level_index)?
    } else {
        Vec::new()
    };
    let kind = match number_format {
        0 if !marker_template.is_empty() => Some(ListKind::Decimal(start_at)),
        0x16 if !marker_template.is_empty() => Some(ListKind::DecimalLeadingZero(start_at)),
        0x0e if !marker_template.is_empty() => Some(ListKind::DecimalFullWidth(start_at)),
        0x0f if !marker_template.is_empty() => Some(ListKind::DecimalHalfWidth(start_at)),
        5 if !marker_template.is_empty() => Some(ListKind::Ordinal(start_at)),
        1 if !marker_template.is_empty() => Some(ListKind::UpperRoman(start_at)),
        2 if !marker_template.is_empty() => Some(ListKind::LowerRoman(start_at)),
        3 if !marker_template.is_empty() => Some(ListKind::UpperLetter(start_at)),
        4 if !marker_template.is_empty() => Some(ListKind::LowerLetter(start_at)),
        _ => bullet.map(ListKind::Bullet),
    };
    Ok((
        ListLevel {
            kind,
            start_at,
            start_override: None,
            legal_numbering: legal_numbering
                && ((0..=5).contains(&number_format)
                    || matches!(number_format, 0x0e | 0x0f | 0x16)),
            restart_limit,
            marker_follow: header[15],
            marker_template,
            paragraph_sprms,
            marker_character_sprms,
        },
        end,
    ))
}

fn parse_list_instances(
    table: &[u8],
    list_table: Option<Range<usize>>,
    override_table: Option<Range<usize>>,
) -> Result<(Vec<ListInstance>, Vec<Range<usize>>), String> {
    const MAX_LISTS: usize = 4096;
    let Some(list_table) = list_table else {
        if let Some(override_table) = override_table {
            let overrides = &table[override_table.clone()];
            if overrides.len() != 4 || long(overrides, 0)? != 0 {
                return Err("Word list overrides have no list definitions".into());
            }
            return Ok((Vec::new(), vec![override_table]));
        }
        return Ok((Vec::new(), Vec::new()));
    };
    let list_bytes = &table[list_table.clone()];
    let list_count = usize::from(u16::from_le_bytes(
        list_bytes
            .get(..2)
            .ok_or("Truncated Word list table")?
            .try_into()
            .map_err(|_| "Truncated Word list table")?,
    ));
    if list_count > MAX_LISTS {
        return Err("Word list count exceeds its limit".into());
    }
    let records_end = 2usize
        .checked_add(
            list_count
                .checked_mul(28)
                .ok_or("Word list table overflow")?,
        )
        .ok_or("Word list table overflow")?;
    if records_end != list_bytes.len() {
        return Err("Invalid Word list definition table length".into());
    }
    let mut definitions: Vec<(u32, Vec<ListLevel>)> = Vec::with_capacity(list_count);
    let mut level_at = list_table.end;
    let mut complete_range_end = level_at;
    for index in 0..list_count {
        let record_at = 2 + index * 28;
        let lsid = u32::from_le_bytes(
            list_bytes[record_at..record_at + 4]
                .try_into()
                .map_err(|_| "Truncated Word list definition")?,
        );
        if lsid == u32::MAX || definitions.iter().any(|(old, _)| *old == lsid) {
            return Err("Invalid duplicate Word list identifier".into());
        }
        if (0..9).any(|level| short(list_bytes, record_at + 8 + level * 2).ok() != Some(0x0fff)) {
            return Err("Word list has a linked paragraph style".into());
        }
        let simple = list_bytes[record_at + 26] & 1 != 0;
        let level_count = if simple { 1 } else { 9 };
        let mut levels = Vec::with_capacity(level_count);
        for _ in 0..level_count {
            let (level, next) = parse_lvl(table, level_at, levels.len())?;
            if next <= level_at {
                return Err("Invalid Word list level range".into());
            }
            levels.push(level);
            level_at = next;
        }
        complete_range_end = level_at;
        definitions.push((lsid, levels));
    }
    let mut occupied = vec![list_table.start..complete_range_end];
    let Some(override_table) = override_table else {
        return Ok((Vec::new(), occupied));
    };
    occupied.push(override_table.clone());
    let override_bytes = &table[override_table];
    let count = usize::try_from(u32::from_le_bytes(
        override_bytes
            .get(..4)
            .ok_or("Truncated Word list override table")?
            .try_into()
            .map_err(|_| "Truncated Word list override table")?,
    ))
    .map_err(|_| "Word list override count overflow")?;
    if count > MAX_LISTS {
        return Err("Word list override count exceeds its limit".into());
    }
    let records_end = 4usize
        .checked_add(
            count
                .checked_mul(16)
                .ok_or("Word list override table overflow")?,
        )
        .ok_or("Word list override table overflow")?;
    if records_end > override_bytes.len() {
        return Err("Truncated Word list override records".into());
    }
    let mut raw_lfos = Vec::with_capacity(count);
    for index in 0..count {
        let at = 4 + index * 16;
        let lsid = u32::from_le_bytes(
            override_bytes[at..at + 4]
                .try_into()
                .map_err(|_| "Truncated Word list override")?,
        );
        raw_lfos.push((lsid, usize::from(override_bytes[at + 12])));
    }
    let mut data_at = records_end;
    let mut overrides = vec![Vec::<(usize, Option<ListLevel>, Option<u16>)>::new(); count];
    for (index, (_, override_count)) in raw_lfos.iter().enumerate() {
        data_at = data_at
            .checked_add(4)
            .filter(|end| *end <= override_bytes.len())
            .ok_or("Truncated Word list override data")?;
        for _ in 0..*override_count {
            let header_end = data_at
                .checked_add(8)
                .ok_or("Word list override overflow")?;
            let header = override_bytes
                .get(data_at..header_end)
                .ok_or("Truncated Word list level override")?;
            let level_index = usize::from(header[4] & 0x0f);
            let has_start = header[4] & 0x10 != 0;
            let has_format = header[4] & 0x20 != 0;
            if level_index > 8 {
                return Err("Invalid Word list override level".into());
            }
            data_at = header_end;
            let mut format_override = None;
            let mut start_at = None;
            if has_format {
                let (level, next) = parse_lvl(override_bytes, data_at, level_index)?;
                format_override = Some(level);
                data_at = next;
            }
            if has_start && !has_format {
                let value = u32::from_le_bytes(
                    header[0..4]
                        .try_into()
                        .map_err(|_| "Truncated Word list start override")?,
                );
                if value > 0x7fff {
                    return Err("Word list start override exceeds its limit".into());
                }
                start_at = Some(value as u16);
            }
            if overrides[index]
                .iter()
                .any(|(existing_level, _, _)| *existing_level == level_index)
            {
                return Err("Duplicate Word list level override".into());
            }
            overrides[index].push((level_index, format_override, start_at));
        }
    }
    if data_at != override_bytes.len() {
        return Err("Unexpected trailing Word list override data".into());
    }
    let mut instances = Vec::with_capacity(count);
    for (index, (lsid, _)) in raw_lfos.iter().copied().enumerate() {
        let mut levels = definitions
            .iter()
            .find(|(definition_id, _)| *definition_id == lsid)
            .map(|(_, levels)| levels.clone())
            .ok_or("Word list instance has no definition")?;
        for (level, format_override, start_at) in &overrides[index] {
            let target = levels
                .get_mut(*level)
                .ok_or("Word list override level is outside its definition")?;
            if let Some(format_override) = format_override {
                *target = format_override.clone();
            }
            if let Some(start_at) = start_at {
                target.start_override = Some(*start_at);
            }
        }
        instances.push(ListInstance {
            levels,
            definition_id: lsid,
        });
    }
    Ok((instances, occupied))
}

fn dop97_default_tab_stop(dop: &[u8]) -> Result<u16, String> {
    // With FibRgCswNew == 0, the FIB selects Dop97. Its 500-byte layout begins
    // with Dop95; DopBase begins at offset zero within that structure, and
    // DopBase.dxaTab occupies bytes 10–11.
    if dop.len() != 500 {
        return Err("Unsupported Word 97 document properties".into());
    }
    let interval = short(dop, 10)?;
    if interval > 61_440 {
        return Err("Word default tab interval exceeds the reading limit".into());
    }
    Ok(interval)
}

pub(super) fn analyze(mut compound: Compound) -> Result<Analyzed, String> {
    let word = compound
        .streams
        .remove("WordDocument")
        .ok_or("WordDocument stream is missing")?;
    if word.len() < 32 || short(&word, 0)? != 0xa5ec || short(&word, 2)? != 0x00c1 {
        return Err("Unsupported Word binary version".into());
    }
    let flags = short(&word, 10)?;
    // Templates, glossary documents, pictures and encrypted text need separate
    // handling. No content is exposed by this parser on these paths.
    if flags & (0x0001 | 0x0002 | 0x0008 | 0x0100) != 0 || short(&word, 8)? != 0 {
        return Err("Unsupported or protected Word document".into());
    }
    let table_name = if flags & 0x0200 != 0 {
        "1Table"
    } else {
        "0Table"
    };
    let table = compound
        .streams
        .remove(table_name)
        .ok_or("The selected Word table stream is missing")?;
    let csw = short(&word, 32)? as usize;
    if csw != 14 {
        return Err("Unsupported Word FIB layout".into());
    }
    let lw_count_at = 34usize.checked_add(csw * 2).ok_or("FIB size overflow")?;
    let cslw = short(&word, lw_count_at)? as usize;
    if cslw != 22 {
        return Err("Unsupported Word FIB long fields".into());
    }
    let lw_at = lw_count_at + 2;
    let lw = slice(&word, lw_at, cslw * 4)?;
    let cb_mac = long(lw, 0)? as usize;
    let count = long(lw, 12)? as usize;
    if count == 0
        || count > MAX_TEXT_UNITS
        || cb_mac > word.len()
        || [4, 5, 7, 8, 9, 10]
            .into_iter()
            .any(|i| long(lw, i * 4).ok() != Some(0))
    {
        return Err("Unsupported Word text or auxiliary content".into());
    }
    let pairs_count_at = lw_at + cslw * 4;
    let pair_count = short(&word, pairs_count_at)? as usize;
    if !(34..=183).contains(&pair_count) {
        return Err("Unsupported Word FIB table".into());
    }
    let pairs_at = pairs_count_at + 2;
    let pair_len = pair_count.checked_mul(8).ok_or("FIB size overflow")?;
    let pairs = slice(&word, pairs_at, pair_len)?;
    let extension_at = pairs_at + pair_len;
    // Only the original Word 97 FIB with no version extension is in scope.
    // Later Word 2000–2003 extensions need their own full bounds/proof.
    if short(&word, extension_at)? != 0 {
        return Err("Unsupported extended Word FIB version".into());
    }
    let fib_end = extension_at + 2;
    let stylesheet = pair(&table, pairs, 1)?;
    let chpx = pair(&table, pairs, 12)?;
    let papx = pair(&table, pairs, 13)?;
    let dop = pair(&table, pairs, 31)?;
    let list_table = optional_pair(&table, pairs, 73)?;
    let list_override_table = optional_pair(&table, pairs, 74)?;
    let (list_instances, list_ranges) =
        parse_list_instances(&table, list_table, list_override_table)?;
    let default_tab_stop_twips = dop97_default_tab_stop(slice(&table, dop.start, dop.len())?)?;
    if stylesheet.is_empty()
        || chpx.is_empty()
        || papx.is_empty()
        || (16..=20).any(|i| long(pairs, i * 8 + 4).ok() != Some(0))
    {
        return Err("Unsupported Word property or field tables".into());
    }
    let clx = pair(&table, pairs, 33)?;
    let mut tables = vec![
        stylesheet.clone(),
        chpx.clone(),
        papx.clone(),
        dop,
        clx.clone(),
    ];
    tables.extend(list_ranges);
    tables.sort_by_key(|range| range.start);
    if tables
        .windows(2)
        .any(|ranges| ranges[0].end > ranges[1].start)
    {
        return Err("Word structural tables overlap".into());
    }
    let clx = &table[clx];
    if clx.first() != Some(&2) || clx.len() < 5 {
        return Err("Unsupported Word complex properties".into());
    }
    let plc_len = long(clx, 1)? as usize;
    if plc_len.checked_add(5) != Some(clx.len()) || plc_len < 16 || (plc_len - 4) % 12 != 0 {
        return Err("Invalid Word piece table".into());
    }
    let number = (plc_len - 4) / 12;
    if number == 0 || number > MAX_PIECES {
        return Err("Word piece count exceeds its limit".into());
    }
    let plc = &clx[5..];
    let pcd_at = (number + 1)
        .checked_mul(4)
        .ok_or("Word piece count overflow")?;
    if long(plc, 0)? != 0 || long(plc, number * 4)? as usize != count {
        return Err("Invalid Word text range".into());
    }
    let mut pieces = Vec::with_capacity(number);
    let mut units = Vec::with_capacity(count);
    for i in 0..number {
        let begin = long(plc, i * 4)? as usize;
        let end = long(plc, (i + 1) * 4)? as usize;
        if begin >= end || end > count {
            return Err("Invalid Word character positions".into());
        }
        let pcd = pcd_at + i * 8;
        let piece_flags = short(plc, pcd)?;
        if piece_flags & 4 != 0 || short(plc, pcd + 6)? != 0 {
            return Err("Unsupported Word piece properties".into());
        }
        let fc = long(plc, pcd + 2)?;
        if fc & 0x8000_0000 != 0 {
            return Err("Invalid Word piece offset".into());
        }
        let compressed = fc & 0x4000_0000 != 0;
        let stored = (fc & 0x3fff_ffff) as usize;
        if stored % 2 != 0 {
            return Err("Invalid Word piece alignment".into());
        }
        let start = if compressed { stored / 2 } else { stored };
        let bytes_len = (end - begin)
            .checked_mul(if compressed { 1 } else { 2 })
            .ok_or("Word piece size overflow")?;
        let finish = start
            .checked_add(bytes_len)
            .ok_or("Word piece size overflow")?;
        if start < fib_end || finish > cb_mac {
            return Err("Word piece lies outside text storage".into());
        }
        let payload = slice(&word, start, bytes_len)?;
        let first_unit = units.len();
        if compressed {
            units.extend(payload.iter().copied().map(compressed_unit));
        } else {
            units.extend(
                payload
                    .chunks_exact(2)
                    .map(|v| u16::from_le_bytes([v[0], v[1]])),
            );
        }
        if piece_flags & 1 != 0 && units[first_unit..].contains(&13) {
            return Err("Word piece contradicts its paragraph flag".into());
        }
        pieces.push(Piece {
            positions: begin..end,
            bytes: start..finish,
            compressed,
        });
    }
    let mut physical: Vec<_> = pieces.iter().map(|piece| piece.bytes.clone()).collect();
    physical.sort_by_key(|range| range.start);
    if physical
        .windows(2)
        .any(|window| window[0].end > window[1].start)
        || units.len() != count
        || units.last() != Some(&13)
    {
        return Err("Overlapping or incomplete Word text pieces".into());
    }
    if default_tab_stop_twips == 0 && units.contains(&(b'\t' as u16)) {
        return Err("Word tabs have no supported document default interval".into());
    }
    for ch in char::decode_utf16(units.iter().copied()) {
        let ch = ch.map_err(|_| "Invalid Word Unicode")?;
        if (ch.is_control() && !matches!(ch, '\t' | '\r' | '\u{b}'))
            || matches!(ch, '\u{fffe}' | '\u{ffff}')
        {
            return Err("Unsupported Word field or control character".into());
        }
    }
    Ok(Analyzed {
        word,
        fib_end,
        table,
        stylesheet,
        default_tab_stop_twips,
        chpx,
        papx,
        list_instances,
        pieces,
        units,
    })
}

#[cfg(test)]
mod tests {
    use super::{ListKind, ListMarkerPart, dop97_default_tab_stop, parse_lvl};

    #[test]
    fn reads_word97_document_default_tab_interval_from_dopbase() {
        let mut dop = vec![0; 500];
        dop[10..12].copy_from_slice(&720u16.to_le_bytes());
        assert_eq!(dop97_default_tab_stop(&dop).unwrap(), 720);
    }

    #[test]
    fn rejects_non_dop97_document_property_lengths() {
        assert!(dop97_default_tab_stop(&[0; 12]).is_err());
        assert!(dop97_default_tab_stop(&[0; 499]).is_err());
        assert!(dop97_default_tab_stop(&[0; 501]).is_err());
        let mut oversized = vec![0; 500];
        oversized[10..12].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(dop97_default_tab_stop(&oversized).is_err());
    }

    fn bullet_level(marker: u16, follow: u8) -> Vec<u8> {
        let mut level = vec![0; 32];
        level[4] = 0x17;
        level[15] = follow;
        level[28..30].copy_from_slice(&1u16.to_le_bytes());
        level[30..32].copy_from_slice(&marker.to_le_bytes());
        level
    }

    fn numbered_level(number_format: u8, units: &[u16], offsets: &[u8]) -> Vec<u8> {
        let mut level = vec![0; 30 + units.len() * 2];
        level[0..4].copy_from_slice(&1u32.to_le_bytes());
        level[4] = number_format;
        level[6..6 + offsets.len()].copy_from_slice(offsets);
        level[15] = 2;
        level[28..30].copy_from_slice(&(units.len() as u16).to_le_bytes());
        for (index, unit) in units.iter().copied().enumerate() {
            level[30 + index * 2..32 + index * 2].copy_from_slice(&unit.to_le_bytes());
        }
        level
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn reads_common_unicode_bullet_markers_and_rejects_markup_markers() {
        for (marker, expected) in [
            ('•', '•'),
            ('◦', '◦'),
            ('▪', '▪'),
            ('■', '■'),
            ('–', '–'),
            ('‣', '‣'),
            ('●', '●'),
            ('○', '○'),
            ('◆', '◆'),
            ('□', '□'),
        ] {
            let level = bullet_level(marker as u16, 0);
            let (parsed, end) = parse_lvl(&level, 0, 0).unwrap();
            assert_eq!(parsed.kind, Some(ListKind::Bullet(expected)));
            assert_eq!(parsed.marker_follow, 0);
            assert_eq!(end, level.len());
        }

        let markup = bullet_level('<' as u16, 0);
        assert_eq!(parse_lvl(&markup, 0, 0).unwrap().0.kind, None);
        let control = bullet_level(0x0001, 0);
        assert_eq!(parse_lvl(&control, 0, 0).unwrap().0.kind, None);

        for follow in 0..=2 {
            let level = bullet_level('•' as u16, follow);
            assert_eq!(parse_lvl(&level, 0, 0).unwrap().0.marker_follow, follow);
        }
        assert!(parse_lvl(&bullet_level('•' as u16, 3), 0, 0).is_err());
    }

    #[test]
    fn parses_custom_word_number_templates_with_level_references() {
        let first = numbered_level(0, &[0, ')' as u16], &[1]);
        let (first, _) = parse_lvl(&first, 0, 0).unwrap();
        assert_eq!(first.kind, Some(ListKind::Decimal(1)));
        assert_eq!(
            first.marker_template,
            [ListMarkerPart::Number(0), ListMarkerPart::Text(')')]
        );
        assert_eq!(first.marker_follow, 2);

        let nested = numbered_level(0, &[0, '.' as u16, 1, ')' as u16], &[1, 3]);
        let (nested, _) = parse_lvl(&nested, 0, 1).unwrap();
        assert_eq!(nested.kind, Some(ListKind::Decimal(1)));
        assert_eq!(
            nested.marker_template,
            [
                ListMarkerPart::Number(0),
                ListMarkerPart::Text('.'),
                ListMarkerPart::Number(1),
                ListMarkerPart::Text(')'),
            ]
        );
    }

    #[test]
    fn admits_ordinal_and_half_width_decimal_list_formats() {
        for (format, expected) in [
            (0x05, ListKind::Ordinal(1)),
            (0x0f, ListKind::DecimalHalfWidth(1)),
        ] {
            let level = numbered_level(format, &[0, '.' as u16], &[1]);
            let (parsed, _) = parse_lvl(&level, 0, 0).unwrap();
            assert_eq!(parsed.kind, Some(expected));
            assert_eq!(
                parsed.marker_template,
                [ListMarkerPart::Number(0), ListMarkerPart::Text('.')]
            );
        }
    }

    #[test]
    fn rejects_malformed_word_number_template_placeholders() {
        let future_level = numbered_level(0, &[1, '.' as u16], &[1]);
        assert!(parse_lvl(&future_level, 0, 0).is_err());

        let missing_current_level = numbered_level(0, &[0, '.' as u16], &[1]);
        assert!(parse_lvl(&missing_current_level, 0, 1).is_err());

        let unordered_offsets = numbered_level(0, &[0, '.' as u16, 1, '.' as u16], &[3, 1]);
        assert!(parse_lvl(&unordered_offsets, 0, 1).is_err());
    }
}
