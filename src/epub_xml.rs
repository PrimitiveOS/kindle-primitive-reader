//! Read declarations common in EPUB 2 without loading an external DTD or expanding declared entities.
use crate::Result;

pub(crate) fn prepare(mut xml: String, limit: usize) -> Result<String> {
    if xml.len() > limit {
        return Err("The EPUB XML exceeds its size limit".into());
    }
    let Some((start, end, html)) = declaration(&xml, false) else {
        return Ok(xml);
    };
    // The chapter parser already accepted this exact form. Keep its revision and anchors.
    if &xml[start..end] != "<!DOCTYPE html>" {
        blank(&mut xml, start, end);
    }
    if html && xml[end..].contains('&') {
        expand_html_names(&mut xml, end, limit, |_, _| Ok(()))?;
    }
    Ok(xml)
}

/// Recover an otherwise XML-compatible HTML chapter whose publisher used
/// built-in HTML character names without declaring an HTML doctype. This is
/// deliberately separate from general XML and package-metadata parsing.
pub(crate) fn recover_html_names(xml: String, limit: usize) -> String {
    if !xml.contains('&') || xml.len() > limit {
        return xml;
    }
    let options = || roxmltree::ParsingOptions {
        nodes_limit: 100_000,
        ..Default::default()
    };
    if !matches!(
        roxmltree::Document::parse_with_options(&xml, options()),
        Err(roxmltree::Error::UnknownEntityReference(_, _))
    ) {
        return xml;
    }
    // Never turn document-defined entities into built-in HTML names. The
    // conservative whole-source check can also refuse declarations in comments.
    if xml
        .as_bytes()
        .windows(9)
        .any(|b| b.eq_ignore_ascii_case(b"<!doctype"))
        || xml
            .as_bytes()
            .windows(8)
            .any(|b| b.eq_ignore_ascii_case(b"<!entity"))
    {
        return xml;
    }
    let mut candidate = xml.clone();
    if expand_html_names(&mut candidate, 0, limit, |_, _| Ok(())).is_err() || candidate == xml {
        return xml;
    }
    let valid = match roxmltree::Document::parse_with_options(&candidate, options()) {
        Ok(document)
            if document.root_element().tag_name().name() == "html"
                && matches!(
                    document.root_element().tag_name().namespace(),
                    None | Some("http://www.w3.org/1999/xhtml")
                ) =>
        {
            true
        }
        _ => false,
    };
    if valid { candidate } else { xml }
}

/// Preserve all source offsets while parsing the EPUB's conventional HTML declaration.
pub(crate) fn without_plain_doctype(xml: &str) -> std::borrow::Cow<'_, str> {
    if let Some((start, end, _)) = declaration(xml, false)
        && &xml[start..end] == "<!DOCTYPE html>"
    {
        let mut masked = xml.to_owned();
        blank(&mut masked, start, end);
        masked.into()
    } else {
        xml.into()
    }
}

/// Admit only these exact declarations for malformed-chapter recovery. The
/// ordinary XML preparation masks them; their URLs are never fetched.
pub(crate) fn known_xhtml_public_doctype(xml: &str) -> bool {
    let Some((start, end, true)) = declaration(xml, false) else {
        return false;
    };
    matches!(
        &xml[start..end],
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd\">"
            | "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">"
            | "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">"
    )
}

/// Repair only unclosed HTML void start tags in an otherwise XML-compatible
/// chapter. Already parseable input is returned by the caller unchanged.
fn parse_recovery_xml(
    text: &str,
) -> std::result::Result<roxmltree::Document<'_>, roxmltree::Error> {
    roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            nodes_limit: 100_000,
            ..Default::default()
        },
    )
}

pub(crate) fn recover_html_voids(xml: &str, limit: usize) -> Option<String> {
    let repaired = html_void_candidate(xml, limit, false)?;
    finish_void_recovery(repaired, limit)
}

fn finish_void_recovery(repaired: String, limit: usize) -> Option<String> {
    let repaired = recover_html_names(repaired, limit);
    let checked = without_plain_doctype(&repaired);
    let doc = parse_recovery_xml(&checked).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "html"
        || !matches!(
            root.tag_name().namespace(),
            None | Some("http://www.w3.org/1999/xhtml")
        )
        || !root.children().any(|node| node.has_tag_name("body"))
    {
        return None;
    }
    drop(doc);
    drop(checked);
    Some(repaired)
}

/// Reuse the exact void-tag scan and only return after the existing
/// ampersand repair validates the entire combined result.
pub(crate) fn recover_html_voids_and_ampersands(xml: &str, limit: usize) -> Option<String> {
    let candidate = html_void_candidate(xml, limit, false)?;
    recover_html_bare_ampersands(&candidate, limit)
}

/// Try ASCII-case variants only after the existing recovery paths failed.
pub(crate) fn recover_html_uppercase_voids(xml: &str, limit: usize) -> Option<String> {
    let candidate = html_void_candidate(xml, limit, true)?;
    finish_void_recovery(candidate.clone(), limit)
        .or_else(|| recover_html_bare_ampersands(&candidate, limit))
}

/// Quote only unambiguous ASCII HTML attribute values after earlier recovery
/// paths fail. Full XML and root validation remains mandatory.
pub(crate) fn recover_html_unquoted_attributes(xml: &str, limit: usize) -> Option<String> {
    recover_html_attributes(xml, limit, false)
}

/// A later fallback for selected HTML boolean attributes. Existing attribute
/// recovery is tried first so previously accepted output remains unchanged.
pub(crate) fn recover_html_boolean_attributes(xml: &str, limit: usize) -> Option<String> {
    recover_html_attributes(xml, limit, true)
}

