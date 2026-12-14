//! Bounded plain-text layout detection based on CREngine's `detectFormatFlags`.
//!
//! Reader keeps physical line breaks in both modes. Auto-detect uses CREngine's
//! bounded line statistics to identify paragraph starts and isolated centered
//! headings, then applies authored presentation markup without changing text.

use std::collections::{BTreeMap, BTreeSet};

const MAX_DETECTION_LINES: usize = 2_000;
const MAX_POSITION: usize = 1_000;
const MAX_RIGHT_FOR_REFLOW: usize = 80;
const MAX_IMPORT_PARAGRAPH_LINES: usize = 30;
const MIN_MULTILINE_PARA_WIDTH: usize = 45;

#[derive(Clone, Copy, Debug, Default)]
struct Line {
    left: usize,
    right: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Detection {
    /// The input has enough PML control sequences for CREngine's PML import path.
    pub(crate) pml: bool,
    pub(crate) reflow: bool,
    /// Input line numbers whose preceding hard break begins an indented paragraph.
    pub(crate) paragraph_start_lines: BTreeSet<usize>,
    /// Isolated line numbers that CREngine classifies as centered headings.
    pub(crate) centered_header_lines: BTreeSet<usize>,
    /// Isolated lines that CREngine recognizes as title text.
    pub(crate) text_header_lines: BTreeSet<usize>,
    /// Last physical line of each recognized title, keyed by its first line.
    pub(crate) text_header_end_lines: BTreeMap<usize, usize>,
    /// Explicit CRE heading-prefix lines that start their own import paragraph
    /// even when they exceed the limit for title styling.
    pub(crate) text_import_heading_lines: BTreeSet<usize>,
    /// Isolated repeated-symbol separators that CREngine imports as subtitles.
    pub(crate) text_subtitle_lines: BTreeSet<usize>,
}

/// Match CREEngine's sample and paragraph-grouping thresholds for the supported
/// plain-text path. PML and one-line-per-paragraph documents retain line breaks.
pub(crate) fn detect(text: &str) -> Detection {
    // CRE reads the first 2,000 physical lines before classifying TXT, and its
    // PML threshold is computed from that same queue. Keep PML detection on the
    // same sample; once selected, the PML importer itself processes the whole
    // document.
    let source_lines: Vec<_> = text.lines().take(MAX_DETECTION_LINES).collect();
    let pml_sequences = source_lines
        .iter()
        .map(|line| count_pml_sequences(line))
        .fold(0usize, usize::saturating_add);
    if pml_sequences > 20 {
        return Detection {
            pml: true,
            ..Detection::default()
        };
    }

    let lines: Vec<_> = source_lines
        .iter()
        .map(|line| line_positions(line))
        .collect();
    let mut text_header_lines = detect_text_headings(&source_lines, &lines);
    let mut text_subtitle_lines = detect_text_subtitles(&source_lines, &lines);
    let text_import_heading_candidates: BTreeSet<_> = source_lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            (is_cre_import_heading(line) && !is_cre_text_heading(line)).then_some(index)
        })
        .collect();
    if lines.len() < 10 {
        add_isolated_single_line_headings(&source_lines, &lines, &mut text_header_lines, None);
        let text_header_end_lines = single_line_header_ends(&text_header_lines);
        return Detection {
            text_header_lines,
            text_header_end_lines,
            text_subtitle_lines,
            ..Detection::default()
        };
    }

    let empty = lines.iter().filter(|line| line.right == 0).count();
    let nonempty = lines.len().saturating_sub(empty);
    if nonempty < 10 {
        add_isolated_single_line_headings(&source_lines, &lines, &mut text_header_lines, None);
        let text_header_end_lines = single_line_header_ends(&text_header_lines);
        return Detection {
            text_header_lines,
            text_header_end_lines,
            text_subtitle_lines,
            ..Detection::default()
        };
    }

    let mut left_counts = vec![0usize; MAX_POSITION];
    let mut right_counts = vec![0usize; MAX_POSITION];
    let mut min_left = usize::MAX;
    let mut max_right = 0usize;
    let mut sum_left = 0usize;
    let mut sum_right = 0usize;
    for line in &lines {
        if line.right == 0 {
            continue;
        }
        if line.left < MAX_POSITION {
            left_counts[line.left] = left_counts[line.left].saturating_add(1);
        }
        if line.right < MAX_POSITION {
            right_counts[line.right] = right_counts[line.right].saturating_add(1);
        }
        min_left = min_left.min(line.left);
        max_right = max_right.max(line.right);
        sum_left = sum_left.saturating_add(line.left);
        sum_right = sum_right.saturating_add(line.right);
    }

    let average_right = sum_right / nonempty;
    if average_right >= MAX_RIGHT_FOR_REFLOW {
        // CREngine preserves near one-for-one blank-line heading separators.
        if empty > nonempty && empty < nonempty.saturating_mul(110) / 100 {
            text_header_lines = detect_double_empty_text_headings(&source_lines, &lines);
            let text_header_end_lines = single_line_header_ends(&text_header_lines);
            text_subtitle_lines.retain(|index| text_header_lines.contains(index));
            return Detection {
                text_header_lines,
                text_header_end_lines,
                text_subtitle_lines,
                ..Detection::default()
            };
        }
        let reflow = empty.saturating_mul(3) > nonempty.saturating_mul(2);
        if !reflow {
            // CRE falls back to one paragraph per physical line here. Its
            // AddPara path still recognizes an isolated line between blank
            // rows as a title, even after the opening generic-title window.
            add_isolated_single_line_headings(&source_lines, &lines, &mut text_header_lines, None);
        }
        let text_header_end_lines = single_line_header_ends(&text_header_lines);
        return Detection {
            reflow,
            paragraph_start_lines: BTreeSet::new(),
            text_header_lines,
            text_header_end_lines,
            text_subtitle_lines,
            ..Detection::default()
        };
    }

    let empty_percent = empty.saturating_mul(100) / lines.len();
    let blank_line_paragraphs = empty_percent > 5 && max_right < MAX_RIGHT_FOR_REFLOW;
    let max_left_position = first_max_index(&left_counts);
    let average_left = sum_left / nonempty;
    let average_center = (average_left + average_right) / 2;

    // CREngine uses these distances to decide whether indentation is common
    // enough to select indentation-delimited import. Once that mode is
    // selected, DoIdentParaImport starts a new paragraph at every line whose
    // left edge is shifted from the file's minimum, including centered lines.
    let max_left_stats_pos = max_left_position;
    let max_right_stats_pos = first_max_index(&right_counts);
    let formatted_width = max_right_stats_pos.saturating_sub(max_left_stats_pos);
    let mut indented = 0usize;
    let mut centered = 0usize;
    let mut paragraph_start_lines = BTreeSet::new();
    let mut centered_lines = BTreeSet::new();
    for (index, line) in lines.iter().enumerate().filter(|(_, line)| line.right > 0) {
        // CRE uses any positive shift as an import boundary once indentation
        // mode is selected; the statistical threshold below is stricter.
        if line.left > min_left && index > 0 {
            paragraph_start_lines.insert(index);
        }
        if line.left <= min_left.saturating_add(1) {
            continue;
        }
        let center_distance =
            (((line.left + line.right) / 2) as isize - average_center as isize).unsigned_abs();
        let left_distance = (line.left as isize - max_left_position as isize).unsigned_abs();
        if center_distance >= left_distance {
            indented = indented.saturating_add(1);
        } else if line.left > min_left.saturating_add(formatted_width / 10)
            && line.left < max_right.saturating_sub(formatted_width / 10)
            && line.right.saturating_sub(line.left) < formatted_width.saturating_mul(9) / 10
        {
            centered = centered.saturating_add(1);
            centered_lines.insert(index);
        }
    }
    let indent_percent = indented.saturating_mul(100) / nonempty;
    let center_percent = centered.saturating_mul(100) / nonempty;
    let indented_paragraphs = indent_percent > 5 && indent_percent < 55;
    let (mut paragraph_start_lines, text_import_heading_lines) = if indented_paragraphs {
        (
            paragraph_start_lines,
            detect_indented_import_heading_lines(
                &source_lines,
                &lines,
                min_left,
                &text_import_heading_candidates,
            ),
        )
    } else if blank_line_paragraphs {
        let mut empty_delimited_headings = text_header_lines.clone();
        empty_delimited_headings.extend(text_import_heading_candidates.iter().copied());
        let (boundaries, headings) = detect_empty_delimited_short_line_boundaries(
            &source_lines,
            &lines,
            &empty_delimited_headings,
        );
        (boundaries, headings)
    } else {
        (BTreeSet::new(), BTreeSet::new())
    };
    let (text_header_lines, text_header_end_lines) = if blank_line_paragraphs {
        // CRE applies its generic title rule once per imported paragraph. A
        // wrapped physical paragraph must consume one slot in that opening
        // context, rather than one slot for each source row.
        detect_empty_delimited_text_headings(&source_lines, &lines)
    } else if indented_paragraphs {
        let (mut headings, mut ends) =
            detect_indented_text_headings(&source_lines, &lines, min_left);
        add_isolated_single_line_headings(&source_lines, &lines, &mut headings, Some(0));
        for &start in &headings {
            ends.entry(start).or_insert(start);
        }
        (headings, ends)
    } else {
        add_isolated_single_line_headings(&source_lines, &lines, &mut text_header_lines, None);
        let ends = single_line_header_ends(&text_header_lines);
        (text_header_lines, ends)
    };
    if indented_paragraphs {
        add_indented_import_line_limit_boundaries(
            &lines,
            &mut paragraph_start_lines,
            &text_header_lines,
            &text_import_heading_lines,
            &text_subtitle_lines,
            &centered_lines,
        );
    }
    let centered_headers = if center_percent > 1 {
        centered_lines
            .into_iter()
            .filter(|index| {
                (*index == 0 || lines[*index - 1].right == 0)
                    && (lines.get(index + 1).is_none_or(|line| line.right == 0))
            })
            .collect()
    } else {
        BTreeSet::new()
    };
    if blank_line_paragraphs || indented_paragraphs {
        Detection {
            reflow: true,
            paragraph_start_lines,
            centered_header_lines: centered_headers,
            text_header_lines,
            text_header_end_lines,
            text_subtitle_lines,
            text_import_heading_lines,
            ..Detection::default()
        }
    } else {
        Detection {
            centered_header_lines: centered_headers,
            text_header_lines,
            text_header_end_lines,
            text_subtitle_lines,
            text_import_heading_lines,
            ..Detection::default()
        }
    }
}

