//! Fail-closed candidate for a narrow Word 97 binary text subset.
//! Only MS-CFB/MS-DOC structures established by the independent parser and
//! visibility proof are used; this does not invoke or include Antiword.
use std::collections::{BTreeMap, BTreeSet};

mod cfb;
mod pieces;
mod visibility;

pub(crate) const MAX_INPUT: usize = cfb::MAX_FILE;
const MAX_XHTML: usize = 512 * 1024;
const MAX_ELEMENTS: usize = 32_000;

fn push(output: &mut String, text: &str) -> Result<(), String> {
    if output
        .len()
        .checked_add(text.len())
        .is_none_or(|n| n > MAX_XHTML)
    {
        return Err("Word text exceeds its converted size limit".into());
    }
    output.push_str(text);
    Ok(())
}

fn validate_text_controls(units: &[u16]) -> Result<(), String> {
    for decoded in char::decode_utf16(units.iter().copied()) {
        let ch = decoded.map_err(|_| "Invalid Word Unicode")?;
        if ch.is_control() && !matches!(ch, '\t' | '\r' | '\u{b}' | '\u{7}') {
            return Err("Word text contains an unsupported control character".into());
        }
    }
    Ok(())
}

fn open_paragraph_with_marker(
    output: &mut String,
    elements: &mut usize,
    style: visibility::ParagraphStyle,
    list_marker: Option<&RenderedListMarker>,
    heading_number: &mut usize,
) -> Result<Option<u8>, String> {
    let heading_level = style.heading_level.filter(|level| (1..=9).contains(level));
    let list_item = style.list_kind.is_some();
    if list_item != list_marker.is_some() {
        return Err("Word list item has no rendered marker".into());
    }
    *elements = elements
        .checked_add(1)
        .ok_or("Word element count overflow")?;
    if list_item {
        push(output, "<li style=\"")?;
    } else if let Some(level) = heading_level {
        let html_level = level.min(6);
        *heading_number = heading_number
            .checked_add(1)
            .ok_or("Word heading count overflow")?;
        push(output, "<h")?;
        push(output, &html_level.to_string())?;
        push(output, " id=\"reader-word-heading-")?;
        push(output, &heading_number.to_string())?;
        if level > 6 {
            push(output, "\" data-primitiveos-word-outline-level=\"")?;
            push(output, &level.to_string())?;
        }
        push(output, "\" style=\"")?;
    } else {
        push(output, "<p style=\"")?;
    }
    push(output, "white-space:pre-wrap;tab-size:")?;
    let tab_step_twips = if style.tab_stop_count > 0 {
        style
            .tab_stop_twips
            .first()
            .copied()
            .map(|step| step as u16)
    } else {
        (style.default_tab_stop_twips > 0).then_some(style.default_tab_stop_twips)
    };
    if let Some(step) = tab_step_twips {
        push(output, &(step / 20).to_string())?;
        let fraction = (step % 20) * 5;
        if fraction != 0 {
            push(output, ".")?;
            push(output, &format!("{fraction:02}"))?;
        }
        push(output, "pt;")?;
    } else {
        push(output, "8;")?;
    }
    match style.alignment {
        visibility::ParagraphAlignment::Left => {}
        visibility::ParagraphAlignment::Center => push(output, "text-align:center;")?,
        visibility::ParagraphAlignment::Right => push(output, "text-align:right;")?,
        visibility::ParagraphAlignment::Justify => push(output, "text-align:justify;")?,
    }
    if let Some(minimum_twips) = style.line_height_minimum_twips {
        push(output, "-primitiveos-line-height-minimum:")?;
        push(output, &(minimum_twips / 20).to_string())?;
        let fraction = (minimum_twips % 20) * 5;
        if fraction != 0 {
            push(output, ".")?;
            push(output, &format!("{fraction:02}"))?;
        }
        push(output, "pt;")?;
    } else if let Some(exact_twips) = style.line_height_exact_twips {
        push(output, "line-height:")?;
        push(output, &(exact_twips / 20).to_string())?;
        let fraction = (exact_twips % 20) * 5;
        if fraction != 0 {
            push(output, ".")?;
            push(output, &format!("{fraction:02}"))?;
        }
        push(output, "pt;")?;
    } else if let Some(factor) = style.line_height_factor_milli {
        push(output, "line-height:")?;
        push(output, &(factor / 1000).to_string())?;
        let fractional = factor % 1000;
        if fractional != 0 {
            let digits = format!("{fractional:03}");
            push(output, ".")?;
            push(output, digits.trim_end_matches('0'))?;
        }
        push(output, ";")?;
    }
    if style.page_break_before {
        push(output, "page-break-before:always;")?;
    }
    if style.keep_together {
        push(output, "page-break-inside:avoid;")?;
    }
    if style.keep_with_next {
        push(output, "page-break-after:avoid;")?;
    }
    for (property, twips) in [
        ("margin-top", style.space_before_twips.map(i32::from)),
        ("margin-right", style.right_indent_twips.map(i32::from)),
        ("margin-bottom", style.space_after_twips.map(i32::from)),
        ("margin-left", style.left_indent_twips.map(i32::from)),
        ("text-indent", style.first_line_indent_twips.map(i32::from)),
    ] {
        if let Some(twips) = twips.filter(|twips| *twips != 0) {
            // 20 twips equal one point. Keep the conversion integral so the
            // generated CSS is deterministic and bounded by paragraph parsing.
            push(output, property)?;
            push(output, ":")?;
            if twips < 0 {
                push(output, "-")?;
            }
            let magnitude = twips.abs();
            push(output, &(magnitude / 20).to_string())?;
            let fraction = (magnitude % 20) * 5;
            if fraction != 0 {
                push(output, ".")?;
                if fraction % 10 == 0 {
                    push(output, &(fraction / 10).to_string())?;
                } else {
                    push(output, &format!("{fraction:02}"))?;
                }
            }
            push(output, "pt;")?;
        }
    }
    push(output, "\">")?;
    if let Some(marker) = list_marker {
        *elements = elements
            .checked_add(1)
            .ok_or("Word element count overflow")?;
        push(
            output,
            "<span style=\"display:inline-block\" aria-hidden=\"true\">",
        )?;
        let mut marker_emphasis = visibility::Emphasis::default();
        set_emphasis(output, &mut marker_emphasis, marker.emphasis, elements)?;
        for character in marker.text.chars() {
            match character {
                '&' => push(output, "&amp;")?,
                '<' => push(output, "&lt;")?,
                '>' => push(output, "&gt;")?,
                '"' => push(output, "&quot;")?,
                _ => {
                    let mut buffer = [0; 4];
                    push(output, character.encode_utf8(&mut buffer))?;
                }
            }
        }
        set_emphasis(
            output,
            &mut marker_emphasis,
            visibility::Emphasis::default(),
            elements,
        )?;
        push(output, "</span>")?;
        match marker.follow {
            0 => push(output, "\t")?,
            1 => push(output, " ")?,
            2 => {}
            _ => return Err("Invalid Word list marker follow character".into()),
        }
    }
    Ok(heading_level)
}

fn open_paragraph(
    output: &mut String,
    elements: &mut usize,
    style: visibility::ParagraphStyle,
    heading_number: &mut usize,
) -> Result<Option<u8>, String> {
    open_paragraph_with_marker(output, elements, style, None, heading_number)
}

fn close_paragraph(
    output: &mut String,
    heading_level: Option<u8>,
    list_item: bool,
) -> Result<(), String> {
    if list_item {
        // The containing list owns the item boundary. Keeping the <li> open
        // until the next paragraph lets a following deeper level become a
        // correctly nested child list.
        Ok(())
    } else if let Some(level) = heading_level.filter(|level| (1..=9).contains(level)) {
        let html_level = level.min(6);
        push(output, "</h")?;
        push(output, &html_level.to_string())?;
        push(output, ">")
    } else {
        push(output, "</p>")
    }
}

struct ActiveListLevel {
    list_id: u16,
    level: u8,
    kind: pieces::ListKind,
    item_open: bool,
}

struct RenderedListMarker {
    text: String,
    follow: u8,
    emphasis: visibility::Emphasis,
}

#[derive(Default)]
struct ListSeriesState {
    items_since_parent: [u16; 9],
    restart_start: [Option<u16>; 9],
    items_since_override: [u16; 9],
    restart_pending: [bool; 9],
    last_numbers: [Option<u16>; 9],
    level_kinds: [Option<pieces::ListKind>; 9],
    seen_lfo_levels: BTreeSet<(u16, u8)>,
}