/// HTML names are case-insensitive: CREngine reads `<P CLASS="c">` as
/// `<p class="c">`. Lowercase uppercase HTML element names and their HTML
/// attribute names (never SVG, MathML or prefixed names). A chapter that
/// parsed before must still parse after, or it is returned unchanged.
pub(crate) fn lowercase_html_names(xml: String, limit: usize) -> String {
    const TAGS: &[&str] = &[
        "a",
        "abbr",
        "address",
        "article",
        "aside",
        "b",
        "big",
        "blockquote",
        "body",
        "br",
        "caption",
        "center",
        "cite",
        "code",
        "col",
        "colgroup",
        "dd",
        "del",
        "dfn",
        "div",
        "dl",
        "dt",
        "em",
        "figcaption",
        "figure",
        "font",
        "footer",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "head",
        "header",
        "hr",
        "html",
        "i",
        "img",
        "ins",
        "kbd",
        "li",
        "link",
        "meta",
        "nav",
        "ol",
        "p",
        "pre",
        "q",
        "s",
        "samp",
        "section",
        "small",
        "span",
        "strike",
        "strong",
        "style",
        "sub",
        "sup",
        "table",
        "tbody",
        "td",
        "tfoot",
        "th",
        "thead",
        "title",
        "tr",
        "tt",
        "u",
        "ul",
        "var",
    ];
    const ATTRIBUTES: &[&str] = &[
        "align",
        "alt",
        "bgcolor",
        "border",
        "cellpadding",
        "cellspacing",
        "class",
        "color",
        "colspan",
        "dir",
        "face",
        "height",
        "href",
        "id",
        "lang",
        "name",
        "rel",
        "rowspan",
        "size",
        "span",
        "src",
        "start",
        "style",
        "title",
        "type",
        "valign",
        "value",
        "width",
    ];
    if xml.len() > limit
        || !xml
            .as_bytes()
            .windows(2)
            .any(|w| w[0] == b'<' && w[1].is_ascii_uppercase())
    {
        return xml;
    }
    let html_name = |name: &str, set: &[&str]| {
        name.bytes().any(|b| b.is_ascii_uppercase())
            && name.bytes().all(|b| b.is_ascii_alphanumeric())
            && set.contains(&name.to_ascii_lowercase().as_str())
    };
    let mut output = String::with_capacity(xml.len());
    let mut cursor = 0usize;
    let mut changed = false;
    while let Some(offset) = xml[cursor..].find('<') {
        let start = cursor + offset;
        output.push_str(&xml[cursor..start]);
        let rest = &xml[start..];
        let literal = if rest.starts_with("<!--") {
            rest.find("-->").map(|end| end + 3)
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>").map(|end| end + 3)
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            rest.find('>').map(|end| end + 1)
        } else {
            None
        };
        if rest.starts_with("<!") || rest.starts_with("<?") {
            let Some(length) = literal else {
                return xml;
            };
            output.push_str(&rest[..length]);
            cursor = start + length;
            continue;
        }
        let closing = rest.as_bytes().get(1) == Some(&b'/');
        let name_start = 1 + usize::from(closing);
        let name_length = rest[name_start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.')))
            .unwrap_or(rest.len() - name_start);
        let name = &rest[name_start..name_start + name_length];
        // The tag ends at the first `>` outside quotes.
        let mut quote = None;
        let mut end = None;
        for (index, byte) in rest.bytes().enumerate().skip(name_start + name_length) {
            match quote {
                Some(q) if byte == q => quote = None,
                Some(_) => {}
                None if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                None if byte == b'>' => {
                    end = Some(index);
                    break;
                }
                None => {}
            }
        }
        let Some(end) = end.filter(|_| name_length > 0) else {
            output.push('<');
            cursor = start + 1;
            continue;
        };
        let tag = &rest[..=end];
        if !html_name(name, TAGS) {
            output.push_str(tag);
        } else {
            changed = true;
            output.push_str(&tag[..name_start]);
            output.push_str(&name.to_ascii_lowercase());
            // Attribute names: a name token outside quotes, before `=`.
            let attributes = &tag[name_start + name_length..];
            let mut quote = None;
            let mut index = 0;
            let bytes = attributes.as_bytes();
            while index < bytes.len() {
                let byte = bytes[index];
                if let Some(q) = quote {
                    if byte == q {
                        quote = None;
                    }
                    output.push(byte as char);
                    index += 1;
                    continue;
                }
                if matches!(byte, b'"' | b'\'') {
                    quote = Some(byte);
                    output.push(byte as char);
                    index += 1;
                    continue;
                }
                let after_space = index == 0 || bytes[index - 1].is_ascii_whitespace();
                if after_space && byte.is_ascii_alphabetic() {
                    let length = attributes[index..]
                        .find(|c: char| {
                            !(c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
                        })
                        .unwrap_or(attributes.len() - index);
                    let attribute = &attributes[index..index + length];
                    if html_name(attribute, ATTRIBUTES) {
                        output.push_str(&attribute.to_ascii_lowercase());
                    } else {
                        output.push_str(attribute);
                    }
                    index += length;
                    continue;
                }
                // Copy one character (multi-byte safe).
                let character = attributes[index..].chars().next().unwrap_or(' ');
                output.push(character);
                index += character.len_utf8();
            }
        }
        cursor = start + end + 1;
        // Raw text: copy through to the end tag unchanged.
        let lower = name.to_ascii_lowercase();
        if !closing && matches!(lower.as_str(), "script" | "style") && !tag.ends_with("/>") {
            let Some(body_end) = xml[cursor..]
                .to_ascii_lowercase()
                .find(&format!("</{lower}"))
                .map(|offset| cursor + offset)
            else {
                return xml;
            };
            output.push_str(&xml[cursor..body_end]);
            cursor = body_end;
        }
    }
    output.push_str(&xml[cursor..]);
    if !changed {
        return xml;
    }
    let checked_before = without_plain_doctype(&xml);
    let parsed_before = parse_recovery_xml(&checked_before).is_ok();
    drop(checked_before);
    if parsed_before && parse_recovery_xml(&without_plain_doctype(&output)).is_err() {
        return xml;
    }
    output
}

/// HTML's implied end tags, after the other repairs failed: a block start
/// closes an open `p`, a new `li` (`dt`, `dd`) closes the open one, and a
/// parent's end tag closes a `p` or list item still open inside it, as an
/// HTML parser (and KOReader) reads such a chapter. The result must still
/// pass full XML and root validation, alone or with the other repairs.
pub(crate) fn recover_html_implied_ends(xml: &str, limit: usize) -> Option<String> {
    const P_CLOSERS: &[&str] = &[
        "address",
        "article",
        "aside",
        "blockquote",
        "center",
        "details",
        "div",
        "dl",
        "fieldset",
        "figcaption",
        "figure",
        "footer",
        "form",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "hgroup",
        "hr",
        "main",
        "menu",
        "nav",
        "ol",
        "p",
        "pre",
        "section",
        "table",
        "ul",
    ];
    const VOIDS: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ];
    let implied = |name: &str| matches!(name, "p" | "li" | "dt" | "dd");
    if xml.len() > limit {
        return None;
    }
    let checked = without_plain_doctype(xml);
    if parse_recovery_xml(&checked).is_ok() {
        return None;
    }
    let mut output = String::with_capacity(xml.len() + 256);
    let mut open: Vec<String> = Vec::new();
    let mut inserted = 0usize;
    let mut cursor = 0usize;
    let close = |output: &mut String, open: &mut Vec<String>, inserted: &mut usize| {
        let name = open.pop().unwrap_or_default();
        output.push_str("</");
        output.push_str(&name);
        output.push('>');
        *inserted += 1;
    };
    while let Some(offset) = xml[cursor..].find('<') {
        let start = cursor + offset;
        output.push_str(&xml[cursor..start]);
        let rest = &xml[start..];
        let literal = if rest.starts_with("<!--") {
            Some(rest.find("-->")? + 3)
        } else if rest.starts_with("<![CDATA[") {
            Some(rest.find("]]>")? + 3)
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            Some(rest.find('>')? + 1)
        } else {
            None
        };
        if let Some(length) = literal {
            output.push_str(&rest[..length]);
            cursor = start + length;
            continue;
        }
        let closing = rest.as_bytes().get(1) == Some(&b'/');
        let name_start = 1 + usize::from(closing);
        let name_length = rest[name_start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.')))
            .unwrap_or(rest.len() - name_start);
        if name_length == 0 {
            // A lone `<` in text: leave it for the other repairs.
            output.push('<');
            cursor = start + 1;
            continue;
        }
        let name = &rest[name_start..name_start + name_length];
        let lower = name.to_ascii_lowercase();
        // The tag ends at the first `>` outside quotes.
        let mut quote = None;
        let mut end = None;
        for (index, byte) in rest.bytes().enumerate().skip(name_start + name_length) {
            match quote {
                Some(q) if byte == q => quote = None,
                Some(_) => {}
                None if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                None if byte == b'>' => {
                    end = Some(index);
                    break;
                }
                None => {}
            }
        }
        let end = end?;
        let self_closing = rest[..end].ends_with('/');
        if closing {
            if open.iter().any(|open| *open == lower) {
                while open.last().is_some_and(|top| *top != lower && implied(top)) {
                    close(&mut output, &mut open, &mut inserted);
                }
                if open.last().is_some_and(|top| *top == lower) {
                    open.pop();
                }
            }
        } else {
            let top_is =
                |open: &Vec<String>, name: &str| open.last().is_some_and(|top| top == name);
            if P_CLOSERS.contains(&lower.as_str()) && top_is(&open, "p") {
                close(&mut output, &mut open, &mut inserted);
            }
            if lower == "li" {
                while top_is(&open, "p") {
                    close(&mut output, &mut open, &mut inserted);
                }
                if top_is(&open, "li") {
                    close(&mut output, &mut open, &mut inserted);
                }
            }
            if matches!(lower.as_str(), "dt" | "dd") {
                while top_is(&open, "p") {
                    close(&mut output, &mut open, &mut inserted);
                }
                if top_is(&open, "dt") || top_is(&open, "dd") {
                    close(&mut output, &mut open, &mut inserted);
                }
            }
            if !self_closing && !VOIDS.contains(&lower.as_str()) {
                if open.len() >= 4_096 {
                    return None;
                }
                open.push(if implied(&lower) {
                    lower.clone()
                } else {
                    name.to_owned()
                });
                if matches!(lower.as_str(), "script" | "style") {
                    // Raw text: copy through to its end tag unchanged.
                    let body_start = start + end + 1;
                    let close_tag = format!("</{name}");
                    let body_end = body_start + xml[body_start..].find(&close_tag)?;
                    output.push_str(&xml[start..body_end]);
                    cursor = body_end;
                    continue;
                }
            }
        }
        output.push_str(&rest[..=end]);
        cursor = start + end + 1;
        if inserted > 8_192 {
            return None;
        }
    }
    output.push_str(&xml[cursor..]);
    if inserted == 0 {
        return None;
    }
    finish_void_recovery(output.clone(), limit)
        .or_else(|| recover_html_voids(&output, limit))
        .or_else(|| recover_html_bare_ampersands(&output, limit))
        .or_else(|| recover_html_voids_and_ampersands(&output, limit))
        .or_else(|| recover_html_uppercase_voids(&output, limit))
        .or_else(|| recover_html_unquoted_attributes(&output, limit))
        .or_else(|| recover_html_boolean_attributes(&output, limit))
        .or_else(|| recover_html_text_controls(&output, limit))
}

/// Remove forbidden C0 controls only from character data after all other
/// recovery paths failed. Attribute values and markup are never changed.
pub(crate) fn recover_html_text_controls(xml: &str, limit: usize) -> Option<String> {
    if xml.len() > limit {
        return None;
    }
    let checked = without_plain_doctype(xml);
    if parse_recovery_xml(&checked).is_ok()
        || checked
            .as_bytes()
            .windows(9)
            .any(|w| w.eq_ignore_ascii_case(b"<!doctype"))
        || checked
            .as_bytes()
            .windows(8)
            .any(|w| w.eq_ignore_ascii_case(b"<!entity"))
    {
        return None;
    }
    let forbidden = |byte: u8| byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r');
    let bytes = xml.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut cursor = 0usize;
    let mut removed = 0usize;
    while cursor < bytes.len() {
        let end = bytes[cursor..]
            .iter()
            .position(|&b| b == b'<')
            .map_or(bytes.len(), |offset| cursor + offset);
        let mut entity_candidate = false;
        for &byte in &bytes[cursor..end] {
            if forbidden(byte) {
                // Do not turn an interrupted entity-like token into a valid
                // reference: that could change more than the removed byte.
                if entity_candidate {
                    return None;
                }
                removed += 1;
                if removed > 8_192 {
                    return None;
                }
            } else {
                output.push(byte);
                if byte == b'&' {
                    entity_candidate = true;
                } else if !(byte.is_ascii_alphanumeric() || byte == b'#') {
                    entity_candidate = false;
                }
            }
        }
        if end == bytes.len() {
            break;
        }
        let start = end;
        let literal_end = if bytes[start..].starts_with(b"<!--") {
            Some(start + 4 + xml[start + 4..].find("-->")? + 3)
        } else if bytes[start..].starts_with(b"<![CDATA[") {
            Some(start + 9 + xml[start + 9..].find("]]>")? + 3)
        } else if bytes[start..].starts_with(b"<?") {
            Some(start + 2 + xml[start + 2..].find("?>")? + 2)
        } else if bytes[start..].starts_with(b"<!DOCTYPE html>") {
            Some(start + "<!DOCTYPE html>".len())
        } else {
            None
        };
        if let Some(end) = literal_end {
            if bytes[start..end].iter().copied().any(forbidden) {
                return None;
            }
            output.extend_from_slice(&bytes[start..end]);
            cursor = end;
            continue;
        }
        if bytes.get(start + 1) == Some(&b'!') {
            return None;
        }
        let closing = bytes.get(start + 1) == Some(&b'/');
        let name_start = start + 1 + usize::from(closing);
        if !bytes.get(name_start).is_some_and(u8::is_ascii_alphabetic) {
            return None;
        }
        let mut name_end = name_start + 1;
        while bytes
            .get(name_end)
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(*b, b':' | b'_' | b'-' | b'.'))
        {
            name_end += 1;
        }
        let name = &xml[name_start..name_end];
        let local = name.rsplit(':').next()?;
        if local.eq_ignore_ascii_case("script")
            || (local.eq_ignore_ascii_case("style") && name != "style")
        {
            return None;
        }
        let mut tag_end = name_end;
        let mut quote = None;
        while tag_end < bytes.len() {
            let byte = bytes[tag_end];
            if forbidden(byte) || byte == b'<' {
                return None;
            }
            if let Some(delimiter) = quote {
                if byte == delimiter {
                    quote = None;
                }
            } else if matches!(byte, b'\'' | b'"') {
                quote = Some(byte);
            } else if byte == b'>' {
                break;
            }
            tag_end += 1;
        }
        if tag_end == bytes.len() || quote.is_some() {
            return None;
        }
        output.extend_from_slice(&bytes[start..=tag_end]);
        cursor = tag_end + 1;
        if !closing && name == "style" && !xml[start + 1..tag_end].trim_end().ends_with('/') {
            let rest = &xml[cursor..];
            let close = rest.find("</style>")?;
            if rest[..close].contains('<') {
                return None;
            }
            // A control byte in a stylesheet becomes a space: KOReader still
            // shows the book, and a space cannot join two CSS tokens into a
            // new one (at worst it invalidates one declaration).
            for &byte in &rest.as_bytes()[..close] {
                if forbidden(byte) {
                    output.push(b' ');
                    removed += 1;
                    if removed > 8_192 {
                        return None;
                    }
                } else {
                    output.push(byte);
                }
            }
            cursor += close;
        }
    }
    if removed == 0 {
        return None;
    }
    let candidate = String::from_utf8(output).ok()?;
    finish_void_recovery(candidate.clone(), limit)
        .or_else(|| recover_html_voids(&candidate, limit))
        .or_else(|| recover_html_bare_ampersands(&candidate, limit))
        .or_else(|| recover_html_voids_and_ampersands(&candidate, limit))
        .or_else(|| recover_html_uppercase_voids(&candidate, limit))
        .or_else(|| recover_html_unquoted_attributes(&candidate, limit))
        .or_else(|| recover_html_boolean_attributes(&candidate, limit))
}

fn recover_html_attributes(xml: &str, limit: usize, boolean: bool) -> Option<String> {
    if xml.len() > limit {
        return None;
    }
    let checked = without_plain_doctype(xml);
    if parse_recovery_xml(&checked).is_ok()
        || checked
            .as_bytes()
            .windows(9)
            .any(|w| w.eq_ignore_ascii_case(b"<!doctype"))
        || checked
            .as_bytes()
            .windows(8)
            .any(|w| w.eq_ignore_ascii_case(b"<!entity"))
    {
        return None;
    }
    let bytes = xml.as_bytes();
    let name_start = |b: u8| b.is_ascii_alphabetic() || matches!(b, b'_' | b':');
    let name_part = |b: u8| name_start(b) || b.is_ascii_digit() || matches!(b, b'-' | b'.');
    let safe_value = |b: u8| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'_' | b'-' | b'.' | b'/' | b'#' | b'?' | b'%' | b'+' | b'@' | b'~'
            )
    };
    let mut insertions = Vec::new();
    let mut added_bytes = 0usize;
    let mut had_boolean = false;
    let mut cursor = 0;
    while cursor < bytes.len() {
        let Some(offset) = bytes[cursor..].iter().position(|&byte| byte == b'<') else {
            break;
        };
        let start = cursor + offset;
        if bytes[start..].starts_with(b"<!--") {
            cursor = start + 4 + xml[start + 4..].find("-->")? + 3;
            continue;
        }
        if bytes[start..].starts_with(b"<![CDATA[") {
            cursor = start + 9 + xml[start + 9..].find("]]>")? + 3;
            continue;
        }
        if bytes[start..].starts_with(b"<?") {
            cursor = start + 2 + xml[start + 2..].find("?>")? + 2;
            continue;
        }
        if bytes[start..].starts_with(b"<!DOCTYPE html>") {
            cursor = start + "<!DOCTYPE html>".len();
            continue;
        }
        if bytes.get(start + 1) == Some(&b'!') {
            return None;
        }
        let mut end = start + 1;
        let mut quote = None;
        while end < bytes.len() {
            let byte = bytes[end];
            if let Some(delimiter) = quote {
                if byte == delimiter {
                    quote = None;
                }
            } else if byte == b'\'' || byte == b'"' {
                quote = Some(byte);
            } else if byte == b'>' {
                break;
            } else if byte == b'<' {
                return None;
            }
            end += 1;
        }
        if end == bytes.len() || quote.is_some() {
            return None;
        }
        let closing = bytes.get(start + 1) == Some(&b'/');
        let mut pos = start + 1 + usize::from(closing);
        if !bytes.get(pos).is_some_and(|b| name_start(*b)) {
            return None;
        }
        let name_begin = pos;
        while pos < end && name_part(bytes[pos]) {
            pos += 1;
        }
        let name = &xml[name_begin..pos];
        let local = name.rsplit(':').next()?;
        if local.eq_ignore_ascii_case("script") {
            return None;
        }
        if local.eq_ignore_ascii_case("style") && name != "style" {
            return None;
        }
        if closing {
            cursor = end + 1;
            continue;
        }
        while pos < end {
            if bytes[pos] == b'/' && pos + 1 == end {
                break;
            }
            if !bytes[pos].is_ascii_whitespace() {
                return None;
            }
            while pos < end && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos == end || bytes[pos] == b'/' && pos + 1 == end {
                break;
            }
            if !name_start(bytes[pos]) {
                return None;
            }
            let attribute_start = pos;
            pos += 1;
            while pos < end && name_part(bytes[pos]) {
                pos += 1;
            }
            let attribute_end = pos;
            while pos < end && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if bytes.get(pos) != Some(&b'=') {
                let attribute = &xml[attribute_start..attribute_end];
                let value = match attribute {
                    "hidden" if boolean => "=\"hidden\"",
                    "reversed" if boolean && name == "ol" => "=\"reversed\"",
                    _ => return None,
                };
                if name.contains(':')
                    || name.bytes().any(|b| b.is_ascii_uppercase())
                    || insertions.len() >= 16_384
                {
                    return None;
                }
                added_bytes = added_bytes.checked_add(value.len())?;
                if xml.len().checked_add(added_bytes)? > limit {
                    return None;
                }
                insertions.push((attribute_end, value));
                had_boolean = true;
                pos = attribute_end;
                continue;
            }
            pos += 1;
            while pos < end && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos == end {
                return None;
            }
            if matches!(bytes[pos], b'\'' | b'"') {
                let delimiter = bytes[pos];
                pos += 1;
                while pos < end && bytes[pos] != delimiter {
                    pos += 1;
                }
                if pos == end {
                    return None;
                }
                pos += 1;
                continue;
            }
            let value_start = pos;
            while pos < end && !bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            let value = &bytes[value_start..pos];
            // A trailing slash before > is ambiguous in HTML's unquoted syntax.
            if value.is_empty()
                || !value.iter().copied().all(safe_value)
                || pos == end && value.last() == Some(&b'/')
                || insertions.len() >= 16_384
            {
                return None;
            }
            added_bytes = added_bytes.checked_add(2)?;
            if xml.len().checked_add(added_bytes)? > limit {
                return None;
            }
            insertions.push((value_start, "\""));
            insertions.push((pos, "\""));
        }
        if name == "style" && !xml[start + 1..end].trim_end().ends_with('/') {
            let after = &xml[end + 1..];
            let close = after.find("</style>")?;
            if after[..close].contains('<') {
                return None;
            }
            cursor = end + 1 + close;
        } else {
            cursor = end + 1;
        }
    }
    if insertions.is_empty() || (boolean && !had_boolean) {
        return None;
    }
    let mut candidate = String::with_capacity(xml.len() + added_bytes);
    let mut last = 0;
    for (at, value) in insertions {
        candidate.push_str(&xml[last..at]);
        candidate.push_str(value);
        last = at;
    }
    candidate.push_str(&xml[last..]);
    let repaired = finish_void_recovery(candidate.clone(), limit)
        .or_else(|| recover_html_voids(&candidate, limit))
        .or_else(|| recover_html_bare_ampersands(&candidate, limit))
        .or_else(|| recover_html_voids_and_ampersands(&candidate, limit))
        .or_else(|| recover_html_uppercase_voids(&candidate, limit))?;
    if boolean {
        // The lexical scanner cannot establish a tag's inherited namespace.
        // Reject foreign elements throughout the repaired document rather
        // than interpreting their attributes as HTML boolean attributes.
        let checked = without_plain_doctype(&repaired);
        let document = parse_recovery_xml(&checked).ok()?;
        if document
            .descendants()
            .filter(|node| node.is_element())
            .any(|node| {
                !matches!(
                    node.tag_name().namespace(),
                    None | Some("http://www.w3.org/1999/xhtml")
                )
            })
        {
            return None;
        }
    }
    Some(repaired)
}

