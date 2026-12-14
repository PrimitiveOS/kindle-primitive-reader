//! Bounded literal readerhandmade data from KOReader metadata sidecars.
use super::{MAX_POINTER_BYTES, Parser, SidecarError, Value};

const MAX_TOC_ENTRIES: usize = 256;
const MAX_FLOW_POINTS: usize = 512;
const MAX_TITLE_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandmadeTocEntry {
    pub title: String,
    /// KOReader's one-based rendered page when it saved a paged location.
    pub page: Option<u32>,
    /// CREngine source pointer when the book was saved in rolling mode.
    pub xpointer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandmadeFlowPoint {
    pub hidden: bool,
    /// KOReader's one-based rendered page when it saved a paged location.
    pub page: Option<u32>,
    /// CREngine source pointer when the book was saved in rolling mode.
    pub xpointer: Option<String>,
}

pub(super) fn parse_toc(bytes: &[u8]) -> Result<Vec<HandmadeTocEntry>, SidecarError> {
    let mut result = Vec::new();
    visit_array(bytes, MAX_TOC_ENTRIES, &mut |record| {
        result.push(parse_toc_entry(record)?);
        Ok(())
    })?;
    Ok(result)
}

pub(super) fn parse_flow_points(bytes: &[u8]) -> Result<Vec<HandmadeFlowPoint>, SidecarError> {
    let mut result = Vec::new();
    visit_array(bytes, MAX_FLOW_POINTS, &mut |record| {
        result.push(parse_flow_point(record)?);
        Ok(())
    })?;
    Ok(result)
}

fn visit_array(
    bytes: &[u8],
    maximum: usize,
    visit: &mut dyn FnMut(&[u8]) -> Result<(), SidecarError>,
) -> Result<(), SidecarError> {
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    let mut count = 0;
    parser.table(
        1,
        Some(&mut |key, value, _raw| {
            if key.is_some() {
                return Err(SidecarError::InvalidField("handmade entries"));
            }
            let Value::Table(record) = value else {
                return Err(SidecarError::InvalidField("handmade entry"));
            };
            count += 1;
            if count > maximum {
                return Err(SidecarError::TooLarge);
            }
            visit(record)
        }),
    )?;
    parser.space()?;
    if parser.offset != bytes.len() {
        return Err(SidecarError::InvalidData);
    }
    Ok(())
}

fn parse_toc_entry(bytes: &[u8]) -> Result<HandmadeTocEntry, SidecarError> {
    let mut title = None;
    let mut page = None;
    let mut xpointer = None;
    let mut seen = 0u8;
    parse_record(bytes, &mut |key, value, _raw| {
        let Some(name) = key.as_deref() else {
            return Ok(());
        };
        let slot = match name {
            b"title" => 0,
            b"page" => 1,
            b"xpointer" => 2,
            _ => return Ok(()),
        };
        if seen & (1 << slot) != 0 {
            return Err(SidecarError::DuplicateField("handmade_toc entry"));
        }
        seen |= 1 << slot;
        match (slot, value) {
            (0, Value::String(bytes)) if bytes.len() <= MAX_TITLE_BYTES => {
                let text = std::str::from_utf8(&bytes)
                    .map_err(|_| SidecarError::InvalidField("handmade_toc.title"))?;
                if text.chars().any(char::is_control) {
                    return Err(SidecarError::InvalidField("handmade_toc.title"));
                }
                title = Some(text.to_owned());
            }
            (1, number @ Value::Number(_)) => {
                page = Some(parse_page(&number, "handmade_toc.page")?);
            }
            (2, Value::String(bytes)) => {
                xpointer = Some(parse_xpointer(&bytes, "handmade_toc.xpointer")?);
            }
            (_, Value::Nil) => {}
            _ => return Err(SidecarError::InvalidField("handmade_toc entry")),
        }
        Ok(())
    })?;
    if page.is_none() && xpointer.is_none() {
        return Err(SidecarError::InvalidField("handmade_toc location"));
    }
    Ok(HandmadeTocEntry {
        title: title.unwrap_or_default(),
        page,
        xpointer,
    })
}

fn parse_flow_point(bytes: &[u8]) -> Result<HandmadeFlowPoint, SidecarError> {
    let mut hidden = None;
    let mut page = None;
    let mut xpointer = None;
    let mut seen = 0u8;
    parse_record(bytes, &mut |key, value, _raw| {
        let Some(name) = key.as_deref() else {
            return Ok(());
        };
        let slot = match name {
            b"hidden" => 0,
            b"page" => 1,
            b"xpointer" => 2,
            _ => return Ok(()),
        };
        if seen & (1 << slot) != 0 {
            return Err(SidecarError::DuplicateField("handmade_flow_points entry"));
        }
        seen |= 1 << slot;
        match (slot, value) {
            (0, Value::Boolean(value)) => hidden = Some(value),
            (1, number @ Value::Number(_)) => {
                page = Some(parse_page(&number, "handmade_flow_points.page")?);
            }
            (2, Value::String(bytes)) => {
                xpointer = Some(parse_xpointer(&bytes, "handmade_flow_points.xpointer")?);
            }
            (_, Value::Nil) => {}
            _ => return Err(SidecarError::InvalidField("handmade_flow_points entry")),
        }
        Ok(())
    })?;
    if page.is_none() && xpointer.is_none() {
        return Err(SidecarError::InvalidField("handmade_flow_points location"));
    }
    Ok(HandmadeFlowPoint {
        hidden: hidden.ok_or(SidecarError::InvalidField("handmade_flow_points.hidden"))?,
        page,
        xpointer,
    })
}

fn parse_record<'a>(
    bytes: &'a [u8],
    visit: &mut super::Visitor<'_, 'a>,
) -> Result<(), SidecarError> {
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    parser.table(1, Some(visit))?;
    parser.space()?;
    if parser.offset != bytes.len() {
        return Err(SidecarError::InvalidData);
    }
    Ok(())
}