/// CRE's per-line and indentation import paths style an isolated one-line
/// paragraph when it is surrounded by blank rows. The empty-line-delimited
/// importer uses a different, opening-only generic-title rule and must not
/// call this helper. `indent_only` models AddPara's extra requirement that an
/// indented importer row have a positive physical left edge.
fn add_isolated_single_line_headings(
    lines: &[&str],
    positions: &[Line],
    headings: &mut BTreeSet<usize>,
    indent_only: Option<usize>,
) {
    for (index, line) in lines.iter().enumerate() {
        let length = line.trim().chars().count();
        if length == 0
            || length >= 48
            || positions[index].right == 0
            || (indent_only.is_some_and(|minimum| positions[index].left <= minimum))
        {
            continue;
        }
        let preceded_by_empty = index == 0 || positions[index - 1].right == 0;
        let followed_by_empty = positions.get(index + 1).is_some_and(|next| next.right == 0);
        if preceded_by_empty && followed_by_empty {
            headings.insert(index);
        }
    }
}

fn detect_empty_delimited_short_line_boundaries(
    lines: &[&str],
    positions: &[Line],
    import_heading_candidates: &BTreeSet<usize>,
) -> (BTreeSet<usize>, BTreeSet<usize>) {
    let mut boundaries = BTreeSet::new();
    let mut import_headings = BTreeSet::new();
    let mut paragraph_start = 0usize;
    while paragraph_start < lines.len() {
        while paragraph_start < lines.len() && positions[paragraph_start].right == 0 {
            paragraph_start += 1;
        }
        if paragraph_start >= lines.len() {
            break;
        }
        let paragraph_end = (paragraph_start..lines.len())
            .find(|index| positions[*index].right == 0)
            .unwrap_or(lines.len());
        // DoEmptyLineParaImport checks recognized and explicit headings only
        // at the current paragraph start, then resumes scanning after that row.
        let mut index = paragraph_start;
        while index < paragraph_end {
            if import_heading_candidates.contains(&index) {
                import_headings.insert(index);
                index += 1;
                continue;
            }
            let scan_end = index
                .saturating_add(MAX_IMPORT_PARAGRAPH_LINES)
                .min(paragraph_end);
            let mut next = index;
            while next < scan_end {
                let width = positions[next].right.saturating_sub(positions[next].left);
                if width < MIN_MULTILINE_PARA_WIDTH {
                    // CRE includes this short line in the current paragraph,
                    // then starts its next import paragraph on the next line.
                    boundaries.insert(next + 1);
                    break;
                }
                next += 1;
            }
            if next < scan_end {
                index = next + 1;
            } else if scan_end < paragraph_end {
                // CRE's DoEmptyLineParaImport scans 30 rows, then includes
                // the following row in AddPara's inclusive end index. The
                // next import paragraph therefore begins at start + 31.
                let next_start = scan_end.saturating_add(1);
                boundaries.insert(next_start);
                index = next_start;
            } else {
                break;
            }
        }
        paragraph_start = paragraph_end.saturating_add(1);
    }
    (boundaries, import_headings)
}