fn html_void_candidate(xml: &str, limit: usize, fold_void_case: bool) -> Option<String> {
    if xml.len() > limit {
        return None;
    }
    let masked = without_plain_doctype(xml);
    if parse_recovery_xml(&masked).is_ok() {
        return None;
    }
    // Never expand document-defined entities or interpret external DTDs.
    if masked
        .as_bytes()
        .windows(9)
        .any(|w| w.eq_ignore_ascii_case(b"<!doctype"))
        || masked
            .as_bytes()
            .windows(8)
            .any(|w| w.eq_ignore_ascii_case(b"<!entity"))
    {
        return None;
    }
    let bytes = xml.as_bytes();
    let mut insertions = Vec::new();
    let mut replacements: Vec<(usize, &'static str)> = Vec::new();
    let mut cursor = 0;
    while cursor < bytes.len() {
        let Some(offset) = bytes[cursor..].iter().position(|&byte| byte == b'<') else {
            break;
        };
        let start = cursor + offset;
        if bytes[start..].starts_with(b"<!--") {
            cursor = start + 4 + xml[start + 4..].find("-->")? + 3;
            continue;
        }
        if bytes[start..].starts_with(b"<![CDATA[") {
            cursor = start + 9 + xml[start + 9..].find("]]>")? + 3;
            continue;
        }
        if bytes[start..].starts_with(b"<?") {
            cursor = start + 2 + xml[start + 2..].find("?>")? + 2;
            continue;
        }
        if bytes[start..].starts_with(b"<!DOCTYPE html>") {
            cursor = start + "<!DOCTYPE html>".len();
            continue;
        }
        if bytes.get(start + 1) == Some(&b'!') {
            return None;
        }
        let mut end = start + 1;
        let mut quote = None;
        while end < bytes.len() {
            let byte = bytes[end];
            if let Some(delimiter) = quote {
                if byte == delimiter {
                    quote = None;
                }
            } else if byte == b'\'' || byte == b'"' {
                quote = Some(byte);
            } else if byte == b'>' {
                break;
            } else if byte == b'<' {
                return None;
            }
            end += 1;
        }
        if end == bytes.len() || quote.is_some() {
            return None;
        }
        let token = &xml[start + 1..end];
        let name = token
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()?;
        let local = name.rsplit(':').next()?;
        if local.eq_ignore_ascii_case("script") {
            return None;
        }
        // Only the exact unprefixed form has the bounded style-text scan below.
        if local.eq_ignore_ascii_case("style") && name != "style" {
            return None;
        }
        if name == "style" && !token.trim_end().ends_with('/') {
            let after = &xml[end + 1..];
            let close = after.find("</style>")?;
            if after[..close].contains('<') {
                return None;
            }
            cursor = end + 1 + close;
            continue;
        }
        let void = [
            "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
            "source", "track", "wbr",
        ]
        .into_iter()
        .find(|tag| *tag == name || fold_void_case && tag.eq_ignore_ascii_case(name));
        if let Some(canonical) = void.filter(|_| !token.trim_end().ends_with('/')) {
            if xml.len().saturating_add(insertions.len() + 1) > limit {
                return None;
            }
            if canonical != name {
                if replacements.len() == 8_192 {
                    return None;
                }
                replacements.push((start + 1, canonical));
            }
            insertions.push(end);
        }
        cursor = end + 1;
    }
    if insertions.is_empty() {
        return None;
    }
    let mut repaired = String::with_capacity(xml.len() + insertions.len());
    let mut last = 0;
    let mut replacement_index = 0;
    for at in insertions {
        if let Some(&(start, canonical)) = replacements.get(replacement_index)
            && start < at
        {
            repaired.push_str(&xml[last..start]);
            repaired.push_str(canonical);
            last = start + canonical.len();
            replacement_index += 1;
        }
        repaired.push_str(&xml[last..at]);
        repaired.push('/');
        last = at;
    }
    repaired.push_str(&xml[last..]);
    Some(repaired)
}

/// Recover unambiguous literal ampersands without rewriting valid entities,
/// comments, processing instructions, CDATA or any already-valid XML.
pub(crate) fn recover_html_bare_ampersands(xml: &str, limit: usize) -> Option<String> {
    if xml.len() > limit {
        return None;
    }
    let checked = without_plain_doctype(xml);
    if parse_recovery_xml(&checked).is_ok()
        || checked
            .as_bytes()
            .windows(9)
            .any(|w| w.eq_ignore_ascii_case(b"<!doctype"))
        || checked
            .as_bytes()
            .windows(8)
            .any(|w| w.eq_ignore_ascii_case(b"<!entity"))
    {
        return None;
    }
    let bytes = xml.as_bytes();
    let mut cursor = 0;
    let mut insertions = Vec::new();
    while cursor < bytes.len() {
        if bytes[cursor..].starts_with(b"<!--") {
            cursor += 4 + xml[cursor + 4..].find("-->")? + 3;
        } else if bytes[cursor..].starts_with(b"<![CDATA[") {
            cursor += 9 + xml[cursor + 9..].find("]]>")? + 3;
        } else if bytes[cursor..].starts_with(b"<?") {
            cursor += 2 + xml[cursor + 2..].find("?>")? + 2;
        } else if bytes[cursor] == b'&' {
            if bytes.get(cursor + 1) == Some(&b'#') {
                cursor += 1;
                continue;
            }
            let start = cursor + 1;
            let mut end = start;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric()
                    || matches!(bytes[end], b'_' | b'-' | b'.' | b':'))
            {
                end += 1;
                if end - start > 128 {
                    return None;
                }
            }
            if end > start && bytes.get(end) == Some(&b';') {
                cursor = end + 1;
                continue;
            }
            // HTML permits some named references without a semicolon. Do not
            // guess whether those sequences are intended as text or entities.
            for boundary in start + 1..=end {
                if html5ever::data::NAMED_ENTITIES
                    .get(&xml[start..boundary])
                    .is_some_and(|&(first, _)| first != 0)
                {
                    return None;
                }
            }
            if xml
                .len()
                .saturating_add((insertions.len() + 1).saturating_mul(4))
                > limit
            {
                return None;
            }
            insertions.push(cursor + 1);
            cursor += 1;
        } else {
            cursor += 1;
        }
    }
    if insertions.is_empty() {
        return None;
    }
    let mut repaired = String::with_capacity(xml.len() + insertions.len() * 4);
    let mut last = 0;
    for at in insertions {
        repaired.push_str(&xml[last..at]);
        repaired.push_str("amp;");
        last = at;
    }
    repaired.push_str(&xml[last..]);
    let repaired = recover_html_names(repaired, limit);
    let checked = without_plain_doctype(&repaired);
    let doc = parse_recovery_xml(&checked).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "html"
        || !matches!(
            root.tag_name().namespace(),
            None | Some("http://www.w3.org/1999/xhtml")
        )
        || !root.children().any(|node| node.has_tag_name("body"))
    {
        return None;
    }
    drop(doc);
    drop(checked);
    Some(repaired)
}