fn parse_page(value: &Value<'_>, field: &'static str) -> Result<u32, SidecarError> {
    value
        .integer()
        .filter(|page| *page > 0)
        .ok_or(SidecarError::InvalidField(field))
}

fn parse_xpointer(bytes: &[u8], field: &'static str) -> Result<String, SidecarError> {
    if !(1..=MAX_POINTER_BYTES).contains(&bytes.len()) {
        return Err(SidecarError::InvalidField(field));
    }
    let pointer = std::str::from_utf8(bytes).map_err(|_| SidecarError::InvalidField(field))?;
    if !pointer.starts_with('/') || pointer.chars().any(char::is_control) {
        return Err(SidecarError::InvalidField(field));
    }
    Ok(pointer.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handmade_toc_and_flows_are_read_as_bounded_literals() {
        let sidecar = super::super::parse(
            br#"return {
                handmade_toc_enabled=true,
                handmade_toc_edit_enabled=false,
                handmade_toc={{title="Opening", page=1}, {title='Middle', xpointer='/body/DocFragment[1]/body/p[2]/text().3', page=7}},
                handmade_flows_enabled=true,
                handmade_flows_edit_enabled=false,
                disable_fuzzy_search=true,
                wikipedia_language="vi",
                handmade_flow_points={{hidden=true, page=4}, {hidden=false, xpointer='/body/DocFragment[1]/body/p[5]'}}
            }"#,
        )
        .unwrap();

        assert_eq!(sidecar.handmade_toc_enabled, Some(true));
        assert_eq!(sidecar.handmade_toc_edit_enabled, Some(false));
        assert_eq!(
            sidecar.handmade_toc,
            Some(vec![
                HandmadeTocEntry {
                    title: "Opening".into(),
                    page: Some(1),
                    xpointer: None,
                },
                HandmadeTocEntry {
                    title: "Middle".into(),
                    page: Some(7),
                    xpointer: Some("/body/DocFragment[1]/body/p[2]/text().3".into()),
                },
            ])
        );
        assert_eq!(sidecar.handmade_flows_enabled, Some(true));
        assert_eq!(sidecar.handmade_flows_edit_enabled, Some(false));
        assert_eq!(sidecar.disable_fuzzy_search, Some(true));
        assert_eq!(sidecar.wikipedia_language.as_deref(), Some("vi"));
        assert_eq!(
            sidecar.handmade_flow_points,
            Some(vec![
                HandmadeFlowPoint {
                    hidden: true,
                    page: Some(4),
                    xpointer: None,
                },
                HandmadeFlowPoint {
                    hidden: false,
                    page: None,
                    xpointer: Some("/body/DocFragment[1]/body/p[5]".into()),
                },
            ])
        );
    }

    #[test]
    fn malformed_or_executable_handmade_records_are_rejected() {
        for bytes in [
            br#"return {handmade_toc={{title='Missing location'}}}"#.as_slice(),
            br#"return {handmade_toc={{title='Bad', page=0}}}"#,
            br#"return {handmade_toc={{title='Bad', xpointer='../outside'}}}"#,
            br#"return {handmade_flow_points={{hidden='yes', page=1}}}"#,
            br#"return {handmade_flow_points={{hidden=true, page=1, hidden=false}}}"#,
            br#"return {handmade_toc_enabled=not false}"#,
        ] {
            assert!(super::super::parse(bytes).is_err(), "{bytes:?}");
        }
    }
}
