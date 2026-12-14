//! KOReader annotation records from readerannotation.lua at 9192014d.
//! EPUB ranges are stored in pos0/pos1 and page bookmarks in page. Older
//! sidecars keep reflow annotations under separate `bookmarks` and `highlight`
//! tables; import those records without evaluating Lua or editing the sidecar.

use super::{MAX_POINTER_BYTES, Parser, SidecarError, Value, Visitor, read_fields};

const MAX_MARKS: usize = 256;
const MAX_TEXT_BYTES: usize = 8192;
const MAX_LABEL_BYTES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidecarMark {
    Bookmark {
        created_at: Option<i64>,
        pointer: String,
        label: Option<String>,
        note: Option<String>,
    },
    Highlight {
        created_at: Option<i64>,
        style: crate::highlight_style::HighlightStyle,
        color: crate::highlight_style::HighlightColor,
        start: String,
        end: String,
        text: String,
        text_edited: bool,
        note: Option<String>,
    },
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct SidecarAnnotations {
    pub marks: Vec<SidecarMark>,
    pub unavailable: usize,
}

pub(super) fn fields<'a>(
    table: &'a [u8],
    visitor: &mut Visitor<'_, 'a>,
) -> Result<(), SidecarError> {
    Parser {
        bytes: table,
        offset: 0,
        fields: 0,
    }
    .table(1, Some(visitor))
}

/// Extract modern annotations or the older reflowable bookmark/highlight
/// tables from a generated data table. Unsupported entries stay visible in the
/// preview count, including fixed-page coordinate ranges.
pub fn parse_annotations(bytes: &[u8]) -> Result<SidecarAnnotations, SidecarError> {
    let mut table = None;
    let mut legacy_bookmarks = None;
    let mut legacy_highlights = None;
    read_fields(bytes, &mut |key, value, _raw| {
        let (slot, name) = match key.as_deref() {
            Some(b"annotations") => (&mut table, "annotations"),
            Some(b"bookmarks") => (&mut legacy_bookmarks, "bookmarks"),
            Some(b"highlight") => (&mut legacy_highlights, "highlight"),
            _ => return Ok(()),
        };
        if slot.is_some() {
            return Err(SidecarError::DuplicateField(name));
        }
        let Value::Table(entries) = value else {
            return Err(SidecarError::InvalidField(name));
        };
        *slot = Some(entries);
        Ok(())
    })?;

    if let Some(table) = table {
        let mut result = SidecarAnnotations::default();
        parse_modern(table, &mut result)?;
        return Ok(result);
    }

    let mut result = SidecarAnnotations::default();
    let mut highlights = legacy_highlights
        .map(|table| parse_legacy_highlights(table, &mut result.unavailable))
        .transpose()?
        .unwrap_or_default();
    if let Some(bookmarks) = legacy_bookmarks {
        parse_legacy_bookmarks(bookmarks, &mut highlights, &mut result)?;
    }
    append_unmatched_highlights(highlights, &mut result)?;
    Ok(result)
}

fn parse_modern(table: &[u8], result: &mut SidecarAnnotations) -> Result<(), SidecarError> {
    fields(table, &mut |key, value, _raw| {
        if key.is_some() {
            return Ok(());
        }
        if result.unavailable + result.marks.len() >= MAX_MARKS {
            return Err(SidecarError::TooLarge);
        }
        let mark = match value {
            Value::Table(record) => mark(record)?,
            _ => None,
        };
        if let Some(mark) = mark {
            result.marks.push(mark);
        } else {
            result.unavailable += 1;
        }
        Ok(())
    })
}

#[derive(Clone, Debug)]
struct LegacyHighlight {
    start: String,
    end: String,
    text: Option<String>,
    style: crate::highlight_style::HighlightStyle,
    color: crate::highlight_style::HighlightColor,
    created_at: Option<i64>,
    text_edited: bool,
    used: bool,
}

fn parse_legacy_highlights(
    table: &[u8],
    unavailable: &mut usize,
) -> Result<Vec<LegacyHighlight>, SidecarError> {
    let mut highlights = Vec::new();
    fields(table, &mut |_, page_records, _raw| {
        let Value::Table(page_records) = page_records else {
            if *unavailable + highlights.len() >= MAX_MARKS {
                return Err(SidecarError::TooLarge);
            }
            *unavailable += 1;
            return Ok(());
        };
        fields(page_records, &mut |_, value, _raw| {
            if *unavailable + highlights.len() >= MAX_MARKS {
                return Err(SidecarError::TooLarge);
            }
            let Value::Table(record) = value else {
                *unavailable += 1;
                return Ok(());
            };
            if let Some(highlight) = legacy_highlight(record)? {
                highlights.push(highlight);
            } else {
                *unavailable += 1;
            }
            Ok(())
        })
    })?;
    Ok(highlights)
}

