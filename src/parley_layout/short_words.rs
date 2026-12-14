//! Source-preserving subset of CREngine's language-specific short-word rules.

use crate::book_style::Style;
use crate::flow_view::LayoutBlock;
use parley::{Language, LineBreak, WordBreak};

const MAX_BOUNDARIES: usize = 4096;
const MAX_DASH_SCAN_CHARS: usize = 256;

/// Find soft-wrap boundaries which would split a CREngine-style em dash from
/// the adjacent word or quote. `safe_at` rejects source positions whose style
/// opts into a line-breaking mode that should override this tailoring.
fn dash_boundaries(
    text: &str,
    english_at: impl Fn(usize) -> bool,
    safe_at: impl Fn(usize) -> bool,
) -> Vec<usize> {
    fn side_has_no_word(
        chars: impl Iterator<Item = (usize, char)>,
        safe_at: &impl Fn(usize) -> bool,
    ) -> Option<bool> {
        for (count, (at, ch)) in chars.enumerate() {
            if count >= MAX_DASH_SCAN_CHARS || !safe_at(at) {
                return None;
            }
            if ch.is_alphanumeric() {
                return Some(false);
            }
            if ch.is_whitespace() {
                return Some(true);
            }
        }
        Some(true)
    }

    let mut result = Vec::new();
    for (start, dash) in text.char_indices() {
        if !matches!(dash, '\u{2014}' | '\u{2e3a}' | '\u{2e3b}')
            || !english_at(start)
            || !safe_at(start)
        {
            continue;
        }
        let end = start + dash.len_utf8();
        let no_break_after =
            side_has_no_word(text[..start].char_indices().rev(), &safe_at).unwrap_or(false);
        let no_break_before = side_has_no_word(
            text[end..].char_indices().map(|(at, ch)| (end + at, ch)),
            &safe_at,
        )
        .unwrap_or(false);
        if no_break_before {
            result.push(start);
        }
        if no_break_after {
            result.push(end);
        }
        if result.len() > MAX_BOUNDARIES {
            return Vec::new();
        }
    }
    result.sort_unstable();
    result.dedup();
    result
}

fn break_style_is_safe(block: &LayoutBlock<'_>, styles: &[Style], offset: usize) -> bool {
    let runs = &*block.styled_text;
    let index = runs.partition_point(|run| run.bytes.end <= offset);
    runs.get(index)
        .filter(|run| run.bytes.contains(&offset))
        .and_then(|run| styles.get(run.element))
        .is_some_and(|style| {
            !style.inline_nowrap
                && !style.preformatted_spaces
                && style.word_break != WordBreak::BreakAll
                && style.line_break != Some(LineBreak::Anywhere)
        })
}

fn uses_english_dash_tweaks(language: Language) -> bool {
    crate::typography_language::canonical_dictionary_language(language.language()) == "en"
}

fn uses_french_spanish_tweaks(language: Language) -> bool {
    matches!(
        crate::typography_language::canonical_dictionary_language(language.language()),
        "fr" | "es"
    ) && matches!(language.script(), None | Some("Latn"))
}

fn repeated_hyphen_offsets(
    text: &str,
    language_at: impl Fn(usize) -> Option<Language>,
    safe_at: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut result = Vec::new();
    for (start, ch) in text.char_indices() {
        if !matches!(ch, '-' | '\u{2010}') || !safe_at(start) {
            continue;
        }
        let end = start + ch.len_utf8();
        let Some(next) = text.get(end..).and_then(|tail| tail.chars().next()) else {
            continue;
        };
        if matches!(next, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            continue;
        }
        let Some(language) = language_at(start) else {
            continue;
        };
        if matches!(
            crate::typography_language::canonical_dictionary_language(language.language()),
            "pl" | "pt" | "sr"
        ) {
            result.push(start);
            if result.len() > MAX_BOUNDARIES {
                return Vec::new();
            }
        }
    }
    result
}

