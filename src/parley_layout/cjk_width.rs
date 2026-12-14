//! Horizontal glyph advances used by KOReader's CJK width control.

use std::ops::Range;

use crate::source::StyledText;
use parley::Language;

pub(super) const FULLWIDTH_QUOTE_MIN_EM_PERCENT: u8 = 80;

type ShrinkLimit = (u8, u8, bool);
type ContextualWidthLimit = (
    Range<usize>,
    u8,
    u8,
    bool,
    Option<ShrinkLimit>,
    Option<ShrinkLimit>,
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CjkScheme {
    Default,
    Simplified,
    Traditional,
    Japanese,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
enum PunctuationClass {
    Other,
    Start,
    End,
    AmbiguousQuote,
    OpeningBracket,
    ClosingBracket,
    Dividing,
    Middle,
    FullStop,
    Comma,
    FullwidthSpace,
}

const DEFAULT_CJK_WIDTHS: [[i8; 11]; 11] = [
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
    [0; 11],
    [0; 11],
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
    [-4, 4, 0, 4, 4, 6, 6, 6, 6, 6, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
];

const SIMPLIFIED_CJK_WIDTHS: [[i8; 11]; 11] = [
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
    [0; 11],
    [0; 11],
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
    [-6, 4, 0, 4, 4, 6, 6, 6, 6, 6, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-6, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [-4, 0, 4, 4, 6, 4, 4, 4, 4, 4, -4],
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
];

const TRADITIONAL_CJK_WIDTHS: [[i8; 11]; 11] = [
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
    [0; 11],
    [0; 11],
    [-6, 0, -6, -6, -6, -6, -6, -6, -6, -6, -6],
    [-6, -4, 0, -4, -4, -6, -4, -4, -4, -4, -4],
    [-6, 0, -4, -4, -6, -4, -4, -4, -4, -4, -4],
    [-6, 0, -6, -6, -6, -6, -6, -6, -6, -6, -6],
    [-6, 0, -6, -6, -6, -6, -6, -6, -6, -6, -6],
    [-6, 0, -6, -6, -6, -6, -6, -6, -6, -6, -6],
    [-6, 0, -6, -6, -6, -6, -6, -6, -6, -6, -6],
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
];

const JAPANESE_CJK_WIDTHS: [[i8; 11]; 11] = [
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
    [0; 11],
    [0; 11],
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
    [-6, 4, 0, 4, 4, 6, -6, -6, 4, 4, -6],
    [-6, 0, -6, 4, 6, 4, -6, 4, 4, 4, -6],
    [-6, 0, -6, -6, -6, -6, -6, -6, -6, -6, -6],
    [-4, 0, -4, -4, -4, -4, -4, -4, -4, -4, -4],
    [-6, 0, -4, -6, -6, 4, -6, 4, 4, 4, -4],
    [-4, 0, -4, 0, 0, 4, -4, 4, 4, 4, -4],
    [8, 0, 8, 8, 8, 8, 8, 8, 8, 8, 8],
];

pub(super) fn grid(width: u32, em: f32, percent: u8) -> Option<(u32, u32, u32)> {
    let unit = (em.floor() as u32 * u32::from(percent) / 100).max(1);
    let aligned = width / unit * unit;
    (aligned > 0).then(|| ((width - aligned) / 2, aligned, unit))
}

pub(super) fn grid_indent(pixels: f32, column: u32, unit: u32) -> f32 {
    let pixels = pixels.round() as i32;
    let magnitude = pixels.unsigned_abs();
    let cells = magnitude / unit;
    let cells = if magnitude == 0 || magnitude % unit == 0 {
        cells
    } else if cells == 0 || column >= 8 * unit {
        cells + 1
    } else {
        cells
    };
    (cells * unit) as f32 * pixels.signum() as f32
}

/// CREngine's lStr_isCJK with its default inclusion of punctuation and fullwidth ASCII.
pub(super) fn eligible(ch: char) -> bool {
    matches!(ch as u32, 0x2e80..=0x9fff | 0xac00..=0xd7ff | 0xf900..=0xfaff |
        0xfe30..=0xfe4f | 0xff00..=0xffef | 0x1f200..=0x1f2ff | 0x20000..=0x3134f)
}

pub(super) fn character_ranges(text: &str) -> Vec<Range<usize>> {
    text.char_indices()
        .filter_map(|(start, ch)| eligible(ch).then_some(start..start + ch.len_utf8()))
        .collect()
}

/// Per-character width limits taken from CREngine's Simplified Chinese,
/// Traditional Chinese and Japanese adjustment tables. Positive table entries
/// are available immediately; negative entries wait until following content
/// needs the width. The line fitter still chooses the actual reduction.
pub(super) fn punctuation_adjustments(
    text: &str,
    publication_language: Option<Language>,
    runs: &[StyledText],
) -> Vec<(Range<usize>, u8, u8)> {
    punctuation_adjustments_with_protected(text, publication_language, runs, &[])
}

pub(super) fn punctuation_adjustments_with_protected(
    text: &str,
    publication_language: Option<Language>,
    runs: &[StyledText],
    protected: &[Range<usize>],
) -> Vec<(Range<usize>, u8, u8)> {
    punctuation_adjustments_with_curly_quotes(text, publication_language, runs, protected, &[])
        .into_iter()
        .filter_map(|(range, minimum, priority, _, _, _)| {
            let language = runs
                .iter()
                .find(|run| run.bytes.start <= range.start && range.end <= run.bytes.end)
                .and_then(|run| run.language)
                .or(publication_language);
            let terminal_close = scheme(language) == CjkScheme::Japanese
                && text
                    .get(range.clone())
                    .and_then(|value| value.chars().next())
                    .is_some_and(|ch| punctuation_class(ch) == PunctuationClass::ClosingBracket)
                && next_class(text, range.end, protected).is_none();
            // The basic helper reports the plain paragraph-fit value. The detailed
            // edge API retains CRE's wider source value and returns the narrower
            // physical line-end limit separately.
            let minimum = if terminal_close { 50 } else { minimum };
            (minimum < 100).then_some((range, minimum, priority))
        })
        .collect()
}

/// Punctuation shrink limits for paragraph context plus the two physical line
/// edges CRE reevaluates during line alignment. Opening brackets inspect the
/// previous character, so only their line-start context changes. Other
/// punctuation inspects the next character, so only its line-end context
/// changes.
pub(super) fn punctuation_adjustments_with_edge_context(
    text: &str,
    publication_language: Option<Language>,
    runs: &[StyledText],
    protected: &[Range<usize>],
) -> Vec<(Range<usize>, u8, u8, Option<(u8, u8)>, Option<(u8, u8)>)> {
    punctuation_adjustments_with_edge_modes(text, publication_language, runs, protected)
        .into_iter()
        .map(|(range, minimum, priority, _, line_start, line_end)| {
            (
                range,
                minimum,
                priority,
                line_start.map(|(minimum, priority, _)| (minimum, priority)),
                line_end.map(|(minimum, priority, _)| (minimum, priority)),
            )
        })
        .collect()
}

/// Punctuation width targets plus whether CRE applies each target before
/// line fitting or reserves it for overflow reduction. Positive CRE table
/// entries are immediate; negative entries are optional.
pub(super) fn punctuation_adjustments_with_edge_modes(
    text: &str,
    publication_language: Option<Language>,
    runs: &[StyledText],
    protected: &[Range<usize>],
) -> Vec<ContextualWidthLimit> {
    punctuation_adjustments_with_curly_quotes(text, publication_language, runs, protected, &[])
}

/// CRE only treats U+2018/U+2019/U+201C/U+201D as flexible CJK punctuation
/// when the selected font shapes them at least four-fifths of an em wide.
/// `fullwidth_curly_quotes` contains the source ranges that passed that shaped
/// glyph check; other punctuation continues to use the pinned class tables.
pub(super) fn punctuation_adjustments_with_curly_quotes(
    text: &str,
    publication_language: Option<Language>,
    runs: &[StyledText],
    protected: &[Range<usize>],
    fullwidth_curly_quotes: &[Range<usize>],
) -> Vec<ContextualWidthLimit> {
    let mut adjustments = Vec::new();
    for run in runs {
        let scheme = scheme(run.language.or(publication_language));
        let Some(source) = text.get(run.bytes.clone()) else {
            continue;
        };
        for (offset, ch) in source.char_indices() {
            if is_cjk_justification_cluster_extender(ch) {
                continue;
            }
            let start = run.bytes.start + offset;
            let end = start + ch.len_utf8();
            let range = start..end;
            let current = punctuation_target_class(ch, &range, fullwidth_curly_quotes);
            if !is_adjustable(current) {
                continue;
            }
            let is_opening = current == PunctuationClass::OpeningBracket;
            let neighbor = if is_opening {
                previous_class(text, start, protected).unwrap_or(PunctuationClass::Start)
            } else {
                next_class(text, end, protected).unwrap_or(PunctuationClass::End)
            };
            // The pinned Simplified table applies the wider opening-bracket
            // allowance to fullwidth brackets, but its curly quote glyphs
            // retain the default table's narrower fit.
            let width_scheme = if is_curly_quote(ch) && scheme == CjkScheme::Simplified {
                CjkScheme::Default
            } else {
                scheme
            };
            let (minimum_percent, priority, immediate) =
                shrink_limit(width_scheme, current, neighbor);
            let line_start =
                is_opening.then(|| shrink_limit(width_scheme, current, PunctuationClass::Start));
            let line_end = (!is_opening).then(|| japanese_line_end_shrink_limit(scheme, current));
            if minimum_percent < 100
                || line_start.is_some_and(|(minimum, _, _)| minimum < 100)
                || line_end.is_some_and(|(minimum, _, _)| minimum < 100)
            {
                adjustments.push((
                    start..end,
                    minimum_percent,
                    priority,
                    immediate,
                    line_start,
                    line_end,
                ));
            }
        }
    }
    adjustments.sort_unstable_by_key(|(range, _, _, _, _, _)| range.start);
    adjustments.dedup_by(|a, b| a.0 == b.0);
    adjustments
}

pub(super) fn curly_quote_ranges(text: &str) -> Vec<Range<usize>> {
    text.char_indices()
        .filter_map(|(start, ch)| is_curly_quote(ch).then_some(start..start + ch.len_utf8()))
        .collect()
}

pub(super) fn is_curly_quote(ch: char) -> bool {
    matches!(ch, '‘' | '’' | '“' | '”')
}

/// Source ranges that can receive the after-side of a CJK inter-character
/// justification gap. The preceding shaped cluster represents the pair's gap:
/// it is suppressed after opening punctuation and before flexible
/// non-opening punctuation.
pub(super) fn justification_candidates(
    text: &str,
    publication_language: Option<Language>,
    runs: &[StyledText],
    protected: &[Range<usize>],
) -> Vec<Range<usize>> {
    justification_candidates_with_curly_quotes(
        text,
        publication_language,
        runs,
        protected,
        &[],
        true,
    )
}

pub(super) fn justification_candidates_with_curly_quotes(
    text: &str,
    _publication_language: Option<Language>,
    runs: &[StyledText],
    protected: &[Range<usize>],
    fullwidth_curly_quotes: &[Range<usize>],
    flexible_cjk_width_enabled: bool,
) -> Vec<Range<usize>> {
    if !text.chars().any(eligible) {
        return Vec::new();
    }
    let grapheme_boundaries: Vec<_> = icu_segmenter::GraphemeClusterSegmenter::new()
        .segment_str(text)
        .collect();
    let line_boundaries: Vec<_> =
        icu_segmenter::LineSegmenter::new_for_non_complex_scripts(Default::default())
            .segment_str(text)
            .collect();
    let mut candidates = Vec::new();
    for run in runs {
        let Some(source) = text.get(run.bytes.clone()) else {
            continue;
        };
        for (offset, ch) in source.char_indices() {
            if is_cjk_justification_cluster_extender(ch) {
                continue;
            }
            let start = run.bytes.start + offset;
            let mut end = start + ch.len_utf8();
            // Parley reports shaped graphemes as one source range. Keep an
            // attached variation selector or Japanese combining dakuten in
            // that range so the after-gap is applied to the shaped glyph,
            // rather than looking for a one-code-point cluster that cannot
            // exist in the layout.
            while let Some(tail) = text[end..].chars().next() {
                if !is_cjk_justification_cluster_extender(tail) {
                    break;
                }
                end += tail.len_utf8();
            }
            let current_range = start..end;
            if !is_effective_cjk_justification_character(ch, &current_range, fullwidth_curly_quotes)
                || ch.is_whitespace()
            {
                continue;
            }
            if protected
                .iter()
                .any(|range| range.start < end && start < range.end)
            {
                continue;
            }

            // CRE also permits the before-side of a CJK opportunity when a
            // preceding non-CJK word can legally wrap here. Reuse ICU's line
            // boundary and grapheme map so the gap belongs to the final
            // shaped cluster of that word, not an arbitrary code point.
            if !flexible_cjk_width_enabled
                || !is_adjustable(punctuation_class(ch))
                || punctuation_class(ch) == PunctuationClass::OpeningBracket
            {
                if let Ok(boundary) = grapheme_boundaries.binary_search(&start)
                    && boundary > 0
                    && line_boundaries.binary_search(&start).is_ok()
                {
                    let previous_start = grapheme_boundaries[boundary - 1];
                    let previous_range = previous_start..start;
                    if let Some(previous) = text
                        .get(previous_range.clone())
                        .and_then(|cluster| cluster.chars().next_back())
                        && !previous.is_whitespace()
                        && !is_effective_cjk_justification_character(
                            previous,
                            &previous_range,
                            fullwidth_curly_quotes,
                        )
                        && !is_curly_quote(previous)
                        && punctuation_context_class(previous) != PunctuationClass::OpeningBracket
                        && !protected
                            .iter()
                            .any(|range| range.start < start && previous_start < range.end)
                    {
                        candidates.push(previous_start..start);
                    }
                }
            }
            let Some(next) = text.get(end..).and_then(|suffix| suffix.chars().next()) else {
                continue;
            };
            if next.is_whitespace() {
                continue;
            }
            let next_start = end;
            let mut next_end = end + next.len_utf8();
            while let Some(tail) = text[next_end..].chars().next() {
                if !is_cjk_justification_cluster_extender(tail) {
                    break;
                }
                next_end += tail.len_utf8();
            }
            let next_range = next_start..next_end;
            if protected
                .iter()
                .any(|range| range.start < next_end && end < range.end)
            {
                continue;
            }
            let current = punctuation_target_class(ch, &current_range, fullwidth_curly_quotes);
            let following = punctuation_target_class(next, &next_range, fullwidth_curly_quotes);
            let next_is_cjk =
                is_effective_cjk_justification_character(next, &next_range, fullwidth_curly_quotes);
            if flexible_cjk_width_enabled
                && (current == PunctuationClass::OpeningBracket
                    || (next_is_cjk
                        && is_adjustable(following)
                        && following != PunctuationClass::OpeningBracket))
            {
                continue;
            }
            candidates.push(start..end);
        }
    }
    candidates.sort_unstable_by_key(|range| range.start);
    candidates.dedup();
    candidates
}

/// CRE inserts a quarter-em gap at a CJK/non-CJK-script boundary when neither
/// side is punctuation, whitespace, or an inline object. The gap belongs to the
/// adjacent non-flexible CJK glyph and applies independently of paragraph
/// justification. `inline_boxes` are sorted source offsets for inline objects.
pub(super) fn inter_script_spacing(
    text: &str,
    byte_start: usize,
    source: &str,
    em: f32,
    protected: &[Range<usize>],
    inline_boxes: &[usize],
) -> (f32, f32) {
    let Some(end) = byte_start.checked_add(source.len()) else {
        return (0.0, 0.0);
    };
    if text.get(byte_start..end) != Some(source)
        || overlaps(protected, &(byte_start..end))
        || !em.is_finite()
        || em <= 0.0
    {
        return (0.0, 0.0);
    }

    let mut chars = source.chars();
    let Some(current) = chars.next() else {
        return (0.0, 0.0);
    };
    // A shaped atom may include a base with combining marks or variation
    // selectors, but do not assign one boundary gap to a multi-base ligature.
    if !eligible(current)
        || punctuation_class(current) != PunctuationClass::Other
        || !chars.all(is_cjk_justification_cluster_extender)
    {
        return (0.0, 0.0);
    }

    let spacing = (em / 4.0).floor().clamp(0.0, 24.0);
    if spacing == 0.0 {
        return (0.0, 0.0);
    }

    let previous = text.get(..byte_start).and_then(|prefix| {
        prefix.char_indices().next_back().map(|(offset, ch)| {
            let start = byte_start - prefix.len() + offset;
            (start..byte_start, ch)
        })
    });
    let next = text.get(end..).and_then(|suffix| {
        suffix
            .char_indices()
            .next()
            .map(|(offset, ch)| (end + offset..end + offset + ch.len_utf8(), ch))
    });

    let has_object = |offset: usize| inline_boxes.binary_search(&offset).is_ok();
    if has_object(byte_start) || has_object(end) {
        return (0.0, 0.0);
    }
    let before = previous
        .is_some_and(|(range, ch)| !overlaps(protected, &range) && is_plain_non_cjk_text(ch));
    let after =
        next.is_some_and(|(range, ch)| !overlaps(protected, &range) && is_plain_non_cjk_text(ch));

    (
        if before { spacing } else { 0.0 },
        if after { spacing } else { 0.0 },
    )
}

fn is_plain_non_cjk_text(ch: char) -> bool {
    !eligible(ch) && !ch.is_whitespace() && punctuation_context_class(ch) == PunctuationClass::Other
}

fn is_cjk_justification_cluster_extender(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3099..=0x309a | 0xfe00..=0xfe0f | 0xe0100..=0xe01ef
    )
}

fn is_cjk_justification_character(ch: char) -> bool {
    // Match CRE's lStr_isCJK set. Fullwidth curly quotes are admitted by
    // is_effective_cjk_justification_character only after the shaped-width
    // check; small-form and vertical presentation punctuation outside these
    // ranges do not create extra inter-character opportunities.
    eligible(ch)
}

fn scheme(language: Option<Language>) -> CjkScheme {
    let Some(language) = language else {
        return CjkScheme::Default;
    };
    match language.language() {
        "ja" => CjkScheme::Japanese,
        // CRE explicitly selects Traditional Chinese for Literary Chinese,
        // even when the tag has no `-Hant` script or region suffix.
        "lzh" => CjkScheme::Traditional,
        "zh" => {
            let tag = language.as_str().to_ascii_lowercase();
            let explicit_simplified = tag.contains("-hans");
            if tag.contains("-hant")
                || (!explicit_simplified
                    && ["-tw", "-hk", "-mo"]
                        .iter()
                        .any(|region| tag.contains(region)))
            {
                CjkScheme::Traditional
            } else {
                CjkScheme::Simplified
            }
        }
        "ko" => CjkScheme::Simplified,
        _ => CjkScheme::Default,
    }
}

fn is_adjustable(class: PunctuationClass) -> bool {
    !matches!(
        class,
        PunctuationClass::Other
            | PunctuationClass::Start
            | PunctuationClass::End
            | PunctuationClass::FullwidthSpace
    )
}

fn punctuation_class(ch: char) -> PunctuationClass {
    use PunctuationClass as C;
    match ch {
        // These categories mirror CREEngine's getCJKCharType exactly. Other
        // Unicode punctuation may still supply neighboring pair context, but
        // does not become a shrinkable CJK target without a pinned mapping.
        '、' | '，' => C::Comma,
        '。' | '．' => C::FullStop,
        '・' | '：' | '；' => C::Middle,
        '！' | '？' => C::Dividing,
        '〉' | '》' | '」' | '』' | '】' | '〕' | '〗' | '〙' | '〛' | '〞' | '〟' | '）'
        | '］' | '｝' | '｠' => C::ClosingBracket,
        '〈' | '《' | '「' | '『' | '【' | '〔' | '〖' | '〘' | '〚' | '〝' | '（' | '［'
        | '｛' | '｟' => C::OpeningBracket,
        '＂' | '＇' => C::AmbiguousQuote,
        '　' => C::FullwidthSpace,
        _ => C::Other,
    }
}

fn punctuation_target_class(
    ch: char,
    range: &Range<usize>,
    fullwidth_curly_quotes: &[Range<usize>],
) -> PunctuationClass {
    if is_curly_quote(ch) && contains_candidate_range(fullwidth_curly_quotes, range) {
        match ch {
            '‘' | '“' => PunctuationClass::OpeningBracket,
            '’' | '”' => PunctuationClass::ClosingBracket,
            _ => unreachable!("only curly quotes reach this branch"),
        }
    } else {
        punctuation_class(ch)
    }
}

fn is_effective_cjk_justification_character(
    ch: char,
    range: &Range<usize>,
    fullwidth_curly_quotes: &[Range<usize>],
) -> bool {
    if is_curly_quote(ch) {
        contains_candidate_range(fullwidth_curly_quotes, range)
    } else {
        is_cjk_justification_character(ch)
    }
}

fn contains_candidate_range(candidates: &[Range<usize>], target: &Range<usize>) -> bool {
    let index = candidates.partition_point(|candidate| candidate.end <= target.start);
    candidates
        .get(index)
        .is_some_and(|candidate| candidate.start == target.start && candidate.end <= target.end)
}

fn punctuation_context_class(ch: char) -> PunctuationClass {
    use PunctuationClass as C;
    use icu_properties::{CodePointMapData, props::GeneralCategory as Gc};

    let class = punctuation_class(ch);
    // CRE checks CJK membership before Unicode punctuation properties. A CJK
    // character outside its flexible-width target set is context class Other,
    // even when Unicode categorizes it as an opening or closing mark (for
    // example, vertical presentation forms U+FE41/U+FE42).
    if class != C::Other || eligible(ch) {
        return class;
    }
    match CodePointMapData::<Gc>::new().get(ch) {
        Gc::OpenPunctuation | Gc::InitialPunctuation => C::OpeningBracket,
        Gc::ClosePunctuation | Gc::FinalPunctuation => C::ClosingBracket,
        Gc::ConnectorPunctuation | Gc::DashPunctuation | Gc::OtherPunctuation => C::Comma,
        _ => C::Other,
    }
}

fn previous_class(
    text: &str,
    start: usize,
    protected: &[Range<usize>],
) -> Option<PunctuationClass> {
    text.get(..start)?
        .char_indices()
        .rev()
        .find_map(|(offset, ch)| {
            let range = offset..offset + ch.len_utf8();
            (!ignored_context(text, &range, protected)).then(|| punctuation_context_class(ch))
        })
}

fn next_class(text: &str, end: usize, protected: &[Range<usize>]) -> Option<PunctuationClass> {
    text.get(end..)?.char_indices().find_map(|(offset, ch)| {
        let start = end + offset;
        let range = start..start + ch.len_utf8();
        (!ignored_context(text, &range, protected)).then(|| punctuation_context_class(ch))
    })
}

fn ignored_context(text: &str, range: &Range<usize>, protected: &[Range<usize>]) -> bool {
    let Some(character) = text
        .get(range.clone())
        .and_then(|value| value.chars().next())
    else {
        return false;
    };
    let codepoint = character as u32;
    if (codepoint <= 0x001f && !matches!(character, '\t' | '\n' | '\r'))
        || (0x007f..=0x009f).contains(&codepoint)
        || (0x202a..=0x202e).contains(&codepoint)
        || (0x2066..=0x2069).contains(&codepoint)
    {
        return true;
    }
    if character != ' ' || overlaps(protected, range) {
        return false;
    }

    // CRE only skips spaces it marked collapsed. It retains the first space
    // between words, NBSP and ideographic space, while skipping repeated and
    // trailing U+0020 characters in non-preformatted text.
    let mut cursor = range.end;
    while text
        .get(cursor..)
        .is_some_and(|suffix| suffix.starts_with(' '))
    {
        let next = cursor + 1;
        if overlaps(protected, &(cursor..next)) {
            break;
        }
        cursor = next;
    }
    let tail = text.get(cursor..).unwrap_or_default();
    let trailing = tail.is_empty() || tail.starts_with('\n') || tail.starts_with('\r');
    if trailing {
        return true;
    }

    text.get(..range.start)
        .and_then(|prefix| prefix.char_indices().next_back())
        .is_some_and(|(previous_start, previous)| {
            if previous != ' ' {
                return false;
            }
            !overlaps(protected, &(previous_start..range.start))
        })
}

fn overlaps(ranges: &[Range<usize>], target: &Range<usize>) -> bool {
    ranges
        .iter()
        .any(|range| range.start < target.end && target.start < range.end)
}

fn adjustment(scheme: CjkScheme, current: PunctuationClass, neighbor: PunctuationClass) -> i8 {
    let table = match scheme {
        CjkScheme::Default => &DEFAULT_CJK_WIDTHS,
        CjkScheme::Simplified => &SIMPLIFIED_CJK_WIDTHS,
        CjkScheme::Traditional => &TRADITIONAL_CJK_WIDTHS,
        CjkScheme::Japanese => &JAPANESE_CJK_WIDTHS,
    };
    let current = current as usize;
    let neighbor = neighbor as usize;
    // CREngine evaluates opening brackets against their preceding character;
    // other adjustable punctuation is evaluated against the following one.
    if current == PunctuationClass::OpeningBracket as usize {
        table[current][neighbor]
    } else {
        table[current][neighbor]
    }
}

fn shrink_limit(
    scheme: CjkScheme,
    current: PunctuationClass,
    neighbor: PunctuationClass,
) -> ShrinkLimit {
    let width_eighths = adjustment(scheme, current, neighbor);
    if width_eighths == 0 || width_eighths.abs() == 8 {
        return (100, 0, false);
    }
    let minimum_percent = (u16::from(width_eighths.unsigned_abs()) * 100 / 8).min(100) as u8;
    let priority = u8::from(width_eighths < 0);
    (minimum_percent, priority, width_eighths > 0)
}

/// CRE pre-shrinks an overflowing Japanese line's terminal flexible glyph to
/// its full line-end minimum before proportionally condensing the remaining
/// spaces and punctuation. Mark that optional terminal budget for the line
/// allocator; the other schemes keep the shared proportional path.
fn japanese_line_end_shrink_limit(scheme: CjkScheme, current: PunctuationClass) -> ShrinkLimit {
    if scheme == CjkScheme::Japanese && current == PunctuationClass::ClosingBracket {
        return (50, 0, false);
    }
    let (minimum, priority, immediate) = shrink_limit(scheme, current, PunctuationClass::End);
    if scheme == CjkScheme::Japanese && minimum < 100 && !immediate {
        (minimum, 0, false)
    } else {
        (minimum, priority, immediate)
    }
}

pub(super) fn policy(
    text: &str,
    percent: u8,
) -> Option<impl Fn(&str, f32, f32) -> u16 + Send + Sync + 'static> {
    (percent > 100 && text.chars().any(eligible))
        .then(|| move |source: &str, advance, em| extra(source, advance, em, percent))
}

pub(super) fn extra(source: &str, advance: f32, em: f32, percent: u8) -> u16 {
    let Some(first) = source.chars().next() else {
        return 0;
    };
    let wide_quote = matches!(first, '‘' | '’' | '“' | '”') && advance >= 0.8 * em;
    if !eligible(first) && !wide_quote {
        return 0;
    }
    // CREngine measures in integer pixels, then rounds the increase down.
    (advance.round() * f32::from(percent - 100) / 100.0).floor() as u16
}