fn single_line_header_ends(headers: &BTreeSet<usize>) -> BTreeMap<usize, usize> {
    headers.iter().map(|&index| (index, index)).collect()
}

fn detect_empty_delimited_text_headings(
    lines: &[&str],
    positions: &[Line],
) -> (BTreeSet<usize>, BTreeMap<usize, usize>) {
    let mut headings = BTreeSet::new();
    let mut heading_ends = BTreeMap::new();
    let mut position = 0usize;
    let mut paragraph_count = 0usize;
    while position < lines.len() {
        while position < lines.len() && positions[position].right == 0 {
            position += 1;
        }
        if position >= lines.len() {
            break;
        }

        let start = position;
        let mut end = start;
        if !is_cre_import_heading(lines[start]) {
            let scan_limit = start.saturating_add(MAX_IMPORT_PARAGRAPH_LINES);
            let mut cursor = start;
            while cursor < lines.len() && cursor < scan_limit {
                let width = positions[cursor]
                    .right
                    .saturating_sub(positions[cursor].left);
                if positions[cursor].right == 0 || width < MIN_MULTILINE_PARA_WIDTH {
                    break;
                }
                cursor += 1;
            }
            // AddPara receives an inclusive end. CRE's importer consequently
            // includes the terminating empty/short row, or the row following
            // its 30-row scan window.
            end = cursor.min(lines.len().saturating_sub(1));
        }

        let heading = is_cre_text_heading(lines[start])
            || cre_generic_title_for_imported_paragraph(
                start,
                end,
                lines,
                positions,
                paragraph_count,
            );
        if heading {
            headings.insert(start);
            let last_content_line = (start..=end)
                .rev()
                .find(|index| positions[*index].right > 0)
                .unwrap_or(start);
            heading_ends.insert(start, last_content_line);
        }

        paragraph_count = paragraph_count.saturating_add(1);
        position = end.saturating_add(1);
    }
    (headings, heading_ends)
}

