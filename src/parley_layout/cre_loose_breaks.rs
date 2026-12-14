//! Source-preserving CREngine line-break substitutions for CJK text.

use crate::book_style::Style;
use crate::flow_view::LayoutBlock;
use icu_properties::props::LineBreak as LineBreakClass;
use icu_properties::{CodePointMapData, CodePointMapDataBorrowed, props::EastAsianWidth};
use parley::{Language, LineBreak, WordBreak};

const MAX_SUBSTITUTIONS: usize = 4096;

fn keep_all_rewrites(class: LineBreakClass) -> bool {
    matches!(
        class,
        LineBreakClass::Ambiguous
            | LineBreakClass::Alphabetic
            | LineBreakClass::Ideographic
            | LineBreakClass::Numeric
            | LineBreakClass::Hyphen
            | LineBreakClass::H2
            | LineBreakClass::H3
            | LineBreakClass::JL
            | LineBreakClass::JV
            | LineBreakClass::JT
            | LineBreakClass::ConditionalJapaneseStarter
    )
}

fn break_all_rewrites(class: LineBreakClass) -> bool {
    matches!(
        class,
        LineBreakClass::Ambiguous
            | LineBreakClass::Alphabetic
            | LineBreakClass::Numeric
            | LineBreakClass::ComplexContext
    )
}

fn strict_nonstarter_rewrite(
    line_break: Option<LineBreak>,
    word_break: WordBreak,
    class: LineBreakClass,
) -> bool {
    line_break == Some(LineBreak::Strict)
        && class == LineBreakClass::ConditionalJapaneseStarter
        // CRE handles `word-break: keep-all` first, mapping CJ to AL before it
        // considers the strict line-break rule.
        && !(word_break == WordBreak::KeepAll && keep_all_rewrites(class))
}

fn is_japanese_or_chinese(language: Option<Language>) -> bool {
    language.is_some_and(|language| matches!(language.language(), "ja" | "zh"))
}

fn is_cre_opportunity(
    previous: char,
    current: char,
    previous_word_break: WordBreak,
    word_break: WordBreak,
    line_break: LineBreak,
    ja_zh: bool,
    line_classes: CodePointMapDataBorrowed<'static, LineBreakClass>,
    east_asian_width: CodePointMapDataBorrowed<'static, EastAsianWidth>,
) -> bool {
    let current_class = line_classes.get(current);

    // CRE applies `word-break: keep-all` before its loose line-break rules.
    if word_break == WordBreak::KeepAll && keep_all_rewrites(current_class) {
        return false;
    }

    let previous_class = line_classes.get(previous);
    let previous_class =
        if previous_word_break == WordBreak::KeepAll && keep_all_rewrites(previous_class) {
            LineBreakClass::Alphabetic
        } else if previous_word_break == WordBreak::BreakAll && break_all_rewrites(previous_class) {
            LineBreakClass::Ideographic
        } else {
            previous_class
        };

    // CRE allows this CJK double-hyphen character as a line starter for
    // Japanese and Chinese under normal and loose line breaking. Unicode's
    // default class treats it as a non-starter, so expose the boundary only
    // in the analysis shadow, leaving the publication text and offsets intact.
    if ja_zh && matches!(line_break, LineBreak::Normal | LineBreak::Loose) && current == '\u{30a0}'
    {
        return true;
    }

    if line_break != LineBreak::Loose {
        return false;
    }

    if matches!(current, '\u{2010}' | '\u{2013}') && previous_class == LineBreakClass::Ideographic {
        return true;
    }

    if matches!(
        current,
        '\u{3005}' | '\u{303b}' | '\u{309d}' | '\u{309e}' | '\u{30fd}' | '\u{30fe}'
    ) || current_class == LineBreakClass::Inseparable
    {
        return true;
    }

    if !ja_zh {
        return false;
    }

    if matches!(
        current,
        '\u{30fb}'
            | '\u{ff1a}'
            | '\u{ff1b}'
            | '\u{ff65}'
            | '\u{203c}'
            | '\u{2047}'
            | '\u{2048}'
            | '\u{2049}'
            | '\u{ff01}'
            | '\u{ff1f}'
    ) {
        return true;
    }

    let fullwidth_or_wide = matches!(
        east_asian_width.get(current),
        EastAsianWidth::Fullwidth | EastAsianWidth::Wide
    );
    fullwidth_or_wide
        && matches!(
            current_class,
            LineBreakClass::PostfixNumeric | LineBreakClass::PrefixNumeric
        )
}