fn open_list(output: &mut String, kind: pieces::ListKind) -> Result<(), String> {
    match kind {
        pieces::ListKind::Bullet(_) => push(output, "<ul style=\"list-style-type:none\">"),
        _ => push(output, "<ol style=\"list-style-type:none\">"),
    }
}

fn close_list(output: &mut String, kind: pieces::ListKind) -> Result<(), String> {
    push(
        output,
        match kind {
            pieces::ListKind::Bullet(_) => "</ul>",
            _ => "</ol>",
        },
    )
}

fn close_list_containers(
    output: &mut String,
    active: &mut Vec<ActiveListLevel>,
) -> Result<(), String> {
    while let Some(level) = active.pop() {
        if level.item_open {
            push(output, "</li>")?;
        }
        close_list(output, level.kind)?;
    }
    Ok(())
}

fn next_list_kind(
    style: visibility::ParagraphStyle,
    series: &mut ListSeriesState,
) -> Result<pieces::ListKind, String> {
    let kind = style.list_kind.ok_or("Word list paragraph has no marker")?;
    let level = usize::from(style.list_level);
    if level >= series.items_since_parent.len() {
        return Err("Word list level exceeds its numbering limit".into());
    }
    let first_lfo_use = series
        .seen_lfo_levels
        .insert((style.list_id, style.list_level));
    if series.restart_pending[level] {
        series.items_since_parent[level] = 0;
        series.restart_start[level] = None;
        series.items_since_override[level] = 0;
        series.restart_pending[level] = false;
        series.last_numbers[level] = None;
    }
    let explicit_start = if first_lfo_use {
        style.list_start_override
    } else {
        None
    };
    if let Some(start) = explicit_start {
        series.restart_start[level] = Some(start);
        series.items_since_override[level] = 0;
    }
    let numbered = !matches!(kind, pieces::ListKind::Bullet(_));
    let number = if numbered {
        if let Some(start) = explicit_start {
            start
        } else if let Some(start) = series.restart_start[level] {
            start
                .checked_add(series.items_since_override[level])
                .and_then(|number| number.checked_add(1))
                .filter(|number| *number <= 0x7fff)
                .ok_or("Word list numbering exceeds its limit")?
        } else {
            style
                .list_start_at
                .checked_add(series.items_since_parent[level])
                .filter(|number| *number <= 0x7fff)
                .ok_or("Word list numbering exceeds its limit")?
        }
    } else {
        style.list_start_at
    };
    if series.restart_start[level].is_some() && explicit_start.is_none() {
        series.items_since_override[level] = series.items_since_override[level]
            .checked_add(1)
            .filter(|items| *items <= 0x7fff)
            .ok_or("Word list length exceeds its limit")?;
    }
    series.items_since_parent[level] = series.items_since_parent[level]
        .checked_add(1)
        .filter(|items| *items <= 0x7fff)
        .ok_or("Word list length exceeds its limit")?;
    for deeper in level + 1..series.restart_pending.len() {
        let restart_limit = style.list_restart_limits[deeper].unwrap_or(deeper as u8);
        if style.list_level < restart_limit {
            series.restart_pending[deeper] = true;
            series.last_numbers[deeper] = None;
        }
    }
    if numbered {
        series.last_numbers[level] = Some(number);
        series.level_kinds[level] = Some(kind);
    }
    Ok(if numbered {
        kind.with_start_at(number)
    } else {
        kind
    })
}

fn format_list_number(kind: pieces::ListKind, number: u16) -> Result<String, String> {
    match kind {
        pieces::ListKind::Decimal(_) => Ok(number.to_string()),
        pieces::ListKind::DecimalHalfWidth(_) => Ok(number.to_string()),
        pieces::ListKind::DecimalLeadingZero(_) => Ok(format!("{number:02}")),
        pieces::ListKind::DecimalFullWidth(_) => number
            .to_string()
            .chars()
            .map(|digit| char::from_u32(digit as u32 + 0xfee0))
            .collect::<Option<String>>()
            .ok_or_else(|| "Word fullwidth list number is invalid".into()),
        pieces::ListKind::Ordinal(_) => {
            let suffix = if (11..=13).contains(&(number % 100)) {
                "th"
            } else {
                match number % 10 {
                    1 => "st",
                    2 => "nd",
                    3 => "rd",
                    _ => "th",
                }
            };
            Ok(format!("{number}{suffix}"))
        }
        pieces::ListKind::UpperLetter(_) | pieces::ListKind::LowerLetter(_) => {
            if number == 0 {
                return Err("Alphabetic Word list numbering cannot start at zero".into());
            }
            let upper = matches!(kind, pieces::ListKind::UpperLetter(_));
            let base = if upper { b'A' } else { b'a' };
            let mut value = u32::from(number);
            let mut letters = Vec::new();
            while value > 0 {
                value -= 1;
                letters.push(char::from(base + (value % 26) as u8));
                value /= 26;
            }
            letters.reverse();
            Ok(letters.into_iter().collect())
        }
        pieces::ListKind::UpperRoman(_) | pieces::ListKind::LowerRoman(_) => {
            if number == 0 {
                return Err("Roman Word list numbering cannot start at zero".into());
            }
            let upper = matches!(kind, pieces::ListKind::UpperRoman(_));
            let roman = [
                (1000, "M"),
                (900, "CM"),
                (500, "D"),
                (400, "CD"),
                (100, "C"),
                (90, "XC"),
                (50, "L"),
                (40, "XL"),
                (10, "X"),
                (9, "IX"),
                (5, "V"),
                (4, "IV"),
                (1, "I"),
            ];
            let mut value = u32::from(number);
            let mut text = String::new();
            for (amount, symbols) in roman {
                while value >= amount {
                    value -= amount;
                    text.push_str(symbols);
                }
            }
            if !upper {
                text.make_ascii_lowercase();
            }
            Ok(text)
        }
        pieces::ListKind::Bullet(_) => Err("A bullet level has no numeric marker".into()),
    }
}

fn render_list_marker(
    style: visibility::ParagraphStyle,
    series: &ListSeriesState,
    list_instances: &[pieces::ListInstance],
) -> Result<RenderedListMarker, String> {
    let kind = style.list_kind.ok_or("Word list paragraph has no marker")?;
    let text = if let pieces::ListKind::Bullet(marker) = kind {
        marker.to_string()
    } else {
        let instance_index = usize::from(
            style
                .list_id
                .checked_sub(1)
                .ok_or("Word list marker has no list identifier")?,
        );
        let instance = list_instances
            .get(instance_index)
            .ok_or("Word list marker has no definition")?;
        let level = instance
            .levels
            .get(usize::from(style.list_level))
            .ok_or("Word list marker has no level definition")?;
        let mut text = String::new();
        for part in &level.marker_template {
            match part {
                pieces::ListMarkerPart::Text(character) => text.push(*character),
                pieces::ListMarkerPart::Number(number_level) => {
                    let index = usize::from(*number_level);
                    let number = series
                        .last_numbers
                        .get(index)
                        .copied()
                        .flatten()
                        .ok_or("Word list marker refers to an unseen parent level")?;
                    let number_kind = series
                        .level_kinds
                        .get(index)
                        .copied()
                        .flatten()
                        .ok_or("Word list marker has no parent number format")?;
                    let number_kind = if style.list_legal_numbering
                        && !matches!(number_kind, pieces::ListKind::DecimalLeadingZero(_))
                    {
                        pieces::ListKind::Decimal(1)
                    } else {
                        number_kind
                    };
                    text.push_str(&format_list_number(number_kind, number)?);
                }
            }
            if text.len() > 1024 {
                return Err("Word list marker exceeds its text limit".into());
            }
        }
        text
    };
    Ok(RenderedListMarker {
        text,
        follow: style.list_marker_follow,
        emphasis: style.list_marker_emphasis,
    })
}