fn detect_indented_text_headings(
    lines: &[&str],
    positions: &[Line],
    min_left: usize,
) -> (BTreeSet<usize>, BTreeMap<usize, usize>) {
    let mut headings = BTreeSet::new();
    let mut heading_ends = BTreeMap::new();
    let mut position = 0usize;
    let mut paragraph_count = 0usize;
    while position < lines.len() {
        if positions[position].right == 0 {
            position += 1;
            continue;
        }

        let start = position;
        let mut cursor = start + 1;
        let mut empty_line = false;
        if !is_cre_import_heading(lines[start]) {
            while cursor < lines.len() && cursor < start.saturating_add(MAX_IMPORT_PARAGRAPH_LINES)
            {
                if positions[cursor].left > min_left {
                    break;
                }
                if positions[cursor].left == positions[cursor].right {
                    cursor += 1;
                    empty_line = true;
                    break;
                }
                cursor += 1;
            }
        }
        let end = if empty_line {
            cursor.saturating_sub(2)
        } else {
            cursor.saturating_sub(1).min(lines.len().saturating_sub(1))
        };
        let heading = is_cre_text_heading(lines[start])
            || cre_generic_title_for_imported_paragraph(
                start,
                end,
                lines,
                positions,
                paragraph_count,
            );
        if heading {
            headings.insert(start);
            heading_ends.insert(start, end);
        }

        paragraph_count = paragraph_count.saturating_add(1);
        position = if empty_line {
            cursor
        } else {
            end.saturating_add(1)
        };
    }
    (headings, heading_ends)
}

fn cre_generic_title_for_imported_paragraph(
    start: usize,
    end: usize,
    lines: &[&str],
    positions: &[Line],
    paragraph_count: usize,
) -> bool {
    let imported_length = cre_imported_text_length(lines, start, end);
    if imported_length > 48 {
        return false;
    }
    let next_is_empty = positions.get(start + 1).is_some_and(|line| line.right == 0)
        || positions.get(start + 2).is_some_and(|line| line.right == 0);
    (start == end && imported_length < 4)
        || (paragraph_count < 2
            && imported_length < 50
            && start < lines.len().saturating_sub(2)
            && next_is_empty)
}

/// Match the text length CRE uses after `AddPara` joins physical rows and
/// `trimDoubleSpaces(false, false, true)` collapses whitespace and removes
/// line-ending hyphens.
fn cre_imported_text_length(lines: &[&str], start: usize, end: usize) -> usize {
    let mut source = Vec::new();
    for line in &lines[start..=end] {
        source.extend(line.chars());
        source.push('\n');
    }

    let mut output = String::new();
    let mut state = 0u8; // 0: start, 1: after whitespace, 2: after text
    for (index, ch) in source.iter().copied().enumerate() {
        if matches!(ch, ' ' | '\t' | '\r' | '\n') {
            if state == 2 {
                if matches!(ch, '\r' | '\n')
                    && output.ends_with('-')
                    && output.chars().rev().nth(1).is_some_and(char::is_alphabetic)
                {
                    output.pop();
                }
                if index + 1 < source.len() {
                    output.push(' ');
                }
            }
            state = 1;
        } else {
            output.push(ch);
            state = 2;
        }
    }
    output.chars().count()
}