#[derive(Default)]
pub(crate) struct SourceOffsets {
    changes: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
}

impl SourceOffsets {
    /// Resolve a source byte inside a character reference to the start of that character.
    pub(crate) fn resolve(&self, offset: usize) -> usize {
        let i = self
            .changes
            .partition_point(|(source, _)| source.end <= offset);
        if let Some((source, normalized)) = self.changes.get(i)
            && source.contains(&offset)
        {
            return normalized.start;
        }
        self.changes
            .get(..i)
            .and_then(|before| before.last())
            .map_or(offset, |(source, normalized)| {
                normalized.end + (offset - source.end)
            })
    }
}

/// Kindle links use offsets in the original, unexpanded UTF-8 chapter.
pub(crate) fn prepare_kf8(xml: &mut String, limit: usize) -> Result<SourceOffsets> {
    let mut positions = SourceOffsets::default();
    if let Some((start, end, html)) = declaration(xml, true) {
        blank(xml, start, end);
        if html && xml[end..].contains('&') {
            expand_html_names(xml, end, limit, |source, normalized| {
                if source.len() != normalized.len() {
                    if positions.changes.len() >= 64 * 1024 {
                        return Err("Too many source offset changes in this Kindle chapter".into());
                    }
                    positions.changes.push((source, normalized));
                }
                Ok(())
            })?;
        }
    }
    Ok(positions)
}