/// Build CREngine-compatible substitutions for explicit CSS line-break modes.
/// The analysis shadow changes only line fitting; source text and UTF-8 offsets stay unchanged.
pub(super) fn substitutions(
    block: &LayoutBlock<'_>,
    styles: &[Style],
    base: &Style,
) -> Vec<(usize, char)> {
    if block.text.len() > super::MAX_TEXT_BYTES {
        return Vec::new();
    }
    let runs = &*block.styled_text;
    let has_loose_run = (base.line_break == Some(LineBreak::Loose)
        && !base.inline_nowrap
        && !base.preformatted_spaces)
        || runs.iter().any(|run| {
            styles.get(run.element).is_some_and(|style| {
                style.line_break == Some(LineBreak::Loose)
                    && !style.inline_nowrap
                    && !style.preformatted_spaces
            })
        });
    let has_normal_cjk_run = (base.line_break == Some(LineBreak::Normal)
        && !base.inline_nowrap
        && !base.preformatted_spaces
        && is_japanese_or_chinese(block.language))
        || runs.iter().any(|run| {
            styles.get(run.element).is_some_and(|style| {
                style.line_break == Some(LineBreak::Normal)
                    && !style.inline_nowrap
                    && !style.preformatted_spaces
                    && is_japanese_or_chinese(run.language.or(block.language))
            })
        });
    let has_strict_run = (base.line_break == Some(LineBreak::Strict)
        && !base.inline_nowrap
        && !base.preformatted_spaces)
        || runs.iter().any(|run| {
            styles.get(run.element).is_some_and(|style| {
                style.line_break == Some(LineBreak::Strict)
                    && !style.inline_nowrap
                    && !style.preformatted_spaces
            })
        });
    if !has_loose_run
        && !(has_normal_cjk_run && block.text.chars().any(|ch| ch == '\u{30a0}'))
        && !has_strict_run
    {
        return Vec::new();
    }

    let line_classes = CodePointMapData::<LineBreakClass>::new();
    let east_asian_width = CodePointMapData::<EastAsianWidth>::new();
    let mut boundaries = Vec::new();
    let mut previous: Option<(char, WordBreak)> = None;
    let mut run_index = 0;

    for (offset, current) in block.text.char_indices() {
        while runs
            .get(run_index)
            .is_some_and(|run| run.bytes.end <= offset)
        {
            run_index += 1;
        }
        let run = runs
            .get(run_index)
            .filter(|run| run.bytes.contains(&offset));
        let style = run.and_then(|run| styles.get(run.element)).unwrap_or(base);

        let language = run.and_then(|run| run.language).or(block.language);
        let line_break = style.line_break;
        if !style.inline_nowrap
            && !style.preformatted_spaces
            && strict_nonstarter_rewrite(line_break, style.word_break, line_classes.get(current))
        {
            // UAX #14 normally permits a break before CJ. CRE's strict mode
            // treats it as NS instead, preventing a line from starting with
            // Japanese small kana or the prolonged sound mark. This character
            // is only in Parley's analysis shadow; source text and offsets stay
            // unchanged.
            boundaries.push((offset, '\u{2047}'));
            if boundaries.len() > MAX_SUBSTITUTIONS {
                return Vec::new();
            }
        }
        let has_cjk_double_hyphen = line_break == Some(LineBreak::Normal)
            && is_japanese_or_chinese(language)
            && current == '\u{30a0}';
        if (line_break == Some(LineBreak::Loose) || has_cjk_double_hyphen)
            && !style.inline_nowrap
            && !style.preformatted_spaces
            && let Some((previous_char, previous_word_break)) = previous
        {
            let line_break = line_break.expect("matched a CRE line-break mode");
            let ja_zh = is_japanese_or_chinese(language);
            if is_cre_opportunity(
                previous_char,
                current,
                previous_word_break,
                style.word_break,
                line_break,
                ja_zh,
                line_classes,
                east_asian_width,
            ) {
                boundaries.push((offset, '\u{5000}'));
                if boundaries.len() > MAX_SUBSTITUTIONS {
                    return Vec::new();
                }
            }
        }

        previous = Some((current, style.word_break));
    }

    boundaries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allows(
        previous: char,
        current: char,
        word_break: WordBreak,
        line_break: LineBreak,
        language: &str,
    ) -> bool {
        let line_classes = CodePointMapData::<LineBreakClass>::new();
        let east_asian_width = CodePointMapData::<EastAsianWidth>::new();
        let language = Language::parse(language).unwrap();
        is_cre_opportunity(
            previous,
            current,
            word_break,
            word_break,
            line_break,
            matches!(language.language(), "ja" | "zh"),
            line_classes,
            east_asian_width,
        )
    }

    #[test]
    fn explicit_loose_mode_adds_cre_iteration_mark_and_inseparable_breaks() {
        assert!(allows(
            '文',
            '\u{3005}',
            WordBreak::Normal,
            LineBreak::Loose,
            "ja"
        ));
        assert!(allows(
            '文',
            '\u{2026}',
            WordBreak::Normal,
            LineBreak::Loose,
            "en"
        ));
        // CRE permits iteration-mark and inseparable-character breaks under
        // explicit loose mode regardless of the publication's language tag.
        assert!(allows(
            '文',
            '\u{3005}',
            WordBreak::Normal,
            LineBreak::Loose,
            "en"
        ));
    }

    #[test]
    fn explicit_loose_mode_adds_japanese_and_chinese_punctuation_breaks() {
        assert!(allows(
            '文',
            '\u{30fb}',
            WordBreak::Normal,
            LineBreak::Loose,
            "ja"
        ));
        assert!(allows(
            '文',
            '\u{ff01}',
            WordBreak::Normal,
            LineBreak::Loose,
            "zh-Hant"
        ));
        assert!(!allows(
            '文',
            '\u{30fb}',
            WordBreak::Normal,
            LineBreak::Loose,
            "en"
        ));
    }

    #[test]
    fn normal_and_loose_cjk_modes_allow_breaks_before_double_hyphen() {
        for mode in [LineBreak::Normal, LineBreak::Loose] {
            assert!(allows('文', '\u{30a0}', WordBreak::Normal, mode, "ja"));
            assert!(allows('文', '\u{30a0}', WordBreak::Normal, mode, "zh-Hant"));
        }
        assert!(!allows(
            '文',
            '\u{30a0}',
            WordBreak::Normal,
            LineBreak::Strict,
            "ja"
        ));
        assert!(!allows(
            '文',
            '\u{30a0}',
            WordBreak::Normal,
            LineBreak::Normal,
            "en"
        ));
    }

    #[test]
    fn normal_mode_keeps_loose_only_exceptions_disabled() {
        assert!(!allows(
            '文',
            '\u{3005}',
            WordBreak::Normal,
            LineBreak::Normal,
            "ja"
        ));
        assert!(!allows(
            '文',
            '\u{30fb}',
            WordBreak::Normal,
            LineBreak::Normal,
            "ja"
        ));
        assert!(!allows(
            '文',
            '\u{30a0}',
            WordBreak::Normal,
            LineBreak::Normal,
            "en"
        ));
    }

    #[test]
    fn explicit_loose_mode_respects_word_break_class_rewrites() {
        assert!(allows(
            '文',
            '\u{2010}',
            WordBreak::Normal,
            LineBreak::Loose,
            "ja"
        ));
        assert!(allows(
            'a',
            '\u{2010}',
            WordBreak::BreakAll,
            LineBreak::Loose,
            "ja"
        ));
        assert!(!allows(
            'a',
            '\u{2010}',
            WordBreak::Normal,
            LineBreak::Loose,
            "ja"
        ));
        assert!(!allows(
            '文',
            '\u{2010}',
            WordBreak::KeepAll,
            LineBreak::Loose,
            "ja"
        ));
    }

    #[test]
    fn strict_mode_rewrites_conditional_japanese_starters_as_nonstarters() {
        let class = CodePointMapData::<LineBreakClass>::new();
        for character in ['ぁ', 'っ', 'ゃ', 'ヶ', 'ー'] {
            assert!(strict_nonstarter_rewrite(
                Some(LineBreak::Strict),
                WordBreak::Normal,
                class.get(character),
            ));
        }
        assert!(!strict_nonstarter_rewrite(
            Some(LineBreak::Normal),
            WordBreak::Normal,
            class.get('ぁ'),
        ));
        assert!(!strict_nonstarter_rewrite(
            Some(LineBreak::Loose),
            WordBreak::Normal,
            class.get('ー'),
        ));
        assert!(!strict_nonstarter_rewrite(
            Some(LineBreak::Strict),
            WordBreak::KeepAll,
            class.get('ぁ'),
        ));
        assert!(strict_nonstarter_rewrite(
            Some(LineBreak::Strict),
            WordBreak::BreakAll,
            class.get('ぁ'),
        ));
        assert!(!strict_nonstarter_rewrite(
            Some(LineBreak::Strict),
            WordBreak::Normal,
            class.get('文'),
        ));
    }

    #[test]
    fn strict_mode_substitutions_preserve_the_publication_source() {
        let source =
            crate::source::Source::parse("<html><body><p>漢ぁっーかな、文。</p></body></html>")
                .unwrap();
        let block = &source.blocks[0];
        let layout_block = LayoutBlock::identity(block);
        let mut base = Style::default();
        base.line_break = Some(LineBreak::Strict);

        let substitutions = substitutions(&layout_block, &[], &base);
        let classes = CodePointMapData::<LineBreakClass>::new();
        let expected = block
            .text
            .char_indices()
            .filter(|(_, character)| {
                classes.get(*character) == LineBreakClass::ConditionalJapaneseStarter
            })
            .map(|(offset, _)| (offset, '\u{2047}'))
            .collect::<Vec<_>>();

        assert!(!expected.is_empty());
        assert_eq!(substitutions, expected);
        assert_eq!(block.text, "漢ぁっーかな、文。");
    }
}
