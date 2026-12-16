//! Narrow, fail-closed navigation-bearing PML fallback.
use std::collections::{BTreeMap, BTreeSet};

use super::{character, is_xhtml_character, style_tag, tag};
use crate::mobi::{MobiError, XHTML_START, cp1252, escape_xml, finish_xhtml};

const MAX_TARGETS: usize = 1_024;
const MAX_NAME: usize = 128;
const MAX_LINK_BYTES: usize = 4_096;
const MAX_CHAPTER_LABEL: usize = 512;

type Chapter = (String, usize, String);

struct ActiveChapter {
    depth: usize,
    id: String,
    label: String,
}

fn name(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Result<String, MobiError> {
    if chars.next() != Some('=') || chars.next() != Some('"') {
        return Err(MobiError::InvalidText);
    }
    let mut result = String::new();
    loop {
        let ch = chars.next().ok_or(MobiError::InvalidText)?;
        if ch == '"' {
            break;
        }
        if result.len() + ch.len_utf8() > MAX_NAME || ch.is_control() {
            return Err(MobiError::InvalidText);
        }
        result.push(ch);
    }
    if result.is_empty() {
        return Err(MobiError::InvalidText);
    }
    Ok(result)
}

fn quoted_value(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    limit: usize,
) -> Result<String, MobiError> {
    if chars.next() != Some('=') || chars.next() != Some('"') {
        return Err(MobiError::InvalidText);
    }
    let mut result = String::new();
    loop {
        let ch = chars.next().ok_or(MobiError::InvalidText)?;
        if ch == '"' {
            return Ok(result);
        }
        if result.len() + ch.len_utf8() > limit || ch.is_control() {
            return Err(MobiError::InvalidText);
        }
        result.push(ch);
    }
}

fn ignored_quoted_value(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
) -> Result<(), MobiError> {
    let mut candidate = chars.clone();
    if candidate.next() != Some('=') || candidate.next() != Some('"') {
        // CRE's readParam() returns an empty value without moving its cursor;
        // the surrounding command loop then advances past this one character.
        chars.next();
        return Ok(());
    }
    let mut bytes = 0usize;
    while let Some(ch) = candidate.next() {
        if ch == '"' {
            *chars = candidate;
            return Ok(());
        }
        bytes += ch.len_utf8();
        if bytes > 4_096 {
            return Err(MobiError::InvalidText);
        }
    }
    // CRE also accepts an unterminated ignored parameter through end of line.
    *chars = candidate;
    Ok(())
}

fn external_href(value: &str) -> Result<String, MobiError> {
    if value.len() > MAX_LINK_BYTES || value.chars().any(char::is_control) {
        return Err(MobiError::InvalidText);
    }
    let url = url::Url::parse(value).map_err(|_| MobiError::InvalidText)?;
    let supported = match url.scheme() {
        "http" | "https" => url.has_host(),
        "file" => url.to_file_path().is_ok(),
        _ => false,
    };
    supported
        .then(|| value.to_owned())
        .ok_or(MobiError::InvalidText)
}

fn open_link(output: &mut String, href: &str, markup: &mut usize) -> Result<(), MobiError> {
    let mut opening = String::from("<a href=\"");
    escape_xml(&mut opening, href)?;
    opening.push_str("\">");
    tag(output, &opening, markup)
}

fn target(value: &str) -> Result<String, MobiError> {
    if value.is_empty() || value.len() > MAX_NAME || value.chars().any(char::is_control) {
        return Err(MobiError::InvalidText);
    }
    // Keep the readable IDs already emitted for conventional ASCII anchors so
    // their saved locations and links remain stable. KOReader passes other
    // quoted PML anchor names through as strings; encode those names into an
    // ASCII-safe ID instead of rejecting Unicode, spaces, or punctuation.
    let readable = value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if readable {
        return Ok(format!("pml-anchor-{value}"));
    }
    let mut id = String::with_capacity("pml-anchor-escaped-".len() + value.len() * 2);
    id.push_str("pml-anchor-escaped-");
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in value.bytes() {
        id.push(HEX[(byte >> 4) as usize] as char);
        id.push(HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(id)
}

pub(crate) fn auxiliary_target(kind: char, value: &str) -> Result<(String, String), MobiError> {
    let name = target(value)?;
    let prefix = match kind {
        'n' => "footnote",
        'd' => "sidebar",
        _ => return Err(MobiError::InvalidText),
    };
    Ok((
        format!("pml-{prefix}-{name}"),
        format!("pml-return-{prefix}-{name}"),
    ))
}

/// Fast path for simple whole-line title commands. Inline or styled titles are
/// handled by the main state machine so their visible text stays in the flow.
fn chapter(line: &str) -> Result<Option<(String, usize, bool)>, MobiError> {
    let line = line.trim();
    let (opening, closing, depth, new_page) = if line.starts_with("\\x") {
        ("\\x", "\\x", 0usize, true)
    } else if line.starts_with("\\X") {
        let Some(level) = line.as_bytes().get(2).copied() else {
            return Ok(None);
        };
        if !matches!(level, b'0'..=b'4') {
            return Ok(None);
        }
        let token = &line[..3];
        (token, token, (level - b'0') as usize, false)
    } else {
        return Ok(None);
    };
    let title = line
        .strip_prefix(opening)
        .and_then(|s| s.strip_suffix(closing));
    let Some(title) = title else {
        return Ok(None);
    };
    let title = title.trim();
    if title.is_empty()
        || title.len() > MAX_CHAPTER_LABEL
        || title.contains('\\')
        || title.chars().any(char::is_control)
    {
        // Let the state machine handle escaped characters and inline styles.
        // Malformed or unfinished markers still fail closed there.
        return Ok(None);
    }
    Ok(Some((title.to_owned(), depth, new_page)))
}

fn open_styles(output: &mut String, styles: &[char], markup: &mut usize) -> Result<(), MobiError> {
    for &style in styles {
        tag(output, style_tag(style, true), markup)?;
    }
    Ok(())
}

fn close_styles(output: &mut String, styles: &[char], markup: &mut usize) -> Result<(), MobiError> {
    for &style in styles.iter().rev() {
        tag(output, style_tag(style, false), markup)?;
    }
    Ok(())
}

fn close_named_link(
    output: &mut String,
    kind: char,
    active_link: &mut Option<String>,
    active_link_kind: &mut Option<char>,
    active_link_styles: &mut Option<Vec<char>>,
    styles: &mut Vec<char>,
    link_segment_open: &mut bool,
    link_autoclosed: &mut bool,
    markup: &mut usize,
) -> Result<(), MobiError> {
    if active_link.is_none() || *active_link_kind != Some(kind) {
        return Err(MobiError::InvalidText);
    }
    if *link_autoclosed {
        *link_segment_open = false;
        *active_link = None;
        *active_link_kind = None;
        *active_link_styles = None;
        *link_autoclosed = false;
        return Ok(());
    }
    let baseline = active_link_styles
        .as_deref()
        .ok_or(MobiError::InvalidText)?;
    if !*link_segment_open || !styles.starts_with(baseline) {
        return Err(MobiError::InvalidText);
    }
    close_styles(output, &styles[baseline.len()..], markup)?;
    tag(output, "</a>", markup)?;
    styles.truncate(baseline.len());
    *link_segment_open = false;
    *link_autoclosed = false;
    *active_link = None;
    *active_link_kind = None;
    *active_link_styles = None;
    Ok(())
}

fn emit_character(
    output: &mut String,
    ch: char,
    visible: &mut bool,
    chapter: &mut Option<ActiveChapter>,
) -> Result<(), MobiError> {
    if let Some(chapter) = chapter {
        if chapter.label.len() + ch.len_utf8() > MAX_CHAPTER_LABEL {
            return Err(MobiError::InvalidText);
        }
        chapter.label.push(ch);
    }
    character(output, ch, visible)
}

pub(super) fn parse(
    text: &str,
    images: Option<&BTreeMap<String, String>>,
) -> Result<(String, Vec<Chapter>), MobiError> {
    parse_with_auxiliary(text, images, None)
}

pub(super) fn parse_with_auxiliary(
    text: &str,
    images: Option<&BTreeMap<String, String>>,
    auxiliary_targets: Option<&BTreeSet<String>>,
) -> Result<(String, Vec<Chapter>), MobiError> {
    let normalized = text.replace("\r\n", "\n");
    let mut output = String::from(XHTML_START);
    let mut styles = Vec::new();
    let mut anchors = BTreeSet::new();
    let mut references = BTreeSet::new();
    let mut used_images = BTreeSet::new();
    let mut chapters = Vec::new();
    let mut paragraph = false;
    let mut align = None;
    let mut indented = false;
    let mut invisible = false;
    let mut pending_page = false;
    let mut active_chapter: Option<ActiveChapter> = None;
    let mut active_link: Option<String> = None;
    let mut active_link_kind: Option<char> = None;
    let mut active_link_styles: Option<Vec<char>> = None;
    // CRE's style stack places a link inside the styles active when `\q`
    // starts. Closing one of those outer styles also closes the link tag; the
    // matching `\q` still clears its logical link state later.
    let mut link_autoclosed = false;
    let mut visible = false;
    let mut markup = 0usize;
    let mut saw_navigation = false;
    let mut saw_control = false;
    let mut chapter_sequence = 0usize;
    for line in normalized.split(['\n', '\r']) {
        if line.trim().is_empty() {
            if active_chapter.is_some() {
                close_styles(&mut output, &styles, &mut markup)?;
                tag(&mut output, "<br />", &mut markup)?;
                open_styles(&mut output, &styles, &mut markup)?;
            } else {
                end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
            }
            continue;
        }
        if line.trim() == "\\p" {
            if active_chapter.is_some() || !styles.is_empty() || pending_page {
                return Err(MobiError::InvalidText);
            }
            end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
            pending_page = true;
            saw_navigation = true;
            saw_control = true;
            continue;
        }
        if active_chapter.is_none()
            && let Some((label, depth, new_page)) = chapter(line)?
        {
            if !styles.is_empty() || chapter_sequence >= MAX_TARGETS {
                return Err(MobiError::InvalidText);
            }
            if paragraph {
                tag(&mut output, "</p>", &mut markup)?;
                paragraph = false;
            }
            if active_chapter.is_some() {
                return Err(MobiError::InvalidText);
            }
            chapter_sequence += 1;
            let id = format!("pml-chapter-{chapter_sequence}");
            let level = depth + 1;
            let page = if new_page || pending_page {
                "always"
            } else {
                "auto"
            };
            tag(
                &mut output,
                &format!("<h{level} id=\"{id}\" style=\"page-break-before: {page}\">"),
                &mut markup,
            )?;
            escape_xml(&mut output, &label)?;
            tag(&mut output, &format!("</h{level}>"), &mut markup)?;
            chapters.push((label, depth, id));
            pending_page = false;
            visible = true;
            saw_navigation = true;
            saw_control = true;
            continue;
        }
        let mut link_segment_open = false;
        let mut line_visible = false;
        if let Some(href) = active_link.as_deref()
            && !link_autoclosed
        {
            let baseline = active_link_styles
                .as_deref()
                .ok_or(MobiError::InvalidText)?;
            if !styles.starts_with(baseline) {
                return Err(MobiError::InvalidText);
            }
            let nested_styles = &styles[baseline.len()..];
            if active_chapter.is_none() {
                start_paragraph(
                    &mut output,
                    baseline,
                    &mut paragraph,
                    align,
                    indented,
                    &mut pending_page,
                    &mut markup,
                )?;
            } else {
                close_styles(&mut output, nested_styles, &mut markup)?;
            }
            open_link(&mut output, href, &mut markup)?;
            open_styles(&mut output, nested_styles, &mut markup)?;
            link_segment_open = true;
        }
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                if !invisible {
                    if active_chapter.is_none() {
                        start_paragraph(
                            &mut output,
                            &styles,
                            &mut paragraph,
                            align,
                            indented,
                            &mut pending_page,
                            &mut markup,
                        )?;
                    }
                    emit_character(&mut output, ch, &mut line_visible, &mut active_chapter)?;
                }
                continue;
            }
            let Some(command) = chars.next() else {
                // CRE treats an unmatched final backslash as an unknown
                // command and emits it literally.
                if !invisible {
                    if active_chapter.is_none() {
                        start_paragraph(
                            &mut output,
                            &styles,
                            &mut paragraph,
                            align,
                            indented,
                            &mut pending_page,
                            &mut markup,
                        )?;
                    }
                    emit_character(&mut output, '\\', &mut line_visible, &mut active_chapter)?;
                }
                continue;
            };
            match command {
                '\\' | '-' => {
                    if !invisible {
                        if active_chapter.is_none() {
                            start_paragraph(
                                &mut output,
                                &styles,
                                &mut paragraph,
                                align,
                                indented,
                                &mut pending_page,
                                &mut markup,
                            )?;
                        }
                        emit_character(
                            &mut output,
                            if command == '\\' { '\\' } else { '\u{ad}' },
                            &mut line_visible,
                            &mut active_chapter,
                        )?;
                    }
                }
                'a' => {
                    let mut candidate = chars.clone();
                    let mut value = 0u32;
                    let mut valid = true;
                    for _ in 0..3 {
                        if let Some(digit) = candidate.next().and_then(|c| c.to_digit(10)) {
                            value = value * 10 + digit;
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    let decoded = valid
                        .then(|| (1..=255).contains(&value).then(|| cp1252(value as u8)))
                        .flatten()
                        .filter(|&ch| is_xhtml_character(ch));
                    if let Some(ch) = decoded {
                        chars = candidate;
                        if !invisible {
                            if active_chapter.is_none() {
                                start_paragraph(
                                    &mut output,
                                    &styles,
                                    &mut paragraph,
                                    align,
                                    indented,
                                    &mut pending_page,
                                    &mut markup,
                                )?;
                            }
                            emit_character(
                                &mut output,
                                ch,
                                &mut line_visible,
                                &mut active_chapter,
                            )?;
                        }
                    } else if !invisible {
                        if active_chapter.is_none() {
                            start_paragraph(
                                &mut output,
                                &styles,
                                &mut paragraph,
                                align,
                                indented,
                                &mut pending_page,
                                &mut markup,
                            )?;
                        }
                        emit_character(&mut output, '\\', &mut line_visible, &mut active_chapter)?;
                        emit_character(&mut output, 'a', &mut line_visible, &mut active_chapter)?;
                    }
                    saw_control = true;
                }
                'U' => {
                    let mut candidate = chars.clone();
                    let mut value = 0u32;
                    let mut valid = true;
                    for _ in 0..4 {
                        if let Some(digit) = candidate.next().and_then(|c| c.to_digit(16)) {
                            value = value * 16 + digit;
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    let decoded = valid
                        .then(|| char::from_u32(value))
                        .flatten()
                        .filter(|&ch| is_xhtml_character(ch));
                    if let Some(ch) = decoded {
                        chars = candidate;
                        if !invisible {
                            if active_chapter.is_none() {
                                start_paragraph(
                                    &mut output,
                                    &styles,
                                    &mut paragraph,
                                    align,
                                    indented,
                                    &mut pending_page,
                                    &mut markup,
                                )?;
                            }
                            emit_character(
                                &mut output,
                                ch,
                                &mut line_visible,
                                &mut active_chapter,
                            )?;
                        }
                    } else if !invisible {
                        if active_chapter.is_none() {
                            start_paragraph(
                                &mut output,
                                &styles,
                                &mut paragraph,
                                align,
                                indented,
                                &mut pending_page,
                                &mut markup,
                            )?;
                        }
                        emit_character(&mut output, '\\', &mut line_visible, &mut active_chapter)?;
                        emit_character(&mut output, 'U', &mut line_visible, &mut active_chapter)?;
                    }
                    saw_control = true;
                }
                style @ ('b' | 'B' | 'i' | 'u' | 'o') => {
                    if let Some(position) = styles.iter().position(|&open| open == style) {
                        if paragraph || active_chapter.is_some() {
                            let baseline_len = active_link_styles
                                .as_ref()
                                .filter(|_| link_segment_open)
                                .map_or(0, |baseline| baseline.len());
                            let closes_outer_link = link_segment_open
                                && active_link.is_some()
                                && position < baseline_len;
                            if closes_outer_link {
                                close_styles(&mut output, &styles[baseline_len..], &mut markup)?;
                                tag(&mut output, "</a>", &mut markup)?;
                                close_styles(
                                    &mut output,
                                    &styles[position..baseline_len],
                                    &mut markup,
                                )?;
                                link_segment_open = false;
                                link_autoclosed = true;
                            } else {
                                close_styles(&mut output, &styles[position..], &mut markup)?;
                            }
                        }
                        styles.truncate(position);
                    } else {
                        styles.push(style);
                        if paragraph || active_chapter.is_some() {
                            tag(&mut output, style_tag(style, true), &mut markup)?;
                        }
                    }
                    saw_control = true;
                }
                'S' => {
                    if chars.peek() == Some(&'d') {
                        chars.next();
                        if active_link.is_some() {
                            close_named_link(
                                &mut output,
                                'd',
                                &mut active_link,
                                &mut active_link_kind,
                                &mut active_link_styles,
                                &mut styles,
                                &mut link_segment_open,
                                &mut link_autoclosed,
                                &mut markup,
                            )?;
                        } else {
                            let raw_name = name(&mut chars)?;
                            let (anchor, return_anchor) = auxiliary_target('d', &raw_name)?;
                            if !auxiliary_targets.is_some_and(|targets| targets.contains(&anchor)) {
                                return Err(MobiError::InvalidText);
                            }
                            if active_chapter.is_none() {
                                start_paragraph(
                                    &mut output,
                                    &styles,
                                    &mut paragraph,
                                    align,
                                    indented,
                                    &mut pending_page,
                                    &mut markup,
                                )?;
                            }
                            tag(
                                &mut output,
                                &format!("<span id=\"{return_anchor}\"></span>"),
                                &mut markup,
                            )?;
                            let href = format!("#{anchor}");
                            open_link(&mut output, &href, &mut markup)?;
                            active_link = Some(href);
                            active_link_kind = Some('d');
                            active_link_styles = Some(styles.clone());
                            link_autoclosed = false;
                            link_segment_open = true;
                        }
                        saw_navigation = true;
                    } else if !invisible {
                        // CRE does not implement `\\Sp`/`\\Sb`; let the
                        // ordinary text path preserve the unknown `\\S`.
                        if active_chapter.is_none() {
                            start_paragraph(
                                &mut output,
                                &styles,
                                &mut paragraph,
                                align,
                                indented,
                                &mut pending_page,
                                &mut markup,
                            )?;
                        }
                        emit_character(&mut output, '\\', &mut line_visible, &mut active_chapter)?;
                        emit_character(&mut output, 'S', &mut line_visible, &mut active_chapter)?;
                    }
                    saw_control = true;
                }
                'x' | 'X' => {
                    let new_page = command == 'x';
                    let depth = if new_page {
                        0
                    } else {
                        chars
                            .next()
                            .and_then(|ch| ch.to_digit(16))
                            .filter(|&level| level <= 4)
                            .unwrap_or(0) as usize
                    };
                    if active_chapter.is_none() {
                        if link_segment_open {
                            return Err(MobiError::InvalidText);
                        }
                        end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
                        if chapter_sequence >= MAX_TARGETS {
                            return Err(MobiError::InvalidText);
                        }
                        chapter_sequence += 1;
                        let id = format!("pml-chapter-{chapter_sequence}");
                        let page = if new_page || pending_page {
                            " style=\"page-break-before: always\""
                        } else {
                            ""
                        };
                        tag(
                            &mut output,
                            &format!("<h{} id=\"{id}\"{page}>", depth + 1),
                            &mut markup,
                        )?;
                        open_styles(&mut output, &styles, &mut markup)?;
                        pending_page = false;
                        active_chapter = Some(ActiveChapter {
                            depth,
                            id,
                            label: String::new(),
                        });
                    } else {
                        let chapter = active_chapter.take().unwrap();
                        close_styles(&mut output, &styles, &mut markup)?;
                        tag(
                            &mut output,
                            &format!("</h{}>", chapter.depth + 1),
                            &mut markup,
                        )?;
                        let label = chapter
                            .label
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ");
                        if !label.is_empty() {
                            chapters.push((label, chapter.depth, chapter.id));
                        }
                    }
                    saw_navigation = true;
                    saw_control = true;
                }
                'm' => {
                    let source = name(&mut chars)?;
                    let path = images
                        .and_then(|items| items.get(&source))
                        .ok_or(MobiError::InvalidText)?;
                    used_images.insert(source);
                    if active_chapter.is_none() {
                        start_paragraph(
                            &mut output,
                            &styles,
                            &mut paragraph,
                            align,
                            indented,
                            &mut pending_page,
                            &mut markup,
                        )?;
                    }
                    tag(&mut output, &format!("<img src=\"{path}\" />"), &mut markup)?;
                    line_visible = true;
                    saw_navigation = true;
                }
                'Q' => {
                    if active_link.is_some() || !styles.is_empty() || anchors.len() >= MAX_TARGETS {
                        return Err(MobiError::InvalidText);
                    }
                    let id = target(&name(&mut chars)?)?;
                    if !anchors.insert(id.clone()) {
                        return Err(MobiError::InvalidText);
                    }
                    if active_chapter.is_none() {
                        start_paragraph(
                            &mut output,
                            &styles,
                            &mut paragraph,
                            align,
                            indented,
                            &mut pending_page,
                            &mut markup,
                        )?;
                    }
                    tag(&mut output, &format!("<a id=\"{id}\"></a>"), &mut markup)?;
                    saw_navigation = true;
                }
                'q' => {
                    if active_link.is_some() {
                        close_named_link(
                            &mut output,
                            'q',
                            &mut active_link,
                            &mut active_link_kind,
                            &mut active_link_styles,
                            &mut styles,
                            &mut link_segment_open,
                            &mut link_autoclosed,
                            &mut markup,
                        )?;
                    } else {
                        let value = quoted_value(&mut chars, MAX_LINK_BYTES)?;
                        let href = if let Some(anchor) = value.strip_prefix('#') {
                            let id = target(anchor)?;
                            if references.len() >= MAX_TARGETS && !references.contains(&id) {
                                return Err(MobiError::InvalidText);
                            }
                            references.insert(id.clone());
                            format!("#{id}")
                        } else {
                            external_href(&value)?
                        };
                        if active_chapter.is_none() {
                            start_paragraph(
                                &mut output,
                                &styles,
                                &mut paragraph,
                                align,
                                indented,
                                &mut pending_page,
                                &mut markup,
                            )?;
                        }
                        open_link(&mut output, &href, &mut markup)?;
                        active_link = Some(href);
                        active_link_kind = Some('q');
                        active_link_styles = Some(styles.clone());
                        link_autoclosed = false;
                        link_segment_open = true;
                    }
                    saw_navigation = true;
                }
                'F' => {
                    if chars.next() != Some('n') {
                        return Err(MobiError::InvalidText);
                    }
                    if active_link.is_some() {
                        close_named_link(
                            &mut output,
                            'n',
                            &mut active_link,
                            &mut active_link_kind,
                            &mut active_link_styles,
                            &mut styles,
                            &mut link_segment_open,
                            &mut link_autoclosed,
                            &mut markup,
                        )?;
                    } else {
                        let raw_name = name(&mut chars)?;
                        let (anchor, return_anchor) = auxiliary_target('n', &raw_name)?;
                        if !auxiliary_targets.is_some_and(|targets| targets.contains(&anchor)) {
                            return Err(MobiError::InvalidText);
                        }
                        if active_chapter.is_none() {
                            start_paragraph(
                                &mut output,
                                &styles,
                                &mut paragraph,
                                align,
                                indented,
                                &mut pending_page,
                                &mut markup,
                            )?;
                        }
                        tag(
                            &mut output,
                            &format!("<span id=\"{return_anchor}\"></span>"),
                            &mut markup,
                        )?;
                        let href = format!("#{anchor}");
                        open_link(&mut output, &href, &mut markup)?;
                        active_link = Some(href);
                        active_link_kind = Some('n');
                        active_link_styles = Some(styles.clone());
                        link_autoclosed = false;
                        link_segment_open = true;
                    }
                    saw_navigation = true;
                }
                'C' => {
                    // CRE recognizes `\Cn="..."`, normalizes a non-hex or
                    // out-of-range depth to zero, and consumes the hint (its
                    // addChapterTitle implementation is a no-op). A malformed
                    // form consumes only the `\C` command letters. A missing
                    // closing quote consumes the rest of this source line,
                    // matching the pinned importer without retaining the hint.
                    let mut candidate = chars.clone();
                    let has_shape = candidate.next().is_some()
                        && candidate.next() == Some('=')
                        && candidate.next() == Some('"');
                    if has_shape {
                        for ch in candidate.by_ref() {
                            if ch == '"' {
                                break;
                            }
                        }
                        chars = candidate;
                    }
                    // CRE's chapter-list hint is a no-op whether valid or
                    // malformed; it never creates a Contents entry.
                    saw_control = true;
                }
                'c' | 'r' => {
                    if link_segment_open {
                        return Err(MobiError::InvalidText);
                    }
                    end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
                    align = if align.is_some() { None } else { Some(command) };
                    saw_control = true;
                }
                't' => {
                    indented = !indented;
                    saw_control = true;
                }
                'v' => {
                    invisible = !invisible;
                    saw_control = true;
                }
                'p' => {
                    if pending_page || active_chapter.is_some() || link_segment_open {
                        return Err(MobiError::InvalidText);
                    }
                    end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
                    pending_page = true;
                    saw_control = true;
                }
                'w' => {
                    if link_segment_open {
                        return Err(MobiError::InvalidText);
                    }
                    ignored_quoted_value(&mut chars)?;
                    end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
                    tag(&mut output, "<hr style=\"width:50%\" />", &mut markup)?;
                    visible = true;
                    saw_control = true;
                }
                'T' => {
                    ignored_quoted_value(&mut chars)?;
                    saw_control = true;
                }
                'd' | 'n' | 's' | 'l' => {
                    saw_control = true;
                }
                _ => {
                    // PML's CRE importer preserves unknown escapes literally
                    // instead of rejecting the complete document.
                    if !invisible {
                        if active_chapter.is_none() {
                            start_paragraph(
                                &mut output,
                                &styles,
                                &mut paragraph,
                                align,
                                indented,
                                &mut pending_page,
                                &mut markup,
                            )?;
                        }
                        emit_character(&mut output, '\\', &mut line_visible, &mut active_chapter)?;
                        emit_character(
                            &mut output,
                            command,
                            &mut line_visible,
                            &mut active_chapter,
                        )?;
                    }
                    saw_control = true;
                }
            }
        }
        if link_segment_open {
            let baseline = active_link_styles
                .as_deref()
                .ok_or(MobiError::InvalidText)?;
            if !styles.starts_with(baseline) {
                return Err(MobiError::InvalidText);
            }
            let nested_styles = &styles[baseline.len()..];
            close_styles(&mut output, nested_styles, &mut markup)?;
            tag(&mut output, "</a>", &mut markup)?;
            if active_chapter.is_some() {
                open_styles(&mut output, nested_styles, &mut markup)?;
            } else {
                let carried_styles = styles.split_off(baseline.len());
                end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
                styles.extend(carried_styles);
            }
        }
        visible |= line_visible;
        if active_chapter.is_some() {
            if let Some(chapter) = &mut active_chapter
                && !chapter
                    .label
                    .chars()
                    .last()
                    .is_some_and(char::is_whitespace)
                && chapter.label.len() < MAX_CHAPTER_LABEL
            {
                chapter.label.push(' ');
            }
            close_styles(&mut output, &styles, &mut markup)?;
            tag(&mut output, "<br />", &mut markup)?;
            open_styles(&mut output, &styles, &mut markup)?;
        } else {
            end_paragraph(&mut output, &styles, &mut paragraph, &mut markup)?;
        }
    }
    if pending_page
        || !styles.is_empty()
        || !visible
        || active_chapter.is_some()
        || active_link.is_some()
        || !(saw_navigation || saw_control)
        || !references.is_subset(&anchors)
        || (auxiliary_targets.is_none()
            && images.is_some_and(|items| used_images.len() != items.len()))
    {
        return Err(MobiError::InvalidText);
    }
    if paragraph {
        tag(&mut output, "</p>", &mut markup)?;
    }
    Ok((finish_xhtml(output)?, chapters))
}

fn start_paragraph(
    output: &mut String,
    styles: &[char],
    paragraph: &mut bool,
    align: Option<char>,
    indented: bool,
    pending_page: &mut bool,
    markup: &mut usize,
) -> Result<(), MobiError> {
    if *paragraph {
        return Ok(());
    }
    let mut declarations = Vec::new();
    if *pending_page {
        declarations.push("page-break-before:always");
        *pending_page = false;
    }
    match align {
        Some('c') => {
            declarations.push("text-align:center");
            if !indented {
                declarations.push("text-indent:0");
            }
        }
        Some('r') => declarations.push("text-align:right"),
        _ => {}
    }
    if indented {
        declarations.push("margin-left:15%");
    }
    let open = if declarations.is_empty() {
        "<p>".to_owned()
    } else {
        format!("<p style=\"{}\">", declarations.join(";"))
    };
    tag(output, &open, markup)?;
    for &style in styles {
        tag(output, style_tag(style, true), markup)?;
    }
    *paragraph = true;
    Ok(())
}

fn end_paragraph(
    output: &mut String,
    styles: &[char],
    paragraph: &mut bool,
    markup: &mut usize,
) -> Result<(), MobiError> {
    if *paragraph {
        for &style in styles.iter().rev() {
            tag(output, style_tag(style, false), markup)?;
        }
        tag(output, "</p>", markup)?;
        *paragraph = false;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{auxiliary_target, parse, parse_with_auxiliary};
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn pml_chapter_closer_uses_the_opening_marker_depth_and_page_behavior() {
        let (xhtml, chapters) = parse(r#"\X2Second level\x\xNew page\X4"#, None).unwrap();

        assert!(xhtml.contains("<h3 id=\"pml-chapter-1\">Second level</h3>"));
        assert!(xhtml.contains(
            "<h1 id=\"pml-chapter-2\" style=\"page-break-before: always\">New page</h1>"
        ));
        assert_eq!(
            chapters,
            [
                ("Second level".to_owned(), 2, "pml-chapter-1".to_owned()),
                ("New page".to_owned(), 0, "pml-chapter-2".to_owned()),
            ]
        );
    }

    #[test]
    fn pml_empty_chapter_heading_does_not_add_a_contents_entry_or_reuse_its_id() {
        let (xhtml, chapters) = parse(r#"\x\xVisible text\X1Nested\x"#, None).unwrap();

        assert!(xhtml.contains("<h1 id=\"pml-chapter-1\" style=\"page-break-before: always\"></h1>"));
        assert!(xhtml.contains("<h2 id=\"pml-chapter-2\">Nested</h2>"));
        assert_eq!(
            chapters,
            [("Nested".to_owned(), 1, "pml-chapter-2".to_owned())]
        );
    }

    #[test]
    fn pml_ignored_indent_parameter_matches_cre_consumption() {
        let (xhtml, _) = parse(
            r#"Before\T="an ignored value longer than eight characters" After \Tbad tail"#,
            None,
        )
        .unwrap();

        assert!(xhtml.contains("Before"));
        assert!(xhtml.contains("After ad tail"));
        assert!(!xhtml.contains("ignored value"));
    }

    #[test]
    fn pml_chapter_list_hints_match_cre_no_op_fallback() {
        let (malformed, chapters) = parse(r#"Before \Cbad hint after"#, None).unwrap();
        assert!(malformed.contains("Before bad hint after"));
        assert!(chapters.is_empty());

        let (unterminated, chapters) =
            parse(r#"Before \C2="hidden hint without a closer"#, None).unwrap();
        assert!(unterminated.contains("Before"));
        assert!(!unterminated.contains("hidden hint"));
        assert!(chapters.is_empty());
    }

    #[test]
    fn pml_non_cre_small_caps_and_script_escapes_stay_literal() {
        let (xhtml, chapters) = parse(r#"\kSmall caps\k \Sp2\Sp and \Sb3\Sb"#, None).unwrap();

        assert!(xhtml.contains(r#"\kSmall caps\k \Sp2\Sp and \Sb3\Sb"#));
        assert!(!xhtml.contains("font-variant-caps"));
        assert!(!xhtml.contains("<sup>"));
        assert!(!xhtml.contains("<sub>"));
        assert!(chapters.is_empty());
    }

    #[test]
    fn pml_unknown_script_escapes_remain_literal_inside_character_styles() {
        let (bold, _) = parse(r#"\b\Sp2\Sp\b"#, None).unwrap();
        assert!(bold.contains(r#"<strong>\Sp2\Sp</strong>"#));

        let (mixed, _) = parse(r#"\Sp\b2\b\Sp"#, None).unwrap();
        assert!(mixed.contains(r#"\Sp<strong>2</strong>\Sp"#));

        let (unfinished, _) = parse(r#"\Spunfinished"#, None).unwrap();
        assert!(unfinished.contains(r#"\Spunfinished"#));
    }

    #[test]
    fn pml_image_names_can_use_printable_unicode_and_spaces() {
        let images = BTreeMap::from([("café cover.png".to_owned(), "pml-images/1.png".to_owned())]);
        let (xhtml, chapters) = parse(r#"A \m="café cover.png""#, Some(&images)).unwrap();

        assert!(xhtml.contains("<img src=\"pml-images/1.png\" />"));
        assert!(chapters.is_empty());
        assert!(parse(r#"A \m="../secret.png""#, Some(&images)).is_err());
    }

    #[test]
    fn pml_embedded_images_work_inside_links_and_character_styles() {
        let images = BTreeMap::from([("figure.png".to_owned(), "pml-images/1.png".to_owned())]);
        let (xhtml, _) = parse(
            r##"\q="#figure"\b\m="figure.png"\b linked figure\q\Q="figure""##,
            Some(&images),
        )
        .unwrap();

        assert!(xhtml.contains(
            "<a href=\"#pml-anchor-figure\"><strong><img src=\"pml-images/1.png\" /></strong> linked figure</a>"
        ));
    }

    #[test]
    fn pml_horizontal_rules_match_koreaders_fixed_width() {
        let (xhtml, chapters) = parse(r#"Before \w="0%" Middle \w="101%" After \w"#, None).unwrap();

        // The pinned CRE importer consumes (and ignores) the PML argument,
        // then emits a 50% separator for every `\w` command.
        assert_eq!(xhtml.matches("<hr style=\"width:50%\" />").count(), 3);
        assert!(xhtml.contains("Before"));
        assert!(xhtml.contains("Middle"));
        assert!(xhtml.contains("After"));
        assert!(chapters.is_empty());
    }

    #[test]
    fn pml_horizontal_rule_inside_a_chapter_title_matches_cre() {
        let (xhtml, chapters) = parse(r#"\xTitle \w="invalid" continues\x"#, None).unwrap();

        assert!(
            xhtml.contains(
                "<h1 id=\"pml-chapter-1\" style=\"page-break-before: always\">Title <hr style=\"width:50%\" /> continues</h1>"
            )
        );
        assert_eq!(
            chapters,
            [("Title continues".to_owned(), 0, "pml-chapter-1".to_owned())]
        );
    }

    #[test]
    fn pml_unicode_and_spaced_anchor_names_resolve_without_changing_ascii_ids() {
        let (xhtml, _) = parse(
            r##"\Q="café / 1"\q="#café / 1"Open chapter\q\Q="plain_1"\q="#plain_1"Open plain\q"##,
            None,
        )
        .unwrap();

        assert!(xhtml.contains("id=\"pml-anchor-escaped-636166c3a9202f2031\""));
        assert!(xhtml.contains("href=\"#pml-anchor-escaped-636166c3a9202f2031\""));
        assert!(xhtml.contains("id=\"pml-anchor-plain_1\""));
        assert!(xhtml.contains("href=\"#pml-anchor-plain_1\""));
    }

    #[test]
    fn pml_unicode_anchor_ids_reject_collisions_with_existing_ascii_names() {
        // An escaped Unicode name and a literal ASCII name can map to the
        // same generated token. Reject the ambiguous document instead of
        // silently directing either link to the wrong anchor.
        assert!(parse(r#"\Q="é"\Q="escaped-c3a9"Visible text"#, None).is_err());
    }

    #[test]
    fn pml_links_keep_balanced_inline_styles_nested_across_physical_lines() {
        let (xhtml, _) = parse(
            r##"\q="#note"Read \bbold
continues\b and \iemphasized\i text\q\Q="note""##,
            None,
        )
        .unwrap();

        assert!(xhtml.contains("<a href=\"#pml-anchor-note\">Read <strong>bold</strong></a>"));
        assert!(xhtml.contains("<a href=\"#pml-anchor-note\"><strong>continues</strong> and <em>emphasized</em> text</a>"));
    }

    #[test]
    fn pml_closing_an_outer_style_closes_its_nested_link_like_cre() {
        let (inline, _) = parse(r##"\b\q="#note"Read\b\q\Q="note""##, None).unwrap();
        assert!(inline.contains("<strong><a href=\"#pml-anchor-note\">Read</a></strong>"));

        let (cross_line, _) = parse(
            r##"\b\q="#note"Read
continued\b\q\Q="note""##,
            None,
        )
        .unwrap();
        assert!(cross_line.contains("<strong><a href=\"#pml-anchor-note\">Read</a></strong>"));
        assert!(cross_line.contains("<strong><a href=\"#pml-anchor-note\">continued</a></strong>"));
    }

    #[test]
    fn pml_does_not_reopen_a_link_after_its_outer_style_closes() {
        let (xhtml, _) = parse(r##"\b\q="#note"first\b\bsecond\q\b\Q="note""##, None).unwrap();

        assert!(xhtml.contains(
            "<strong><a href=\"#pml-anchor-note\">first</a></strong><strong>second</strong>"
        ));

        let (next_line, _) = parse(
            r##"\b\q="#note"first\b
second\q\Q="note""##,
            None,
        )
        .unwrap();
        assert!(next_line.contains("<strong><a href=\"#pml-anchor-note\">first</a></strong>"));
        assert!(!next_line.contains("<a href=\"#pml-anchor-note\">second"));
    }

    #[test]
    fn pml_links_accept_safe_web_and_file_destinations() {
        let (xhtml, _) = parse(
            r##"\q="https://example.org/harbor?first=1&second=2#map"Open web link\q \q="file:///Documents/notes.pdf"Open local file\q"##,
            None,
        )
        .unwrap();

        assert!(xhtml.contains(
            "<a href=\"https://example.org/harbor?first=1&amp;second=2#map\">Open web link</a>"
        ));
        assert!(xhtml.contains("<a href=\"file:///Documents/notes.pdf\">Open local file</a>"));
        assert!(parse(r##"\q="javascript:alert(1)"Unsafe\q"##, None).is_err());
        assert!(parse(r##"\q="mailto:reader@example.org"Unsupported\q"##, None).is_err());
    }

    #[test]
    fn pml_footnote_and_sidebar_references_target_declared_auxiliary_content() {
        let (note, note_return) = auxiliary_target('n', "note-1").unwrap();
        let (sidebar, sidebar_return) = auxiliary_target('d', "sidebar 2").unwrap();
        let targets = BTreeSet::from([note.clone(), sidebar.clone()]);
        let (xhtml, _) = parse_with_auxiliary(
            r##"Read\Fn="note-1" the note\Fn and\Sd="sidebar 2" this sidebar\Sd"##,
            None,
            Some(&targets),
        )
        .unwrap();

        assert!(xhtml.contains(&format!("id=\"{note_return}\"></span><a href=\"#{note}\">")));
        assert!(xhtml.contains(&format!(
            "id=\"{sidebar_return}\"></span><a href=\"#{sidebar}\">"
        )));
        assert!(
            parse_with_auxiliary(r##"Read\Fn="missing" the note\Fn"##, None, Some(&targets),)
                .is_err()
        );
    }

    #[test]
    fn pml_link_closure_ends_styles_nested_inside_the_link() {
        let (xhtml, _) = parse(r##"\q="#note"\bbold\q plain\Q="note""##, None).unwrap();

        assert!(xhtml.contains("<a href=\"#pml-anchor-note\"><strong>bold</strong></a> plain"));
        assert!(!xhtml.contains("</a><strong> plain"));
    }
}