fn add_indented_import_line_limit_boundaries(
    lines: &[Line],
    paragraph_starts: &mut BTreeSet<usize>,
    text_headers: &BTreeSet<usize>,
    import_headings: &BTreeSet<usize>,
    subtitles: &BTreeSet<usize>,
    centered_headers: &BTreeSet<usize>,
) {
    let isolated_lines: BTreeSet<_> = text_headers
        .iter()
        .chain(import_headings)
        .chain(subtitles)
        .chain(centered_headers)
        .copied()
        .collect();
    let mut index = 0usize;
    while index < lines.len() {
        if lines[index].right == 0 || isolated_lines.contains(&index) {
            index += 1;
            continue;
        }
        let mut group_start = index;
        let mut group_lines = 0usize;
        while index < lines.len() && lines[index].right > 0 && !isolated_lines.contains(&index) {
            if index > group_start && paragraph_starts.contains(&index) {
                group_start = index;
                group_lines = 0;
            }
            group_lines += 1;
            index += 1;
            if group_lines == MAX_IMPORT_PARAGRAPH_LINES
                && index < lines.len()
                && lines[index].right > 0
                && !isolated_lines.contains(&index)
                && !paragraph_starts.contains(&index)
            {
                paragraph_starts.insert(index);
                group_start = index;
                group_lines = 0;
            }
        }
    }
}

fn detect_indented_import_heading_lines(
    lines: &[&str],
    positions: &[Line],
    min_left: usize,
    import_heading_candidates: &BTreeSet<usize>,
) -> BTreeSet<usize> {
    let mut headings = BTreeSet::new();
    let mut position = 0usize;
    while position < lines.len() {
        while position < lines.len() && positions[position].right == 0 {
            position += 1;
        }
        if position >= lines.len() {
            break;
        }
        if import_heading_candidates.contains(&position) {
            headings.insert(position);
            position += 1;
            continue;
        }
        let mut next = position + 1;
        while next < lines.len() {
            if positions[next].right == 0 {
                next += 1;
                break;
            }
            if positions[next].left > min_left {
                break;
            }
            next += 1;
        }
        position = next.max(position + 1);
    }
    headings
}

fn detect_double_empty_text_headings(lines: &[&str], positions: &[Line]) -> BTreeSet<usize> {
    let mut headings = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        let length = line.trim().chars().count();
        if length == 0 || length >= 48 || index >= lines.len().saturating_sub(1) {
            continue;
        }
        let followed_by_empty = positions.get(index + 1).is_some_and(|line| line.right == 0);
        if !followed_by_empty {
            continue;
        }
        let followed_by_two_empty = index <= 1
            || positions
                .get(index.saturating_sub(2))
                .is_some_and(|line| line.right == 0);
        let preceded_by_empty = index == 0 || positions[index - 1].right == 0;
        let generic_early_heading = preceded_by_empty && index < 3 || index < 2;
        if followed_by_two_empty || generic_early_heading {
            headings.insert(index);
        }
    }
    headings
}

#[cfg(test)]
pub(crate) fn has_detectable_paragraphs(text: &str) -> bool {
    detect(text).reflow
}

fn detect_text_headings(lines: &[&str], positions: &[Line]) -> BTreeSet<usize> {
    let mut headings = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        let starts_paragraph = index == 0 || positions[index - 1].right == 0;
        // CRE checks explicit volume/part/chapter prefixes on the first
        // imported line before it groups the following body lines. Its
        // generic opening-title rule also considers the first two imported
        // paragraphs, which can be short physical lines inside one paragraph.
        if starts_paragraph && is_cre_text_heading(line)
            || is_cre_generic_text_heading(index, lines, positions)
        {
            headings.insert(index);
        }
    }
    headings
}

fn is_cre_generic_text_heading(index: usize, lines: &[&str], positions: &[Line]) -> bool {
    let text = lines[index].trim();
    let length = text.chars().count();
    if length == 0 || length > 48 {
        return false;
    }
    if length < 4 {
        return true;
    }
    let preceding_paragraphs = positions[..index]
        .iter()
        .filter(|line| line.right > 0)
        .count();
    preceding_paragraphs < 2
        && index < lines.len().saturating_sub(2)
        && length < 50
        && (positions.get(index + 1).is_some_and(|line| line.right == 0)
            || positions.get(index + 2).is_some_and(|line| line.right == 0))
}

fn detect_text_subtitles(lines: &[&str], positions: &[Line]) -> BTreeSet<usize> {
    let mut subtitles = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        if !is_cre_text_subtitle(line) {
            continue;
        }
        let starts_paragraph = index == 0 || positions[index - 1].right == 0;
        let ends_paragraph = positions.get(index + 1).is_none_or(|line| line.right == 0);
        if starts_paragraph && ends_paragraph {
            subtitles.insert(index);
        }
    }
    subtitles
}

fn is_cre_text_subtitle(line: &str) -> bool {
    let mut non_space = None;
    for ch in line.chars().filter(|ch| !ch.is_whitespace()) {
        match non_space {
            Some(first) if first != ch => return false,
            None => non_space = Some(ch),
            _ => {}
        }
    }
    non_space.is_some_and(|ch| ch < 'A')
}

fn is_cre_text_heading(line: &str) -> bool {
    let text = line.trim();
    // LVXMLParser uses MAX_HEADING_CHARS = 48 after its text-pattern check.
    if text.is_empty() || text.chars().count() > 48 {
        return false;
    }
    is_cre_import_heading(text)
}