fn legacy_highlight(record: &[u8]) -> Result<Option<LegacyHighlight>, SidecarError> {
    const KEYS: [&[u8]; 7] = [
        b"pos0",
        b"pos1",
        b"text",
        b"drawer",
        b"color",
        b"edited",
        b"datetime",
    ];
    let mut values: [Option<String>; 5] = Default::default();
    let mut seen = 0u8;
    let mut text_edited = false;
    let mut date_seen = false;
    let mut created_at = None;
    let mut supported = true;
    fields(record, &mut |key, value, _raw| {
        let Some(index) = KEYS.iter().position(|field| Some(*field) == key.as_deref()) else {
            return Ok(());
        };
        if index == 6 {
            created_at = match value {
                Value::String(bytes) if !date_seen => crate::mark_time::parse(&bytes),
                _ => None,
            };
            date_seen = true;
            return Ok(());
        }
        if seen & (1 << index) != 0 {
            supported = false;
        }
        seen |= 1 << index;
        match value {
            Value::Nil => {}
            Value::Boolean(value) if index == 5 => text_edited = value,
            Value::String(bytes) if index < 5 => {
                let limit = if index < 2 {
                    MAX_POINTER_BYTES
                } else if index == 2 {
                    MAX_TEXT_BYTES
                } else {
                    128
                };
                if bytes.len() <= limit
                    && let Ok(text) = std::str::from_utf8(&bytes)
                    && !text.contains('\0')
                {
                    values[index] = Some(text.to_owned());
                } else {
                    supported = false;
                }
            }
            _ => supported = false,
        }
        Ok(())
    })?;
    if !supported {
        return Ok(None);
    }
    let [start, end, text, drawer, color] = values;
    let (Some(start), Some(end)) = (start, end) else {
        return Ok(None);
    };
    if !valid_pointer(&start) || !valid_pointer(&end) {
        return Ok(None);
    }
    Ok(Some(LegacyHighlight {
        start,
        end,
        text: text.filter(|text| !text.trim().is_empty()),
        style: drawer
            .as_deref()
            .map(crate::highlight_style::HighlightStyle::from_drawer)
            .unwrap_or_default(),
        color: color
            .as_deref()
            .map(crate::highlight_style::HighlightColor::from_name)
            .unwrap_or_default(),
        created_at,
        text_edited,
        used: false,
    }))
}

fn parse_legacy_bookmarks(
    table: &[u8],
    highlights: &mut [LegacyHighlight],
    result: &mut SidecarAnnotations,
) -> Result<(), SidecarError> {
    fields(table, &mut |key, value, _raw| {
        if key.is_some() {
            return Ok(());
        }
        if result.unavailable + result.marks.len() >= MAX_MARKS {
            return Err(SidecarError::TooLarge);
        }
        let mark = match value {
            Value::Table(record) => legacy_bookmark(record, highlights)?,
            _ => None,
        };
        if let Some(mark) = mark {
            result.marks.push(mark);
        } else {
            result.unavailable += 1;
        }
        Ok(())
    })
}