/// Identify real source hyphens that CRE duplicates when the following text
/// moves to a soft-wrapped line. The renderer keeps each duplicate outside the
/// source ranges used for selection, lookup and saved locations.
pub(super) fn repeated_hyphens(block: &LayoutBlock<'_>, styles: &[Style]) -> Vec<usize> {
    repeated_hyphen_offsets(
        block.text,
        |offset| {
            let runs = &*block.styled_text;
            let index = runs.partition_point(|run| run.bytes.end <= offset);
            runs.get(index)
                .filter(|run| run.bytes.contains(&offset))
                .and_then(|run| run.language)
        },
        |offset| break_style_is_safe(block, styles, offset),
    )
}

/// Preserve CRE's French and Spanish quote classes and alphabetic em-dash
/// treatment by removing only the affected soft-wrap opportunities. The
/// canonical source text and its byte offsets stay unchanged.
fn french_spanish_boundaries(
    text: &str,
    language_at: impl Fn(usize) -> Option<Language>,
    safe_at: impl Fn(usize) -> bool,
) -> Vec<usize> {
    const OPEN_QUOTES: [char; 4] = ['‘', '“', '‹', '«'];
    const CLOSE_QUOTES: [char; 3] = ['”', '›', '»'];

    let mut result = Vec::new();
    for (start, ch) in text.char_indices() {
        let Some(language) =
            language_at(start).filter(|language| uses_french_spanish_tweaks(*language))
        else {
            continue;
        };
        let end = start + ch.len_utf8();
        if !safe_at(start) {
            continue;
        }

        if OPEN_QUOTES.contains(&ch) {
            let mut boundary = end;
            let mut scanned = 0;
            while let Some(next) = text.get(boundary..).and_then(|tail| tail.chars().next()) {
                if !next.is_whitespace() {
                    break;
                }
                if scanned == MAX_DASH_SCAN_CHARS
                    || language_at(boundary) != Some(language)
                    || !safe_at(boundary)
                {
                    boundary = text.len();
                    break;
                }
                scanned += 1;
                boundary += next.len_utf8();
            }
            if boundary < text.len() && language_at(boundary) == Some(language) && safe_at(boundary)
            {
                result.push(boundary);
            }
        } else if CLOSE_QUOTES.contains(&ch) {
            // A closing quote is a close-punctuation class in CRE, so the
            // boundary after any preceding spaces cannot move it to a new line.
            let mut preceding = text[..start].char_indices().rev();
            let mut scanned = 0;
            let mut same_run = true;
            while let Some((at, previous)) = preceding.next() {
                if !previous.is_whitespace() {
                    same_run = language_at(at) == Some(language) && safe_at(at);
                    break;
                }
                if scanned == MAX_DASH_SCAN_CHARS
                    || language_at(at) != Some(language)
                    || !safe_at(at)
                {
                    same_run = false;
                    break;
                }
                scanned += 1;
            }
            if same_run {
                result.push(start);
            }
        } else if matches!(ch, '\u{2014}' | '\u{2e3a}' | '\u{2e3b}') {
            // CRE treats these dashes as alphabetic in French and Spanish.
            // Therefore a directly adjacent alphabetic word cannot wrap away
            // from the dash; spaces around it remain ordinary break points.
            if let Some((at, previous)) = text[..start].char_indices().next_back()
                && previous.is_alphanumeric()
                && language_at(at) == Some(language)
                && safe_at(at)
            {
                result.push(start);
            }
            if let Some(next) = text.get(end..).and_then(|tail| tail.chars().next())
                && next.is_alphanumeric()
                && language_at(end) == Some(language)
                && safe_at(end)
            {
                result.push(end);
            }
        }

        if result.len() > MAX_BOUNDARIES {
            return Vec::new();
        }
    }
    result.sort_unstable();
    result.dedup();
    result
}

#[derive(Clone, Copy)]
enum CreQuoteClass {
    Open,
    Close,
    Glue,
}

