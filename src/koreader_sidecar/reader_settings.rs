//! Bounded literal parsing for selected per-book KOReader reader settings.
use super::{Parser, SidecarError, Value};
use std::collections::HashSet;

const MAX_DICTIONARY_NAMES: usize = 128;
const MAX_DICTIONARY_NAME_BYTES: usize = 4096;

pub(super) fn parse_dictionary_name(
    bytes: &[u8],
    field: &'static str,
) -> Result<String, SidecarError> {
    if bytes.is_empty() || bytes.len() > MAX_DICTIONARY_NAME_BYTES {
        return Err(SidecarError::InvalidField(field));
    }
    let name = std::str::from_utf8(bytes).map_err(|_| SidecarError::InvalidField(field))?;
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(SidecarError::InvalidField(field));
    }
    Ok(name.to_owned())
}

pub(super) fn parse_preferred_dictionaries(bytes: &[u8]) -> Result<Vec<String>, SidecarError> {
    parse_dictionary_table(bytes, false)
}

pub(super) fn parse_disabled_dictionaries(bytes: &[u8]) -> Result<Vec<String>, SidecarError> {
    parse_dictionary_table(bytes, true)
}

pub(super) fn parse_word_spacing(bytes: &[u8]) -> Result<crate::WordSpacePercent, SidecarError> {
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    let mut values = [None, None];
    let mut count = 0usize;
    parser.table(
        1,
        Some(&mut |key, value, _raw| {
            if key.is_some() || count >= values.len() {
                return Err(SidecarError::InvalidField("word_spacing"));
            }
            values[count] = value.integer();
            if values[count].is_none() {
                return Err(SidecarError::InvalidField("word_spacing"));
            }
            count += 1;
            Ok(())
        }),
    )?;
    parser.space()?;
    if parser.offset != bytes.len() || count != 2 {
        return Err(SidecarError::InvalidField("word_spacing"));
    }
    let scaling = values[0]
        .and_then(|value| u16::try_from(value).ok())
        .ok_or(SidecarError::InvalidField("word_spacing"))?;
    let minimum = values[1]
        .and_then(|value| u8::try_from(value).ok())
        .ok_or(SidecarError::InvalidField("word_spacing"))?;
    let spacing = crate::WordSpacePercent { scaling, minimum };
    spacing
        .valid()
        .then_some(spacing)
        .ok_or(SidecarError::InvalidField("word_spacing"))
}

pub(super) fn parse_margin_pair(bytes: &[u8]) -> Result<[u8; 2], SidecarError> {
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    let mut values = [None, None];
    let mut count = 0usize;
    parser.table(
        1,
        Some(&mut |key, value, _raw| {
            if key.is_some() || count >= values.len() {
                return Err(SidecarError::InvalidField("h_page_margins"));
            }
            values[count] = value
                .integer()
                .and_then(|margin| u8::try_from(margin).ok())
                .filter(|margin| *margin <= 140);
            if values[count].is_none() {
                return Err(SidecarError::InvalidField("h_page_margins"));
            }
            count += 1;
            Ok(())
        }),
    )?;
    parser.space()?;
    if parser.offset != bytes.len() || count != 2 {
        return Err(SidecarError::InvalidField("h_page_margins"));
    }
    Ok([values[0].unwrap(), values[1].unwrap()])
}

