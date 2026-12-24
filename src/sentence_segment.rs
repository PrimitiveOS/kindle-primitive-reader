//! KOReader's highlight extension to a sentence segment (crengine's
//! `extendXPointersToSentenceSegment`, used by `ReaderHighlight:saveHighlight(true)`).
//!
//! When a selection starts a sentence segment (after other punctuation, the
//! start of its block, or opening punctuation), the saved highlight takes the
//! opening punctuation before it and the closing punctuation after it, such as
//! quotes, brackets and a full stop. A selection that starts mid-sentence is
//! saved as selected. Both walks stay inside their own block.

/// Opening punctuation, taken before a segment. Straight quotes open when
/// they come before the selection.
fn is_opening(c: char) -> bool {
    matches!(
        c,
        '(' | '['
            | '{'
            | '"'
            | '\''
            | '«'
            | '‹'
            | '“'
            | '‘'
            | '„'
            | '‚'
            | '¿'
            | '¡'
            | '「'
            | '『'
            | '（'
            | '【'
            | '〈'
            | '《'
            | '〔'
            | '［'
            | '｛'
    )
}

fn is_punctuation(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(
            c,
            '«' | '»'
                | '‹'
                | '›'
                | '“'
                | '”'
                | '‘'
                | '’'
                | '„'
                | '‚'
                | '¿'
                | '¡'
                | '…'
                | '–'
                | '—'
                | '·'
                | '。'
                | '、'
                | '，'
                | '．'
                | '！'
                | '？'
                | '：'
                | '；'
                | '「'
                | '」'
                | '『'
                | '』'
                | '（'
                | '）'
                | '【'
                | '】'
                | '〈'
                | '〉'
                | '《'
                | '》'
                | '〔'
                | '〕'
                | '［'
                | '］'
                | '｛'
                | '｝'
        )
}

/// The extended `(start, end)` byte offsets, or `None` when the selection is
/// not a sentence segment or nothing around it would be added. `start` is in
/// `start_text` and `end` (exclusive) in `end_text`; both texts may be the
/// same block.
pub(crate) fn extend(
    start_text: &str,
    start: usize,
    end_text: &str,
    end: usize,
) -> Option<(usize, usize)> {
    let mut new_start = start;
    let mut grabbed_opening = false;
    let mut segment = true;
    for (index, c) in start_text.get(..start)?.char_indices().rev() {
        if c.is_whitespace() {
            continue;
        }
        if is_opening(c) {
            new_start = index;
            grabbed_opening = true;
            continue;
        }
        if !is_punctuation(c) && !grabbed_opening {
            segment = false;
        }
        break;
    }
    if !segment {
        return None;
    }
    let mut new_end = end;
    let mut grabbed_closing = false;
    for (index, c) in end_text.get(end..)?.char_indices() {
        if c.is_whitespace() {
            continue;
        }
        let quote = matches!(c, '"' | '\'');
        if is_punctuation(c) && (quote || !is_opening(c)) {
            new_end = end + index + c.len_utf8();
            grabbed_closing = true;
            continue;
        }
        if !grabbed_closing {
            segment = false;
        }
        break;
    }
    (segment && (new_start, new_end) != (start, end)).then_some((new_start, new_end))
}

#[cfg(test)]
mod tests {
    use super::extend;

    fn apply(text: &str, selected: &str) -> Option<String> {
        let start = text.find(selected).unwrap();
        let (a, b) = extend(text, start, text, start + selected.len())?;
        Some(text[a..b].to_owned())
    }

    #[test]
    fn whole_sentences_take_their_punctuation_like_koreader() {
        let text = "He said: \u{201c}The tide keeps its own time.\u{201d} Then he left.";
        assert_eq!(
            apply(text, "The tide keeps its own time").as_deref(),
            Some("\u{201c}The tide keeps its own time.\u{201d}")
        );
        assert_eq!(
            apply(text, "Then he left").as_deref(),
            Some("Then he left.")
        );
        // Mid-sentence selections are kept as selected.
        assert_eq!(apply(text, "tide keeps"), None);
        // A block start counts as a sentence start.
        assert_eq!(
            apply("Night falls (slowly) here.", "Night falls").as_deref(),
            None,
            "followed by an opening bracket, not closing punctuation"
        );
        assert_eq!(
            apply("(Night falls) over the bay.", "Night falls").as_deref(),
            Some("(Night falls)")
        );
        assert_eq!(
            apply("Say \"yes\", she said.", "yes").as_deref(),
            Some("\"yes\",")
        );
        assert_eq!(apply("Done.", "Done.").as_deref(), None);
        assert_eq!(
            apply("「潮が満ちる」と彼は言った。", "潮が満ちる").as_deref(),
            Some("「潮が満ちる」")
        );
    }
}