fn prepare_list_container(
    output: &mut String,
    active: &mut Vec<ActiveListLevel>,
    style: visibility::ParagraphStyle,
    list_series: &mut BTreeMap<u32, ListSeriesState>,
    list_instances: &[pieces::ListInstance],
) -> Result<Option<RenderedListMarker>, String> {
    if style.list_kind.is_none() {
        close_list_containers(output, active)?;
        return Ok(None);
    }
    let series = list_series.entry(style.list_definition_id).or_default();
    let kind = next_list_kind(style, series)?;
    let marker = render_list_marker(style, series, list_instances)?;
    let target_depth = usize::from(style.list_level) + 1;
    if target_depth > active.len() + 1 {
        return Err("Word list skips a nested level".into());
    }
    while active.len() > target_depth {
        let level = active.pop().ok_or("Word list stack is empty")?;
        if level.item_open {
            push(output, "</li>")?;
        }
        close_list(output, level.kind)?;
    }
    if active.len() == target_depth {
        let current = active.last_mut().ok_or("Word list stack is empty")?;
        if current.level != style.list_level {
            return Err("Word list level does not match its container".into());
        }
        if current.list_id == style.list_id {
            if !same_list_marker_format(current.kind, kind) {
                return Err("Word list level changes marker format mid-list".into());
            }
            if current.item_open {
                push(output, "</li>")?;
                current.item_open = false;
            }
        } else {
            if current.item_open {
                push(output, "</li>")?;
            }
            close_list(output, current.kind)?;
            active.pop();
        }
    }
    if active.len() < target_depth {
        if let Some(parent) = active.last() {
            if !parent.item_open {
                return Err("Word nested list has no open parent item".into());
            }
        } else if target_depth != 1 {
            return Err("Word list starts at a nested level without its parent".into());
        }
        open_list(output, kind)?;
        active.push(ActiveListLevel {
            list_id: style.list_id,
            level: style.list_level,
            kind,
            item_open: false,
        });
    }
    Ok(Some(marker))
}

fn mark_list_item_open(
    active: &mut [ActiveListLevel],
    style: visibility::ParagraphStyle,
) -> Result<(), String> {
    let Some(kind) = style.list_kind else {
        return Ok(());
    };
    let level = active.last_mut().ok_or("Word list item has no container")?;
    if level.list_id != style.list_id
        || level.level != style.list_level
        || !same_list_marker_format(level.kind, kind)
        || level.item_open
    {
        return Err("Word list item does not match its container".into());
    }
    level.item_open = true;
    Ok(())
}

fn same_list_marker_format(left: pieces::ListKind, right: pieces::ListKind) -> bool {
    use pieces::ListKind;
    match (left, right) {
        (ListKind::Bullet(left), ListKind::Bullet(right)) => left == right,
        (ListKind::Decimal(_), ListKind::Decimal(_))
        | (ListKind::DecimalHalfWidth(_), ListKind::DecimalHalfWidth(_))
        | (ListKind::DecimalLeadingZero(_), ListKind::DecimalLeadingZero(_))
        | (ListKind::DecimalFullWidth(_), ListKind::DecimalFullWidth(_))
        | (ListKind::Ordinal(_), ListKind::Ordinal(_))
        | (ListKind::UpperRoman(_), ListKind::UpperRoman(_))
        | (ListKind::LowerRoman(_), ListKind::LowerRoman(_))
        | (ListKind::UpperLetter(_), ListKind::UpperLetter(_))
        | (ListKind::LowerLetter(_), ListKind::LowerLetter(_)) => true,
        _ => false,
    }
}

fn open_table(
    output: &mut String,
    elements: &mut usize,
    paragraph_styles: &[visibility::ParagraphSpan],
    style_index: usize,
) -> Result<(), String> {
    let row_definition = next_table_row_definition(paragraph_styles, style_index)?;
    let columns = usize::from(
        row_definition
            .table_columns
            .ok_or("Word table has no bounded column definition")?,
    );
    if !(1..=63).contains(&columns) {
        return Err("Word table has an unsupported column count".into());
    }
    let stored_widths = &row_definition.table_column_widths[..columns];
    let total: u32 = stored_widths.iter().map(|width| u32::from(*width)).sum();
    let equal_width = total == 0;
    let even = 10_000 / columns as u32;
    let mut assigned = 0u32;
    push(output, "<table><colgroup>")?;
    for (column, stored) in stored_widths.iter().enumerate() {
        let width = if equal_width {
            if column + 1 == columns {
                10_000 - assigned
            } else {
                assigned += even;
                even
            }
        } else {
            u32::from(*stored)
        };
        push(output, "<col style=\"width:")?;
        push(output, &(width / 100).to_string())?;
        push(output, ".")?;
        push(output, &format!("{:02}", width % 100))?;
        push(output, "%\"/>")?;
    }
    push(output, "</colgroup><tbody>")?;
    *elements = elements
        .checked_add(columns + 3)
        .ok_or("Word element count overflow")?;
    Ok(())
}

fn table_cell_colspan(
    paragraph_styles: &[visibility::ParagraphSpan],
    style_index: usize,
    cell_index: usize,
) -> Result<u8, String> {
    let row = next_table_row_definition(paragraph_styles, style_index)?;
    let vertical_merge = row
        .table_cell_vertical_merge_flags
        .get(cell_index)
        .copied()
        .ok_or_else(|| "Word table cell has no bounded vertical-merge flag".to_owned())?;
    if vertical_merge == 1 {
        return Ok(0);
    }
    row.table_cell_colspans
        .get(cell_index)
        .copied()
        .ok_or_else(|| "Word table cell has no bounded column span".into())
}

fn next_table_row_definition_index(
    paragraph_styles: &[visibility::ParagraphSpan],
    style_index: usize,
) -> Result<usize, String> {
    paragraph_styles
        .iter()
        .enumerate()
        .skip(style_index)
        .take_while(|(_, span)| span.style.in_table)
        .find(|(_, span)| span.style.table_terminator)
        .map(|(index, _)| index)
        .ok_or_else(|| "Word table has no bounded row definition".into())
}

fn next_table_row_definition(
    paragraph_styles: &[visibility::ParagraphSpan],
    style_index: usize,
) -> Result<visibility::ParagraphStyle, String> {
    let index = next_table_row_definition_index(paragraph_styles, style_index)?;
    paragraph_styles
        .get(index)
        .map(|span| span.style)
        .ok_or_else(|| "Word table has no bounded row definition".into())
}

fn resolve_table_vertical_rowspans(
    paragraph_styles: &[visibility::ParagraphSpan],
) -> Result<BTreeMap<usize, [u16; 63]>, String> {
    fn resolve_group(
        paragraph_styles: &[visibility::ParagraphSpan],
        rows: &[usize],
        rowspans: &mut BTreeMap<usize, [u16; 63]>,
    ) -> Result<(), String> {
        // A rectangular merge may combine Word's horizontal cell merging with
        // a vertical merge. Track the same logical merge rectangle across
        // each covered column so the XHTML can emit one colspan/rowspan cell.
        let mut leaders = [None::<(usize, usize, usize)>; 63];
        for row_index in rows {
            let row = paragraph_styles
                .get(*row_index)
                .ok_or("Word table row index is outside paragraph styles")?
                .style;
            let columns = usize::from(
                row.table_columns
                    .ok_or("Word table has no bounded column definition")?,
            );
            if !(1..=63).contains(&columns) {
                return Err("Word table has an unsupported column count".into());
            }
            let mut column = 0;
            while column < columns {
                let colspan = usize::from(row.table_cell_colspans[column]);
                if colspan == 0 || column + colspan > columns {
                    return Err("Invalid Word horizontal-merge cell span".into());
                }
                if row.table_cell_colspans[column + 1..column + colspan]
                    .iter()
                    .any(|continuation| *continuation != 0)
                {
                    return Err("Invalid Word horizontal-merge continuation".into());
                }

                let end = column + colspan;
                let flag = row.table_cell_vertical_merge_flags[column];
                if row.table_cell_vertical_merge_flags[column..end]
                    .iter()
                    .any(|cell_flag| *cell_flag != flag)
                {
                    return Err("Inconsistent Word merge flags across a spanning cell".into());
                }

                match flag {
                    0 => leaders[column..end].fill(None),
                    1 => {
                        let leader = leaders[column]
                            .ok_or("Orphan Word vertical-merge continuation cell")?;
                        if leader.1 != column
                            || leader.2 != colspan
                            || leaders[column..end]
                                .iter()
                                .any(|continued| *continued != Some(leader))
                        {
                            return Err("Word vertical merge changes its horizontal span".into());
                        }
                        let spans = rowspans.entry(leader.0).or_insert([0; 63]);
                        spans[leader.1] = spans[leader.1]
                            .checked_add(1)
                            .ok_or("Word vertical-merge row span overflow")?;
                        leaders[column..end].fill(Some(leader));
                    }
                    3 => {
                        let leader = (*row_index, column, colspan);
                        leaders[column..end].fill(Some(leader));
                        rowspans.entry(*row_index).or_insert([0; 63])[column] = 1;
                    }
                    _ => return Err("Invalid Word vertical-merge flag".into()),
                }
                column = end;
            }
            leaders[columns..].fill(None);
        }
        Ok(())
    }

    let mut rowspans = BTreeMap::new();
    let mut table_rows = Vec::new();
    for (index, span) in paragraph_styles.iter().enumerate() {
        if span.style.in_table {
            if span.style.table_terminator {
                table_rows.push(index);
            }
        } else if !table_rows.is_empty() {
            resolve_group(paragraph_styles, &table_rows, &mut rowspans)?;
            table_rows.clear();
        }
    }
    if !table_rows.is_empty() {
        resolve_group(paragraph_styles, &table_rows, &mut rowspans)?;
    }
    Ok(rowspans)
}