fn blank(xml: &mut String, start: usize, end: usize) {
    // Preserve offsets and line numbers when only the declaration changes.
    let padding: String = xml.as_bytes()[start..end]
        .iter()
        .map(|&byte| match byte {
            b'\n' => '\n',
            b'\r' => '\r',
            _ => ' ',
        })
        .collect();
    xml.replace_range(start..end, &padding);
}

/// Accept a simple root name and an optional quoted external identifier. Anything containing
/// custom declarations or an internal subset stays with the ordinary DTD-disabled XML parser.
fn declaration(xml: &str, kindle_html: bool) -> Option<(usize, usize, bool)> {
    let mut rest = xml.trim_start_matches(xml_space);
    loop {
        if rest.starts_with("<?") {
            rest = rest
                .get(rest.find("?>")? + 2..)?
                .trim_start_matches(xml_space);
        } else if rest.starts_with("<!--") {
            rest = rest
                .get(rest.find("-->")? + 3..)?
                .trim_start_matches(xml_space);
        } else {
            break;
        }
    }
    let start = xml.len() - rest.len();
    let token = rest.get(..9)?;
    let html_declaration = kindle_html && token.eq_ignore_ascii_case("<!doctype");
    if token != "<!DOCTYPE" && !html_declaration {
        return None;
    }
    rest = &rest[9..];
    if !rest.starts_with(xml_space) {
        return None;
    }
    rest = rest.trim_start_matches(xml_space);
    let end_name = rest.find(|c| xml_space(c) || c == '>')?;
    let name = &rest[..end_name];
    if token != "<!DOCTYPE"
        && (!name.eq_ignore_ascii_case("html")
            || !rest[end_name..]
                .trim_start_matches(xml_space)
                .starts_with('>'))
    {
        return None;
    }
    if !matches!(name, "html" | "ncx" | "package" | "container" | "svg") {
        return None;
    }
    rest = rest[end_name..].trim_start_matches(xml_space);
    if !rest.starts_with('>') {
        let literals = if let Some(after) = rest.strip_prefix("PUBLIC") {
            rest = after;
            2
        } else {
            rest = rest.strip_prefix("SYSTEM")?;
            1
        };
        for _ in 0..literals {
            if !rest.starts_with(xml_space) {
                return None;
            }
            rest = rest.trim_start_matches(xml_space);
            let quote = rest.chars().next().filter(|ch| matches!(ch, '\'' | '"'))?;
            rest = &rest[1..];
            rest = rest.get(rest.find(quote)? + 1..)?;
        }
        rest = rest.trim_start_matches(xml_space);
    }
    rest = rest.strip_prefix('>')?;
    Some((start, xml.len() - rest.len(), name == "html"))
}