fn cre_quote_class(language: Language, ch: char) -> Option<CreQuoteClass> {
    match crate::typography_language::canonical_dictionary_language(language.language()) {
        // Pinned CRE marks English left single/double curly quotes as opening
        // punctuation and the right double quote as closing punctuation.
        // The generic Unicode QU class does not preserve those boundaries.
        "en" => match ch {
            '‘' | '“' => Some(CreQuoteClass::Open),
            '”' => Some(CreQuoteClass::Close),
            _ => None,
        },
        // Pinned CRE marks German low quotation marks as closing punctuation and
        // right single quotation mark as glue on both sides.
        "de" => match ch {
            '‘' | '“' => Some(CreQuoteClass::Close),
            '’' => Some(CreQuoteClass::Glue),
            _ => None,
        },
        // Russian uses guillemets as opening and closing punctuation. Curly
        // double quotes intentionally retain the generic Unicode classes.
        "ru" => match ch {
            '«' => Some(CreQuoteClass::Open),
            '»' => Some(CreQuoteClass::Close),
            _ => None,
        },
        // Simplified and traditional Chinese use paired curly single and double
        // quotation marks as opening and closing punctuation.
        "zh" => match ch {
            '‘' | '“' => Some(CreQuoteClass::Open),
            '’' | '”' => Some(CreQuoteClass::Close),
            _ => None,
        },
        _ => None,
    }
}