fn open_table_row(
    output: &mut String,
    elements: &mut usize,
    paragraph_styles: &[visibility::ParagraphSpan],
    style_index: usize,
    header_rows_allowed: bool,
) -> Result<bool, String> {
    let row = next_table_row_definition(paragraph_styles, style_index)?;
    let header = header_rows_allowed && row.table_header;
    if row.table_row_keep_together || row.table_row_keep_with_next {
        push(output, "<tr style=\"")?;
        if row.table_row_keep_together {
            push(output, "page-break-inside:avoid")?;
        }
        if row.table_row_keep_together && row.table_row_keep_with_next {
            push(output, ";")?;
        }
        if row.table_row_keep_with_next {
            push(output, "page-break-after:avoid")?;
        }
        push(output, "\">")?;
    } else {
        push(output, "<tr>")?;
    }
    *elements = elements
        .checked_add(1)
        .ok_or("Word element count overflow")?;
    Ok(header)
}

fn open_table_cell(
    output: &mut String,
    elements: &mut usize,
    paragraph_styles: &[visibility::ParagraphSpan],
    style_index: usize,
    cell_index: usize,
    header: bool,
    rowspans: &BTreeMap<usize, [u16; 63]>,
) -> Result<(), String> {
    let row_index = next_table_row_definition_index(paragraph_styles, style_index)?;
    let row = paragraph_styles
        .get(row_index)
        .ok_or("Word table has no bounded row definition")?
        .style;
    let colspan = row
        .table_cell_colspans
        .get(cell_index)
        .copied()
        .ok_or("Word table cell has no bounded column span")?;
    if colspan == 0 {
        return Err("Merged continuation cells do not open a Word table cell".into());
    }
    let rowspan = rowspans
        .get(&row_index)
        .and_then(|spans| spans.get(cell_index))
        .copied()
        .unwrap_or(1);
    let alignment = row
        .table_cell_vertical_alignments
        .get(cell_index)
        .copied()
        .ok_or("Word table cell has no bounded alignment")?;
    push(output, if header { "<th scope=\"col\"" } else { "<td" })?;
    if colspan > 1 {
        push(output, " colspan=\"")?;
        push(output, &colspan.to_string())?;
        push(output, "\"")?;
    }
    if rowspan > 1 {
        push(output, " rowspan=\"")?;
        push(output, &rowspan.to_string())?;
        push(output, "\"")?;
    }
    match alignment {
        visibility::TableCellVerticalAlignment::Top => {}
        visibility::TableCellVerticalAlignment::Center => {
            push(output, " style=\"vertical-align:middle\"")?;
        }
        visibility::TableCellVerticalAlignment::Bottom => {
            push(output, " style=\"vertical-align:bottom\"")?;
        }
    }
    push(output, ">")?;
    *elements = elements
        .checked_add(1)
        .ok_or("Word element count overflow")?;
    Ok(())
}

fn set_emphasis(
    output: &mut String,
    current: &mut visibility::Emphasis,
    next: visibility::Emphasis,
    elements: &mut usize,
) -> Result<(), String> {
    if *current == next {
        return Ok(());
    }
    match current.position {
        visibility::ScriptPosition::Normal => {}
        visibility::ScriptPosition::Superscript => push(output, "</sup>")?,
        visibility::ScriptPosition::Subscript => push(output, "</sub>")?,
    }
    if current.strike {
        push(output, "</s>")?;
    }
    if current.underline {
        push(output, "</u>")?;
    }
    if current.italic {
        push(output, "</em>")?;
    }
    if current.bold {
        push(output, "</strong>")?;
    }
    if current.font_size_half_points.is_some() {
        push(output, "</span>")?;
    }
    if let Some(half_points) = next.font_size_half_points {
        *elements = elements
            .checked_add(1)
            .ok_or("Word element count overflow")?;
        push(output, "<span style=\"font-size:")?;
        push(output, &(half_points * 5).to_string())?;
        push(output, "%;\">")?;
    }
    if next.bold {
        *elements = elements
            .checked_add(1)
            .ok_or("Word element count overflow")?;
        push(output, "<strong>")?;
    }
    if next.italic {
        *elements = elements
            .checked_add(1)
            .ok_or("Word element count overflow")?;
        push(output, "<em>")?;
    }
    if next.underline {
        *elements = elements
            .checked_add(1)
            .ok_or("Word element count overflow")?;
        push(output, "<u>")?;
    }
    if next.strike {
        *elements = elements
            .checked_add(1)
            .ok_or("Word element count overflow")?;
        push(output, "<s>")?;
    }
    match next.position {
        visibility::ScriptPosition::Normal => {}
        position => {
            *elements = elements
                .checked_add(1)
                .ok_or("Word element count overflow")?;
            match position {
                visibility::ScriptPosition::Superscript => push(output, "<sup>")?,
                visibility::ScriptPosition::Subscript => push(output, "<sub>")?,
                visibility::ScriptPosition::Normal => unreachable!(),
            }
        }
    }
    *current = next;
    Ok(())
}

/// Convert a proven Normal/default-character document with fixed-heading
/// semantics to safe XHTML. This candidate is locally routed but has not been
/// validated or released to users.
pub(crate) fn convert(data: &[u8]) -> Result<String, String> {
    let compound = cfb::read(data)?;
    let document = pieces::analyze(compound)?;
    let (styles, paragraph_styles) = visibility::prove(&document)?;
    render_text_with_default_tabs(
        &document.units,
        &styles,
        &paragraph_styles,
        document.default_tab_stop_twips,
        &document.list_instances,
    )
}

fn render_text(
    units: &[u16],
    styles: &[visibility::StyleSpan],
    paragraph_styles: &[visibility::ParagraphSpan],
) -> Result<String, String> {
    render_text_with_default_tabs(units, styles, paragraph_styles, 0, &[])
}