fn xml_space(c: char) -> bool {
    matches!(c, ' ' | '\n' | '\r' | '\t')
}

/// Only replace names from the built-in HTML vocabulary. Numeric references remain XML-safe
/// in both text and attributes. Contents of comments, PIs and CDATA are literal.
fn expand_html_names(
    xml: &mut String,
    start: usize,
    limit: usize,
    mut record: impl FnMut(std::ops::Range<usize>, std::ops::Range<usize>) -> Result<()>,
) -> Result<()> {
    use std::fmt::Write;
    let mut rest = &xml[start..];
    let mut output = String::new();
    let mut copied = 0;
    while let Some(next) = rest.find(['<', '&']) {
        rest = &rest[next..];
        if let Some(terminator) = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")]
            .into_iter()
            .find_map(|(open, close)| rest.starts_with(open).then_some(close))
        {
            let Some(end) = rest.find(terminator) else {
                break;
            };
            rest = &rest[end + terminator.len()..];
            continue;
        }
        if !rest.starts_with('&') {
            rest = &rest[1..];
            continue;
        }
        let offset = xml.len() - rest.len();
        rest = &rest[1..];
        let length = rest
            .bytes()
            .take(33)
            .take_while(u8::is_ascii_alphanumeric)
            .count();
        if length == 0 || rest.as_bytes().get(length) != Some(&b';') {
            continue;
        }
        let name = &rest[..=length];
        if matches!(name, "amp;" | "apos;" | "lt;" | "gt;" | "quot;") {
            continue;
        }
        let Some(&(first, second)) = html5ever::data::NAMED_ENTITIES.get(name) else {
            continue;
        };
        output.push_str(&xml[copied..offset]);
        let normalized = output.len();
        write!(&mut output, "&#{first};")?;
        if second != 0 {
            write!(&mut output, "&#{second};")?;
        }
        rest = &rest[name.len()..];
        copied = xml.len() - rest.len();
        record(offset..copied, normalized..output.len())?;
        if output.len() > limit {
            return Err("The EPUB XML exceeds its size limit".into());
        }
    }
    if copied != 0 {
        if output.len() + xml.len() - copied > limit {
            return Err("The EPUB XML exceeds its size limit".into());
        }
        output.push_str(&xml[copied..]);
        *xml = output;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use roxmltree::Document;

    #[test]
    fn kindle_positions_follow_shorter_longer_and_two_codepoint_names() {
        let original = "<!DOCTYPE html><html><p>&shy; É &RightArrow; &NotEqualTilde; &nbsp;</p><h1 id='next'>Next</h1></html>";
        let mut normalized = original.to_owned();
        let offsets = prepare_kf8(&mut normalized, 2048).unwrap();
        assert_eq!(
            offsets.resolve(original.find("<h1").unwrap()),
            normalized.find("<h1").unwrap()
        );
        assert_eq!(
            offsets.resolve(original.find("&RightArrow;").unwrap() + 3),
            normalized.find("&#8594;").unwrap()
        );
        let doc = Document::parse(&normalized).unwrap();
        assert!(
            doc.descendants()
                .find(|n| n.has_tag_name("p"))
                .unwrap()
                .text()
                .unwrap()
                .contains('→')
        );
    }

    #[test]
    fn keeps_character_data_and_offsets_when_skipping_an_external_declaration() {
        let start = "<?xml version='1.0'?>\n<!-- footnotes -->\n<!DOCTYPE html PUBLIC 'a'\n'b'>\n";
        let xml = format!("{start}<html><p>a &amp; b</p></html>");
        let result = prepare(xml.clone(), 5000).unwrap();
        assert_eq!(result.find("<html>"), xml.find("<html>"));
        assert_eq!(result.lines().count(), xml.lines().count());
        assert_eq!(
            Document::parse(&result)
                .unwrap()
                .root_element()
                .first_element_child()
                .unwrap()
                .text(),
            Some("a & b")
        );
        let short = "<!DOCTYPE html><html/>";
        assert_eq!(prepare(short.to_owned(), 100).unwrap(), short);
    }

    #[test]
    fn handles_standard_names_in_text_and_attributes_and_leaves_literal_sections_intact() {
        let raw = "<!DOCTYPE html SYSTEM 'reference.dtd'><html a='&nbsp;'><!-- &copy; --><?note &ndash;?><p><![CDATA[&copy;]]></p><p>&ndash;&lt;&NotEqualTilde;</p></html>";
        let clean = prepare(raw.to_owned(), 2000).unwrap();
        assert!(clean.contains("<!-- &copy; --><?note &ndash;?>"));
        let doc = Document::parse(&clean).unwrap();
        let root = doc.root_element();
        assert_eq!(root.attribute("a"), Some("\u{00a0}"));
        assert_eq!(root.first_element_child().unwrap().text(), Some("&copy;"));
        assert_eq!(
            root.last_element_child().unwrap().text(),
            Some("–<≂\u{0338}")
        );
        let unknown = "<!DOCTYPE html SYSTEM 'reference.dtd'><html>&Unlisted;</html>";
        assert!(Document::parse(&prepare(unknown.into(), 500).unwrap()).is_err());
    }

    #[test]
    fn document_defined_entities_still_require_a_dtd_and_are_rejected() {
        let raw = "<!DOCTYPE html [<!ENTITY custom 'term'>]><html>&custom;</html>";
        assert_eq!(prepare(raw.to_owned(), 500).unwrap(), raw);
        assert!(matches!(
            Document::parse(raw),
            Err(roxmltree::Error::DtdDetected)
        ));
    }

    #[test]
    fn a_control_byte_in_a_stylesheet_becomes_a_space() {
        let xml = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><style>q { quotes: \"\u{0}\" \"x\"; }\np { color: red }</style></head><body><p>Text\u{1} here.</p></body></html>";
        let recovered = recover_html_text_controls(xml, 1 << 20).unwrap();
        assert!(recovered.contains("<style>q { quotes: \" \" \"x\"; }\np { color: red }</style>"));
        assert!(recovered.contains("<p>Text here.</p>"));
        assert!(parse_recovery_xml(&recovered).is_ok());
    }

    #[test]
    fn unclosed_paragraphs_and_list_items_close_as_html_implies() {
        let xml = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><style>p{}</style></head><body><p>One<p>Two<div>Box</div><ul><li>a<li>b</ul><p>Last<br>line</body></html>";
        let recovered = recover_html_implied_ends(xml, 1 << 20).unwrap();
        assert!(recovered.contains("<p>One</p><p>Two</p><div>Box</div><ul><li>a</li><li>b</li></ul><p>Last<br/>line</p></body>"), "{recovered}");
        assert!(parse_recovery_xml(&recovered).is_ok());
        // Well-formed input is left alone.
        assert!(recover_html_implied_ends("<html><body><p>a</p></body></html>", 1 << 20).is_none());
    }

    #[test]
    fn uppercase_html_names_are_read_as_html() {
        let xml = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><STYLE>P.C { color: red }</STYLE></head><body><P CLASS=\"c\" ID=\"x\" data-Keep=\"1\">One <I>two</I><BR/></P><svg xmlns=\"http://www.w3.org/2000/svg\"><linearGradient/></svg></body></html>".to_owned();
        let lowered = lowercase_html_names(xml, 1 << 20);
        assert!(
            lowered.contains("<style>P.C { color: red }</style>"),
            "{lowered}"
        );
        assert!(
            lowered.contains("<p class=\"c\" id=\"x\" data-Keep=\"1\">One <i>two</i><br/></p>"),
            "{lowered}"
        );
        assert!(lowered.contains("<linearGradient/>"));
        assert!(parse_recovery_xml(&lowered).is_ok());
        let plain = "<html><body><p>a</p></body></html>".to_owned();
        assert_eq!(lowercase_html_names(plain.clone(), 1 << 20), plain);
    }
}