fn legacy_bookmark(
    record: &[u8],
    highlights: &mut [LegacyHighlight],
) -> Result<Option<SidecarMark>, SidecarError> {
    const KEYS: [&[u8]; 8] = [
        b"page",
        b"pos0",
        b"pos1",
        b"text",
        b"notes",
        b"chapter",
        b"datetime",
        b"highlighted",
    ];
    let mut values: [Option<String>; 6] = Default::default();
    let mut seen = 0u16;
    let mut highlighted = false;
    let mut date_seen = false;
    let mut created_at = None;
    let mut supported = true;
    fields(record, &mut |key, value, _raw| {
        let Some(index) = KEYS.iter().position(|field| Some(*field) == key.as_deref()) else {
            return Ok(());
        };
        if index == 6 {
            created_at = match value {
                Value::String(bytes) if !date_seen => crate::mark_time::parse(&bytes),
                _ => None,
            };
            date_seen = true;
            return Ok(());
        }
        if seen & (1 << index) != 0 {
            supported = false;
        }
        seen |= 1 << index;
        match value {
            Value::Nil => {}
            Value::Boolean(value) if index == 7 => highlighted = value,
            Value::String(bytes) if index < 6 => {
                let limit = if index < 3 {
                    MAX_POINTER_BYTES
                } else if index == 5 {
                    MAX_LABEL_BYTES
                } else {
                    MAX_TEXT_BYTES
                };
                if bytes.len() <= limit
                    && let Ok(text) = std::str::from_utf8(&bytes)
                    && !text.contains('\0')
                {
                    values[index] = Some(text.to_owned());
                } else {
                    supported = false;
                }
            }
            _ => supported = false,
        }
        Ok(())
    })?;
    if !supported {
        return Ok(None);
    }
    let [page, start, end, text, notes, chapter] = values;
    if highlighted {
        let (Some(start), Some(end)) = (start, end) else {
            return Ok(None);
        };
        if !valid_pointer(&start) || !valid_pointer(&end) {
            return Ok(None);
        }
        let compatible_index = highlights
            .iter()
            .position(|highlight| legacy_highlight_matches(highlight, &start, &end, created_at));
        let metadata_index = compatible_index.or_else(|| {
            highlights
                .iter()
                .position(|highlight| highlight.start == start && highlight.end == end)
        });
        let (style, color, text_edited, fallback_text) =
            metadata_index.map_or_else(default_legacy_highlight_style, |index| {
                let highlight = &mut highlights[index];
                highlight.used = true;
                if legacy_highlight_matches(highlight, &start, &end, created_at) {
                    (
                        highlight.style,
                        highlight.color,
                        highlight.text_edited,
                        highlight.text.clone(),
                    )
                } else {
                    default_legacy_highlight_style()
                }
            });
        let Some(selected_text) = notes
            .filter(|text| !text.trim().is_empty())
            .or(fallback_text)
        else {
            return Ok(None);
        };
        return Ok(Some(SidecarMark::Highlight {
            start,
            end,
            text: selected_text,
            text_edited,
            style,
            color,
            note: text.filter(|text| !text.trim().is_empty()),
            created_at,
        }));
    }
    let Some(page) = page.filter(|page| valid_pointer(page)) else {
        return Ok(None);
    };
    Ok(Some(SidecarMark::Bookmark {
        pointer: page,
        label: chapter.filter(|chapter| !chapter.trim().is_empty()),
        note: text.filter(|text| !text.trim().is_empty()),
        created_at,
    }))
}

fn legacy_highlight_matches(
    highlight: &LegacyHighlight,
    start: &str,
    end: &str,
    created_at: Option<i64>,
) -> bool {
    highlight.start == start
        && highlight.end == end
        && (highlight.created_at.is_none()
            || created_at.is_none()
            || highlight.created_at == created_at)
}

fn default_legacy_highlight_style() -> (
    crate::highlight_style::HighlightStyle,
    crate::highlight_style::HighlightColor,
    bool,
    Option<String>,
) {
    (
        crate::highlight_style::HighlightStyle::default(),
        crate::highlight_style::HighlightColor::default(),
        false,
        None,
    )
}

fn append_unmatched_highlights(
    highlights: Vec<LegacyHighlight>,
    result: &mut SidecarAnnotations,
) -> Result<(), SidecarError> {
    for highlight in highlights.into_iter().filter(|highlight| !highlight.used) {
        if result.unavailable + result.marks.len() >= MAX_MARKS {
            return Err(SidecarError::TooLarge);
        }
        if let Some(text) = highlight.text.filter(|text| !text.trim().is_empty()) {
            result.marks.push(SidecarMark::Highlight {
                start: highlight.start,
                end: highlight.end,
                text: text.clone(),
                text_edited: highlight.text_edited,
                style: highlight.style,
                color: highlight.color,
                note: None,
                created_at: highlight.created_at,
            });
        } else {
            result.unavailable += 1;
        }
    }
    Ok(())
}

fn valid_pointer(pointer: &str) -> bool {
    pointer.starts_with('/')
        && pointer.len() <= MAX_POINTER_BYTES
        && !pointer.chars().any(char::is_control)
}