fn render_text_with_default_tabs(
    units: &[u16],
    styles: &[visibility::StyleSpan],
    paragraph_styles: &[visibility::ParagraphSpan],
    default_tab_stop_twips: u16,
    list_instances: &[pieces::ListInstance],
) -> Result<String, String> {
    validate_text_controls(units)?;
    let table_rowspans = resolve_table_vertical_rowspans(paragraph_styles)?;
    let mut output =
        String::from("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head></head><body>");
    let mut paragraph = false;
    let mut paragraph_heading = None;
    let mut paragraph_is_list_item = false;
    let mut visible = false;
    let mut elements = 0usize;
    let mut heading_number = 0usize;
    let mut position = 0usize;
    let mut span_index = 0usize;
    let mut paragraph_style_index = 0usize;
    let mut current = visibility::Emphasis::default();
    let mut table_open = false;
    let mut table_row_open = false;
    let mut table_cell_open = false;
    let mut table_row_header = false;
    let mut table_header_rows_allowed = true;
    let mut table_row_cells = 0usize;
    let mut table_cell_suppressed = false;
    let mut previous_cell_mark = false;
    let mut active_list = Vec::new();
    let mut list_series = BTreeMap::new();
    for decoded in char::decode_utf16(units.iter().copied()) {
        let ch = decoded.map_err(|_| "Invalid Word Unicode")?;
        while styles
            .get(span_index)
            .is_some_and(|span| span.positions.end <= position)
        {
            span_index += 1;
        }
        let character_patch = styles
            .get(span_index)
            .filter(|span| span.positions.contains(&position))
            .map_or_else(visibility::EmphasisPatch::default, |span| span.style);
        while paragraph_styles
            .get(paragraph_style_index)
            .is_some_and(|span| span.positions.end <= position)
        {
            paragraph_style_index += 1;
        }
        let paragraph_style = paragraph_styles
            .get(paragraph_style_index)
            .filter(|span| span.positions.contains(&position))
            .map_or_else(
                || visibility::ParagraphStyle {
                    default_tab_stop_twips,
                    ..visibility::ParagraphStyle::default()
                },
                |span| span.style,
            );
        let next = character_patch.apply(paragraph_style.character);
        let is_table = paragraph_style.in_table;
        if is_table && paragraph_style.table_depth != 1 {
            return Err("Word table paragraph has an unsupported depth".into());
        }
        if is_table && !table_open && !active_list.is_empty() {
            if paragraph {
                return Err("Word list paragraph crosses into a table".into());
            }
            close_list_containers(&mut output, &mut active_list)?;
        }
        if table_open && !is_table {
            if paragraph || table_row_open || table_cell_open {
                return Err("Word table ended before its row marker".into());
            }
            push(&mut output, "</tbody></table>")?;
            table_open = false;
            table_row_header = false;
            table_header_rows_allowed = true;
        }
        if is_table && !table_open {
            open_table(
                &mut output,
                &mut elements,
                paragraph_styles,
                paragraph_style_index,
            )?;
            table_open = true;
        }
        if ch != '\u{7}' {
            previous_cell_mark = false;
        }
        if is_table && ch != '\u{7}' {
            if !table_row_open {
                table_row_header = open_table_row(
                    &mut output,
                    &mut elements,
                    paragraph_styles,
                    paragraph_style_index,
                    table_header_rows_allowed,
                )?;
                if !table_row_header {
                    table_header_rows_allowed = false;
                }
                table_row_open = true;
                table_row_cells = 0;
                table_cell_suppressed = false;
            }
            if !table_cell_open {
                if table_cell_colspan(paragraph_styles, paragraph_style_index, table_row_cells)?
                    == 0
                {
                    table_cell_suppressed = true;
                } else {
                    open_table_cell(
                        &mut output,
                        &mut elements,
                        paragraph_styles,
                        paragraph_style_index,
                        table_row_cells,
                        table_row_header,
                        &table_rowspans,
                    )?;
                    table_cell_open = true;
                    table_cell_suppressed = false;
                }
            }
        }
        position = position
            .checked_add(ch.len_utf16())
            .ok_or("Word text position overflow")?;
        if table_cell_suppressed && ch != '\u{7}' {
            continue;
        }
        match ch {
            '\r' => {
                if paragraph {
                    set_emphasis(
                        &mut output,
                        &mut current,
                        visibility::Emphasis::default(),
                        &mut elements,
                    )?;
                    close_paragraph(&mut output, paragraph_heading, paragraph_is_list_item)?;
                    paragraph = false;
                    paragraph_heading = None;
                    paragraph_is_list_item = false;
                } else {
                    let marker = prepare_list_container(
                        &mut output,
                        &mut active_list,
                        paragraph_style,
                        &mut list_series,
                        list_instances,
                    )?;
                    paragraph_is_list_item = paragraph_style.list_kind.is_some();
                    let heading = open_paragraph_with_marker(
                        &mut output,
                        &mut elements,
                        paragraph_style,
                        marker.as_ref(),
                        &mut heading_number,
                    )?;
                    mark_list_item_open(&mut active_list, paragraph_style)?;
                    elements = elements
                        .checked_add(1)
                        .ok_or("Word element count overflow")?;
                    push(&mut output, "<br />")?;
                    close_paragraph(&mut output, heading, paragraph_is_list_item)?;
                    paragraph_is_list_item = false;
                }
            }
            '\u{b}' => {
                if !paragraph {
                    let marker = prepare_list_container(
                        &mut output,
                        &mut active_list,
                        paragraph_style,
                        &mut list_series,
                        list_instances,
                    )?;
                    paragraph_is_list_item = paragraph_style.list_kind.is_some();
                    paragraph_heading = open_paragraph_with_marker(
                        &mut output,
                        &mut elements,
                        paragraph_style,
                        marker.as_ref(),
                        &mut heading_number,
                    )?;
                    mark_list_item_open(&mut active_list, paragraph_style)?;
                    paragraph = true;
                }
                set_emphasis(&mut output, &mut current, next, &mut elements)?;
                elements = elements
                    .checked_add(1)
                    .ok_or("Word element count overflow")?;
                push(&mut output, "<br />")?;
            }
            '\u{7}' => {
                if !is_table || paragraph_style.table_depth != 1 {
                    return Err("Word contains a cell mark outside a top-level table".into());
                }
                if paragraph_style.table_terminator {
                    if !previous_cell_mark
                        || !table_open
                        || !table_row_open
                        || table_cell_open
                        || !active_list.is_empty()
                        || table_row_cells == 0
                        || paragraph_style.table_columns.map(usize::from) != Some(table_row_cells)
                    {
                        return Err("Invalid Word table row boundary".into());
                    }
                    push(&mut output, "</tr>")?;
                    table_row_open = false;
                    table_row_header = false;
                    table_row_cells = 0;
                    previous_cell_mark = false;
                } else {
                    if !table_row_open {
                        table_row_header = open_table_row(
                            &mut output,
                            &mut elements,
                            paragraph_styles,
                            paragraph_style_index,
                            table_header_rows_allowed,
                        )?;
                        if !table_row_header {
                            table_header_rows_allowed = false;
                        }
                        table_row_open = true;
                        table_row_cells = 0;
                        table_cell_suppressed = false;
                    }
                    if paragraph {
                        set_emphasis(
                            &mut output,
                            &mut current,
                            visibility::Emphasis::default(),
                            &mut elements,
                        )?;
                        close_paragraph(&mut output, paragraph_heading, paragraph_is_list_item)?;
                        paragraph = false;
                        paragraph_heading = None;
                        paragraph_is_list_item = false;
                    } else {
                        set_emphasis(
                            &mut output,
                            &mut current,
                            visibility::Emphasis::default(),
                            &mut elements,
                        )?;
                    }
                    if !table_cell_open {
                        if table_cell_colspan(
                            paragraph_styles,
                            paragraph_style_index,
                            table_row_cells,
                        )? == 0
                        {
                            table_cell_suppressed = true;
                        } else {
                            open_table_cell(
                                &mut output,
                                &mut elements,
                                paragraph_styles,
                                paragraph_style_index,
                                table_row_cells,
                                table_row_header,
                                &table_rowspans,
                            )?;
                            table_cell_open = true;
                        }
                    }
                    if table_cell_open {
                        close_list_containers(&mut output, &mut active_list)?;
                        push(
                            &mut output,
                            if table_row_header { "</th>" } else { "</td>" },
                        )?;
                        table_cell_open = false;
                    }
                    table_cell_suppressed = false;
                    table_row_cells = table_row_cells
                        .checked_add(1)
                        .ok_or("Word table cell count overflow")?;
                    if table_row_cells > 63 {
                        return Err("Word table row exceeds its cell limit".into());
                    }
                    previous_cell_mark = true;
                }
            }
            _ => {
                if !paragraph {
                    let marker = prepare_list_container(
                        &mut output,
                        &mut active_list,
                        paragraph_style,
                        &mut list_series,
                        list_instances,
                    )?;
                    paragraph_is_list_item = paragraph_style.list_kind.is_some();
                    paragraph_heading = open_paragraph_with_marker(
                        &mut output,
                        &mut elements,
                        paragraph_style,
                        marker.as_ref(),
                        &mut heading_number,
                    )?;
                    mark_list_item_open(&mut active_list, paragraph_style)?;
                    paragraph = true;
                }
                set_emphasis(&mut output, &mut current, next, &mut elements)?;
                visible |= !ch.is_whitespace();
                match ch {
                    '&' => push(&mut output, "&amp;")?,
                    '<' => push(&mut output, "&lt;")?,
                    '>' => push(&mut output, "&gt;")?,
                    '"' => push(&mut output, "&quot;")?,
                    _ => {
                        let mut buffer = [0; 4];
                        push(&mut output, ch.encode_utf8(&mut buffer))?;
                    }
                }
            }
        }
        if elements > MAX_ELEMENTS {
            return Err("Word document has too many layout elements".into());
        }
    }
    if table_open {
        if paragraph || table_row_open || table_cell_open {
            return Err("Word table ended before its row marker".into());
        }
        push(&mut output, "</tbody></table>")?;
    }
    if !active_list.is_empty() {
        close_list_containers(&mut output, &mut active_list)?;
    }
    if !visible || paragraph {
        return Err("Word document has no valid main text".into());
    }
    push(&mut output, "</body></html>")?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_word_ordinal_markers_with_english_suffix_rules() {
        use super::pieces::ListKind;

        let kind = ListKind::Ordinal(1);
        for (number, expected) in [
            (1, "1st"),
            (2, "2nd"),
            (3, "3rd"),
            (4, "4th"),
            (11, "11th"),
            (12, "12th"),
            (13, "13th"),
            (21, "21st"),
            (22, "22nd"),
            (23, "23rd"),
            (111, "111th"),
        ] {
            assert_eq!(format_list_number(kind, number).unwrap(), expected);
        }
    }

    #[test]
    fn formats_word_half_width_decimal_as_ascii_digits() {
        assert_eq!(
            format_list_number(super::pieces::ListKind::DecimalHalfWidth(1), 2048).unwrap(),
            "2048"
        );
    }

    #[test]
    fn word_spacing_controls_allow_tabs_and_repeated_or_edge_spaces() {
        let text: Vec<_> = "  left\tcolumn  \r\rnext  ".encode_utf16().collect();
        assert!(validate_text_controls(&text).is_ok());
        assert!(validate_text_controls(&"cell\u{7}".encode_utf16().collect::<Vec<_>>()).is_ok());
    }

    #[test]
    fn word_spacing_controls_reject_unmapped_control_characters() {
        let text: Vec<_> = "visible\u{1}hidden".encode_utf16().collect();
        assert!(validate_text_controls(&text).is_err());
    }

    #[test]
    fn preserved_word_paragraphs_use_reader_raw_whitespace_layout() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        let tag = open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle::default(),
            &mut headings,
        )
        .unwrap();
        assert_eq!(tag, None);
        assert_eq!(output, "<p style=\"white-space:pre-wrap;tab-size:8;\">");
        assert_eq!(elements, 1);
    }

    #[test]
    fn alternate_word_bullet_glyphs_keep_their_own_marker_and_list_container() {
        let style = visibility::ParagraphStyle {
            list_kind: Some(super::pieces::ListKind::Bullet('◦')),
            ..visibility::ParagraphStyle::default()
        };
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        let marker = RenderedListMarker {
            text: "◦".into(),
            follow: 0,
            emphasis: visibility::Emphasis::default(),
        };
        open_list(&mut output, style.list_kind.unwrap()).unwrap();
        let heading = open_paragraph_with_marker(
            &mut output,
            &mut elements,
            style,
            Some(&marker),
            &mut headings,
        )
        .unwrap();
        assert_eq!(heading, None);
        assert!(output.starts_with(
            "<ul style=\"list-style-type:none\"><li style=\"white-space:pre-wrap;tab-size:8;\"><span style=\"display:inline-block\" aria-hidden=\"true\">◦</span>\t"
        ));
        assert_eq!(elements, 2);
        close_paragraph(&mut output, heading, true).unwrap();
        close_list(&mut output, style.list_kind.unwrap()).unwrap();
        assert!(output.ends_with("</ul>"));
    }

    #[test]
    fn word_bullet_marker_follow_is_tab_space_or_empty() {
        for (follow, expected) in [(0, "\t"), (1, " "), (2, "")] {
            let mut output = String::new();
            let mut elements = 0;
            let mut headings = 0;
            let marker = RenderedListMarker {
                text: "•".into(),
                follow,
                emphasis: visibility::Emphasis::default(),
            };
            open_paragraph_with_marker(
                &mut output,
                &mut elements,
                visibility::ParagraphStyle {
                    list_kind: Some(super::pieces::ListKind::Bullet('•')),
                    list_marker_follow: follow,
                    ..visibility::ParagraphStyle::default()
                },
                Some(&marker),
                &mut headings,
            )
            .unwrap();
            assert!(output.ends_with(&format!("</span>{expected}")));
            assert_eq!(elements, 2);
        }
    }

    #[test]
    fn custom_word_list_templates_render_ancestor_and_current_numbers() {
        let list_instances = [pieces::ListInstance {
            definition_id: 77,
            levels: vec![
                pieces::ListLevel {
                    kind: Some(pieces::ListKind::Decimal(1)),
                    start_at: 1,
                    start_override: None,
                    legal_numbering: false,
                    restart_limit: None,
                    marker_follow: 1,
                    marker_template: vec![
                        pieces::ListMarkerPart::Number(0),
                        pieces::ListMarkerPart::Text('.'),
                    ],
                    paragraph_sprms: vec![],
                    marker_character_sprms: vec![],
                },
                pieces::ListLevel {
                    kind: Some(pieces::ListKind::Decimal(1)),
                    start_at: 1,
                    start_override: None,
                    legal_numbering: false,
                    restart_limit: None,
                    marker_follow: 2,
                    marker_template: vec![
                        pieces::ListMarkerPart::Number(0),
                        pieces::ListMarkerPart::Text('.'),
                        pieces::ListMarkerPart::Number(1),
                        pieces::ListMarkerPart::Text(')'),
                    ],
                    paragraph_sprms: vec![],
                    marker_character_sprms: vec![],
                },
            ],
        }];
        let parent = visibility::ParagraphStyle {
            list_id: 1,
            list_level: 0,
            list_kind: Some(super::pieces::ListKind::Decimal(1)),
            list_definition_id: 77,
            list_start_at: 1,
            list_marker_follow: 1,
            ..visibility::ParagraphStyle::default()
        };
        let nested = visibility::ParagraphStyle {
            list_level: 1,
            list_marker_follow: 2,
            ..parent
        };
        let mut series = ListSeriesState::default();

        next_list_kind(parent, &mut series).unwrap();
        let nested_one = next_list_kind(nested, &mut series).unwrap();
        assert_eq!(
            render_list_marker(nested, &series, &list_instances)
                .unwrap()
                .text,
            "1.1)"
        );
        let nested_two = next_list_kind(nested, &mut series).unwrap();
        assert_eq!(nested_two, pieces::ListKind::Decimal(2));
        assert_eq!(
            render_list_marker(nested, &series, &list_instances)
                .unwrap()
                .text,
            "1.2)"
        );

        let parent_two = next_list_kind(parent, &mut series).unwrap();
        assert_eq!(parent_two, pieces::ListKind::Decimal(2));
        next_list_kind(nested, &mut series).unwrap();
        let reset_marker = render_list_marker(nested, &series, &list_instances).unwrap();
        assert_eq!(reset_marker.text, "2.1)");
        assert_eq!(reset_marker.follow, 2);
        assert_eq!(nested_one, pieces::ListKind::Decimal(1));
    }

    #[test]
    fn word_number_progression_keeps_the_active_marker_format() {
        let mut active = [ActiveListLevel {
            list_id: 1,
            level: 0,
            kind: super::pieces::ListKind::Decimal(1),
            item_open: false,
        }];
        let next_number = visibility::ParagraphStyle {
            list_id: 1,
            list_level: 0,
            list_kind: Some(super::pieces::ListKind::Decimal(2)),
            ..visibility::ParagraphStyle::default()
        };
        mark_list_item_open(&mut active, next_number).unwrap();
        assert!(active[0].item_open);

        let wrong_bullet = visibility::ParagraphStyle {
            list_id: 1,
            list_level: 0,
            list_kind: Some(super::pieces::ListKind::Bullet('◦')),
            ..visibility::ParagraphStyle::default()
        };
        assert!(mark_list_item_open(&mut active, wrong_bullet).is_err());
    }

    #[test]
    fn word_font_size_is_relative_to_the_reading_base_size() {
        let mut output = String::new();
        let mut current = visibility::Emphasis::default();
        let mut elements = 0;
        set_emphasis(
            &mut output,
            &mut current,
            visibility::Emphasis {
                font_size_half_points: Some(24),
                ..visibility::Emphasis::default()
            },
            &mut elements,
        )
        .unwrap();
        assert_eq!(output, "<span style=\"font-size:120%;\">");
        assert_eq!(elements, 1);

        set_emphasis(
            &mut output,
            &mut current,
            visibility::Emphasis::default(),
            &mut elements,
        )
        .unwrap();
        assert_eq!(output, "<span style=\"font-size:120%;\"></span>");
    }

    #[test]
    fn word_paragraph_layout_preserves_safe_alignment_and_spacing() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        let _tag = open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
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
                list_marker_emphasis: visibility::Emphasis::default(),
                alignment: visibility::ParagraphAlignment::Center,
                page_break_before: false,
                keep_together: false,
                keep_with_next: false,
                tab_stop_twips: [0; 64],
                tab_stop_count: 0,
                default_tab_stop_twips: 0,
                left_indent_twips: None,
                right_indent_twips: None,
                first_line_indent_twips: None,
                space_before_twips: Some(180),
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
                table_cell_vertical_alignments: [visibility::TableCellVerticalAlignment::Top; 63],
                table_cell_vertical_merge_flags: [0; 63],
                table_cell_colspans: [0; 63],
                character: visibility::Emphasis::default(),
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(
            output,
            "<p style=\"white-space:pre-wrap;tab-size:8;text-align:center;margin-top:9pt;margin-bottom:4.5pt;\">"
        );
    }

    #[test]
    fn word_paragraph_layout_preserves_hanging_indent_and_physical_margins() {
        let style = visibility::ParagraphStyle {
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
            list_marker_emphasis: visibility::Emphasis::default(),
            alignment: visibility::ParagraphAlignment::Left,
            page_break_before: false,
            keep_together: false,
            keep_with_next: false,
            tab_stop_twips: [0; 64],
            tab_stop_count: 0,
            default_tab_stop_twips: 0,
            left_indent_twips: Some(720),
            right_indent_twips: Some(360),
            first_line_indent_twips: Some(-360),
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
            table_cell_vertical_alignments: [visibility::TableCellVerticalAlignment::Top; 63],
            table_cell_vertical_merge_flags: [0; 63],
            table_cell_colspans: [0; 63],
            character: visibility::Emphasis::default(),
        };
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        let _tag = open_paragraph(&mut output, &mut elements, style, &mut headings).unwrap();
        assert_eq!(
            output,
            "<p style=\"white-space:pre-wrap;tab-size:8;margin-right:18pt;margin-left:36pt;text-indent:-18pt;\">"
        );
    }

    #[test]
    fn word_paragraph_layout_emits_bounded_multiplier_line_spacing() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
                line_height_factor_milli: Some(1146),
                ..visibility::ParagraphStyle::default()
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(
            output,
            "<p style=\"white-space:pre-wrap;tab-size:8;line-height:1.146;\">"
        );
    }

    #[test]
    fn word_paragraph_page_break_starts_a_new_page() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        let _tag = open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
                heading_level: None,
                page_break_before: true,
                ..visibility::ParagraphStyle::default()
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(
            output,
            "<p style=\"white-space:pre-wrap;tab-size:8;page-break-before:always;\">"
        );
    }

    #[test]
    fn word_paragraph_keep_rules_map_to_reader_page_break_controls() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
                keep_together: true,
                keep_with_next: true,
                ..visibility::ParagraphStyle::default()
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(
            output,
            "<p style=\"white-space:pre-wrap;tab-size:8;page-break-inside:avoid;page-break-after:avoid;\">"
        );
    }

    #[test]
    fn word_custom_uniform_tabs_use_a_length_based_reader_interval() {
        let mut stops = [0; 64];
        stops[..3].copy_from_slice(&[720, 1440, 2160]);
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
                tab_stop_twips: stops,
                tab_stop_count: 3,
                ..visibility::ParagraphStyle::default()
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(output, "<p style=\"white-space:pre-wrap;tab-size:36pt;\">");
    }

    #[test]
    fn word_default_tab_interval_uses_document_twips() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
                default_tab_stop_twips: 960,
                ..visibility::ParagraphStyle::default()
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(output, "<p style=\"white-space:pre-wrap;tab-size:48pt;\">");
    }

    #[test]
    fn word_heading_paragraphs_keep_their_semantic_level_and_stable_anchor() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        let tag = open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
                heading_level: Some(2),
                ..visibility::ParagraphStyle::default()
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(tag, Some(2));
        assert_eq!(
            output,
            "<h2 id=\"reader-word-heading-1\" style=\"white-space:pre-wrap;tab-size:8;\">"
        );
        close_paragraph(&mut output, tag, false).unwrap();
        assert!(output.ends_with("</h2>"));
    }

    #[test]
    fn deep_word_headings_use_valid_html_and_retain_the_contents_level() {
        let mut output = String::new();
        let mut elements = 0;
        let mut headings = 0;
        let tag = open_paragraph(
            &mut output,
            &mut elements,
            visibility::ParagraphStyle {
                heading_level: Some(9),
                ..visibility::ParagraphStyle::default()
            },
            &mut headings,
        )
        .unwrap();
        assert_eq!(tag, Some(9));
        assert_eq!(
            output,
            "<h6 id=\"reader-word-heading-1\" data-primitiveos-word-outline-level=\"9\" style=\"white-space:pre-wrap;tab-size:8;\">"
        );
        close_paragraph(&mut output, tag, false).unwrap();
        assert!(output.ends_with("</h6>"));
    }

    #[test]
    fn renders_bounded_word_table_cells_and_closes_table_before_body_text() {
        let units: Vec<_> = "a\u{7}b\u{7}\u{7}after\r".encode_utf16().collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let row_mark = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(2),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..4,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 4..5,
                style: row_mark,
            },
        ];
        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains(
            "<table><colgroup><col style=\"width:50.00%\"/><col style=\"width:50.00%\"/></colgroup><tbody><tr><td><p"
        ));
        assert!(output.contains("</td><td><p"));
        assert!(output.contains("</td></tr></tbody></table><p"));
        assert!(output.contains(">after</p>"));
    }

    #[test]
    fn renders_word_list_paragraphs_inside_table_cells_and_closes_them_at_cell_edges() {
        let units: Vec<_> = "outside\rone\rtwo\r\u{7}right\u{7}\u{7}"
            .encode_utf16()
            .collect();
        let list = visibility::ParagraphStyle {
            list_id: 1,
            list_level: 0,
            list_kind: Some(super::pieces::ListKind::Decimal(1)),
            list_definition_id: 77,
            list_start_at: 1,
            list_marker_follow: 1,
            ..visibility::ParagraphStyle::default()
        };
        let table_list = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..list
        };
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let row_mark = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(2),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..8,
                style: list,
            },
            visibility::ParagraphSpan {
                positions: 8..17,
                style: table_list,
            },
            visibility::ParagraphSpan {
                positions: 17..23,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 23..24,
                style: row_mark,
            },
        ];
        let list_instances = [super::pieces::ListInstance {
            definition_id: 77,
            levels: vec![super::pieces::ListLevel {
                kind: Some(super::pieces::ListKind::Decimal(1)),
                start_at: 1,
                start_override: None,
                legal_numbering: false,
                restart_limit: None,
                marker_follow: 1,
                marker_template: vec![
                    super::pieces::ListMarkerPart::Number(0),
                    super::pieces::ListMarkerPart::Text('.'),
                ],
                paragraph_sprms: vec![],
                marker_character_sprms: vec![],
            }],
        }];

        let output = super::render_text_with_default_tabs(
            &units,
            &[],
            &paragraph_styles,
            0,
            &list_instances,
        )
        .unwrap();

        assert_eq!(output.matches("<ol").count(), 2);
        assert!(output.contains("</li></ol><table"));
        assert!(output.contains(">2.</span>"));
        assert!(output.contains(">3.</span>"));
        assert!(output.contains("</ol></td><td><p"));
        assert!(output.contains(">right</p></td></tr></tbody></table>"));
    }

    #[test]
    fn renders_word_table_cant_split_as_row_pagination_hint() {
        let units: Vec<_> = "kept\u{7}\u{7}\r".encode_utf16().collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let row_mark = visibility::ParagraphStyle {
            table_terminator: true,
            table_row_keep_together: true,
            table_columns: Some(1),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..5,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 5..6,
                style: row_mark,
            },
        ];
        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains(
            "<tbody><tr style=\"page-break-inside:avoid\"><td><p style=\"white-space:pre-wrap;tab-size:8;\">kept</p>"
        ));
    }

    #[test]
    fn renders_word_table_keep_follow_as_page_break_after_hint() {
        let units: Vec<_> = "one\u{7}\u{7}two\u{7}\u{7}\r".encode_utf16().collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let first_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_row_keep_with_next: true,
            table_columns: Some(1),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let last_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(1),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..4,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 4..5,
                style: first_row,
            },
            visibility::ParagraphSpan {
                positions: 5..9,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 9..10,
                style: last_row,
            },
        ];
        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains("<tr style=\"page-break-after:avoid\">"));
        assert!(output.contains("</td></tr><tr><td>"));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn renders_word_vertical_merge_as_rowspan_and_suppresses_continuation_text() {
        let units: Vec<_> = "top\u{7}\u{7}bottom\u{7}\u{7}\r".encode_utf16().collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let first_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(1),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let mut first_row = first_row;
        first_row.table_cell_vertical_merge_flags[0] = 3;
        let mut second_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(1),
            table_cell_colspans: [1; 63],
            ..cell
        };
        second_row.table_cell_vertical_merge_flags[0] = 1;
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..4,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 4..5,
                style: first_row,
            },
            visibility::ParagraphSpan {
                positions: 5..11,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 11..12,
                style: second_row,
            },
        ];
        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains(
            "<td rowspan=\"2\"><p style=\"white-space:pre-wrap;tab-size:8;\">top</p></td></tr><tr></tr>"
        ));
        assert!(!output.contains("bottom"));
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn renders_rectangular_word_merge_as_colspan_and_rowspan() {
        let units: Vec<_> = "top\u{7}ignored\u{7}right\u{7}\u{7}\u{7}lower\u{7}\u{7}\r"
            .encode_utf16()
            .collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let mut first_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(3),
            ..cell
        };
        first_row.table_cell_colspans[..3].copy_from_slice(&[2, 0, 1]);
        first_row.table_cell_vertical_merge_flags[..2].fill(3);
        let mut second_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(3),
            ..cell
        };
        second_row.table_cell_colspans[..3].copy_from_slice(&[2, 0, 1]);
        second_row.table_cell_vertical_merge_flags[..2].fill(1);
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..19,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 19..20,
                style: first_row,
            },
            visibility::ParagraphSpan {
                positions: 20..28,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 28..29,
                style: second_row,
            },
        ];

        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains(
            "<td colspan=\"2\" rowspan=\"2\"><p style=\"white-space:pre-wrap;tab-size:8;\">top</p></td>"
        ));
        assert!(output.contains(
            "<td><p style=\"white-space:pre-wrap;tab-size:8;\">right</p></td></tr><tr><td><p style=\"white-space:pre-wrap;tab-size:8;\">lower</p></td></tr>"
        ));
        assert!(!output.contains("ignored"));
    }

    #[test]
    fn rejects_word_rectangular_merge_with_a_changed_horizontal_span() {
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let mut first_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(3),
            ..cell
        };
        first_row.table_cell_colspans[..3].copy_from_slice(&[2, 0, 1]);
        first_row.table_cell_vertical_merge_flags[..2].fill(3);
        let mut second_row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(3),
            ..cell
        };
        second_row.table_cell_colspans[..3].copy_from_slice(&[1, 1, 1]);
        second_row.table_cell_vertical_merge_flags[0] = 1;
        let styles = [
            visibility::ParagraphSpan {
                positions: 0..1,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 1..2,
                style: first_row,
            },
            visibility::ParagraphSpan {
                positions: 2..3,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 3..4,
                style: second_row,
            },
        ];
        assert!(resolve_table_vertical_rowspans(&styles).is_err());
    }

    #[test]
    fn rejects_orphan_word_vertical_merge_continuations() {
        let units: Vec<_> = "orphan\u{7}\u{7}\r".encode_utf16().collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let mut row = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(1),
            table_cell_colspans: [1; 63],
            ..cell
        };
        row.table_cell_vertical_merge_flags[0] = 1;
        let styles = [
            visibility::ParagraphSpan {
                positions: 0..7,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 7..8,
                style: row,
            },
        ];
        assert!(render_text(&units, &[], &styles).is_err());
    }

    #[test]
    fn renders_horizontal_word_table_merges_as_colspans_and_omits_continuation_text() {
        let units: Vec<_> = "wide\u{7}ignored\u{7}last\u{7}\u{7}after\r"
            .encode_utf16()
            .collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let mut row_mark = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(3),
            ..cell
        };
        row_mark.table_cell_colspans[..3].copy_from_slice(&[2, 0, 1]);
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..18,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 18..19,
                style: row_mark,
            },
        ];
        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains(
            "<td colspan=\"2\"><p style=\"white-space:pre-wrap;tab-size:8;\">wide</p></td>"
        ));
        assert!(
            output.contains("<td><p style=\"white-space:pre-wrap;tab-size:8;\">last</p></td></tr>")
        );
        assert!(!output.contains("ignored"));
        assert!(output.contains(">after</p>"));
    }

    #[test]
    fn renders_bounded_word_table_cell_vertical_alignment() {
        let units: Vec<_> = "top\u{7}center\u{7}bottom\u{7}\u{7}after\r"
            .encode_utf16()
            .collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let mut row_mark = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(3),
            table_cell_colspans: [1; 63],
            ..cell
        };
        row_mark.table_cell_vertical_alignments[..3].copy_from_slice(&[
            visibility::TableCellVerticalAlignment::Top,
            visibility::TableCellVerticalAlignment::Center,
            visibility::TableCellVerticalAlignment::Bottom,
        ]);
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..18,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 18..19,
                style: row_mark,
            },
        ];
        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains("<td><p style=\"white-space:pre-wrap;tab-size:8;\">top</p></td>"));
        assert!(output.contains("<td style=\"vertical-align:middle\"><p"));
        assert!(output.contains("<td style=\"vertical-align:bottom\"><p"));
        assert!(output.contains(">bottom</p></td></tr>"));
    }

    #[test]
    fn renders_initial_word_table_header_rows_as_column_headers() {
        let units: Vec<_> = "\u{7}h2\u{7}\u{7}a\u{7}b\u{7}\u{7}c\u{7}d\u{7}\u{7}after\r"
            .encode_utf16()
            .collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let header_row_mark = visibility::ParagraphStyle {
            table_header: true,
            table_terminator: true,
            table_columns: Some(2),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let data_row_mark = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(2),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let later_header_row_mark = visibility::ParagraphStyle {
            table_header: true,
            table_terminator: true,
            table_columns: Some(2),
            table_cell_colspans: [1; 63],
            ..cell
        };
        let paragraph_styles = vec![
            visibility::ParagraphSpan {
                positions: 0..4,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 4..5,
                style: header_row_mark,
            },
            visibility::ParagraphSpan {
                positions: 5..9,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 9..10,
                style: data_row_mark,
            },
            visibility::ParagraphSpan {
                positions: 10..14,
                style: cell,
            },
            visibility::ParagraphSpan {
                positions: 14..15,
                style: later_header_row_mark,
            },
        ];
        let output = render_text(&units, &[], &paragraph_styles).unwrap();
        assert!(output.contains(
            "<tbody><tr><th scope=\"col\"></th><th scope=\"col\"><p style=\"white-space:pre-wrap;tab-size:8;\">h2</p></th></tr><tr><td><p"
        ));
        assert!(output.contains("</td><td><p"));
        assert!(output.contains(
            ">b</p></td></tr><tr><td><p style=\"white-space:pre-wrap;tab-size:8;\">c</p>"
        ));
        assert!(
            !output
                .contains("<tr><th scope=\"col\"><p style=\"white-space:pre-wrap;tab-size:8;\">c")
        );
        assert!(output.contains("</td></tr></tbody></table><p"));
        assert!(output.contains(">after</p>"));
    }

    #[test]
    fn rejects_word_table_rows_with_wrong_cell_count_or_missing_row_marker() {
        let units: Vec<_> = "a\u{7}b\u{7}\u{7}after\r".encode_utf16().collect();
        let cell = visibility::ParagraphStyle {
            in_table: true,
            table_depth: 1,
            ..visibility::ParagraphStyle::default()
        };
        let wrong_count = visibility::ParagraphStyle {
            table_terminator: true,
            table_columns: Some(3),
            table_cell_colspans: [1; 63],
            ..cell
        };
        assert!(
            render_text(
                &units,
                &[],
                &[
                    visibility::ParagraphSpan {
                        positions: 0..4,
                        style: cell
                    },
                    visibility::ParagraphSpan {
                        positions: 4..5,
                        style: wrong_count
                    },
                ],
            )
            .is_err()
        );

        // A cell mark cannot be guessed as ordinary text when its paragraph
        // visibility proof says that it is not part of a table.
        let malformed: Vec<_> = "body\u{7}\r".encode_utf16().collect();
        assert!(render_text(&malformed, &[], &[]).is_err());

        let unterminated: Vec<_> = "cell\u{7}".encode_utf16().collect();
        assert!(
            render_text(
                &unterminated,
                &[],
                &[visibility::ParagraphSpan {
                    positions: 0..unterminated.len(),
                    style: cell,
                }],
            )
            .is_err()
        );
    }
}