fn is_cre_import_heading(line: &str) -> bool {
    let text = line.trim();
    if text.is_empty() {
        return false;
    }
    let lower = text.to_lowercase();
    if ["volume", "vol", "том", "part", "часть", "chapter", "глава"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        return true;
    }
    if text.chars().next().is_some_and(|ch| ch.is_ascii_digit())
        && text.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
    {
        return true;
    }
    (1..=39).any(|number| roman_number(number) == text)
}

fn roman_number(mut number: usize) -> String {
    let mut output = String::new();
    for (value, numeral) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while number >= value {
            number -= value;
            output.push_str(numeral);
        }
    }
    output
}

fn line_positions(line: &str) -> Line {
    let mut column = 0usize;
    let mut left = 0usize;
    let mut right = 0usize;
    for ch in line.chars() {
        if ch == '\t' {
            column = column.saturating_add(8 - column % 8);
        } else {
            if ch != ' ' {
                if right == 0 {
                    left = column;
                }
                right = column.saturating_add(1);
            }
            column = column.saturating_add(1);
        }
    }
    Line { left, right }
}

fn first_max_index(counts: &[usize]) -> usize {
    counts
        .iter()
        .enumerate()
        .fold((0usize, 0usize), |best, current| {
            if *current.1 > best.1 {
                (current.0, *current.1)
            } else {
                best
            }
        })
        .0
}