fn mark(record: &[u8]) -> Result<Option<SidecarMark>, SidecarError> {
    const KEYS: [&[u8]; 7] = [
        b"page",
        b"pos0",
        b"pos1",
        b"text",
        b"note",
        b"drawer",
        b"text_edited",
    ];
    let mut values: [Option<String>; 7] = Default::default();
    let mut seen = 0u8;
    let mut color = crate::highlight_style::HighlightColor::default();
    let mut color_seen = false;
    let mut date_seen = false;
    let mut created_at = None;
    let mut text_edited = false;
    let mut supported = true;
    fields(record, &mut |key, value, _raw| {
        if key.as_deref() == Some(b"color") {
            if !color_seen
                && let Value::String(bytes) = value
                && bytes.len() <= 128
                && let Ok(name) = std::str::from_utf8(&bytes)
            {
                color = crate::highlight_style::HighlightColor::from_name(name);
            }
            color_seen = true;
            return Ok(());
        }
        if key.as_deref() == Some(b"datetime") {
            // A bad or repeated date must not discard an otherwise usable annotation.
            created_at = match value {
                Value::String(bytes) if !date_seen => crate::mark_time::parse(&bytes),
                _ => None,
            };
            date_seen = true;
            return Ok(());
        }
        let Some(index) = KEYS.iter().position(|k| Some(*k) == key.as_deref()) else {
            return Ok(());
        };
        if seen & (1 << index) != 0 {
            supported = false;
        }
        seen |= 1 << index;
        match value {
            Value::Nil => {}
            Value::Boolean(value) if index == 6 => text_edited = value,
            Value::String(bytes) if index < 6 => {
                let limit = [
                    MAX_POINTER_BYTES,
                    MAX_POINTER_BYTES,
                    MAX_POINTER_BYTES,
                    8192,
                    4096,
                    128,
                ][index];
                if let Ok(s) = std::str::from_utf8(&bytes)
                    && s.len() <= limit
                    && !s.contains('\0')
                {
                    values[index] = Some(s.to_owned());
                } else {
                    supported = false;
                }
            }
            _ => supported = false,
        }
        Ok(())
    })?;
    if !supported {
        return Ok(None);
    }
    let [page, start, end, text, note, drawer, _] = values;
    let pointer = |s: &String| s.starts_with('/') && !s.chars().any(char::is_control);
    let note = note.filter(|s| !s.trim().is_empty());
    Ok(match (drawer, start, end) {
        (Some(drawer), Some(start), Some(end)) if pointer(&start) && pointer(&end) => text
            .filter(|s| !s.trim().is_empty())
            .map(|text| SidecarMark::Highlight {
                color,
                created_at,
                style: crate::highlight_style::HighlightStyle::from_drawer(&drawer),
                start,
                end,
                text,
                text_edited,
                note,
            }),
        (None, None, None) => page.filter(pointer).map(|pointer| SidecarMark::Bookmark {
            created_at,
            pointer,
            label: text.filter(|s| !s.trim().is_empty()),
            note,
        }),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_or_conflicting_created_dates_keep_marks_undated() {
        let input = br#"return {annotations={
            {page="/one",datetime="invalid",datetime_updated="2024-01-01 00:00:00"},
            {page="/two",datetime="2024-01-01",datetime="2024-02-01"},
            {page="/three",datetime=12345},
            {page="/four",datetime_updated="2024-01-01"},
        }}"#;
        let marks = parse_annotations(input).unwrap();
        assert_eq!((marks.marks.len(), marks.unavailable), (4, 0));
        assert!(marks.marks.iter().all(|mark| matches!(
            mark,
            SidecarMark::Bookmark {
                created_at: None,
                ..
            }
        )));
    }

    #[test]
    fn separates_page_bookmarks_from_ranged_text_and_keeps_unknown_counts() {
        let data = br#"return { annotations = {
            [1]={page="/node", text="Chapter one"},
            [2]={drawer="underscore",pos0="/a",pos1="/b",text="Some text",note="Remember"},
            [3]={page=2,pos0={x=12,y=3}}, [4]={page="/note",note="Separate note"},
            [5]={page="/a",page="/b"},
        }, nested={annotations={{page="/wrong"}}} }"#;
        let result = parse_annotations(data).unwrap();
        // The numeric page and the duplicate-key record are unknown. A page with a
        // note and no range is a KOReader bookmark carrying that note.
        assert_eq!(result.unavailable, 2);
        assert!(
            matches!(&result.marks[..], [SidecarMark::Bookmark {pointer,label:Some(label),created_at:None,..}, SidecarMark::Highlight{color:crate::highlight_style::HighlightColor::Gray,style:crate::highlight_style::HighlightStyle::Underline,start,end,text,note:Some(note),created_at:None,..}, SidecarMark::Bookmark {pointer: note_pointer, ..}] if pointer=="/node" && label=="Chapter one" && start=="/a" && end=="/b" && text=="Some text" && note=="Remember" && note_pointer=="/note")
        );
        assert!(parse_annotations(b"return {annotations={{page=foo()}}}").is_err());
        assert!(parse_annotations(b"return {annotations={},annotations={}}").is_err());
    }

    #[test]
    fn imports_legacy_reflow_bookmarks_and_highlights_without_running_lua() {
        let data = br#"return {
            bookmarks = {
                {page="/body/p[1]", text="Margin note", chapter="Harbor",
                 datetime="2024-04-03 12:30:00"},
                {page="/body/p[2]", pos0="/body/p[2]/text().1", pos1="/body/p[2]/text().5",
                 highlighted=true, text="Check this", notes="saved passage",
                 datetime="2024-04-04 08:00:00"},
                {page=7, highlighted=true},
            },
            highlight = {
                [1] = {{pos0="/body/p[2]/text().1", pos1="/body/p[2]/text().5",
                        drawer="underscore", color="Blue", edited=true,
                        datetime="2024-04-04 08:00:00"}},
                [2] = {{pos0="/body/p[3]/text().1", pos1="/body/p[3]/text().4",
                        drawer="strikeout", text="older passage"}},
            },
        }"#;
        let parsed = parse_annotations(data).unwrap();
        assert_eq!(parsed.unavailable, 1);
        assert!(matches!(
            parsed.marks.as_slice(),
            [
                SidecarMark::Bookmark {
                    pointer,
                    label: Some(label),
                    note: Some(bookmark_note),
                    created_at: Some(_),
                },
                SidecarMark::Highlight {
                    start,
                    end,
                    text,
                    text_edited: true,
                    style: crate::highlight_style::HighlightStyle::Underline,
                    color: crate::highlight_style::HighlightColor::Blue,
                    note: Some(highlight_note),
                    created_at: Some(_),
                },
                SidecarMark::Highlight {
                    text: orphan_text,
                    text_edited: false,
                    style: crate::highlight_style::HighlightStyle::Strikethrough,
                    note: None,
                    ..
                },
            ] if pointer == "/body/p[1]"
                && label == "Harbor"
                && bookmark_note == "Margin note"
                && start == "/body/p[2]/text().1"
                && end == "/body/p[2]/text().5"
                && text == "saved passage"
                && highlight_note == "Check this"
                && orphan_text == "older passage"
        ));
        assert!(matches!(
            parse_annotations(br#"return {annotations={}, bookmarks={{page="/old"}}}"#)
                .unwrap()
                .marks
                .as_slice(),
            []
        ));
    }

    #[test]
    fn legacy_highlight_with_a_different_timestamp_uses_the_bookmark_fallback_once() {
        let data = br#"return {
            bookmarks = {{
                page="/body/p", pos0="/body/p/text().1", pos1="/body/p/text().6",
                highlighted=true, text="Margin note", notes="selected words",
                datetime="2024-04-04 08:00:00"
            }},
            highlight = {[1]={{
                pos0="/body/p/text().1", pos1="/body/p/text().6",
                drawer="strikeout", text="stale quote",
                datetime="2024-04-03 08:00:00"
            }}}
        }"#;
        let parsed = parse_annotations(data).unwrap();
        assert_eq!(parsed.unavailable, 0);
        assert!(matches!(
            parsed.marks.as_slice(),
            [SidecarMark::Highlight {
                text,
                text_edited: false,
                style: crate::highlight_style::HighlightStyle::Lighten,
                color: crate::highlight_style::HighlightColor::Gray,
                note: Some(note),
                created_at: Some(_),
                ..
            }] if text == "selected words" && note == "Margin note"
        ));
    }

    #[test]
    fn keeps_koreader_edited_highlight_text_as_a_display_override() {
        let source = br#"return {annotations={
            {drawer="lighten",pos0="/start",pos1="/end",text="A corrected quote",text_edited=true}
        }}"#;
        let parsed = parse_annotations(source).unwrap();
        assert_eq!(parsed.unavailable, 0);
        assert!(matches!(
            parsed.marks.as_slice(),
            [SidecarMark::Highlight {
                text,
                text_edited: true,
                ..
            }] if text == "A corrected quote"
        ));
    }
}
