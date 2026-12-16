//! Fail-closed visibility proof for an intentionally minimal MS-DOC subset.
//! Only proven Normal/default-character style records, fixed Heading 1–9, and
//! bounded custom paragraph styles are accepted. Inherited appearance is
//! restricted to the explicitly decoded paragraph and character properties.
use super::pieces::{Analyzed, ListKind};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

fn u16le(b: &[u8], at: usize) -> Result<u16, String> {
    let end = at.checked_add(2).ok_or("Word property offset overflow")?;
    Ok(u16::from_le_bytes(
        b.get(at..end)
            .ok_or("Truncated Word properties")?
            .try_into()
            .map_err(|_| "Truncated Word properties")?,
    ))
}
fn u32le(b: &[u8], at: usize) -> Result<u32, String> {
    let end = at.checked_add(4).ok_or("Word property offset overflow")?;
    Ok(u32::from_le_bytes(
        b.get(at..end)
            .ok_or("Truncated Word properties")?
            .try_into()
            .map_err(|_| "Truncated Word properties")?,
    ))
}
fn bytes(b: &[u8], range: Range<usize>) -> Result<&[u8], String> {
    b.get(range)
        .ok_or_else(|| "Word property range is outside its stream".into())
}

#[derive(Clone)]
struct RawParagraphStyle {
    base: u16,
    paragraph_sprms: Vec<u8>,
    character_sprms: Vec<u8>,
}

fn style_name_end(style: &[u8]) -> Result<usize, String> {
    let names = usize::from(u16le(style, 10)?);
    if names == 0 || names > 255 {
        return Err("Invalid Word style name".into());
    }
    let end = 12usize
        .checked_add(names.checked_mul(2).ok_or("Word style name overflow")?)
        .ok_or("Word style name overflow")?;
    let raw = bytes(style, 12..end)?;
    let units: Vec<u16> = raw
        .chunks_exact(2)
        .map(|value| u16::from_le_bytes([value[0], value[1]]))
        .collect();
    if units.contains(&0) || String::from_utf16(&units).is_err() || u16le(style, end)? != 0 {
        return Err("Invalid Word style name".into());
    }
    Ok(end)
}

/// Prove the Normal/default-character styles and resolve bounded paragraph
/// styles, including user-defined paragraph styles and fixed Heading 1–9.
fn stylesheet_paragraph_styles(
    sheet: &[u8],
    default_tab_stop_twips: u16,
) -> Result<Vec<Option<ParagraphStyle>>, String> {
    let header = usize::from(u16le(sheet, 0)?);
    if header != 18 || sheet.len() < header + 2 {
        return Err("Unsupported Word stylesheet header".into());
    }
    let count = usize::from(u16le(sheet, 2)?);
    if !(15..=1024).contains(&count)
        || u16le(sheet, 4)? != 10
        || u16le(sheet, 6)? != 1
        || u16le(sheet, 10)? != 15
    {
        return Err("Unsupported Word stylesheet defaults".into());
    }
    let mut at = 2 + header;
    let mut raw_styles = vec![None; count];
    let mut style_kinds = vec![None; count];
    for index in 0..count {
        let len = usize::from(u16le(sheet, at)?);
        at = at.checked_add(2).ok_or("Word stylesheet overflow")?;
        let end = at.checked_add(len).ok_or("Word stylesheet overflow")?;
        let style = bytes(sheet, at..end)?;
        if len == 0 {
            continue;
        }
        if (13..=14).contains(&index) {
            return Err("Reserved Word stylesheet slots must be empty".into());
        }
        if len < 12 || u16le(style, 6)? as usize != len {
            return Err("Invalid Word style record".into());
        }
        let sti = usize::from(u16le(style, 0)? & 0x0fff);
        let kind = u16le(style, 2)? & 0x000f;
        if !(1..=4).contains(&kind) {
            return Err("Invalid Word style kind".into());
        }
        let base = u16le(style, 2)? >> 4;
        let cupx = u16le(style, 4)? & 0x000f;
        style_kinds[index] = Some(kind);
        if index == 0 {
            if len < 16 || sti != 0 || kind != 1 || base != 0x0fff || cupx != 2 {
                return Err("Unsupported Word Normal style".into());
            }
            raw_styles[0] = Some(parse_paragraph_style_record(
                style,
                0,
                default_tab_stop_twips,
            )?);
        }
        if index == 10 {
            // The default character style is istd 10 even if no explicit
            // sprmCIstd occurs. Do not assume an empty or inherited style is safe.
            if len < 14 || sti != 65 || kind != 2 || base != 0x0fff || cupx != 1 {
                return Err("Unsupported default Word character style".into());
            }
            let name_end = style_name_end(style)?;
            if u16le(style, name_end + 2)? != 0 || name_end + 4 != style.len() {
                return Err("Word default character style has unsupported properties".into());
            }
        }
        // MS-DOC reserves istd 1–9 for the built-in Heading 1–9 styles and
        // gives each one the same invariant sti. Reader maps levels 7–9 to an
        // HTML h6 with a private outline-depth attribute, retaining Word's
        // deeper Contents hierarchy without inventing nonstandard h7–h9 tags.
        // Empty fixed-index heading styles are valid. A populated heading may
        // inherit only a paragraph style. Its UPX properties are restricted to
        // the bounded parsers below.
        if (1..=9).contains(&index) {
            if len != 0 && (sti != index || kind != 1 || cupx != 2 || (base != 0x0fff && base > 9))
            {
                return Err("Unsupported Word built-in heading style".into());
            }
            if len != 0 {
                raw_styles[index] = Some(parse_paragraph_style_record(
                    style,
                    index as u16,
                    default_tab_stop_twips,
                )?);
                raw_styles[index].as_mut().unwrap().base = base;
            }
        }
        if (11..=12).contains(&index) && kind == 1 {
            let expected_sti = if index == 11 { 105 } else { 107 };
            if sti == expected_sti && cupx == 2 && base != index as u16 {
                raw_styles[index] =
                    parse_paragraph_style_record(style, index as u16, default_tab_stop_twips).ok();
                if let Some(style) = &mut raw_styles[index] {
                    style.base = base;
                }
            }
        }
        // Only paragraph styles can affect paragraph layout. Ignore other
        // unused custom style kinds; if a paragraph or a style chain refers to
        // one, the lookup below rejects it. Custom paragraph styles use the
        // same bounded UPX parser as Normal and the fixed heading styles.
        if index >= 15 && kind == 1 {
            if sti == 0x0ffe && cupx == 2 && base as usize != index {
                raw_styles[index] =
                    parse_paragraph_style_record(style, index as u16, default_tab_stop_twips).ok();
                if let Some(style) = &mut raw_styles[index] {
                    style.base = base;
                }
            }
        }
        at = end;
    }
    if at != sheet.len() {
        return Err("Unexpected Word stylesheet data".into());
    }
    let mut resolved = vec![None; count];
    for index in 0..=9 {
        if raw_styles[index].is_some() {
            let mut visiting = vec![false; count];
            resolve_paragraph_style(
                index,
                &raw_styles,
                &style_kinds,
                &mut resolved,
                &mut visiting,
                default_tab_stop_twips,
                0,
            )?;
        }
    }
    for index in (11..=12).chain(15..count) {
        if raw_styles[index].is_some() {
            let mut visiting = vec![false; count];
            // Unused custom styles may contain properties outside this safe
            // reading subset. Keep those records available as unsupported
            // parents, but reject the file only if a paragraph uses them.
            let _ = resolve_paragraph_style(
                index,
                &raw_styles,
                &style_kinds,
                &mut resolved,
                &mut visiting,
                default_tab_stop_twips,
                0,
            );
        }
    }
    for index in 1..=9 {
        if resolved[index].is_none() {
            resolved[index] = Some(ParagraphStyle {
                heading_level: Some(index as u8),
                default_tab_stop_twips,
                ..ParagraphStyle::default()
            });
        }
    }
    if resolved.first().is_none_or(|style| style.is_none()) {
        return Err("Word stylesheet has no usable Normal style".into());
    }
    Ok(resolved)
}

fn parse_paragraph_style_record(
    style: &[u8],
    expected_istd: u16,
    default_tab_stop_twips: u16,
) -> Result<RawParagraphStyle, String> {
    let name_end = style_name_end(style)?;
    let papx_len = usize::from(u16le(style, name_end + 2)?);
    if papx_len % 2 != 0 {
        return Err("Invalid Word paragraph style UPX length".into());
    }
    let papx_start = name_end
        .checked_add(4)
        .ok_or("Word style offset overflow")?;
    let papx_end = papx_start
        .checked_add(papx_len)
        .ok_or("Word style offset overflow")?;
    let papx = bytes(style, papx_start..papx_end)?;
    if papx_len < 2 || u16le(papx, 0)? != expected_istd {
        return Err("Invalid Word paragraph style UPX".into());
    }
    let paragraph_sprms = trim_upx_padding(&papx[2..], |group| {
        let mut parsed = ParagraphStyle {
            default_tab_stop_twips,
            ..ParagraphStyle::default()
        };
        apply_paragraph_sprms(&mut parsed, group)?;
        if parsed.in_table
            || parsed.table_depth != 0
            || parsed.table_header
            || parsed.table_terminator
            || parsed.table_row_keep_together
            || parsed.table_row_keep_with_next
            || parsed.table_columns.is_some()
            || parsed
                .table_cell_vertical_merge_flags
                .iter()
                .any(|flag| *flag != 0)
            || parsed.list_id != 0
            || parsed.list_level != 0
        {
            return Err("Word table properties in a style are unsupported".into());
        }
        Ok(())
    })?;
    let chpx_len = usize::from(u16le(style, papx_end)?);
    if chpx_len % 2 != 0 {
        return Err("Invalid Word character style UPX length".into());
    }
    let chpx_start = papx_end
        .checked_add(2)
        .ok_or("Word style offset overflow")?;
    let chpx_end = chpx_start
        .checked_add(chpx_len)
        .ok_or("Word style offset overflow")?;
    let chpx = bytes(style, chpx_start..chpx_end)?;
    if chpx_end != style.len() {
        return Err("Unexpected Word paragraph style data".into());
    }
    let character_sprms = trim_upx_padding(chpx, character_properties)?;
    Ok(RawParagraphStyle {
        base: 0x0fff,
        paragraph_sprms,
        character_sprms,
    })
}

fn resolve_paragraph_style(
    index: usize,
    raw: &[Option<RawParagraphStyle>],
    kinds: &[Option<u16>],
    resolved: &mut [Option<ParagraphStyle>],
    visiting: &mut [bool],
    default_tab_stop_twips: u16,
    depth: usize,
) -> Result<ParagraphStyle, String> {
    if let Some(style) = resolved.get(index).copied().flatten() {
        return Ok(style);
    }
    if depth >= 64 {
        return Err("Word style inheritance exceeds its depth limit".into());
    }
    if visiting.get(index).copied().unwrap_or(true) {
        return Err("Cyclic Word paragraph style inheritance".into());
    }
    if kinds.get(index).copied().flatten() != Some(1) {
        return Err("Word paragraph style inherits a non-paragraph style".into());
    }
    let definition = raw
        .get(index)
        .and_then(Option::as_ref)
        .ok_or("Word paragraph style inherits an empty style")?;
    visiting[index] = true;
    let mut style = if definition.base == 0x0fff {
        ParagraphStyle {
            default_tab_stop_twips,
            ..ParagraphStyle::default()
        }
    } else {
        let base = usize::from(definition.base);
        resolve_paragraph_style(
            base,
            raw,
            kinds,
            resolved,
            visiting,
            default_tab_stop_twips,
            depth + 1,
        )?
    };
    if (1..=9).contains(&index) {
        style.heading_level = Some(index as u8);
    }
    apply_paragraph_sprms(&mut style, &definition.paragraph_sprms)?;
    validate_custom_tab_placement(&style)?;
    style.character = character_properties(&definition.character_sprms)?.apply(style.character);
    visiting[index] = false;
    resolved[index] = Some(style);
    Ok(style)
}