fn hard_line_break(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Apply the remaining locale-specific quote classes configured by pinned
/// CREngine. Returns only soft-wrap offsets, leaving source bytes untouched.
fn locale_quote_boundaries(
    text: &str,
    language_at: impl Fn(usize) -> Option<Language>,
    safe_at: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut result = Vec::new();
    for (start, ch) in text.char_indices() {
        let Some(language) = language_at(start) else {
            continue;
        };
        let Some(class) = cre_quote_class(language, ch) else {
            continue;
        };
        if !safe_at(start) {
            continue;
        }
        let end = start + ch.len_utf8();
        match class {
            CreQuoteClass::Open => {
                // UAX #14 keeps an opening mark with the first following word,
                // including intervening spaces, as CRE's OP class does.
                let mut boundary = end;
                let mut scanned = 0;
                let mut forced_break = false;
                while let Some(next) = text.get(boundary..).and_then(|tail| tail.chars().next()) {
                    if hard_line_break(next) {
                        forced_break = true;
                        break;
                    }
                    if !next.is_whitespace() {
                        break;
                    }
                    if scanned == MAX_DASH_SCAN_CHARS
                        || language_at(boundary) != Some(language)
                        || !safe_at(boundary)
                    {
                        boundary = text.len();
                        break;
                    }
                    scanned += 1;
                    boundary += next.len_utf8();
                }
                if !forced_break
                    && boundary < text.len()
                    && language_at(boundary) == Some(language)
                    && safe_at(boundary)
                {
                    result.push(boundary);
                }
            }
            CreQuoteClass::Close => {
                // Do not strand a closing mark at the start of the next line.
                let previous_same_run =
                    text[..start]
                        .char_indices()
                        .next_back()
                        .is_some_and(|(at, previous)| {
                            !hard_line_break(previous)
                                && language_at(at) == Some(language)
                                && safe_at(at)
                        });
                if previous_same_run {
                    result.push(start);
                }
            }
            CreQuoteClass::Glue => {
                // CRE maps the German right single quote to GL: it stays with
                // text on both sides when those characters share its language run.
                let previous_same_run =
                    text[..start]
                        .char_indices()
                        .next_back()
                        .is_some_and(|(at, previous)| {
                            !hard_line_break(previous)
                                && language_at(at) == Some(language)
                                && safe_at(at)
                        });
                let next_same_run = text
                    .get(end..)
                    .and_then(|tail| tail.char_indices().next())
                    .is_some_and(|(relative, next)| {
                        !hard_line_break(next)
                            && language_at(end + relative) == Some(language)
                            && safe_at(end + relative)
                    });
                if previous_same_run {
                    result.push(start);
                }
                if next_same_run {
                    result.push(end);
                }
            }
        }
        if result.len() > MAX_BOUNDARIES {
            return Vec::new();
        }
    }
    result.sort_unstable();
    result.dedup();
    result
}

fn english_break_language(block: &LayoutBlock<'_>, offset: usize) -> bool {
    let runs = &*block.styled_text;
    let index = runs.partition_point(|run| run.bytes.end <= offset);
    runs.get(index)
        .filter(|run| run.bytes.contains(&offset))
        .and_then(|run| run.language)
        .is_some_and(uses_english_dash_tweaks)
}

fn is_one_letter_word_character(language: Language, ch: char) -> bool {
    let primary = crate::typography_language::canonical_dictionary_language(language.language());
    match primary {
        "pl" if matches!(language.script(), None | Some("Latn")) => matches!(
            ch,
            'a' | 'i' | 'o' | 'u' | 'w' | 'z' | 'A' | 'I' | 'O' | 'U' | 'W' | 'Z'
        ),
        "cs" | "sk" if matches!(language.script(), None | Some("Latn")) => {
            matches!(
                ch,
                'A' | 'I'
                    | 'K'
                    | 'O'
                    | 'S'
                    | 'U'
                    | 'V'
                    | 'Z'
                    | 'i'
                    | 'k'
                    | 'o'
                    | 's'
                    | 'u'
                    | 'v'
                    | 'z'
            )
        }
        "ru" if matches!(language.script(), None | Some("Cyrl")) => {
            matches!(
                ch,
                'А' | 'В'
                    | 'И'
                    | 'К'
                    | 'О'
                    | 'С'
                    | 'У'
                    | 'а'
                    | 'в'
                    | 'и'
                    | 'к'
                    | 'о'
                    | 'с'
                    | 'у'
            )
        }
        _ => false,
    }
}

/// Preserve CRE's one-letter preposition/conjunction classes through ordinary
/// spaces. CRE's callback rewrites the single-letter word as opening
/// punctuation, which prevents a break after it even when the next visible
/// character is punctuation or several collapsed spaces intervene.
fn one_letter_word_boundaries(
    text: &str,
    language_at: impl Fn(usize) -> Option<Language>,
    safe_at: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut result = Vec::new();
    let mut previous: Option<(usize, char)> = None;
    for (at, ch) in text.char_indices() {
        if let Some((previous_at, ' ')) = previous
            && let Some(language) = language_at(at)
            && is_one_letter_word_character(language, ch)
            && language_at(previous_at) == Some(language)
            && safe_at(previous_at)
            && safe_at(at)
        {
            let mut boundary = at + ch.len_utf8();
            let mut has_space = false;
            let mut valid = true;
            while text
                .get(boundary..)
                .is_some_and(|tail| tail.starts_with(' '))
            {
                if language_at(boundary) != Some(language) || !safe_at(boundary) {
                    valid = false;
                    break;
                }
                has_space = true;
                boundary += 1;
            }
            if valid
                && has_space
                && boundary < text.len()
                && language_at(boundary) == Some(language)
                && safe_at(boundary)
            {
                result.push(boundary);
                if result.len() > MAX_BOUNDARIES {
                    return Vec::new();
                }
            }
        }
        previous = Some((at, ch));
    }
    result
}

/// Identify soft wraps after a one-letter word and its collapsed ordinary
/// spaces. Keep source text intact and skip mixed-language or explicitly
/// tailored runs.
pub(super) fn suppressed(block: &LayoutBlock<'_>, styles: &[Style]) -> Vec<usize> {
    let language_at = |offset: usize| {
        let runs = &*block.styled_text;
        let index = runs.partition_point(|run| run.bytes.end <= offset);
        runs.get(index)
            .filter(|run| run.bytes.contains(&offset))
            .and_then(|run| run.language)
    };
    let safe_at = |offset: usize| {
        let runs = &*block.styled_text;
        let index = runs.partition_point(|run| run.bytes.end <= offset);
        runs.get(index)
            .filter(|run| run.bytes.contains(&offset))
            .and_then(|run| styles.get(run.element))
            .is_some_and(|style| {
                !style.inline_nowrap
                    && !style.preformatted_spaces
                    && style.word_break != WordBreak::BreakAll
                    && style.line_break != Some(LineBreak::Anywhere)
            })
    };
    let mut result = one_letter_word_boundaries(block.text, language_at, safe_at);
    result.extend(dash_boundaries(
        block.text,
        |offset| english_break_language(block, offset),
        |offset| break_style_is_safe(block, styles, offset),
    ));
    result.extend(french_spanish_boundaries(
        block.text,
        |offset| {
            let runs = &*block.styled_text;
            let index = runs.partition_point(|run| run.bytes.end <= offset);
            runs.get(index)
                .filter(|run| run.bytes.contains(&offset))
                .and_then(|run| run.language)
        },
        |offset| break_style_is_safe(block, styles, offset),
    ));
    result.extend(locale_quote_boundaries(
        block.text,
        |offset| {
            let runs = &*block.styled_text;
            let index = runs.partition_point(|run| run.bytes.end <= offset);
            runs.get(index)
                .filter(|run| run.bytes.contains(&offset))
                .and_then(|run| run.language)
        },
        |offset| break_style_is_safe(block, styles, offset),
    ));
    if result.len() > MAX_BOUNDARIES {
        return Vec::new();
    }
    result.sort_unstable();
    result.dedup();
    result
}

#[cfg(test)]
mod tests {
    use super::{
        Language, dash_boundaries, french_spanish_boundaries, locale_quote_boundaries,
        one_letter_word_boundaries, repeated_hyphen_offsets, uses_english_dash_tweaks,
    };

    fn boundaries(text: &str) -> Vec<usize> {
        dash_boundaries(text, |_| true, |_| true)
    }

    #[test]
    fn em_dash_stays_with_opening_or_closing_quote_when_word_is_on_one_side() {
        let after = "word “—word";
        let before = "word—” word";
        assert_eq!(
            boundaries(after),
            vec![after.find('—').unwrap() + '—'.len_utf8()]
        );
        assert_eq!(boundaries(before), vec![before.find('—').unwrap()]);
    }

    #[test]
    fn em_dash_with_spaces_stays_between_the_spaces() {
        let text = "word — word";
        let dash = text.find('—').unwrap();
        assert_eq!(boundaries(text), vec![dash, dash + '—'.len_utf8()]);
    }

    #[test]
    fn em_dash_between_words_remains_breakable_on_both_sides() {
        assert!(boundaries("word—word").is_empty());
    }

    #[test]
    fn all_cre_long_dash_forms_and_text_edges_are_handled() {
        for dash in ['—', '⸺', '⸻'] {
            let text = format!("{dash}word word{dash}");
            let first = text.find(dash).unwrap();
            let last = text.rfind(dash).unwrap();
            assert_eq!(boundaries(&text), vec![first + dash.len_utf8(), last]);
        }
    }

    #[test]
    fn explicit_line_break_override_disables_dash_tailoring() {
        let text = "word — word";
        let dash = text.find('—').unwrap();
        let breaks = dash_boundaries(text, |_| true, |at| at != dash);
        assert!(breaks.is_empty());
    }

    #[test]
    fn long_dash_tailoring_is_language_scoped() {
        let text = "word — word";
        let dash = text.find('—').unwrap();
        let english = dash_boundaries(text, |at| at == dash, |_| true);
        let non_english = dash_boundaries(text, |_| false, |_| true);
        assert_eq!(english.len(), 2);
        assert!(non_english.is_empty());
    }

    #[test]
    fn english_dash_callback_matches_cre_language_registration() {
        assert!(uses_english_dash_tweaks(Language::parse("en-US").unwrap()));
        assert!(uses_english_dash_tweaks(Language::parse("eng").unwrap()));
        assert!(!uses_english_dash_tweaks(Language::parse("fr-FR").unwrap()));
    }

    #[test]
    fn one_letter_prepositions_stay_with_following_punctuation_and_collapsed_spaces() {
        let polish = Language::parse("pl-PL").unwrap();
        let text = "x a  , dalej";
        let boundary = text.find(',').unwrap();
        assert_eq!(
            one_letter_word_boundaries(text, |_| Some(polish), |_| true),
            vec![boundary]
        );

        let czech = Language::parse("cs-CZ").unwrap();
        let text = "slovo k  ; text";
        let boundary = text.find(';').unwrap();
        assert_eq!(
            one_letter_word_boundaries(text, |_| Some(czech), |_| true),
            vec![boundary]
        );

        let russian = Language::parse("ru-RU").unwrap();
        let text = "дом и , затем";
        let boundary = text.find(',').unwrap();
        assert_eq!(
            one_letter_word_boundaries(text, |_| Some(russian), |_| true),
            vec![boundary]
        );
    }

    #[test]
    fn one_letter_preposition_tailoring_respects_language_and_style_boundaries() {
        let polish = Language::parse("pl-PL").unwrap();
        let english = Language::parse("en-US").unwrap();
        let text = "x a word";
        let boundary = text.find("word").unwrap();
        assert!(
            one_letter_word_boundaries(
                text,
                |offset| (offset < boundary).then_some(polish).or(Some(english)),
                |_| true,
            )
            .is_empty()
        );
        assert!(
            one_letter_word_boundaries(
                text,
                |_| Some(polish),
                |offset| offset != text.find(' ').unwrap() + 1,
            )
            .is_empty()
        );

        let script_variant = Language::parse("pl-Arab").unwrap();
        assert!(one_letter_word_boundaries(text, |_| Some(script_variant), |_| true).is_empty());
    }

    #[test]
    fn long_punctuation_runs_fail_open_without_unbounded_scanning() {
        let text = format!("{}—word", "“".repeat(300));
        assert!(boundaries(&text).is_empty());
    }

    fn locale_boundaries(text: &str, tag: &str) -> Vec<usize> {
        let language = Language::parse(tag).unwrap();
        french_spanish_boundaries(text, |_| Some(language), |_| true)
    }

    #[test]
    fn french_and_spanish_keep_open_and_close_quotes_with_their_text() {
        for language in ["fr-FR", "es-ES"] {
            let text = "« mot »";
            assert_eq!(
                locale_boundaries(text, language),
                vec![text.find("mot").unwrap(), text.rfind('»').unwrap()]
            );

            for (text, expected) in [("“mot”", vec![3, 6]), ("‹mot›", vec![3, 6])] {
                assert_eq!(locale_boundaries(text, language), expected);
            }
        }
        assert_eq!(locale_boundaries("‘mot’", "fr"), vec![3]);
        assert!(locale_boundaries("« mot »", "fr-Arab").is_empty());
    }

    fn cre_quote_boundaries(text: &str, tag: &str) -> Vec<usize> {
        let language = Language::parse(tag).unwrap();
        locale_quote_boundaries(text, |_| Some(language), |_| true)
    }

    #[test]
    fn german_russian_and_chinese_quotes_follow_pinned_cre_classes() {
        let german = "Wort ‘ Schluss “ Zitat";
        assert_eq!(
            cre_quote_boundaries(german, "de-DE"),
            vec![german.find('‘').unwrap(), german.find('“').unwrap()]
        );
        let german_glue = "Wort ’ danach";
        let glue = german_glue.find('’').unwrap();
        assert_eq!(
            cre_quote_boundaries(german_glue, "de"),
            vec![glue, glue + '’'.len_utf8()]
        );

        let russian = "« слово »";
        assert_eq!(
            cre_quote_boundaries(russian, "ru-RU"),
            vec![russian.find("слово").unwrap(), russian.find('»').unwrap()]
        );

        let chinese = "“ 你好 ”";
        assert_eq!(
            cre_quote_boundaries(chinese, "zh-Hant"),
            vec![chinese.find("你好").unwrap(), chinese.find('”').unwrap()]
        );
        assert!(cre_quote_boundaries("« palabra »", "es").is_empty());
    }

    #[test]
    fn english_curly_quotes_follow_pinned_cre_classes() {
        for tag in ["en-US", "en-GB"] {
            let text = "“ word ”";
            assert_eq!(
                cre_quote_boundaries(text, tag),
                vec![text.find("word").unwrap(), text.rfind('”').unwrap()]
            );
        }

        // CRE only reclassifies the left single quote and right double quote
        // for English; the right single quote keeps its generic Unicode class.
        assert_eq!(cre_quote_boundaries("‘word’", "en"), vec![3]);
    }

    #[test]
    fn locale_quote_classes_preserve_forced_breaks_and_explicit_break_styles() {
        let text = "«\nслово»";
        assert!(!cre_quote_boundaries(text, "ru").contains(&text.find('\n').unwrap()));
        let text = "« слово »";
        let opening = text.find("слово").unwrap();
        assert!(cre_quote_boundaries(text, "ru").contains(&opening));
        assert!(
            !locale_quote_boundaries(
                text,
                |_| Some(Language::parse("ru").unwrap()),
                |at| at != opening,
            )
            .contains(&opening)
        );
    }

    #[test]
    fn french_and_spanish_treat_attached_long_dashes_as_alphabetic() {
        for language in ["fr", "es"] {
            let attached = "a—b";
            assert_eq!(locale_boundaries(attached, language), vec![1, "a—".len()]);
            assert!(locale_boundaries("a — b", language).is_empty());
        }
        assert!(locale_boundaries("a—b", "en").is_empty());
        assert!(locale_boundaries("a—b", "de").is_empty());
    }

    #[test]
    fn explicit_break_styles_disable_french_and_spanish_tailoring_at_affected_boundaries() {
        let text = "« mot »";
        let opening = text.find("mot").unwrap();
        let closing = text.rfind('»').unwrap();
        assert!(locale_boundaries(text, "fr").contains(&opening));
        let styled = french_spanish_boundaries(
            text,
            |_| Some(Language::parse("fr").unwrap()),
            |at| at != opening,
        );
        assert!(!styled.contains(&opening));
        assert!(styled.contains(&closing));
    }

    #[test]
    fn repeated_real_hyphens_follow_polish_portuguese_and_serbian_tags() {
        let text = "first-second";
        for tag in ["pl", "pt-BR", "sr-Cyrl"] {
            let language = Language::parse(tag).unwrap();
            assert_eq!(
                repeated_hyphen_offsets(text, |_| Some(language), |_| true),
                vec![text.find('-').unwrap()]
            );
            let text = "first‐second";
            assert_eq!(
                repeated_hyphen_offsets(text, |_| Some(language), |_| true),
                vec![text.find('‐').unwrap()]
            );
        }
        for tag in ["en", "fr", "ru"] {
            let language = Language::parse(tag).unwrap();
            assert!(repeated_hyphen_offsets(text, |_| Some(language), |_| true).is_empty());
        }
    }

    #[test]
    fn repeated_hyphens_skip_paragraph_ends_forced_breaks_and_override_styles() {
        let language = Language::parse("pl").unwrap();
        assert!(repeated_hyphen_offsets("ending-", |_| Some(language), |_| true).is_empty());
        assert!(repeated_hyphen_offsets("before-\nafter", |_| Some(language), |_| true).is_empty());
        let text = "first-second";
        let hyphen = text.find('-').unwrap();
        assert!(repeated_hyphen_offsets(text, |_| Some(language), |at| at != hyphen,).is_empty());
    }
}