fn count_pml_sequences(line: &str) -> usize {
    line.as_bytes()
        .windows(2)
        .filter(|pair| {
            pair[0] == b'\\'
                && matches!(
                    pair[1],
                    b'p' | b'x'
                        | b'X'
                        | b'C'
                        | b'c'
                        | b'r'
                        | b'u'
                        | b'o'
                        | b'v'
                        | b't'
                        | b'n'
                        | b's'
                        | b'b'
                        | b'l'
                        | b'a'
                        | b'U'
                        | b'm'
                        | b'q'
                        | b'Q'
                )
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::{MAX_DETECTION_LINES, detect, has_detectable_paragraphs, line_positions};

    #[test]
    fn detects_blank_line_delimited_wrapped_paragraphs() {
        let prose = (0..6)
            .map(|_| "A long paragraph line that wraps naturally on an e-reader.")
            .collect::<Vec<_>>()
            .join("\n");
        assert!(has_detectable_paragraphs(&format!("{prose}\n\n{prose}")));
        assert!(!has_detectable_paragraphs("First line.\n\nSecond line."));
    }

    #[test]
    fn detects_fixed_right_edge_txt_as_justified_reflowable_paragraphs() {
        let fixture = include_str!("../tests/fixtures/txt-layout-justified.txt");
        let nonempty: Vec<_> = fixture
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(line_positions)
            .collect();
        assert_eq!(nonempty.len(), 18);
        assert!(
            nonempty
                .iter()
                .all(|line| line.left == 0 && line.right == 78)
        );

        let detected = detect(fixture);
        assert!(!detected.pml);
        assert!(detected.reflow);
        assert!(detected.paragraph_start_lines.is_empty());
        assert!(detected.centered_header_lines.is_empty());
        assert!(detected.text_header_lines.is_empty());
    }

    #[test]
    fn detects_indented_paragraph_starts_without_empty_lines() {
        let text = (0..20)
            .map(|line| {
                if line % 5 == 0 {
                    "        This starts the paragraph."
                } else {
                    "A continued paragraph line stays aligned with the left edge of this page."
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let detected = detect(&text);
        assert!(detected.reflow);
        assert_eq!(detected.paragraph_start_lines, [5, 10, 15].into());
    }

    #[test]
    fn cre_indent_import_starts_a_paragraph_at_every_shifted_line() {
        let fixture = include_str!("../tests/fixtures/txt-layout-mixed-indentation.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.paragraph_start_lines, [3, 7, 12, 16].into());
        // CRE classifies the unisolated shifted header as a centered line for
        // format statistics, but its paragraph importer still starts a new
        // paragraph there. It is not an isolated styled heading.
        assert!(detected.centered_header_lines.is_empty());
    }

    #[test]
    fn cre_indent_import_uses_a_looser_boundary_than_its_indent_classifier() {
        let fixture = include_str!("../tests/fixtures/txt-layout-minimal-indent-boundary.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.paragraph_start_lines, [2, 4, 7].into());
    }

    #[test]
    fn cre_keeps_short_source_lines_in_one_opening_title_paragraph() {
        let fixture = include_str!("../tests/fixtures/txt-layout-multiline-title.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.text_header_lines, [0].into());
        assert_eq!(detected.text_header_end_lines, [(0, 1)].into());
    }

    #[test]
    fn wrapped_opening_title_uses_cre_normalized_length_at_the_48_character_boundary() {
        let title = "A practical guide to reading old maps, Volume";
        assert_eq!(title.chars().count(), 45);
        let body = (0..10)
            .map(|_| "A body paragraph wide enough to remain a wrapped physical line.")
            .collect::<Vec<_>>()
            .join("\n");
        let fixture = format!("{title}\nII\n\n{body}");
        let detected = detect(&fixture);

        assert!(detected.reflow);
        assert_eq!(detected.text_header_lines, [0].into());
        assert_eq!(detected.text_header_end_lines, [(0, 1)].into());
    }

    #[test]
    fn cre_imported_text_length_collapses_whitespace_and_eol_hyphenation() {
        assert_eq!(
            super::cre_imported_text_length(&["  The quiet-", "river"], 0, 1),
            "The quiet river".chars().count()
        );
        assert_eq!(
            super::cre_imported_text_length(&["  A \t B", " C"], 0, 1),
            "A B C".chars().count()
        );
    }

    #[test]
    fn cre_empty_delimited_import_starts_after_short_physical_lines() {
        let fixture = include_str!("../tests/fixtures/txt-layout-short-line-boundary.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.paragraph_start_lines, [4].into());
        assert!(detected.text_header_lines.is_empty());
    }

    #[test]
    fn cre_empty_delimited_import_splits_only_below_45_columns() {
        let fixture = include_str!("../tests/fixtures/txt-layout-short-line-thresholds.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.paragraph_start_lines, [3].into());
        assert!(detected.text_header_lines.is_empty());
    }

    #[test]
    fn cre_empty_delimited_import_caps_paragraphs_at_31_rows() {
        let fixture = include_str!("../tests/fixtures/txt-layout-max-para-lines-empty.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.paragraph_start_lines, [31].into());
        assert!(detected.text_header_lines.is_empty());
    }

    #[test]
    fn cre_indented_import_caps_paragraphs_at_30_rows() {
        let fixture = include_str!("../tests/fixtures/txt-layout-max-para-lines-indent.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert!(detected.paragraph_start_lines.contains(&30));
        assert!(detected.paragraph_start_lines.contains(&33));
    }

    #[test]
    fn cre_empty_delimited_import_resumes_short_line_grouping_after_a_heading() {
        let fixture = include_str!("../tests/fixtures/txt-layout-heading-short-line.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.text_header_lines, [0].into());
        assert_eq!(detected.paragraph_start_lines, [4].into());
    }

    #[test]
    fn cre_import_splits_long_explicit_heading_without_styling_it_as_a_title() {
        let fixture = include_str!("../tests/fixtures/txt-layout-long-heading-short-line.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert!(detected.text_header_lines.is_empty());
        assert_eq!(detected.text_import_heading_lines, [0].into());
        assert_eq!(detected.paragraph_start_lines, [4].into());
    }

    #[test]
    fn cre_import_does_not_split_a_long_heading_prefix_inside_a_paragraph() {
        let fixture = include_str!("../tests/fixtures/txt-layout-long-heading-short-line.txt");
        let text = fixture.replacen(
            "Chapter: A Chapter Title That Deliberately Exceeds Forty Eight Characters",
            "An ordinary opening line has enough width to stay within this prose paragraph.",
            1,
        );
        let text = text.replacen(
            "Morning clouds gathered above the western breakwater as the forecast shifted.",
            "Chapter: A Chapter Title That Deliberately Exceeds Forty Eight Characters",
            1,
        );
        let detected = detect(&text);

        assert!(detected.reflow);
        assert!(detected.text_header_lines.is_empty());
        assert!(detected.text_import_heading_lines.is_empty());
        assert_eq!(detected.paragraph_start_lines, [4].into());
    }

    #[test]
    fn detects_isolated_centered_heading_lines_with_the_cre_thresholds() {
        let mut lines =
            vec!["A long baseline sentence used to establish the left edge.".to_owned()];
        lines.push(String::new());
        lines.push("                       CHAPTER ONE".to_owned());
        lines.push(String::new());
        lines.extend(
            (0..12).map(|_| "A long baseline sentence used to establish the left edge.".to_owned()),
        );
        let detection = detect(&lines.join("\n"));
        assert_eq!(detection.centered_header_lines, [2].into());
    }

    #[test]
    fn detects_cre_title_patterns_even_in_short_text_documents() {
        let detection = detect("Chapter 2\n\nOpening prose.\n\n1.1\n\nIV");
        assert_eq!(detection.text_header_lines, [0, 2, 4, 6].into());
    }

    #[test]
    fn recognizes_cre_generic_opening_title_context_even_when_it_wraps() {
        let fixture = include_str!("../tests/fixtures/txt-layout-generic-headings.txt");
        let detected = detect(fixture);
        // CRE also recognizes the isolated Epilogue row after the opening
        // generic-title window, so it remains a heading in this fixture.
        assert_eq!(detected.text_header_lines, [0, 8].into());

        let wrapped = detect(
            "A short paragraph begins here.\nAnother physical line continues it.\n\nA later paragraph has enough text to stay body text.",
        );
        assert_eq!(wrapped.text_header_lines, [0, 1].into());
    }

    #[test]
    fn generic_title_context_counts_wrapped_import_paragraphs_once() {
        let fixture =
            include_str!("../tests/fixtures/txt-layout-wrapped-opening-paragraph-title.txt");
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert_eq!(detected.text_header_lines, [3].into());
        assert!(!detected.text_header_lines.contains(&0));
        assert!(!detected.text_header_lines.contains(&1));
    }

    #[test]
    fn generic_title_context_counts_wrapped_paragraph_once_in_indentation_import() {
        let fixture = include_str!(
            "../tests/fixtures/txt-layout-indented-wrapped-opening-paragraph-title.txt"
        );
        let detected = detect(fixture);

        assert!(detected.reflow);
        assert!(detected.paragraph_start_lines.contains(&5));
        assert!(detected.paragraph_start_lines.contains(&7));
        assert_eq!(detected.text_header_lines, [3].into());
        assert!(!detected.text_header_lines.contains(&0));
        assert!(!detected.text_header_lines.contains(&1));
    }

    #[test]
    fn per_line_import_keeps_later_isolated_headings_after_wrapped_opening_text() {
        let fixture =
            include_str!("../tests/fixtures/txt-layout-short-wrapped-opening-paragraph.txt");
        let detected = detect(fixture);

        assert!(!detected.reflow);
        assert_eq!(detected.text_header_lines, [1, 3].into());
    }

    #[test]
    fn recognizes_cre_titles_in_the_double_empty_line_format() {
        let fixture = include_str!("../tests/fixtures/txt-layout-double-empty-headings.txt");
        let detected = detect(fixture);
        assert!(!detected.pml);
        assert!(!detected.reflow);
        assert_eq!(detected.text_header_lines, [3].into());
    }

    #[test]
    fn cre_text_heading_prefixes_are_case_folded_and_limited_to_48_characters() {
        let mut lines = [
            "Volume 1",
            "",
            "Vol. 2",
            "",
            "ТОМ 3",
            "",
            "Part IV",
            "",
            "Часть 4",
            "",
            "Chapter 2",
            "",
            "Глава 5",
            "",
            "ChapterTitles",
            "",
            "1.2.3",
            "",
            "XXXIX",
            "",
            "XL",
            "",
            "1.2x",
            "",
            "This is chapter 2",
            "",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        lines.push(format!("Chapter {}", "x".repeat(41)));
        let detected = detect(&lines.join("\n"));
        assert_eq!(
            detected.text_header_lines,
            [0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20].into()
        );
    }

    #[test]
    fn detects_cre_repeated_symbol_subtitle_lines() {
        let detected = detect("Opening prose.\n\n* * *\n\nFollowing prose.");
        assert_eq!(detected.text_subtitle_lines, [2].into());
        assert!(
            detect("Opening prose.\n\n***x\n\nFollowing prose.")
                .text_subtitle_lines
                .is_empty()
        );
    }

    #[test]
    fn keeps_short_fixed_width_and_pml_samples_preformatted() {
        let line = "x".repeat(88);
        let wide = vec![line.as_str(); 20].join("\n");
        assert!(!has_detectable_paragraphs(&wide));
        assert!(!has_detectable_paragraphs("First line.\n\nSecond line."));
        let pml = (0..21)
            .map(|_| r"\p\x1 Chapter title")
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!has_detectable_paragraphs(&pml));
        assert!(detect(&pml).pml);
    }

    #[test]
    fn pml_detection_stays_within_cre_bounded_format_sample() {
        let mut lines = (0..MAX_DETECTION_LINES)
            .map(|_| "ordinary text line")
            .collect::<Vec<_>>();
        lines.extend((0..11).map(|index| {
            // Two recognized PML controls per line cross CRE's >20 threshold.
            if index % 2 == 0 {
                r"\bPML passage {index}\b"
            } else {
                r"\p\x1 PML passage {index}"
            }
        }));

        let detected = detect(&lines.join("\n"));
        assert!(!detected.pml);
        assert!(detected.paragraph_start_lines.is_empty());
        assert!(detected.centered_header_lines.is_empty());
    }

    #[test]
    fn wide_text_only_groups_when_blank_lines_exceed_the_stock_threshold() {
        let line = "x".repeat(88);
        let grouped = (0..10)
            .map(|_| line.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        assert!(has_detectable_paragraphs(&grouped));
        let heading_separators = format!(
            "\n\n{}",
            (0..20)
                .map(|_| line.as_str())
                .collect::<Vec<_>>()
                .join("\n\n")
        );
        assert!(!has_detectable_paragraphs(&heading_separators));

        let nearly_one_empty_per_line = format!(
            "\n\n{}",
            (0..19)
                .map(|_| line.as_str())
                .collect::<Vec<_>>()
                .join("\n\n")
        );
        assert!(has_detectable_paragraphs(&nearly_one_empty_per_line));
    }
}