fn parse_dictionary_table(bytes: &[u8], disabled_map: bool) -> Result<Vec<String>, SidecarError> {
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    parser.table(
        1,
        Some(&mut |key, value, _raw| {
            let name = match (key, value) {
                (None, Value::String(bytes)) => {
                    Some(parse_dictionary_name(&bytes, "dictionary name")?)
                }
                (Some(key), Value::Boolean(true)) if disabled_map => {
                    Some(parse_dictionary_name(&key, "disabled dictionary name")?)
                }
                (Some(_), Value::Boolean(false)) if disabled_map => None,
                _ => return Err(SidecarError::InvalidField("dictionary list")),
            };
            if let Some(name) = name {
                if !seen.insert(name.to_ascii_lowercase()) {
                    return Err(SidecarError::DuplicateField("dictionary name"));
                }
                if names.len() >= MAX_DICTIONARY_NAMES {
                    return Err(SidecarError::TooLarge);
                }
                names.push(name);
            }
            Ok(())
        }),
    )?;
    parser.space()?;
    if parser.offset != bytes.len() {
        return Err(SidecarError::InvalidData);
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_preferred_dictionary_arrays_and_disabled_name_maps() {
        let sidecar = super::super::parse(
            br#"return {
                preferred_dictionaries={"English Core", "Vietnamese"},
                disabled_dicts={ ["Old Lexicon"]=true, ["Enabled Default"]=false },
                disable_fuzzy_search=true,
                wikipedia_language="vi"
            }"#,
        )
        .unwrap();
        assert_eq!(
            sidecar
                .preferred_dictionary_names
                .as_ref()
                .map(|names| { names.iter().map(String::as_str).collect::<Vec<_>>() }),
            Some(vec!["English Core", "Vietnamese"])
        );
        assert_eq!(
            sidecar
                .disabled_dictionary_names
                .as_ref()
                .map(|names| { names.iter().map(String::as_str).collect::<Vec<_>>() }),
            Some(vec!["Old Lexicon"])
        );
    }

    #[test]
    fn rejects_executable_or_ambiguous_dictionary_values() {
        assert!(
            super::super::parse(br#"return { preferred_dictionaries={"Core", "core"} }"#).is_err()
        );
        assert!(
            super::super::parse(br#"return { disabled_dicts={ ["Core"]=os.execute("bad") } }"#)
                .is_err()
        );
    }

    #[test]
    fn parses_bounded_koreader_word_spacing_pair() {
        let sidecar = super::super::parse(
            b"return {word_spacing={95, 75}, word_expansion=12, cjk_width_scaling=125, font_gamma=15}",
        )
        .unwrap();
        assert_eq!(
            sidecar.reading_text.word_spacing,
            Some(crate::WordSpacePercent {
                scaling: 95,
                minimum: 75,
            })
        );
        assert_eq!(sidecar.reading_text.word_expansion, Some(12));
        assert_eq!(sidecar.reading_text.cjk_width_scaling, Some(125));
        assert_eq!(sidecar.reading_text.font_gamma, Some(15));

        for invalid in [
            b"return {word_spacing={9, 75}}".as_slice(),
            b"return {word_spacing={95, 101}}",
            b"return {word_spacing={95}}",
            b"return {word_spacing={95, 75, 80}}",
            b"return {word_spacing={scaling=95, minimum=75}}",
            b"return {word_expansion=21}",
            b"return {cjk_width_scaling=99}",
            b"return {font_gamma=57}",
        ] {
            assert!(
                super::super::parse(invalid).is_err(),
                "accepted {invalid:?}"
            );
        }
    }

    #[test]
    fn parses_bounded_koreader_horizontal_margins() {
        assert_eq!(
            super::super::parse(b"return {h_page_margins={0,140}}")
                .unwrap()
                .reading_text
                .horizontal_margins,
            Some([0, 140])
        );
        for invalid in [
            b"return {h_page_margins={-1,20}}".as_slice(),
            b"return {h_page_margins={141,20}}",
            b"return {h_page_margins={20}}",
            b"return {h_page_margins={20,30,40}}",
            b"return {h_page_margins={left=20,right=30}}",
        ] {
            assert!(
                super::super::parse(invalid).is_err(),
                "accepted {invalid:?}"
            );
        }
    }

    #[test]
    fn parses_koreader_fixed_zoom_modes_and_bounded_factor() {
        for (name, mode) in [
            ("page", super::super::SidecarZoomMode::Page),
            ("pagewidth", super::super::SidecarZoomMode::PageWidth),
            ("pageheight", super::super::SidecarZoomMode::PageHeight),
            ("content", super::super::SidecarZoomMode::Content),
            ("contentwidth", super::super::SidecarZoomMode::ContentWidth),
            (
                "contentheight",
                super::super::SidecarZoomMode::ContentHeight,
            ),
            ("columns", super::super::SidecarZoomMode::Columns),
            ("rows", super::super::SidecarZoomMode::Rows),
            ("manual", super::super::SidecarZoomMode::Manual),
        ] {
            let input = format!("return {{zoom_mode=\"{name}\", kopt_zoom_factor=1.75}}");
            let sidecar = super::super::parse(input.as_bytes()).unwrap();
            assert_eq!(sidecar.zoom_mode, Some(mode), "{name}");
            assert_eq!(sidecar.kopt_zoom_factor, Some(1.75), "{name}");
        }
        for invalid in [
            b"return {zoom_mode='free'}".as_slice(),
            b"return {zoom_mode=1}",
            b"return {kopt_zoom_factor=0.09}",
            b"return {kopt_zoom_factor=20.01}",
            b"return {kopt_zoom_factor=math.huge}",
        ] {
            assert!(
                super::super::parse(invalid).is_err(),
                "accepted {invalid:?}"
            );
        }
    }
}
