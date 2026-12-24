//! KOReader's note viewer formats (`ReaderHighlight:showHighlightNoteOrDialog`):
//! a note whose first non-space character is `<` is shown as HTML, one that
//! starts with `#`, `*` or `[` as Markdown, and any other note as plain text.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoteFormat {
    Html,
    Markdown,
}

pub(crate) fn detect(note: &str) -> Option<NoteFormat> {
    match note.trim_start().chars().next()? {
        '<' => Some(NoteFormat::Html),
        '#' | '*' | '[' => Some(NoteFormat::Markdown),
        _ => None,
    }
}

/// The note as the formatted viewer shows it: paragraphs, headings, list
/// markers and entities resolved, tags and Markdown markup removed. `None`
/// for a plain note, or when the markup gives no text.
pub(crate) fn formatted_text(note: &str) -> Option<String> {
    let html = match detect(note)? {
        NoteFormat::Html => note.to_owned(),
        NoteFormat::Markdown => {
            let mut html = String::new();
            pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new(note));
            html
        }
    };
    let text = crate::dictionary::html_note_text(&html)?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_pick_koreaders_format_from_their_first_character() {
        assert_eq!(detect("  <p>Tide</p>"), Some(NoteFormat::Html));
        assert_eq!(detect("# Heading"), Some(NoteFormat::Markdown));
        assert_eq!(detect("* item"), Some(NoteFormat::Markdown));
        assert_eq!(detect("[link](x)"), Some(NoteFormat::Markdown));
        assert_eq!(detect("Plain note"), None);
        assert_eq!(formatted_text("Plain note"), None);
    }

    #[test]
    fn formatted_notes_drop_their_markup() {
        let html = formatted_text("<p>High <b>tide</b> &amp; low</p><p>Second</p>").unwrap();
        assert!(html.contains("High tide & low"), "{html}");
        assert!(html.contains("Second"));
        assert!(!html.contains('<'));
        let markdown = formatted_text("# Harbor\n\n* **first** item\n* second").unwrap();
        assert!(markdown.contains("Harbor"), "{markdown}");
        assert!(markdown.contains("first item"), "{markdown}");
        assert!(
            !markdown.contains("**") && !markdown.contains('#'),
            "{markdown}"
        );
    }
}