fn trim_upx_padding<T>(
    bytes: &[u8],
    parse: impl Fn(&[u8]) -> Result<T, String>,
) -> Result<Vec<u8>, String> {
    match parse(bytes) {
        Ok(_) => Ok(bytes.to_vec()),
        Err(_) if bytes.last() == Some(&0) => {
            let trimmed = &bytes[..bytes.len() - 1];
            parse(trimmed)?;
            Ok(trimmed.to_vec())
        }
        Err(error) => Err(error),
    }
}

const MAX_STYLE_RUNS: usize = 32_768;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ScriptPosition {
    #[default]
    Normal,
    Superscript,
    Subscript,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Emphasis {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strike: bool,
    pub(super) position: ScriptPosition,
    pub(super) font_size_half_points: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ToggleValue {
    #[default]
    Inherit,
    Off,
    On,
    Invert,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct EmphasisPatch {
    bold: Option<ToggleValue>,
    italic: Option<ToggleValue>,
    underline: Option<bool>,
    strike: Option<ToggleValue>,
    position: Option<ScriptPosition>,
    font_size_half_points: Option<u16>,
}

impl EmphasisPatch {
    pub(super) fn apply(self, base: Emphasis) -> Emphasis {
        Emphasis {
            bold: apply_toggle(base.bold, self.bold),
            italic: apply_toggle(base.italic, self.italic),
            underline: self.underline.unwrap_or(base.underline),
            strike: apply_toggle(base.strike, self.strike),
            position: self.position.unwrap_or(base.position),
            font_size_half_points: self.font_size_half_points.or(base.font_size_half_points),
        }
    }
}

fn apply_toggle(base: bool, value: Option<ToggleValue>) -> bool {
    match value.unwrap_or_default() {
        ToggleValue::Inherit => base,
        ToggleValue::Off => false,
        ToggleValue::On => true,
        ToggleValue::Invert => !base,
    }
}

#[derive(Clone, Debug)]
pub(super) struct StyleSpan {
    pub(super) positions: Range<usize>,
    pub(super) style: EmphasisPatch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ParagraphAlignment {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ParagraphStyle {
    pub(super) heading_level: Option<u8>,
    /// Zero means this paragraph has no automatic list formatting.
    pub(super) list_id: u16,
    pub(super) list_level: u8,
    pub(super) list_kind: Option<ListKind>,
    pub(super) list_definition_id: u32,
    pub(super) list_start_at: u16,
    /// Word's one-time `fStartAt` restart value for this LFO and level.
    pub(super) list_start_override: Option<u16>,
    /// Current LVL `fLegal` flag for custom marker templates.
    pub(super) list_legal_numbering: bool,
    /// Per-level LVLF restart thresholds for the active list definition.
    /// `None` uses Word's default threshold equal to that level's index.
    pub(super) list_restart_limits: [Option<u8>; 9],
    /// LVLF `ixchFollow`: tab (0), space (1), or nothing (2).
    pub(super) list_marker_follow: u8,
    /// Bounded LVLF `grpprlChpx` character formatting for the marker text.
    pub(super) list_marker_emphasis: Emphasis,
    pub(super) alignment: ParagraphAlignment,
    pub(super) page_break_before: bool,
    /// Word `sprmPFKeep`: keep this paragraph on one page when possible.
    pub(super) keep_together: bool,
    /// Word `sprmPFKeepFollow`: keep the next paragraph on the same page.
    pub(super) keep_with_next: bool,
    /// Uniform, left-aligned custom Word tab stops, in twips.
    pub(super) tab_stop_twips: [i16; 64],
    pub(super) tab_stop_count: u8,
    /// Document-level automatic tab interval from DopBase.dxaTab.
    pub(super) default_tab_stop_twips: u16,
    pub(super) left_indent_twips: Option<i16>,
    pub(super) right_indent_twips: Option<i16>,
    pub(super) first_line_indent_twips: Option<i16>,
    pub(super) space_before_twips: Option<u16>,
    pub(super) space_after_twips: Option<u16>,
    /// Word multiplier line spacing, in thousandths (1000 = single spacing).
    pub(super) line_height_factor_milli: Option<u16>,
    /// Word exact line spacing in twips. Minimum spacing is stored separately
    /// because it must preserve the natural height of each line.
    pub(super) line_height_exact_twips: Option<u16>,
    /// Word minimum line spacing in twips, applied as a floor to natural metrics.
    pub(super) line_height_minimum_twips: Option<u16>,
    /// Top-level Word 97 table visibility. Nested tables remain unsupported.
    pub(super) in_table: bool,
    pub(super) table_depth: u32,
    /// `sprmTTableHeader` on this row; only an initial contiguous run is honored.
    pub(super) table_header: bool,
    pub(super) table_terminator: bool,
    /// `sprmTFCantSplit`: avoid breaking this table row across pages.
    pub(super) table_row_keep_together: bool,
    /// `sprmTFKeepFollow`: avoid a break between this row and the next row.
    pub(super) table_row_keep_with_next: bool,
    /// Column count from the row's explicit `sprmTDefTable` definition.
    pub(super) table_columns: Option<u8>,
    /// Proportional widths from `sprmTDefTable`, in hundredths of one percent.
    /// Only the first `table_columns` entries are meaningful.
    pub(super) table_column_widths: [u16; 63],
    /// `TC80.vertAlign` defaults for this row, one value per table column.
    pub(super) table_cell_vertical_alignments: [TableCellVerticalAlignment; 63],
    /// `TC80.vertMerge` / `sprmTVertMerge`: 0 clear, 1 continuation, 3 restart.
    pub(super) table_cell_vertical_merge_flags: [u8; 63],
    /// `TC80.horzMerge` colspans. A zero marks a merged continuation cell.
    pub(super) table_cell_colspans: [u8; 63],
    pub(super) character: Emphasis,
}

impl Default for ParagraphStyle {
    fn default() -> Self {
        Self {
            heading_level: None,
            list_id: 0,
            list_level: 0,
            list_kind: None,
            list_definition_id: 0,
            list_start_at: 0,
            list_start_override: None,
            list_legal_numbering: false,
            list_restart_limits: [None; 9],
            list_marker_follow: 0,
            list_marker_emphasis: Emphasis::default(),
            alignment: ParagraphAlignment::Left,
            page_break_before: false,
            keep_together: false,
            keep_with_next: false,
            tab_stop_twips: [0; 64],
            tab_stop_count: 0,
            default_tab_stop_twips: 0,
            left_indent_twips: None,
            right_indent_twips: None,
            first_line_indent_twips: None,
            space_before_twips: None,
            space_after_twips: None,
            line_height_factor_milli: None,
            line_height_exact_twips: None,
            line_height_minimum_twips: None,
            in_table: false,
            table_depth: 0,
            table_header: false,
            table_terminator: false,
            table_row_keep_together: false,
            table_row_keep_with_next: false,
            table_columns: None,
            table_column_widths: [0; 63],
            table_cell_vertical_alignments: [TableCellVerticalAlignment::Top; 63],
            table_cell_vertical_merge_flags: [0; 63],
            table_cell_colspans: [0; 63],
            character: Emphasis::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum TableCellVerticalAlignment {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Debug)]
pub(super) struct ParagraphSpan {
    pub(super) positions: Range<usize>,
    pub(super) style: ParagraphStyle,
}

#[derive(Clone)]
struct PhysicalRun {
    bytes: Range<usize>,
    style: EmphasisPatch,
}

#[derive(Clone)]
struct PhysicalParagraphRun {
    bytes: Range<usize>,
    style: ParagraphStyle,
}

fn sprm_operand_len(code: u16) -> Result<usize, String> {
    let spra = usize::from(code >> 13);
    match spra {
        0 | 1 => Ok(1),
        2 => Ok(2),
        3 => Ok(4),
        4 | 5 => Ok(2),
        7 => Ok(3),
        // Variable-length and newer operand forms are outside this bounded
        // reader subset. None of the admitted paragraph properties uses them.
        _ => Err("Unsupported variable-length Word paragraph property".into()),
    }
}

/// `sprmTDefTable` and `sprmTVertMerge` are spra=6 exceptions. TDefTable
/// uses a 16-bit `cb`; VertMerge uses the one-byte length in its operand.
fn table_definition_len(sprms: &[u8], operand_at: usize) -> Result<usize, String> {
    let cb = usize::from(u16le(sprms, operand_at)?);
    let len = cb
        .checked_add(1)
        .ok_or("Word table definition length overflow")?;
    if len < 3
        || operand_at
            .checked_add(len)
            .is_none_or(|end| end > sprms.len())
    {
        return Err("Truncated Word table definition".into());
    }
    Ok(len)
}

fn table_vertical_merge_len(sprms: &[u8], operand_at: usize) -> Result<usize, String> {
    let cb = *sprms
        .get(operand_at)
        .ok_or("Truncated Word vertical-merge operand")?;
    if cb != 2 {
        return Err("Invalid Word vertical-merge operand length".into());
    }
    let len = usize::from(cb) + 1;
    if operand_at
        .checked_add(len)
        .is_none_or(|end| end > sprms.len())
    {
        return Err("Truncated Word vertical-merge operand".into());
    }
    Ok(len)
}

fn paragraph_tabs_operand_len(sprms: &[u8], operand_at: usize) -> Result<usize, String> {
    let cb = usize::from(
        *sprms
            .get(operand_at)
            .ok_or("Truncated Word paragraph tab-stop operand")?,
    );
    if !(2..=255).contains(&cb) {
        return Err("Invalid Word paragraph tab-stop operand length".into());
    }
    let len = cb.checked_add(1).ok_or("Word tab-stop length overflow")?;
    if operand_at
        .checked_add(len)
        .is_none_or(|end| end > sprms.len())
    {
        return Err("Truncated Word paragraph tab-stop operand".into());
    }
    Ok(len)
}

fn apply_paragraph_tab_stops(style: &mut ParagraphStyle, operand: &[u8]) -> Result<(), String> {
    let (&cb, rest) = operand
        .split_first()
        .ok_or("Truncated Word paragraph tab-stop operand")?;
    if usize::from(cb).checked_add(1) != Some(operand.len()) {
        return Err("Invalid Word paragraph tab-stop operand length".into());
    }
    let (&deleted_count, rest) = rest
        .split_first()
        .ok_or("Truncated Word tab-stop deletion list")?;
    let deleted_count = usize::from(deleted_count);
    if deleted_count > 64 {
        return Err("Word tab-stop deletion list exceeds the limit".into());
    }
    let deleted_bytes = deleted_count
        .checked_mul(2)
        .ok_or("Word tab-stop deletion count overflow")?;
    let (deleted, rest) = rest
        .split_at_checked(deleted_bytes)
        .ok_or("Truncated Word tab-stop deletion list")?;
    let deleted_positions: Vec<i16> = deleted
        .chunks_exact(2)
        .map(|value| i16::from_le_bytes([value[0], value[1]]))
        .collect();
    if deleted_positions.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err("Word tab-stop deletions are not ordered".into());
    }
    if deleted_count != 0 {
        return Err("Word paragraph tab-stop deletions are unsupported".into());
    }

    let (&added_count, rest) = rest
        .split_first()
        .ok_or("Truncated Word tab-stop addition list")?;
    let added_count = usize::from(added_count);
    if added_count > 64 {
        return Err("Word tab-stop addition list exceeds the limit".into());
    }
    let positions_bytes = added_count
        .checked_mul(2)
        .ok_or("Word tab-stop addition count overflow")?;
    let (positions, leaders) = rest
        .split_at_checked(positions_bytes)
        .ok_or("Truncated Word tab-stop positions")?;
    if leaders.len() != added_count {
        return Err("Invalid Word tab-stop addition length".into());
    }
    let additions: Vec<i16> = positions
        .chunks_exact(2)
        .map(|value| i16::from_le_bytes([value[0], value[1]]))
        .collect();
    if additions.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err("Word tab-stop additions are not ordered".into());
    }
    if leaders.iter().any(|value| value & 0x3f != 0) {
        return Err("Word tab-stop alignment or leader is unsupported".into());
    }

    let mut combined = Vec::with_capacity(usize::from(style.tab_stop_count) + added_count);
    combined.extend_from_slice(&style.tab_stop_twips[..usize::from(style.tab_stop_count)]);
    combined.extend_from_slice(&additions);
    combined.sort_unstable();
    combined.dedup();
    if combined.len() > 64
        || combined
            .iter()
            .any(|position| *position <= 0 || *position > 1440)
    {
        return Err("Word custom tab stops exceed the reading limit".into());
    }
    if let Some(step) = combined.first().copied()
        && combined
            .iter()
            .enumerate()
            .any(|(index, position)| i32::from(*position) != i32::from(step) * (index as i32 + 1))
    {
        return Err("Nonuniform Word paragraph tab stops are unsupported".into());
    }
    if !combined.is_empty()
        && (style.default_tab_stop_twips == 0
            || u16::try_from(combined[0]).ok() != Some(style.default_tab_stop_twips))
    {
        return Err("Word custom stops do not match the automatic tab interval".into());
    }
    style.tab_stop_twips = [0; 64];
    style.tab_stop_twips[..combined.len()].copy_from_slice(&combined);
    style.tab_stop_count = combined.len() as u8;
    Ok(())
}

fn table_definition_columns(
    operand: &[u8],
) -> Result<
    (
        u8,
        [u16; 63],
        [TableCellVerticalAlignment; 63],
        [u8; 63],
        [u8; 63],
    ),
    String,
> {
    if operand.len() < 3 {
        return Err("Truncated Word table definition".into());
    }
    let cb = usize::from(u16le(operand, 0)?);
    if cb.checked_add(1) != Some(operand.len()) {
        return Err("Invalid Word table definition length".into());
    }
    let columns = operand[2];
    if !(1..=63).contains(&columns) {
        return Err("Unsupported Word table column count".into());
    }
    let edges_len = (usize::from(columns) + 1)
        .checked_mul(2)
        .ok_or("Word table edge count overflow")?;
    let edges_start = 3usize;
    let edges_end = edges_start
        .checked_add(edges_len)
        .ok_or("Word table edge range overflow")?;
    let edges = operand
        .get(edges_start..edges_end)
        .ok_or("Truncated Word table cell edges")?;
    let positions: Vec<i16> = edges
        .chunks_exact(2)
        .map(|edge| i16::from_le_bytes([edge[0], edge[1]]))
        .collect();
    if positions.windows(2).any(|pair| pair[0] > pair[1]) {
        return Err("Word table cell edges are not ordered".into());
    }
    let mut widths = [0; 63];
    let total_width = i32::from(positions[usize::from(columns)]) - i32::from(positions[0]);
    if total_width > 0 {
        let mut assigned = 0u32;
        let mut last_nonzero = None;
        for column in 0..usize::from(columns) {
            let width = i32::from(positions[column + 1]) - i32::from(positions[column]);
            if width > 0 {
                last_nonzero = Some(column);
                let basis_points = (width as u32 * 10_000) / total_width as u32;
                widths[column] = basis_points as u16;
                assigned += basis_points;
            }
        }
        if let Some(column) = last_nonzero {
            widths[column] += (10_000 - assigned) as u16;
        }
    }
    let cells = operand
        .get(edges_end..)
        .ok_or("Truncated Word table cell formatting")?;
    if cells.len() % 20 != 0 || cells.len() / 20 != usize::from(columns) {
        return Err("Invalid Word table cell formatting length".into());
    }
    // TC80 starts with TCGRF. Horizontal and vertical merge flags have bounded
    // HTML representations; rotated text flow remains outside this subset.
    let mut vertical_alignments = [TableCellVerticalAlignment::Top; 63];
    let mut horizontal_merges = [0; 63];
    let mut vertical_merges = [0; 63];
    for (column, cell) in cells.chunks_exact(20).enumerate() {
        let flags = u16le(cell, 0)?;
        if flags & 0x001c != 0 {
            return Err("Rotated Word table text flow is unsupported".into());
        }
        if flags & 0xfe00 != 0 {
            return Err("Unsupported Word table cell sizing flags".into());
        }
        horizontal_merges[column] = (flags & 0x0003) as u8;
        vertical_merges[column] = ((flags & 0x0060) >> 5) as u8;
        if !matches!(vertical_merges[column], 0 | 1 | 3) {
            return Err("Invalid Word table vertical-merge flag".into());
        }
        vertical_alignments[column] = match (flags & 0x0180) >> 7 {
            0 => TableCellVerticalAlignment::Top,
            1 => TableCellVerticalAlignment::Center,
            2 => TableCellVerticalAlignment::Bottom,
            _ => return Err("Invalid Word table cell vertical alignment".into()),
        };
    }
    let colspans = horizontal_merge_colspans(&horizontal_merges[..usize::from(columns)])?;
    Ok((
        columns,
        widths,
        vertical_alignments,
        colspans,
        vertical_merges,
    ))
}

fn apply_table_vertical_merge(style: &mut ParagraphStyle, operand: &[u8]) -> Result<(), String> {
    if operand.len() != 3 || operand[0] != 2 {
        return Err("Invalid Word vertical-merge operand".into());
    }
    let columns = usize::from(
        style
            .table_columns
            .ok_or("Word vertical merge appears before its row definition")?,
    );
    let cell = usize::from(operand[1]);
    let flag = operand[2];
    if cell >= columns || !matches!(flag, 0 | 1 | 3) {
        return Err("Word vertical merge is outside its row or invalid".into());
    }
    style.table_cell_vertical_merge_flags[cell] = flag;
    Ok(())
}

fn horizontal_merge_colspans(flags: &[u8]) -> Result<[u8; 63], String> {
    if flags.len() > 63 || flags.iter().any(|flag| *flag > 3) {
        return Err("Invalid Word table horizontal-merge flags".into());
    }
    let mut colspans = [0; 63];
    let mut cell = 0usize;
    while cell < flags.len() {
        match flags[cell] {
            0 => {
                colspans[cell] = 1;
                cell += 1;
            }
            1 => return Err("Orphan Word table merge-continuation cell".into()),
            2 | 3 => {
                let start = cell;
                cell += 1;
                while cell < flags.len() && flags[cell] == 1 {
                    cell += 1;
                }
                let span = cell - start;
                if span < 2 {
                    return Err("Word table merge has no continuation cell".into());
                }
                colspans[start] =
                    u8::try_from(span).map_err(|_| "Word table merge span overflow".to_owned())?;
            }
            _ => return Err("Invalid Word table horizontal-merge flags".into()),
        }
    }
    Ok(colspans)
}

fn apply_table_merge_range(
    style: &mut ParagraphStyle,
    operand: &[u8],
    merge: bool,
) -> Result<(), String> {
    if operand.len() != 2 {
        return Err("Invalid Word table merge range".into());
    }
    let columns = usize::from(
        style
            .table_columns
            .ok_or("Word table merge appears before its row definition")?,
    );
    let first = usize::from(operand[0]);
    let limit = usize::from(operand[1]);
    if first > limit || limit > columns {
        return Err("Word table merge range is outside its row".into());
    }
    let mut flags = [0; 63];
    for (cell, colspan) in style.table_cell_colspans[..columns]
        .iter()
        .copied()
        .enumerate()
    {
        flags[cell] = match colspan {
            0 => 1,
            1 => 0,
            2..=63 => 2,
            _ => return Err("Invalid Word table merge state".into()),
        };
    }
    if merge {
        if limit.saturating_sub(first) > 1 {
            flags[first] = 2;
            flags[first + 1..limit].fill(1);
        }
    } else {
        flags[first..limit].fill(0);
    }
    style.table_cell_colspans = horizontal_merge_colspans(&flags[..columns])?;
    Ok(())
}

fn paragraph_properties(
    papx: &[u8],
    paragraph_styles: &[Option<ParagraphStyle>],
) -> Result<ParagraphStyle, String> {
    let (&cb, rest) = papx
        .split_first()
        .ok_or("Truncated Word paragraph properties")?;
    let (group, group_len) = if cb == 0 {
        let (&cb_prime, rest) = rest
            .split_first()
            .ok_or("Truncated Word paragraph property length")?;
        if cb_prime == 0 {
            return Err("Invalid Word paragraph property length".into());
        }
        let len = usize::from(cb_prime)
            .checked_mul(2)
            .ok_or("Word paragraph property length overflow")?;
        (
            rest.get(..len)
                .ok_or("Truncated Word paragraph properties")?,
            len,
        )
    } else {
        let len = usize::from(cb)
            .checked_mul(2)
            .and_then(|len| len.checked_sub(1))
            .ok_or("Word paragraph property length overflow")?;
        (
            rest.get(..len)
                .ok_or("Truncated Word paragraph properties")?,
            len,
        )
    };
    if group_len < 2 {
        return Err("Word paragraph uses an unsupported style".into());
    }

    let istd = usize::from(u16le(group, 0)?);
    let mut style = paragraph_styles
        .get(istd)
        .copied()
        .flatten()
        .ok_or("Word paragraph uses an unsupported style")?;
    if (1..=9).contains(&istd) && style.heading_level != Some(istd as u8) {
        return Err("Word paragraph uses an unsupported heading style".into());
    }
    apply_paragraph_sprms(&mut style, &group[2..group_len])?;
    validate_custom_tab_placement(&style)?;
    Ok(style)
}

fn validate_custom_tab_placement(style: &ParagraphStyle) -> Result<(), String> {
    if style.tab_stop_count > 0
        && (style.left_indent_twips.is_some_and(|value| value != 0)
            || style
                .first_line_indent_twips
                .is_some_and(|value| value != 0))
    {
        return Err("Word custom tabs with paragraph indentation are unsupported".into());
    }
    Ok(())
}

fn apply_paragraph_sprms(style: &mut ParagraphStyle, sprms: &[u8]) -> Result<(), String> {
    let mut at = 0usize;
    while at < sprms.len() {
        let code = u16le(sprms, at)?;
        at = at
            .checked_add(2)
            .ok_or("Word paragraph property overflow")?;
        if code == 0xc615 {
            return Err("The sprmPChgTabs operand is unsupported".into());
        }
        let operand_len = if code == 0xd608 {
            table_definition_len(sprms, at)?
        } else if code == 0xd62b {
            table_vertical_merge_len(sprms, at)?
        } else if code == 0xc60d {
            paragraph_tabs_operand_len(sprms, at)?
        } else {
            sprm_operand_len(code)?
        };
        let end = at
            .checked_add(operand_len)
            .ok_or("Word paragraph property overflow")?;
        let operand = sprms
            .get(at..end)
            .ok_or("Truncated Word paragraph property operand")?;
        let sgc = (code >> 10) & 0x7;
        let f_spec = code & 0x0200 != 0;
        if code == 0xd608 {
            let (columns, widths, vertical_alignments, colspans, vertical_merges) =
                table_definition_columns(operand)?;
            style.table_columns = Some(columns);
            style.table_column_widths = widths;
            style.table_cell_vertical_alignments = vertical_alignments;
            style.table_cell_colspans = colspans;
            style.table_cell_vertical_merge_flags = vertical_merges;
            at = end;
            continue;
        }
        if code == 0xd62b {
            apply_table_vertical_merge(style, operand)?;
            at = end;
            continue;
        }
        if code == 0x3404 {
            style.table_header = match operand[0] {
                0 => false,
                1 => true,
                _ => return Err("Invalid Word table-header operand".into()),
            };
            at = end;
            continue;
        }
        if code == 0x3403 || code == 0x3466 {
            style.table_row_keep_together = match operand[0] {
                0 => false,
                1 => true,
                _ => return Err("Invalid Word table row keep operand".into()),
            };
            at = end;
            continue;
        }
        if code == 0x3619 {
            style.table_row_keep_with_next = match operand[0] {
                0 => false,
                1 => true,
                _ => return Err("Invalid Word table keep-follow operand".into()),
            };
            at = end;
            continue;
        }
        if code == 0x5624 || code == 0x5625 {
            apply_table_merge_range(style, operand, code == 0x5624)?;
            at = end;
            continue;
        }
        if code == 0xc60d {
            apply_paragraph_tab_stops(style, operand)?;
            at = end;
            continue;
        }
        if sgc != 1 || f_spec {
            return Err("Unsupported Word paragraph property class".into());
        }
        match code {
            0x260a if operand_len == 1 => {
                style.list_level = operand[0];
            }
            0x460b if operand_len == 2 => {
                style.list_id = u16le(operand, 0)?;
            }
            // Both the Word 97 and later paragraph-justification SPRMs are
            // accepted. In a sequence the last one wins, as MS-DOC specifies.
            0x2403 | 0x2461 if operand_len == 1 => {
                style.alignment = match operand[0] {
                    0 => ParagraphAlignment::Left,
                    1 => ParagraphAlignment::Center,
                    2 => ParagraphAlignment::Right,
                    3 => ParagraphAlignment::Justify,
                    _ => return Err("Unsupported Word paragraph alignment".into()),
                };
            }
            0x2407 if operand_len == 1 => {
                style.page_break_before = match operand[0] {
                    0 => false,
                    1 => true,
                    _ => return Err("Invalid Word page-break operand".into()),
                };
            }
            0x2405 if operand_len == 1 => {
                style.keep_together = match operand[0] {
                    0 => false,
                    1 => true,
                    _ => return Err("Invalid Word keep-together operand".into()),
                };
            }
            0x2406 if operand_len == 1 => {
                style.keep_with_next = match operand[0] {
                    0 => false,
                    1 => true,
                    _ => return Err("Invalid Word keep-with-next operand".into()),
                };
            }
            0x2416 if operand_len == 1 => {
                style.in_table = match operand[0] {
                    0 => false,
                    1 => true,
                    _ => return Err("Invalid Word in-table operand".into()),
                };
            }
            0x2417 if operand_len == 1 => {
                style.table_terminator = match operand[0] {
                    0 => false,
                    1 => true,
                    _ => return Err("Invalid Word table-row operand".into()),
                };
            }
            0x6649 if operand_len == 4 => {
                style.table_depth = u32le(operand, 0)?;
                if style.table_depth > 1 {
                    return Err("Nested Word tables are unsupported".into());
                }
            }
            0xa413 if operand_len == 2 => {
                let twips = u16::from_le_bytes([operand[0], operand[1]]);
                if twips > 1440 {
                    return Err("Word paragraph space before exceeds the reading limit".into());
                }
                style.space_before_twips = Some(twips);
            }
            0xa414 if operand_len == 2 => {
                let twips = u16::from_le_bytes([operand[0], operand[1]]);
                if twips > 1440 {
                    return Err("Word paragraph space after exceeds the reading limit".into());
                }
                style.space_after_twips = Some(twips);
            }
            0x6412 if operand_len == 4 => {
                let line_twips = u16le(operand, 0)?;
                let multiplier = u16le(operand, 2)?;
                if multiplier > 1 {
                    return Err("Invalid Word line-spacing multiplier flag".into());
                }
                if multiplier == 1 {
                    if !(240..=720).contains(&line_twips) {
                        return Err("Word line-spacing multiplier exceeds the reading range".into());
                    }
                    style.line_height_factor_milli =
                        Some(((u32::from(line_twips) * 1000 + 120) / 240) as u16);
                    style.line_height_exact_twips = None;
                    style.line_height_minimum_twips = None;
                } else if line_twips >= 0x8440 {
                    let exact_twips = 0u16.wrapping_sub(line_twips);
                    if !(1..=1440).contains(&exact_twips) {
                        return Err("Word exact line spacing exceeds the reading limit".into());
                    }
                    style.line_height_factor_milli = None;
                    style.line_height_exact_twips = Some(exact_twips);
                    style.line_height_minimum_twips = None;
                } else if line_twips <= 1440 {
                    style.line_height_factor_milli = None;
                    style.line_height_exact_twips = None;
                    style.line_height_minimum_twips = Some(line_twips);
                } else {
                    return Err("Invalid Word line-spacing twips".into());
                }
            }
            // Word 97 stores physical left/right indents; later logical forms
            // are accepted as equivalent in this LTR-only visibility subset.
            0x840f | 0x845e if operand_len == 2 => {
                let twips = i16::from_le_bytes([operand[0], operand[1]]);
                if i32::from(twips).abs() > 1440 {
                    return Err("Word paragraph left indent exceeds the reading limit".into());
                }
                style.left_indent_twips = Some(twips);
            }
            0x840e | 0x845d if operand_len == 2 => {
                let twips = i16::from_le_bytes([operand[0], operand[1]]);
                if i32::from(twips).abs() > 1440 {
                    return Err("Word paragraph right indent exceeds the reading limit".into());
                }
                style.right_indent_twips = Some(twips);
            }
            0x8411 | 0x8460 if operand_len == 2 => {
                let twips = i16::from_le_bytes([operand[0], operand[1]]);
                if i32::from(twips).abs() > 1440 {
                    return Err("Word paragraph first-line indent exceeds the reading limit".into());
                }
                style.first_line_indent_twips = Some(twips);
            }
            _ => return Err("Unsupported Word paragraph property".into()),
        }
        at = end;
    }
    if style.in_table != (style.table_depth == 1)
        || style.list_level > 8
        || style.table_terminator != style.table_columns.is_some()
        || (style.table_terminator && !style.in_table)
        || (style.table_row_keep_together && (!style.table_terminator || !style.in_table))
        || (style.table_row_keep_with_next && (!style.table_terminator || !style.in_table))
    {
        return Err("Inconsistent Word table paragraph properties".into());
    }
    Ok(())
}

fn character_properties(group: &[u8]) -> Result<EmphasisPatch, String> {
    let mut style = EmphasisPatch::default();
    let mut seen_bold = false;
    let mut seen_italic = false;
    let mut seen_underline = false;
    let mut seen_strike = false;
    let mut seen_position = false;
    let mut seen_font_size = false;
    let mut at = 0usize;
    while at < group.len() {
        let code = u16le(group, at)?;
        at = at
            .checked_add(2)
            .ok_or("Word character property overflow")?;
        let operand_len = sprm_operand_len(code)?;
        let end = at
            .checked_add(operand_len)
            .ok_or("Word character property overflow")?;
        let operand = group
            .get(at..end)
            .ok_or("Truncated Word character property operand")?;
        if (code >> 10) & 0x7 != 2 {
            return Err("Unsupported Word character property class".into());
        }
        match code {
            0x0835 if operand_len == 1 && !seen_bold => {
                style.bold = Some(toggle(operand[0])?);
                seen_bold = true;
            }
            0x0836 if operand_len == 1 && !seen_italic => {
                style.italic = Some(toggle(operand[0])?);
                seen_italic = true;
            }
            0x0837 if operand_len == 1 && !seen_strike => {
                style.strike = Some(toggle(operand[0])?);
                seen_strike = true;
            }
            0x4a43 if operand_len == 2 && !seen_font_size => {
                let half_points = u16::from_le_bytes([operand[0], operand[1]]);
                if !(2..=144).contains(&half_points) {
                    return Err("Word character font size exceeds the reading limit".into());
                }
                style.font_size_half_points = Some(half_points);
                seen_font_size = true;
            }
            // Kul is an enumeration, not a toggle operand. Preserve only
            // no underline and a normal single underline; all other styles
            // require rendering behavior that this adapter cannot prove.
            0x2a3e if operand_len == 1 && !seen_underline => {
                style.underline = Some(match operand[0] {
                    0x00 => false,
                    0x01 => true,
                    _ => return Err("Unsupported Word underline style".into()),
                });
                seen_underline = true;
            }
            // Iss is an enumeration; it is not a boolean or toggle operand.
            0x2a48 if operand_len == 1 && !seen_position => {
                style.position = Some(match operand[0] {
                    0 => ScriptPosition::Normal,
                    1 => ScriptPosition::Superscript,
                    2 => ScriptPosition::Subscript,
                    _ => return Err("Unsupported Word script position".into()),
                });
                seen_position = true;
            }
            _ => return Err("Unsupported or repeated Word character property".into()),
        }
        at = end;
    }
    Ok(style)
}

fn toggle(operand: u8) -> Result<ToggleValue, String> {
    match operand {
        0x00 => Ok(ToggleValue::Off),
        0x01 => Ok(ToggleValue::On),
        0x80 => Ok(ToggleValue::Inherit),
        0x81 => Ok(ToggleValue::Invert),
        _ => Err("Unsupported Word toggle operand".into()),
    }
}

/// Validate FKP coverage. PAPX allows bounded catalog paragraph styles and
/// direct layout properties; CHPX allows only explicitly decoded emphasis and
/// script position.
fn property_map(
    doc: &Analyzed,
    range: Range<usize>,
    paragraph: bool,
    paragraph_styles: &[Option<ParagraphStyle>],
) -> Result<(BTreeSet<usize>, Vec<PhysicalRun>, Vec<PhysicalParagraphRun>), String> {
    let plc = bytes(&doc.table, range)?;
    if plc.len() < 12 || (plc.len() - 4) % 8 != 0 {
        return Err("Invalid Word property index".into());
    }
    let count = (plc.len() - 4) / 8;
    if count == 0 || count > 4096 {
        return Err("Word property index exceeds its limit".into());
    }
    let pn_base = (count + 1) * 4;
    let mut boundaries = Vec::with_capacity(count + 1);
    for i in 0..=count {
        boundaries.push(u32le(plc, i * 4)? as usize);
    }
    if boundaries.windows(2).any(|p| p[0] >= p[1]) {
        return Err("Unsorted Word property boundaries".into());
    }
    for piece in &doc.pieces {
        if piece.bytes.start < boundaries[0] || piece.bytes.end > boundaries[count] {
            return Err("Word property coverage is incomplete".into());
        }
    }
    let mut pages = BTreeSet::new();
    let mut styled = Vec::new();
    let mut paragraph_runs = Vec::new();
    for i in 0..count {
        let pn = u32le(plc, pn_base + i * 4)?;
        if pn >> 22 != 0 {
            return Err("Unsupported Word property page number".into());
        }
        let start = (pn as usize)
            .checked_mul(512)
            .ok_or("Word property page overflow")?;
        let end = start
            .checked_add(512)
            .ok_or("Word property page overflow")?;
        if start < doc.fib_end
            || !pages.insert(start)
            || doc
                .pieces
                .iter()
                .any(|piece| piece.bytes.start < end && start < piece.bytes.end)
        {
            return Err("Word property pages overlap text or each other".into());
        }
        let page = bytes(&doc.word, start..end)?;
        let runs = usize::from(page[511]);
        let width = if paragraph { 13 } else { 1 };
        let records = (runs + 1)
            .checked_mul(4)
            .and_then(|v| v.checked_add(runs * width))
            .ok_or("Word property page overflow")?;
        if runs == 0 || records > 511 {
            return Err("Invalid Word property page".into());
        }
        let mut offsets = Vec::with_capacity(runs + 1);
        for j in 0..=runs {
            offsets.push(u32le(page, j * 4)? as usize);
        }
        if offsets.windows(2).any(|p| p[0] >= p[1])
            || offsets[0] > boundaries[i]
            || offsets[runs] < boundaries[i + 1]
        {
            return Err("Word property page coverage is invalid".into());
        }
        let base = (runs + 1) * 4;
        let mut groups: Vec<Range<usize>> = Vec::new();
        let paragraph_offsets: Vec<usize> = if paragraph {
            (0..runs)
                .map(|j| usize::from(page[base + j * width]) * 2)
                .collect()
        } else {
            Vec::new()
        };
        for j in 0..runs {
            let offset = usize::from(page[base + j * width]) * 2;
            if !paragraph {
                let style = if offset == 0 {
                    EmphasisPatch::default()
                } else {
                    if offset < records || offset >= 511 {
                        return Err("Word character property offset is invalid".into());
                    }
                    let end = offset
                        .checked_add(1 + usize::from(page[offset]))
                        .filter(|&end| end <= 511)
                        .ok_or("Word character property is truncated")?;
                    let group = offset..end;
                    if groups
                        .iter()
                        .any(|old| old != &group && old.start < group.end && group.start < old.end)
                    {
                        return Err("Word character property groups overlap".into());
                    }
                    groups.push(group.clone());
                    character_properties(&page[group.start + 1..group.end])?
                };
                if style != EmphasisPatch::default() {
                    let start = offsets[j].max(boundaries[i]);
                    let end = offsets[j + 1].min(boundaries[i + 1]);
                    if start < end {
                        if styled.len() >= MAX_STYLE_RUNS {
                            return Err("Word has too many styled runs".into());
                        }
                        styled.push(PhysicalRun {
                            bytes: start..end,
                            style,
                        });
                    }
                }
            } else {
                if offset != 0 && (offset < records || offset >= 511) {
                    return Err("Word paragraph property offset is invalid".into());
                }
                let style = if offset == 0 {
                    paragraph_styles
                        .first()
                        .copied()
                        .flatten()
                        .ok_or("Word stylesheet has no usable Normal style")?
                } else {
                    let limit = paragraph_offsets
                        .iter()
                        .copied()
                        .filter(|candidate| *candidate > offset)
                        .min()
                        .unwrap_or(511);
                    paragraph_properties(&page[offset..limit], paragraph_styles)?
                };
                let default_style = ParagraphStyle {
                    default_tab_stop_twips: doc.default_tab_stop_twips,
                    ..ParagraphStyle::default()
                };
                if style != default_style {
                    let start = offsets[j].max(boundaries[i]);
                    let end = offsets[j + 1].min(boundaries[i + 1]);
                    if start < end {
                        if paragraph_runs.len() >= MAX_STYLE_RUNS {
                            return Err("Word has too many styled paragraphs".into());
                        }
                        paragraph_runs.push(PhysicalParagraphRun {
                            bytes: start..end,
                            style,
                        });
                    }
                }
            }
        }
    }
    styled.sort_unstable_by_key(|run| run.bytes.start);
    paragraph_runs.sort_unstable_by_key(|run| run.bytes.start);
    Ok((pages, styled, paragraph_runs))
}

pub(super) fn prove(doc: &Analyzed) -> Result<(Vec<StyleSpan>, Vec<ParagraphSpan>), String> {
    let paragraph_styles = stylesheet_paragraph_styles(
        bytes(&doc.table, doc.stylesheet.clone())?,
        doc.default_tab_stop_twips,
    )?;
    let (chpx, runs, _) = property_map(doc, doc.chpx.clone(), false, &paragraph_styles)?;
    let (papx, _, paragraph_runs) = property_map(doc, doc.papx.clone(), true, &paragraph_styles)?;
    if !chpx.is_disjoint(&papx) {
        return Err("Word character and paragraph property pages overlap".into());
    }
    let mut spans = Vec::new();
    for piece in &doc.pieces {
        let width = if piece.compressed { 1 } else { 2 };
        let first = runs.partition_point(|run| run.bytes.end <= piece.bytes.start);
        for run in runs[first..]
            .iter()
            .take_while(|run| run.bytes.start < piece.bytes.end)
        {
            let start = run.bytes.start.max(piece.bytes.start) - piece.bytes.start;
            let end = run.bytes.end.min(piece.bytes.end) - piece.bytes.start;
            if start % width != 0 || end % width != 0 {
                return Err("Word style splits a text code unit".into());
            }
            let start = piece.positions.start + start / width;
            let end = piece.positions.start + end / width;
            // A formatting edge cannot split a UTF-16 surrogate pair.
            for boundary in [start, end] {
                if boundary > 0
                    && boundary < doc.units.len()
                    && (0xd800..=0xdbff).contains(&doc.units[boundary - 1])
                    && (0xdc00..=0xdfff).contains(&doc.units[boundary])
                {
                    return Err("Word style splits a Unicode character".into());
                }
            }
            if start < end {
                if spans.len() >= MAX_STYLE_RUNS {
                    return Err("Word has too many styled spans".into());
                }
                spans.push(StyleSpan {
                    positions: start..end,
                    style: run.style,
                });
            }
        }
    }
    spans.sort_unstable_by_key(|span| span.positions.start);
    if spans
        .windows(2)
        .any(|items| items[0].positions.end > items[1].positions.start)
    {
        return Err("Word styled spans overlap".into());
    }
    let mut paragraph_spans = Vec::new();
    for piece in &doc.pieces {
        let width = if piece.compressed { 1 } else { 2 };
        let first = paragraph_runs.partition_point(|run| run.bytes.end <= piece.bytes.start);
        for run in paragraph_runs[first..]
            .iter()
            .take_while(|run| run.bytes.start < piece.bytes.end)
        {
            let start = run.bytes.start.max(piece.bytes.start) - piece.bytes.start;
            let end = run.bytes.end.min(piece.bytes.end) - piece.bytes.start;
            if start % width != 0 || end % width != 0 {
                return Err("Word paragraph style splits a text code unit".into());
            }
            let start = piece.positions.start + start / width;
            let end = piece.positions.start + end / width;
            if start < end {
                if paragraph_spans.len() >= MAX_STYLE_RUNS {
                    return Err("Word has too many styled paragraph spans".into());
                }
                paragraph_spans.push(ParagraphSpan {
                    positions: start..end,
                    style: run.style,
                });
            }
        }
    }
    paragraph_spans.sort_unstable_by_key(|span| span.positions.start);
    if paragraph_spans
        .windows(2)
        .any(|items| items[0].positions.end > items[1].positions.start)
    {
        return Err("Word paragraph styles overlap".into());
    }
    for span in &mut paragraph_spans {
        if span.style.list_id == 0 {
            continue;
        }
        if span.style.heading_level.is_some()
            || (span.style.in_table && span.style.table_depth != 1)
            || (!span.style.in_table && span.style.table_depth != 0)
        {
            return Err("Styled Word lists are unsupported".into());
        }
        let instance = doc
            .list_instances
            .get(usize::from(span.style.list_id - 1))
            .ok_or("Word paragraph refers to a missing list")?;
        let level_count = instance.levels.len();
        if !matches!(level_count, 1 | 9) || usize::from(span.style.list_level) >= level_count {
            return Err("Word paragraph refers to an unsupported list level".into());
        }
        let level = instance
            .levels
            .get(usize::from(span.style.list_level))
            .ok_or("Word paragraph refers to an unsupported list level")?
            .clone();
        let list_id = span.style.list_id;
        let list_level = span.style.list_level;
        let original_structure = span.style;
        apply_paragraph_sprms(&mut span.style, &level.paragraph_sprms)?;
        validate_custom_tab_placement(&span.style)?;
        if span.style.list_id != list_id
            || span.style.list_level != list_level
            || span.style.in_table != original_structure.in_table
            || span.style.table_depth != original_structure.table_depth
            || span.style.table_header != original_structure.table_header
            || span.style.table_terminator != original_structure.table_terminator
            || span.style.table_row_keep_together != original_structure.table_row_keep_together
            || span.style.table_row_keep_with_next != original_structure.table_row_keep_with_next
            || span.style.table_columns != original_structure.table_columns
            || span.style.table_column_widths != original_structure.table_column_widths
            || span.style.table_cell_vertical_alignments
                != original_structure.table_cell_vertical_alignments
            || span.style.table_cell_vertical_merge_flags
                != original_structure.table_cell_vertical_merge_flags
            || span.style.table_cell_colspans != original_structure.table_cell_colspans
        {
            return Err("Word list paragraph properties alter unsupported structure".into());
        }
        span.style.list_kind = Some(level.kind.ok_or("Word list marker format is unsupported")?);
        span.style.list_definition_id = instance.definition_id;
        span.style.list_start_at = level.start_at;
        span.style.list_start_override = level.start_override;
        span.style.list_legal_numbering = level.legal_numbering;
        span.style.list_marker_emphasis =
            character_properties(&level.marker_character_sprms)?.apply(Emphasis::default());
        for (index, definition) in instance.levels.iter().enumerate() {
            span.style.list_restart_limits[index] = definition.restart_limit;
        }
        span.style.list_marker_follow = level.marker_follow;
    }
    Ok((spans, paragraph_spans))
}

#[cfg(test)]
mod tests {
    use super::{
        Emphasis, ParagraphAlignment, ParagraphStyle, TableCellVerticalAlignment,
        paragraph_properties, stylesheet_paragraph_styles, table_definition_columns,
    };

    fn papx(properties: &[u8]) -> Vec<u8> {
        papx_for(0, properties)
    }

    fn papx_for(istd: u16, properties: &[u8]) -> Vec<u8> {
        let mut group = istd.to_le_bytes().to_vec();
        group.extend_from_slice(properties);
        if group.len() % 2 == 0 {
            let mut result = vec![0, (group.len() / 2) as u8];
            result.extend_from_slice(&group);
            result
        } else {
            let mut result = vec![((group.len() + 1) / 2) as u8];
            result.extend_from_slice(&group);
            result
        }
    }

    fn tab_changes(positions: &[i16], descriptors: &[u8], deletions: &[i16]) -> Vec<u8> {
        assert_eq!(positions.len(), descriptors.len());
        let mut operand = vec![0, deletions.len() as u8];
        for position in deletions {
            operand.extend_from_slice(&position.to_le_bytes());
        }
        operand.push(positions.len() as u8);
        for position in positions {
            operand.extend_from_slice(&position.to_le_bytes());
        }
        operand.extend_from_slice(descriptors);
        operand[0] = (operand.len() - 1) as u8;
        let mut sprm = vec![0x0d, 0xc6]; // sprmPChgTabsPapx
        sprm.extend_from_slice(&operand);
        sprm
    }

    fn built_in_headings() -> Vec<Option<ParagraphStyle>> {
        (0..15)
            .map(|index| {
                (index < 10).then_some(ParagraphStyle {
                    heading_level: (index != 0).then_some(index as u8),
                    default_tab_stop_twips: 720,
                    ..ParagraphStyle::default()
                })
            })
            .collect()
    }

    fn table_definition(columns: u8, cell_flags: u16) -> Vec<u8> {
        let mut operand = vec![0, 0, columns];
        for edge in 0..=columns {
            operand.extend_from_slice(&(i16::from(edge) * 720).to_le_bytes());
        }
        for _ in 0..columns {
            operand.extend_from_slice(&cell_flags.to_le_bytes());
            operand.extend_from_slice(&[0; 18]);
        }
        let cb = (operand.len() - 1) as u16;
        operand[0..2].copy_from_slice(&cb.to_le_bytes());
        operand
    }

    fn top_level_row_mark(columns: u8, cell_flags: u16) -> Vec<u8> {
        let mut properties = vec![
            0x16, 0x24, 1, // sprmPFInTable
            0x49, 0x66, 1, 0, 0, 0, // sprmPItap: depth one
            0x17, 0x24, 1, // sprmPFTtp
            0x08, 0xd6, // sprmTDefTable
        ];
        properties.extend(table_definition(columns, cell_flags));
        papx(&properties)
    }

    fn style_record(sti: u16, style_type: u16, name: &str, character: bool) -> Vec<u8> {
        let name: Vec<_> = name.encode_utf16().collect();
        let len = if character {
            16 + name.len() * 2
        } else {
            20 + name.len() * 2
        };
        let mut style = vec![0; len];
        style[0..2].copy_from_slice(&sti.to_le_bytes());
        style[2..4].copy_from_slice(&style_type.to_le_bytes());
        style[4..6].copy_from_slice(&(if character { 1u16 } else { 2u16 }).to_le_bytes());
        style[6..8].copy_from_slice(&(len as u16).to_le_bytes());
        style[8..10].copy_from_slice(&0u16.to_le_bytes());
        style[10..12].copy_from_slice(&(name.len() as u16).to_le_bytes());
        for (index, unit) in name.iter().enumerate() {
            let at = 12 + index * 2;
            style[at..at + 2].copy_from_slice(&unit.to_le_bytes());
        }
        let name_end = 12 + name.len() * 2;
        if character {
            style[name_end..name_end + 2].copy_from_slice(&0u16.to_le_bytes());
            style[name_end + 2..name_end + 4].copy_from_slice(&0u16.to_le_bytes());
        } else {
            style[name_end..name_end + 2].copy_from_slice(&0u16.to_le_bytes());
            style[name_end + 2..name_end + 4].copy_from_slice(&2u16.to_le_bytes());
            style[name_end + 4..name_end + 6].copy_from_slice(&sti.to_le_bytes());
            style[name_end + 6..name_end + 8].copy_from_slice(&0u16.to_le_bytes());
        }
        style
    }

    fn heading_record(sti: u16, base: u16, sprms: &[u8], chpx: &[u8]) -> Vec<u8> {
        let name: Vec<_> = "Überschrift".encode_utf16().collect();
        let papx_len = 2 + sprms.len() + sprms.len() % 2;
        let chpx_len = chpx.len() + chpx.len() % 2;
        let len = 18 + name.len() * 2 + papx_len + chpx_len;
        let mut style = vec![0; len];
        style[0..2].copy_from_slice(&sti.to_le_bytes());
        style[2..4].copy_from_slice(&((base << 4) | 1).to_le_bytes());
        style[4..6].copy_from_slice(&2u16.to_le_bytes());
        style[6..8].copy_from_slice(&(len as u16).to_le_bytes());
        style[10..12].copy_from_slice(&(name.len() as u16).to_le_bytes());
        for (index, unit) in name.iter().enumerate() {
            let at = 12 + index * 2;
            style[at..at + 2].copy_from_slice(&unit.to_le_bytes());
        }
        let name_end = 12 + name.len() * 2;
        let papx_start = name_end + 4;
        style[name_end + 2..name_end + 4].copy_from_slice(&(papx_len as u16).to_le_bytes());
        style[papx_start..papx_start + 2].copy_from_slice(&sti.to_le_bytes());
        style[papx_start + 2..papx_start + 2 + sprms.len()].copy_from_slice(sprms);
        let chpx_len_at = name_end + 4 + papx_len;
        style[chpx_len_at..chpx_len_at + 2].copy_from_slice(&(chpx_len as u16).to_le_bytes());
        style[chpx_len_at + 2..chpx_len_at + 2 + chpx.len()].copy_from_slice(chpx);
        style
    }

    fn stylesheet_with_headings(overrides: &[(u16, u16, &[u8], &[u8])]) -> Vec<u8> {
        let mut sheet = vec![0; 20];
        sheet[0..2].copy_from_slice(&18u16.to_le_bytes());
        sheet[2..4].copy_from_slice(&15u16.to_le_bytes());
        sheet[4..6].copy_from_slice(&10u16.to_le_bytes());
        sheet[6..8].copy_from_slice(&1u16.to_le_bytes());
        sheet[10..12].copy_from_slice(&15u16.to_le_bytes());
        for index in 0..15u16 {
            let heading_override = overrides
                .iter()
                .copied()
                .find(|(heading, _, _, _)| *heading == index);
            let style = match index {
                0 => heading_override.map_or_else(
                    || style_record(0, 0xfff1, "Normal", false),
                    |(_, base, sprms, chpx)| heading_record(index, base, sprms, chpx),
                ),
                1..=9 => heading_override.map_or_else(
                    || style_record(index, 0xfff1, "Überschrift", false),
                    |(_, base, sprms, chpx)| heading_record(index, base, sprms, chpx),
                ),
                10 => style_record(65, 0xfff2, "Default Font", true),
                _ => Vec::new(),
            };
            sheet.extend_from_slice(&(style.len() as u16).to_le_bytes());
            sheet.extend_from_slice(&style);
        }
        sheet
    }

    fn stylesheet() -> Vec<u8> {
        let mut sheet = vec![0; 20];
        sheet[0..2].copy_from_slice(&18u16.to_le_bytes());
        sheet[2..4].copy_from_slice(&15u16.to_le_bytes());
        sheet[4..6].copy_from_slice(&10u16.to_le_bytes());
        sheet[6..8].copy_from_slice(&1u16.to_le_bytes());
        sheet[10..12].copy_from_slice(&15u16.to_le_bytes());
        for index in 0..15u16 {
            let style = match index {
                0 => style_record(0, 0xfff1, "Normal", false),
                1..=9 => style_record(index, 0xfff1, "Überschrift", false),
                10 => style_record(65, 0xfff2, "Default Font", true),
                _ => Vec::new(),
            };
            sheet.extend_from_slice(&(style.len() as u16).to_le_bytes());
            sheet.extend_from_slice(&style);
        }
        sheet
    }

    #[test]
    fn parses_bounded_word_alignment_and_paragraph_spacing() {
        let properties = [
            0x03, 0x24, 1, // sprmPJc80: center
            0x13, 0xa4, 0x68, 0x01, // sprmPDyaBefore: 360 twips
            0x14, 0xa4, 0x5a, 0x00, // sprmPDyaAfter: 90 twips
        ];
        assert_eq!(
            paragraph_properties(&papx(&properties), &built_in_headings()).unwrap(),
            ParagraphStyle {
                heading_level: None,
                list_id: 0,
                list_level: 0,
                list_kind: None,
                list_definition_id: 0,
                list_start_at: 0,
                list_start_override: None,
                list_legal_numbering: false,
                list_restart_limits: [None; 9],
                list_marker_follow: 0,
                list_marker_emphasis: Emphasis::default(),
                alignment: ParagraphAlignment::Center,
                page_break_before: false,
                keep_together: false,
                keep_with_next: false,
                tab_stop_twips: [0; 64],
                tab_stop_count: 0,
                default_tab_stop_twips: 720,
                left_indent_twips: None,
                right_indent_twips: None,
                first_line_indent_twips: None,
                space_before_twips: Some(360),
                space_after_twips: Some(90),
                line_height_factor_milli: None,
                line_height_exact_twips: None,
                line_height_minimum_twips: None,
                in_table: false,
                table_depth: 0,
                table_header: false,
                table_terminator: false,
                table_row_keep_together: false,
                table_row_keep_with_next: false,
                table_columns: None,
                table_column_widths: [0; 63],
                table_cell_vertical_alignments: [TableCellVerticalAlignment::Top; 63],
                table_cell_vertical_merge_flags: [0; 63],
                table_cell_colspans: [0; 63],
                character: super::Emphasis::default(),
            }
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn parses_bounded_word_multiplier_line_spacing_and_rejects_other_forms() {
        let style = paragraph_properties(
            &papx(&[0x12, 0x64, 0x68, 0x01, 0x01, 0x00]), // 1.5 × line spacing
            &built_in_headings(),
        )
        .unwrap();
        assert_eq!(style.line_height_factor_milli, Some(1500));

        let rounded = paragraph_properties(
            &papx(&[0x12, 0x64, 0x13, 0x01, 0x01, 0x00]), // 275/240 -> 1.146
            &built_in_headings(),
        )
        .unwrap();
        assert_eq!(rounded.line_height_factor_milli, Some(1146));

        // Exact/minimum twips, malformed flags, and factors outside the
        // renderer's 1–3× safe range stay fail-closed.
        for properties in [
            [0x12, 0x64, 0x68, 0x01, 0x00, 0x00],
            [0x12, 0x64, 0x68, 0x01, 0x02, 0x00],
            [0x12, 0x64, 0xef, 0x00, 0x01, 0x00],
            [0x12, 0x64, 0xd1, 0x02, 0x01, 0x00],
        ] {
            assert!(paragraph_properties(&papx(&properties), &built_in_headings()).is_err());
        }
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn parses_bounded_top_level_word_table_row_definition() {
        let style = paragraph_properties(&top_level_row_mark(2, 0), &built_in_headings()).unwrap();
        assert!(style.in_table);
        assert_eq!(style.table_depth, 1);
        assert!(!style.table_header);
        assert!(style.table_terminator);
        assert_eq!(style.table_columns, Some(2));
        assert_eq!(&style.table_column_widths[..2], &[5_000, 5_000]);
        assert_eq!(
            &style.table_cell_vertical_alignments[..2],
            &[
                TableCellVerticalAlignment::Top,
                TableCellVerticalAlignment::Top,
            ]
        );
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn parses_word_table_header_row_flag() {
        let mut properties = vec![
            0x16, 0x24, 1, // sprmPFInTable
            0x49, 0x66, 1, 0, 0, 0, // sprmPItap: depth one
            0x17, 0x24, 1, // sprmPFTtp
            0x04, 0x34, 1, // sprmTTableHeader: true
            0x08, 0xd6, // sprmTDefTable
        ];
        properties.extend(table_definition(2, 0));
        let style = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert!(style.in_table);
        assert!(style.table_header);
        assert!(style.table_terminator);
        assert_eq!(style.table_columns, Some(2));
    }

    #[test]
    fn table_definition_preserves_relative_column_widths() {
        let mut operand = vec![0, 0, 2];
        for edge in [0i16, 800, 2_400] {
            operand.extend_from_slice(&edge.to_le_bytes());
        }
        for _ in 0..2 {
            operand.extend_from_slice(&0u16.to_le_bytes());
            operand.extend_from_slice(&[0; 18]);
        }
        let cb = (operand.len() - 1) as u16;
        operand[0..2].copy_from_slice(&cb.to_le_bytes());
        let (columns, widths, vertical_alignments, colspans, vertical_merges) =
            table_definition_columns(&operand).unwrap();
        assert_eq!(columns, 2);
        assert_eq!(&widths[..2], &[3_333, 6_667]);
        assert_eq!(
            &vertical_alignments[..2],
            &[
                TableCellVerticalAlignment::Top,
                TableCellVerticalAlignment::Top,
            ]
        );
        assert_eq!(&colspans[..2], &[1, 1]);
        assert_eq!(&vertical_merges[..2], &[0, 0]);
    }

    #[test]
    fn table_definition_preserves_top_center_and_bottom_cell_alignment() {
        let mut operand = table_definition(3, 0);
        // TC80 cells begin after cb, NumberOfColumns and four XAS edges.
        let first_cell = 3 + (3 + 1) * 2;
        for (column, value) in [0u16, 1, 2].into_iter().enumerate() {
            let flags = value << 7;
            let at = first_cell + column * 20;
            operand[at..at + 2].copy_from_slice(&flags.to_le_bytes());
        }
        let (_, _, alignments, _, _) = table_definition_columns(&operand).unwrap();
        assert_eq!(
            &alignments[..3],
            &[
                TableCellVerticalAlignment::Top,
                TableCellVerticalAlignment::Center,
                TableCellVerticalAlignment::Bottom,
            ]
        );

        let invalid_alignment = 3u16 << 7;
        operand[first_cell..first_cell + 2].copy_from_slice(&invalid_alignment.to_le_bytes());
        assert!(table_definition_columns(&operand).is_err());
    }

    #[test]
    fn table_definition_preserves_bounded_horizontal_merge_colspans() {
        let mut operand = table_definition(5, 0);
        let first_cell = 3 + (5 + 1) * 2;
        for (column, merge) in [0u16, 2, 1, 3, 1].into_iter().enumerate() {
            let at = first_cell + column * 20;
            operand[at..at + 2].copy_from_slice(&merge.to_le_bytes());
        }
        let (_, _, _, colspans, _) = table_definition_columns(&operand).unwrap();
        assert_eq!(&colspans[..5], &[1, 2, 0, 2, 0]);
    }

    #[test]
    fn table_definition_preserves_word_vertical_merge_states() {
        let mut operand = table_definition(3, 0);
        let first_cell = 3 + (3 + 1) * 2;
        for (column, flag) in [3u16, 1, 0].into_iter().enumerate() {
            let at = first_cell + column * 20;
            operand[at..at + 2].copy_from_slice(&(flag << 5).to_le_bytes());
        }
        let (_, _, _, _, vertical_merges) = table_definition_columns(&operand).unwrap();
        assert_eq!(&vertical_merges[..3], &[3, 1, 0]);

        let invalid = 2u16 << 5;
        operand[first_cell..first_cell + 2].copy_from_slice(&invalid.to_le_bytes());
        assert!(table_definition_columns(&operand).is_err());
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn bounded_table_merge_and_split_sprms_update_cell_spans() {
        let mut properties = vec![
            0x16, 0x24, 1, // sprmPFInTable
            0x49, 0x66, 1, 0, 0, 0, // sprmPItap: depth one
            0x17, 0x24, 1, // sprmPFTtp
            0x08, 0xd6, // sprmTDefTable
        ];
        properties.extend(table_definition(3, 0));
        properties.extend_from_slice(&[
            0x24, 0x56, 1, 3, // sprmTMerge: merge cells 1 and 2
        ]);
        let merged = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert_eq!(&merged.table_cell_colspans[..3], &[1, 2, 0]);

        properties.extend_from_slice(&[
            0x25, 0x56, 0, 3, // sprmTSplit: restore all three cells
        ]);
        let split = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert_eq!(&split.table_cell_colspans[..3], &[1, 1, 1]);

        properties.extend_from_slice(&[
            0x24, 0x56, 0, 4, // a merge range beyond the row is invalid
        ]);
        assert!(paragraph_properties(&papx(&properties), &built_in_headings()).is_err());
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn word_table_row_cant_split_aliases_override_in_source_order() {
        let mut properties = vec![
            0x16, 0x24, 1, // sprmPFInTable
            0x49, 0x66, 1, 0, 0, 0, // sprmPItap: depth one
            0x17, 0x24, 1, // sprmPFTtp
            0x08, 0xd6, // sprmTDefTable
        ];
        properties.extend(table_definition(1, 0));

        properties.extend_from_slice(&[
            0x03, 0x34, 1, // sprmTFCantSplit90: keep the row together
        ]);
        assert!(
            paragraph_properties(&papx(&properties), &built_in_headings())
                .unwrap()
                .table_row_keep_together
        );

        properties.extend_from_slice(&[
            0x66, 0x34, 0, // sprmTFCantSplit: later false overrides the old form
        ]);
        assert!(
            !paragraph_properties(&papx(&properties), &built_in_headings())
                .unwrap()
                .table_row_keep_together
        );

        properties.extend_from_slice(&[
            0x66, 0x34, 2, // non-Boolean values fail closed
        ]);
        assert!(paragraph_properties(&papx(&properties), &built_in_headings()).is_err());
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn word_table_keep_follow_is_a_bounded_ordered_row_boolean() {
        let mut properties = vec![
            0x16, 0x24, 1, // sprmPFInTable
            0x49, 0x66, 1, 0, 0, 0, // sprmPItap: depth one
            0x17, 0x24, 1, // sprmPFTtp
            0x08, 0xd6, // sprmTDefTable
        ];
        properties.extend(table_definition(1, 0));
        properties.extend_from_slice(&[0x19, 0x36, 1]); // sprmTFKeepFollow
        assert!(
            paragraph_properties(&papx(&properties), &built_in_headings())
                .unwrap()
                .table_row_keep_with_next
        );

        properties.extend_from_slice(&[0x19, 0x36, 0]); // later explicit false
        assert!(
            !paragraph_properties(&papx(&properties), &built_in_headings())
                .unwrap()
                .table_row_keep_with_next
        );
        properties.extend_from_slice(&[0x19, 0x36, 2]); // invalid Boolean
        assert!(paragraph_properties(&papx(&properties), &built_in_headings()).is_err());
        assert!(paragraph_properties(&papx(&[0x19, 0x36, 1]), &built_in_headings()).is_err());
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn sprm_tvertmerge_updates_one_bounded_cell_in_source_order() {
        let mut properties = vec![
            0x16, 0x24, 1, // sprmPFInTable
            0x49, 0x66, 1, 0, 0, 0, // sprmPItap: depth one
            0x17, 0x24, 1, // sprmPFTtp
            0x08, 0xd6, // sprmTDefTable
        ];
        properties.extend(table_definition(2, 0));
        properties.extend_from_slice(&[0x2b, 0xd6, 2, 1, 3]); // restart cell 1
        let style = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert_eq!(&style.table_cell_vertical_merge_flags[..2], &[0, 3]);

        properties.extend_from_slice(&[0x2b, 0xd6, 2, 1, 0]); // later clear
        let style = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert_eq!(&style.table_cell_vertical_merge_flags[..2], &[0, 0]);

        properties.extend_from_slice(&[0x2b, 0xd6, 2, 2, 1]); // out-of-row index
        assert!(paragraph_properties(&papx(&properties), &built_in_headings()).is_err());
        assert!(
            paragraph_properties(
                &papx(&[0x2b, 0xd6, 1, 0, 1]), // truncated operand form
                &built_in_headings()
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_orphan_merges_and_inconsistent_word_table_rows() {
        assert!(paragraph_properties(&top_level_row_mark(2, 1), &built_in_headings()).is_err());

        let mut vertical_merge = table_definition(2, 0);
        let first_cell = 3 + (2 + 1) * 2;
        vertical_merge[first_cell..first_cell + 2].copy_from_slice(&0x0020u16.to_le_bytes());
        let (_, _, _, _, vertical_merges) = table_definition_columns(&vertical_merge).unwrap();
        assert_eq!(vertical_merges[0], 1);

        vertical_merge[first_cell..first_cell + 2].copy_from_slice(&0x0040u16.to_le_bytes());
        assert!(table_definition_columns(&vertical_merge).is_err());

        let mut unordered = table_definition(2, 0);
        unordered[3..5].copy_from_slice(&1200i16.to_le_bytes());
        unordered[5..7].copy_from_slice(&600i16.to_le_bytes());
        assert!(table_definition_columns(&unordered).is_err());

        let mut missing_cell_descriptor = table_definition(2, 0);
        missing_cell_descriptor.truncate(missing_cell_descriptor.len() - 20);
        let cb = (missing_cell_descriptor.len() - 1) as u16;
        missing_cell_descriptor[0..2].copy_from_slice(&cb.to_le_bytes());
        assert!(table_definition_columns(&missing_cell_descriptor).is_err());

        let table_cell_without_row_definition = papx(&[
            0x16, 0x24, 1, // sprmPFInTable
            0x49, 0x66, 1, 0, 0, 0, // sprmPItap: depth one
            0x17, 0x24, 1, // sprmPFTtp without cell definitions
        ]);
        assert!(
            paragraph_properties(&table_cell_without_row_definition, &built_in_headings()).is_err()
        );

        let nested = papx(&[
            0x16, 0x24, 1, 0x49, 0x66, 2, 0, 0, 0, // nested depth is excluded
        ]);
        assert!(paragraph_properties(&nested, &built_in_headings()).is_err());

        let table_insert = papx(&[
            0x16, 0x24, 1, 0x49, 0x66, 1, 0, 0, 0, 0x21, 0x76, 0, 0, 0,
            0, // sprmTInsert is not admitted
        ]);
        assert!(paragraph_properties(&table_insert, &built_in_headings()).is_err());
    }

    #[test]
    fn later_word_alignment_modifier_wins_and_left_resets_alignment() {
        let properties = [
            0x03, 0x24, 2, // sprmPJc80: right
            0x61, 0x24, 0, // sprmPJc: left
        ];
        assert_eq!(
            paragraph_properties(&papx(&properties), &built_in_headings())
                .unwrap()
                .alignment,
            ParagraphAlignment::Left
        );
    }

    #[test]
    fn parses_word97_physical_indents_and_signed_hanging_indent() {
        let properties = [
            0x0f, 0x84, 0xd0, 0x02, // sprmPDxaLeft80: 720 twips
            0x0e, 0x84, 0x68, 0x01, // sprmPDxaRight80: 360 twips
            0x11, 0x84, 0x98, 0xfe, // sprmPDxaLeft180: -360 twips
        ];
        let style = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert_eq!(style.left_indent_twips, Some(720));
        assert_eq!(style.right_indent_twips, Some(360));
        assert_eq!(style.first_line_indent_twips, Some(-360));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn parses_bounded_uniform_left_word_tab_stops() {
        let properties = tab_changes(&[720, 1440, 2160], &[0, 0, 0], &[]);
        let style = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert_eq!(style.tab_stop_count, 3);
        assert_eq!(&style.tab_stop_twips[..3], &[720, 1440, 2160]);

        assert!(
            paragraph_properties(
                &papx(&tab_changes(&[720, 1440, 2100], &[0, 0, 0], &[])),
                &built_in_headings()
            )
            .is_err()
        );
        assert!(
            paragraph_properties(
                &papx(&tab_changes(&[720, 1440], &[1, 1], &[])),
                &built_in_headings()
            )
            .is_err()
        );
        assert!(
            paragraph_properties(
                &papx(&tab_changes(&[720, 1440], &[0, 0], &[360])),
                &built_in_headings()
            )
            .is_err()
        );
        assert!(
            paragraph_properties(
                &papx(&tab_changes(&[360, 720], &[0, 0], &[])),
                &built_in_headings()
            )
            .is_err()
        );
        let mut indented_tabs = tab_changes(&[720, 1440], &[0, 0], &[]);
        indented_tabs.extend_from_slice(&[0x0f, 0x84, 0xd0, 0x02]); // sprmPDxaLeft: 720 twips
        assert!(paragraph_properties(&papx(&indented_tabs), &built_in_headings()).is_err());
        assert!(paragraph_properties(&papx(&[0x15, 0xc6, 2, 0, 0]), &built_in_headings()).is_err());
    }

    #[test]
    fn supports_explicit_word_page_breaks_and_rejects_unsupported_properties() {
        let page_break = papx(&[0x07, 0x24, 1]);
        assert!(
            paragraph_properties(&page_break, &built_in_headings())
                .unwrap()
                .page_break_before
        );

        let invalid_page_break = papx(&[0x07, 0x24, 2]);
        assert!(paragraph_properties(&invalid_page_break, &built_in_headings()).is_err());

        let too_large = papx(&[0x13, 0xa4, 0x01, 0x06]); // 1537 twips
        assert!(paragraph_properties(&too_large, &built_in_headings()).is_err());

        let inherited_style = papx(&[0x01, 0x00]);
        assert!(paragraph_properties(&inherited_style, &built_in_headings()).is_err());

        let oversized_indent = papx(&[0x0f, 0x84, 0xa1, 0x05]); // 1,441 twips
        assert!(paragraph_properties(&oversized_indent, &built_in_headings()).is_err());
    }

    #[test]
    fn parses_word_keep_together_and_keep_with_next_as_ordered_booleans() {
        let properties = [
            0x05, 0x24, 1, // sprmPFKeep: true
            0x06, 0x24, 1, // sprmPFKeepFollow: true
            0x05, 0x24, 0, // later sprmPFKeep: false
        ];
        let style = paragraph_properties(&papx(&properties), &built_in_headings()).unwrap();
        assert!(!style.keep_together);
        assert!(style.keep_with_next);

        assert!(paragraph_properties(&papx(&[0x05, 0x24, 2]), &built_in_headings()).is_err());
        assert!(paragraph_properties(&papx(&[0x06, 0x24, 2]), &built_in_headings()).is_err());
    }

    #[test]
    fn maps_all_nine_fixed_word_heading_styles_to_outline_levels() {
        for level in 1..=9u16 {
            assert_eq!(
                paragraph_properties(&papx_for(level, &[]), &built_in_headings())
                    .unwrap()
                    .heading_level,
                Some(level as u8)
            );
        }
        assert!(paragraph_properties(&papx_for(10, &[]), &built_in_headings()).is_err());
        assert!(
            paragraph_properties(
                &papx_for(1, &[]),
                &vec![Some(ParagraphStyle::default()); 10]
            )
            .is_err()
        );
    }

    #[test]
    fn validates_fixed_heading_style_identity_without_using_localized_names() {
        let sheet = stylesheet();
        assert_eq!(
            stylesheet_paragraph_styles(&sheet, 720).unwrap(),
            built_in_headings()
        );

        // A populated fixed Heading 2 slot with a mismatched invariant style
        // identifier is malformed rather than silently treated as a heading.
        let mut mismatched = sheet;
        let mut at = 20;
        for _ in 0..2 {
            let len = usize::from(u16::from_le_bytes([mismatched[at], mismatched[at + 1]]));
            at += 2 + len;
        }
        mismatched[at + 2..at + 4].copy_from_slice(&3u16.to_le_bytes());
        assert!(stylesheet_paragraph_styles(&mismatched, 720).is_err());
    }

    #[test]
    fn heading_styles_inherit_and_override_bounded_paragraph_layout() {
        let mut before = vec![
            0x13, 0xa4, 0x68, 0x01, // 360 twips
            0x05, 0x24, 1, // keep together
            0x06, 0x24, 1, // keep with next
            0x12, 0x64, 0x68, 0x01, 0x01, 0x00, // 1.5 × line spacing
        ];
        before.extend_from_slice(&tab_changes(&[720, 1440], &[0, 0], &[]));
        let after = [0x14, 0xa4, 0x5a, 0x00]; // 90 twips
        let empty_chpx: &[u8] = &[];
        let sheet =
            stylesheet_with_headings(&[(1, 0, &before, empty_chpx), (2, 1, &after, empty_chpx)]);
        let headings = stylesheet_paragraph_styles(&sheet, 720).unwrap();
        let inherited = paragraph_properties(&papx_for(2, &[]), &headings).unwrap();
        assert_eq!(inherited.heading_level, Some(2));
        assert_eq!(inherited.space_before_twips, Some(360));
        assert_eq!(inherited.space_after_twips, Some(90));
        assert_eq!(inherited.line_height_factor_milli, Some(1500));
        assert!(inherited.keep_together);
        assert!(inherited.keep_with_next);
        assert_eq!(inherited.tab_stop_count, 2);
        assert_eq!(&inherited.tab_stop_twips[..2], &[720, 1440]);

        let direct_after = [
            0x13, 0xa4, 0x2d, 0x00, // 45 twips, last applied
            0x05, 0x24, 0, // direct explicit false
            0x12, 0x64, 0xe0, 0x01, 0x01, 0x00, // 2 × line spacing overrides style
        ];
        let direct = paragraph_properties(&papx_for(2, &direct_after), &headings).unwrap();
        assert_eq!(direct.space_before_twips, Some(45));
        assert_eq!(direct.space_after_twips, Some(90));
        assert_eq!(direct.line_height_factor_milli, Some(2000));
        assert!(!direct.keep_together);
        assert!(direct.keep_with_next);
    }

    #[test]
    fn heading_style_inheritance_rejects_cycles_and_custom_bases() {
        let empty: &[u8] = &[];
        let cycle = stylesheet_with_headings(&[(1, 2, empty, empty), (2, 1, empty, empty)]);
        assert!(stylesheet_paragraph_styles(&cycle, 720).is_err());

        let custom_parent = stylesheet_with_headings(&[(1, 10, empty, empty)]);
        assert!(stylesheet_paragraph_styles(&custom_parent, 720).is_err());
    }

    #[test]
    fn heading_character_styles_inherit_and_apply_toggle_operands() {
        let empty: &[u8] = &[];
        let bold_and_size = [0x35, 0x08, 0x01, 0x43, 0x4a, 24, 0];
        let italic_invert_bold = [0x36, 0x08, 0x01, 0x35, 0x08, 0x81];
        let sheet = stylesheet_with_headings(&[
            (1, 0, empty, &bold_and_size),
            (2, 1, empty, &italic_invert_bold),
        ]);
        let headings = stylesheet_paragraph_styles(&sheet, 720).unwrap();
        let first = paragraph_properties(&papx_for(1, &[]), &headings).unwrap();
        assert!(first.character.bold);
        assert!(!first.character.italic);
        assert_eq!(first.character.font_size_half_points, Some(24));
        let second = paragraph_properties(&papx_for(2, &[]), &headings).unwrap();
        assert!(!second.character.bold);
        assert!(second.character.italic);
        assert_eq!(second.character.font_size_half_points, Some(24));

        let inherited = super::character_properties(&[0x35, 0x08, 0x80]).unwrap();
        let inverted = super::character_properties(&[0x35, 0x08, 0x81]).unwrap();
        assert!(inherited.apply(first.character).bold);
        assert!(!inverted.apply(first.character).bold);

        let direct_size = super::character_properties(&[0x43, 0x4a, 30, 0]).unwrap();
        assert_eq!(
            direct_size.apply(first.character).font_size_half_points,
            Some(30)
        );
    }

    #[test]
    fn direct_character_properties_keep_size_underline_and_script_position() {
        let properties = [
            0x3e, 0x2a, 1, // sprmCKul: single underline
            0x48, 0x2a, 1, // sprmCIss: superscript
            0x43, 0x4a, 24, 0, // sprmCHps: 12 points
        ];
        let style = super::character_properties(&properties)
            .unwrap()
            .apply(super::Emphasis::default());
        assert!(style.underline);
        assert_eq!(style.position, super::ScriptPosition::Superscript);
        assert_eq!(style.font_size_half_points, Some(24));

        assert!(super::character_properties(&[0x43, 0x4a, 1, 0]).is_err());
        assert!(super::character_properties(&[0x43, 0x4a, 145, 0]).is_err());
        assert!(super::character_properties(&[0x61, 0x4a, 24, 0]).is_err());
    }

    #[test]
    fn heading_character_styles_can_inherit_from_normal() {
        let empty: &[u8] = &[];
        let bold = [0x35, 0x08, 0x01];
        let sheet = stylesheet_with_headings(&[(0, 0x0fff, empty, &bold), (1, 0, empty, empty)]);
        let headings = stylesheet_paragraph_styles(&sheet, 720).unwrap();
        let first = paragraph_properties(&papx_for(1, &[]), &headings).unwrap();
        assert!(first.character.bold);
    }
}
