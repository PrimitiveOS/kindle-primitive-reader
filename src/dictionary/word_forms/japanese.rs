//! Independently authored, dictionary-validated Japanese morphology.
//!
//! These are productive conjugation facts, not a port of KOReader/Yomichan's
//! licensed rule tables. Ambiguous bases have equal cost. A real installed
//! dictionary, never this module, decides which candidates have definitions.
use std::collections::{HashSet, VecDeque};

pub(super) const MAX_CANDIDATES: usize = 128;
const MAX_TEXT_VARIANTS: usize = 32;
// Compound auxiliaries can wrap an already inflected V1 (for example,
// polite compound V2 + `V1-causative + te-shimau`). Six bounded reductions
// cover representative documented stacks while MAX_CANDIDATES caps breadth.
const MAX_DEPTH: usize = 6;

// Productive te/de auxiliaries can be removed before reducing the underlying
// verb form. Keep this list limited to common inflections; a dictionary still
// decides whether the resulting lexical form exists.
const TE_DE_AUXILIARIES: &[&str] = &[
    "くださいませんでした",
    "くださいません",
    "くださいましたら",
    "くださいました",
    "くださいませんか",
    "くださいます",
    "くださいますか",
    "くださった",
    "くださって",
    "くださる",
    "ください",
    "下さいませんでした",
    "下さいません",
    "下さいませんか",
    "下さいました",
    "下さいましたら",
    "下さい",
    "下さいます",
    "下さいますか",
    "下さった",
    "下さって",
    "下さる",
    "いただけませんでした",
    "いただけませんでしたか",
    "いただけません",
    "いただけませんか",
    "いただけましたら",
    "いただけました",
    "いただけましたか",
    "いただけます",
    "いただけますか",
    "いただけない",
    "いただけなかった",
    "いただければ",
    "いただけた",
    "いただきませんでした",
    "いただきません",
    "いただきましたら",
    "いただきました",
    "いただいて",
    "いただいた",
    "いただく",
    "頂けませんでした",
    "頂けませんでしたか",
    "頂けません",
    "頂けませんか",
    "頂けましたら",
    "頂けました",
    "頂けましたか",
    "頂けます",
    "頂けますか",
    "頂けない",
    "頂けなかった",
    "頂ければ",
    "頂けた",
    "頂きませんでした",
    "頂きません",
    "頂きましたら",
    "頂きました",
    "頂いて",
    "頂いた",
    "頂く",
    "もらえませんでした",
    "もらえませんでしたか",
    "もらえません",
    "もらえませんか",
    "もらえました",
    "もらえましたか",
    "もらえます",
    "もらえますか",
    "もらえなかった",
    "もらえない",
    "もらえれば",
    "もらえた",
    "もらいませんでした",
    "もらいません",
    "もらいました",
    "もらいます",
    "もらわなかった",
    "もらわない",
    "もらって",
    "もらった",
    "もらう",
    "貰えませんでした",
    "貰えませんでしたか",
    "貰えません",
    "貰えませんか",
    "貰えました",
    "貰えましたか",
    "貰えます",
    "貰えますか",
    "貰えなかった",
    "貰えない",
    "貰えれば",
    "貰えた",
    "貰いませんでした",
    "貰いません",
    "貰いました",
    "貰います",
    "貰わなかった",
    "貰わない",
    "貰って",
    "貰った",
    "貰う",
    "くれませんでした",
    "くれませんでしたか",
    "くれません",
    "くれませんか",
    "くれました",
    "くれましたか",
    "くれます",
    "くれますか",
    "くれなかった",
    "くれない",
    "くれれば",
    "くれて",
    "くれた",
    "くれる",
    "あげませんでした",
    "あげません",
    "あげました",
    "あげます",
    "あげなかった",
    "あげない",
    "あげれば",
    "あげて",
    "あげた",
    "あげる",
    "やりませんでした",
    "やりません",
    "やりました",
    "やります",
    "やらなかった",
    "やらない",
    "やれば",
    "やって",
    "やった",
    "やる",
    "みませんでした",
    "みません",
    "みたくなかった",
    "みたくない",
    "みたかった",
    "みたい",
    "みれば",
    "みよう",
    "みろ",
    "みました",
    "みます",
    "みなかった",
    "みない",
    "みて",
    "みた",
    "みる",
    "見ませんでした",
    "見ません",
    "見たくなかった",
    "見たくない",
    "見たかった",
    "見たい",
    "見れば",
    "見よう",
    "見ろ",
    "見ました",
    "見ます",
    "見なかった",
    "見ない",
    "見て",
    "見た",
    "見る",
    "いきませんでした",
    "いきません",
    "いきました",
    "いきます",
    "いかなかった",
    "いかない",
    "いけば",
    "いって",
    "いった",
    "いく",
    "きませんでした",
    "きません",
    "きました",
    "きます",
    "こなかった",
    "こない",
    "くれば",
    "きて",
    "きた",
    "くる",
    "おりませんでした",
    "おりません",
    "おりました",
    "おります",
    "おらなかった",
    "おらない",
    "おれば",
    "おって",
    "おった",
    "おる",
    "おきませんでした",
    "おきません",
    "おきましょう",
    "おきました",
    "おきます",
    "おきたくなかった",
    "おきたくない",
    "おきたかった",
    "おきたい",
    "おかなかった",
    "おかない",
    "おけば",
    "おこう",
    "おいて",
    "おいた",
    "おく",
    "しまいたくなかった",
    "しまいたくない",
    "しまいたかった",
    "しまいたい",
    "しまいませんでした",
    "しまいません",
    "しまいました",
    "しまいます",
    "しまわなかった",
    "しまわない",
    "しまえば",
    "しまって",
    "しまった",
    "しまう",
];

// `V-てほしい` / `V-でほしい` expresses that the speaker wants someone
// else to perform the action. Its tail inflects as an i-adjective. The shared
// reducer below accepts these endings only when the retained text ends in て
// or で, then ordinary verb morphology proposes the headword.
const TE_HOSHII_ENDINGS: &[&str] = &[
    "ほしくありませんでした",
    "欲しくありませんでした",
    "ほしくなかったんですが",
    "欲しくなかったんですが",
    "ほしくなかったです",
    "欲しくなかったです",
    "ほしくありません",
    "欲しくありません",
    "ほしくなければ",
    "欲しくなければ",
    "ほしくないです",
    "欲しくないです",
    "ほしかったです",
    "欲しかったです",
    "ほしいんですけれど",
    "欲しいんですけれど",
    "ほしいんですけど",
    "欲しいんですけど",
    "ほしいんですが",
    "欲しいんですが",
    "ほしいんですよ",
    "欲しいんですよ",
    "ほしいのですが",
    "欲しいのですが",
    "ほしくなかった",
    "欲しくなかった",
    "ほしくない",
    "欲しくない",
    "ほしかった",
    "欲しかった",
    "ほしくて",
    "欲しくて",
    "ほしければ",
    "欲しければ",
    "ほしいです",
    "欲しいです",
    "ほしい",
    "欲しい",
];

// `V-てある` / `V-である` describes an intentionally prepared or resulting
// state. Keep this separate from `ている`: the constructions carry different
// meanings even though both reduce to the preceding te/de form for lookup.
const TE_ARU_ENDINGS: &[&str] = &[
    "ありませんでした",
    "ありましたら",
    "ありません",
    "ありました",
    "あります",
    "ありまして",
    "あったのですが",
    "あったんですが",
    "あったのです",
    "あったんです",
    "あった",
    "あって",
    "あるのですが",
    "あるんですが",
    "あるのです",
    "あるんです",
    "あれば",
    "ある",
];

// Common inflections of the progressive/resultative `Vて/でいる` auxiliary.
// The reducer below first restores the preceding te/de form, then delegates
// its lexical verb to the ordinary bounded conjugation rules.
const TE_IRU_ENDINGS: &[&str] = &[
    "いませんでした",
    "いませんでしたら",
    "いません",
    "いましたら",
    "いました",
    "います",
    "いれば",
    "いないです",
    "いなかったです",
    "いなかった",
    "いなくて",
    "いなければ",
    "いないで",
    "いない",
    "いて",
    "いた",
    "いる",
];

// `て/でおる` is a common humble or literary counterpart of `て/でいる`.
const TE_ORU_ENDINGS: &[&str] = &[
    "おりませんでした",
    "おりません",
    "おりましたら",
    "おりました",
    "おります",
    "おれば",
    "おらなかった",
    "おらない",
    "おって",
    "おった",
    "おる",
];

// Common spoken contractions of `て/でいる`, where the initial `い` is
// dropped. Keep this list separate from the full auxiliary forms above so
// each contraction remains an explicit, bounded lookup rule.
const TE_IRU_CONTRACTED_ENDINGS: &[&str] = &[
    "ませんでした",
    "ません",
    "ましたら",
    "ました",
    "ます",
    "なかったです",
    "なかった",
    "ないです",
    "なくて",
    "なければ",
    "ないで",
    "ないんです",
    "ないんだ",
    "ないの",
    "ない",
    "れば",
    "たんです",
    "たんだ",
    "たら",
    "た",
    "るんです",
    "るんだ",
    "るの",
    "る",
];

/// Apply the same bounded kana-conversion combinations as the Japanese
/// dictionary workflow. These spellings are lookup candidates only; source
/// text and selection anchors remain untouched.
pub(super) fn text_conversion_variants(
    text: &str,
    settings: super::JapaneseTextConversions,
) -> Vec<String> {
    use super::JapaneseTextConversion as Conversion;

    let mut variants = vec![text.to_owned()];
    for conversion in [
        Conversion::HalfwidthToFullwidth,
        Conversion::HiraganaToKatakana,
        Conversion::KatakanaToHiragana,
        Conversion::CollapseEmphatic,
    ] {
        if !settings.enabled(conversion) {
            continue;
        }
        let prior = variants.clone();
        for variant in prior {
            let converted = match conversion {
                Conversion::HalfwidthToFullwidth => vec![halfwidth_to_fullwidth(&variant)],
                Conversion::HiraganaToKatakana => vec![hiragana_to_katakana(&variant)],
                Conversion::KatakanaToHiragana => vec![katakana_to_hiragana(&variant)],
                Conversion::CollapseEmphatic => collapse_emphatic(&variant),
            };
            for candidate in converted {
                if !candidate.is_empty()
                    && candidate.len() <= super::super::MAX_WORD_BYTES
                    && !variants.contains(&candidate)
                    && variants.len() < MAX_TEXT_VARIANTS
                {
                    variants.push(candidate);
                }
            }
        }
    }
    variants
}

pub(super) fn compatibility_normalize(text: &str, halfwidth_to_fullwidth: bool) -> String {
    let normalizer = icu_normalizer::ComposingNormalizer::new_nfkc();
    if halfwidth_to_fullwidth {
        return normalizer.normalize(text).into_owned();
    }

    // Preserve half-width kana when that Japanese conversion is disabled,
    // while keeping Reader's independent compatibility normalization for all
    // other text.
    let mut output = String::with_capacity(text.len());
    let mut run = String::new();
    let flush = |run: &mut String, output: &mut String| {
        if !run.is_empty() {
            output.push_str(&normalizer.normalize(run).to_string());
            run.clear();
        }
    };
    for ch in text.chars() {
        if matches!(ch, '\u{ff66}'..='\u{ff9f}') {
            flush(&mut run, &mut output);
            output.push(ch);
        } else {
            run.push(ch);
        }
    }
    flush(&mut run, &mut output);
    output
}

fn halfwidth_to_fullwidth(text: &str) -> String {
    let chars: Vec<_> = text.chars().collect();
    let mut output = String::with_capacity(text.len());
    let normalizer = icu_normalizer::ComposingNormalizer::new_nfkc();
    let mut index = 0;
    while index < chars.len() {
        if matches!(chars[index], '\u{ff66}'..='\u{ff9d}') {
            let mut pair = chars[index].to_string();
            if chars
                .get(index + 1)
                .is_some_and(|mark| matches!(mark, '\u{ff9e}' | '\u{ff9f}'))
            {
                pair.push(chars[index + 1]);
                index += 1;
            }
            output.push_str(&normalizer.normalize(&pair).to_string());
        } else {
            output.push(chars[index]);
        }
        index += 1;
    }
    output
}

fn hiragana_to_katakana(text: &str) -> String {
    let chars: Vec<_> = text.chars().collect();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        let code = u32::from(ch);
        if ch == 'わ' && chars.get(index + 1) == Some(&'\u{3099}') {
            output.push('ヷ');
            index += 1;
        } else if ch == 'を' && chars.get(index + 1) == Some(&'\u{3099}') {
            output.push('ヺ');
            index += 1;
        } else if matches!(code, 0x3041..=0x308f | 0x3094..=0x3096 | 0x309d..=0x309e) {
            // The reference's paired kana table intentionally omits historic
            // ゐ/ゑ and maps only supported current/iteration characters.
            output.push(char::from_u32(code + 0x60).unwrap_or(ch));
        } else {
            output.push(ch);
        }
        index += 1;
    }
    output
}

fn katakana_to_hiragana(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        let code = u32::from(ch);
        match code {
            0x30a1..=0x30f6 | 0x30fd..=0x30fe => {
                output.push(char::from_u32(code - 0x60).unwrap_or(ch));
            }
            0x30f7 => output.push_str("わ\u{3099}"),
            0x30fa => output.push_str("を\u{3099}"),
            _ => output.push(ch),
        }
    }
    output
}

fn collapse_emphatic(text: &str) -> Vec<String> {
    let mut one_each = String::with_capacity(text.len());
    let mut none = String::with_capacity(text.len());
    let mut previous = None;
    let mut found_marker = false;
    for ch in text.chars() {
        let emphatic = matches!(ch, 'っ' | 'ッ' | 'ー' | '〜');
        if !emphatic {
            one_each.push(ch);
            none.push(ch);
        } else {
            found_marker = true;
            if previous != Some(ch) {
                one_each.push(ch);
            }
        }
        previous = Some(ch);
    }
    if !found_marker {
        return Vec::new();
    }
    let mut variants = Vec::with_capacity(2);
    if one_each != text {
        variants.push(one_each);
    }
    if none != text && !variants.contains(&none) {
        variants.push(none);
    }
    variants
}

pub(super) fn candidates(word: &str) -> Vec<(String, usize)> {
    // These lexical/particle phrases must remain literal. A longer phrase
    // such as `私を除いて` is handled by the construction rule.
    if matches!(word, "を除いて" | "いただく") {
        return Vec::new();
    }
    if !word.chars().any(|c| matches!(c, '\u{3041}'..='\u{3096}'))
        && !matches!(word, "来次第" | "來次第")
    {
        return Vec::new();
    }
    let mut seen = HashSet::from([word.to_owned()]);
    // (text, depth, cost): depth bounds the unwrapping; cost ranks the result.
    let mut queue = VecDeque::from([(word.to_owned(), 0, 0)]);
    let mut result = Vec::new();
    while let Some((text, depth, cost)) = queue.pop_front() {
        if depth == MAX_DEPTH || lexicalized_movement_headword(&text) {
            continue;
        }
        // A bare auxiliary (して, した) is itself the valid form, and its verb
        // (する, す) is the same lexical unit, so unwrapping it adds no cost.
        let bare_auxiliary = matches!(text.as_str(), "して" | "した");
        let base_cost = if bare_auxiliary { cost } else { cost + 1 };
        for base in bases(&text) {
            if base.len() > super::super::MAX_WORD_BYTES || !seen.insert(base.clone()) {
                continue;
            }
            // A valid auxiliary form and its final verb must both remain
            // visible when a dictionary indexes both (e.g. して and する).
            // Depth limits work; it does not guess the entry's lexical class.
            // Prefer a direct conjugation to one that must unwrap several
            // auxiliary layers, while keeping each valid intermediate form
            // available if an installed dictionary indexes it.
            result.push((base.clone(), base_cost));
            if result.len() == MAX_CANDIDATES {
                return result;
            }
            queue.push_back((base, depth + 1, base_cost));
        }
    }
    if let Some(false_base) = lexicalized_movement_root(word) {
        result.retain(|(candidate, _)| candidate != false_base);
    }
    result
}

fn lexicalized_movement_headword(word: &str) -> bool {
    ["持って", "もって", "連れて", "つれて"]
        .iter()
        .any(|prefix| word.starts_with(prefix))
        && ["いく", "行く", "くる", "来る"]
            .iter()
            .any(|suffix| word.ends_with(suffix))
}

fn lexicalized_movement_root(word: &str) -> Option<&'static str> {
    if [
        "持ってい",
        "持って行",
        "持ってき",
        "持って来",
        "もってい",
        "もってき",
    ]
    .iter()
    .any(|prefix| word.starts_with(prefix))
    {
        return Some("持つ");
    }
    if [
        "連れてい",
        "連れて行",
        "連れてき",
        "連れて来",
        "つれてい",
        "つれてき",
    ]
    .iter()
    .any(|prefix| word.starts_with(prefix))
    {
        return Some("連れる");
    }
    None
}

fn looks_like_te_de_form(text: &str) -> bool {
    text.ends_with('て') || text.ends_with("んで") || text.ends_with("いで")
}

fn push_yagaru_bases(word: &str, out: &mut Vec<String>) {
    // The contempt auxiliary やがる attaches to a verb's continuative stem;
    // colloquial speech also attaches it to a te/de form, with ていやがる
    // sometimes reduced to てやがる. Keep only productive, bounded inflections
    // here; exact dictionary entries validate every proposed headword.
    const ENDINGS: &[&str] = &[
        "いやがりませんでした",
        "やがりませんでした",
        "いやがりません",
        "やがりません",
        "いやがりました",
        "やがりました",
        "いやがります",
        "やがります",
        "いやがらなかった",
        "やがらなかった",
        "いやがらなくて",
        "やがらなくて",
        "いやがらない",
        "やがらない",
        "いやがらずに",
        "やがらずに",
        "いやがらず",
        "やがらず",
        "いやがれば",
        "やがれば",
        "いやがろう",
        "やがろう",
        "いやがって",
        "やがって",
        "いやがった",
        "やがった",
        "いやがる",
        "やがる",
        "いやがれ",
        "やがれ",
    ];

    for ending in ENDINGS {
        let Some(stem) = strip_question_ending(word, ending).filter(|stem| !stem.is_empty()) else {
            continue;
        };
        let te_form = stem.ends_with('て') || stem.ends_with('で');
        let Some(last) = stem.chars().last() else {
            continue;
        };
        if !te_form
            && !I_ROW
                .iter()
                .chain(E_ROW.iter())
                .any(|(kana, _)| *kana == last)
            && !matches!(last, 'き' | '来')
        {
            continue;
        }

        let includes_i = ending.starts_with('い');
        out.push(format!(
            "{stem}{}",
            if includes_i {
                "いやがる"
            } else {
                "やがる"
            }
        ));
        if includes_i {
            // Preserve the contracted dictionary-form variant as well.
            out.push(format!("{stem}やがる"));
        }
        if te_form {
            out.push(stem.to_owned());
        } else {
            masu_stem_bases(stem, out);
        }
        return;
    }
}

fn push_te_iru_bases(word: &str, out: &mut Vec<String>) {
    for (connector, endings) in [
        ("て", TE_IRU_ENDINGS),
        ("で", TE_IRU_ENDINGS),
        ("て", TE_ORU_ENDINGS),
        ("で", TE_ORU_ENDINGS),
    ] {
        for ending in endings {
            let mut suffix = String::with_capacity(connector.len() + ending.len());
            suffix.push_str(connector);
            suffix.push_str(ending);
            if let Some(stem) = strip_question_ending(word, &suffix)
                && !stem.is_empty()
            {
                let mut te_form = String::with_capacity(stem.len() + connector.len());
                te_form.push_str(stem);
                te_form.push_str(connector);
                if looks_like_te_de_form(&te_form) {
                    out.push(te_form);
                }
            }
        }
    }
    // In spoken Japanese, `ている` is commonly contracted to `てる`, and
    // its inflections lose that same `い` (`てない`, `てました`, etc.).
    // Restore only the known `て/で` auxiliary boundary, then let the ordinary
    // verb rules resolve the lexical form.
    for connector in ["て", "で"] {
        for ending in TE_IRU_CONTRACTED_ENDINGS {
            let mut suffix = String::with_capacity(connector.len() + ending.len());
            suffix.push_str(connector);
            suffix.push_str(ending);
            if let Some(stem) = strip_question_ending(word, &suffix)
                && !stem.is_empty()
            {
                let mut te_form = String::with_capacity(stem.len() + connector.len());
                te_form.push_str(stem);
                te_form.push_str(connector);
                if looks_like_te_de_form(&te_form) {
                    out.push(te_form);
                }
            }
        }
    }
}

fn push_tari_listing_bases(word: &str, out: &mut Vec<String>) {
    // The Japanese listing construction joins completed verb forms with
    // `たり` or `だり`, often followed by an inflected form of `する`.
    // Recover each completed form independently so dictionary validation can
    // offer the verbs named by a selected phrase without rewriting that text.
    const SUFFIXES: &[&str] = &[
        "していませんでした",
        "していなかった",
        "していません",
        "していました",
        "していない",
        "しています",
        "していた",
        "している",
        "しませんでした",
        "しなかった",
        "しません",
        "しました",
        "しない",
        "します",
        "してた",
        "してる",
        "した",
        "する",
        "して",
        "",
    ];

    for &suffix in SUFFIXES {
        let Some(listing) = word.strip_suffix(suffix) else {
            continue;
        };
        if listing.is_empty() {
            continue;
        }

        let mut rest = listing;
        let mut forms = Vec::new();
        while let Some((index, connector)) = ["たり", "だり"]
            .into_iter()
            .filter_map(|connector| rest.find(connector).map(|index| (index, connector)))
            .min_by_key(|(index, _)| *index)
        {
            let stem = &rest[..index];
            if stem.is_empty() || forms.len() == 7 {
                forms.clear();
                break;
            }
            let past = if connector == "たり" { 'た' } else { 'だ' };
            forms.push(format!("{stem}{past}"));
            rest = &rest[index + connector.len()..];
        }

        // Require at least two completed clauses and a final connector. This
        // keeps an isolated lexical word ending in `たり` from being treated
        // as a list of actions.
        if forms.len() >= 2 && rest.is_empty() {
            out.extend(forms);
            return;
        }
    }
}

const SAE_CASE_PARTICLES: &[&str] = &[
    "から", "まで", "には", "では", "が", "を", "に", "で", "へ", "と",
];
const SAE_NOUNS_ENDING_IN_TO: &[&str] = &[
    "こと",
    "ひと",
    "もと",
    "あと",
    "そと",
    "おと",
    "さと",
    "みなと",
    "まと",
];

fn sae_noun_candidate(stem: &str) -> &str {
    // These nouns' final kana can also be the case particle `と`. Preserve
    // actual lexical endings (including compounds such as `そのこと`) before
    // attempting to strip a particle.
    if SAE_NOUNS_ENDING_IN_TO
        .iter()
        .any(|noun| stem.ends_with(noun))
    {
        return stem;
    }
    for &particle in SAE_CASE_PARTICLES {
        if let Some(noun) = stem.strip_suffix(particle)
            && !noun.is_empty()
        {
            return noun;
        }
    }
    stem
}

fn sae_masu_stem(stem: &str) -> &str {
    for &particle in SAE_CASE_PARTICLES {
        if let Some((_, lexical)) = stem.rsplit_once(particle)
            && !lexical.is_empty()
        {
            return lexical;
        }
    }
    stem
}

fn push_sae_candidates(word: &str, out: &mut Vec<String>) {
    // The Japan Foundation documents `N (+ particle) さえ V` and the focus
    // particle `さえ` in `Vてさえ` clauses. Keep a focused noun when an
    // explicit case particle precedes `さえ`; for a full conditional sentence,
    // also find a nearby `ば` even when its result clause follows. An exact
    // dictionary confirms candidates and the literal selection remains intact.
    for (offset, _) in word.match_indices("さえ") {
        let before = &word[..offset];
        let after = &word[offset + "さえ".len()..];
        if before.is_empty() {
            continue;
        }
        if looks_like_te_de_form(before) {
            if after.is_empty() {
                out.push(before.to_owned());
            } else {
                // Removing the inserted focus particle exposes the ordinary
                // te/de auxiliary chain to the existing bounded reducers.
                out.push(format!("{before}{after}"));
            }
            continue;
        }
        // Do not split the lexical verb `押さえる` (or its common compound,
        // passive and potential continuations) at its internal `さえ`.
        if ["れば", "こめば", "込めば", "られれば", "られなければ"]
            .iter()
            .any(|continuation| after.starts_with(continuation))
        {
            continue;
        }
        let has_case_particle = SAE_CASE_PARTICLES
            .iter()
            .any(|particle| before.ends_with(particle));
        // A one-character prefix can be the beginning of a lexical word such
        // as `押さえる`; only accept its conditional when the following text
        // begins with a clear predicate form.
        let single_character_noun = before.chars().count() == 1;
        let unambiguous_conditional_prefix = !single_character_noun
            || after.starts_with("あれば")
            || after.starts_with("いれば")
            || after.chars().next().is_some_and(|character| {
                matches!(
                    character,
                    '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
                )
            });
        let conditional_ba = unambiguous_conditional_prefix
            && (after.ends_with('ば')
                || after.starts_with("あれば")
                || after
                    .match_indices('ば')
                    .next()
                    .is_some_and(|(offset, _)| after[..offset].chars().count() <= 20));
        if after.is_empty()
            || matches!(after, "も" | "は" | "なら")
            || has_case_particle
            || conditional_ba
        {
            let noun = sae_noun_candidate(before);
            if !noun.is_empty() {
                out.push(noun.to_owned());
            }
            // In the documented `Vます-stem さえ すれば` construction, the
            // retained lexical stem may be ichidan, godan, `する`, or `来る`.
            // Let the common row mapper contribute bounded candidates.
            if conditional_ba && after.starts_with("すれば") {
                let lexical_stem = sae_masu_stem(before);
                masu_stem_bases(lexical_stem, out);
                // The source pattern also includes potential e-row forms
                // such as `入れさえすれば`; keep the underlying godan verb
                // alongside the potential headword candidate.
                stem_bases(lexical_stem, &E_ROW, out);
            }
            continue;
        }
    }
}

fn push_koso_candidates(word: &str, out: &mut Vec<String>) {
    // The Japan Foundation documents `N (+ particle) こそ`, `Vてこそ`,
    // `...からこそ`, and conditional `...ばこそ`. Preserve the bounded
    // focused phrase before existing morphology reduces any predicate.
    for (offset, _) in word.match_indices("こそ") {
        let before = &word[..offset];
        let after = &word[offset + "こそ".len()..];
        if before.is_empty() {
            continue;
        }
        if looks_like_te_de_form(before) {
            out.push(before.to_owned());
            continue;
        }
        if let Some(reason) = before.strip_suffix("だから") {
            out.push(before.to_owned());
            if !reason.is_empty() {
                out.push(reason.to_owned());
            }
            continue;
        }
        if let Some(reason) = before.strip_suffix("から") {
            out.push(before.to_owned());
            if !reason.is_empty() {
                out.push(reason.to_owned());
            }
            continue;
        }
        if let Some(noun) = before.strip_suffix("であれば")
            && !noun.is_empty()
        {
            out.push(noun.to_owned());
        }
        if before.ends_with('ば') {
            out.push(before.to_owned());
            continue;
        }
        // Do not interpret the lexical substring in volitional `...こそう`
        // (e.g. `起こそう`) as a focus particle.
        if after.starts_with('う') {
            continue;
        }
        for particle in [
            "から", "まで", "には", "では", "に", "へ", "で", "と", "を", "が", "は", "も",
        ] {
            if let Some(noun) = before.strip_suffix(particle)
                && !noun.is_empty()
            {
                out.push(noun.to_owned());
                break;
            }
        }
        if !out.iter().any(|candidate| candidate.as_str() == before) {
            out.push(before.to_owned());
        }
    }
}

fn push_godan_voice_bases(word: &str, out: &mut Vec<String>) {
    // Godan passive, causative, and causative-passive forms use productive
    // a-row stems followed by the ichidan auxiliaries れる / せる. Reduce the
    // whole finite auxiliary tail in one step so common polite, negative,
    // connective, and past forms reach the same headword without requiring
    // dictionary-specific rule tables.
    const VOICE_TAILS: &[&str] = &[
        "ませんでした",
        "ません",
        "ました",
        "ます",
        "なかったです",
        "なかった",
        "なければ",
        "なくて",
        "ないです",
        "ないで",
        "ない",
        "れば",
        "よう",
        "ずに",
        "ず",
        "ぬ",
        "ん",
        "たら",
        "たり",
        "た",
        "て",
    ];

    for auxiliary in ["れ", "せ", "せられ", "され"] {
        for tail in VOICE_TAILS {
            let suffix = format!("{auxiliary}{tail}");
            if let Some(stem) = strip_question_ending(word, &suffix) {
                row_base(stem, &A_ROW, out);
                // Verbal nouns take する after させる / される. Keep that
                // dictionary-validated candidate beside the productive row
                // mapping; the exact installed entry filters ambiguities.
                if let Some(prefix) = stem.strip_suffix('さ').filter(|s| !s.is_empty()) {
                    out.push(format!("{prefix}する"));
                }
            }
        }
    }

    // Passive and causative verbs commonly take the same bounded te-form
    // auxiliaries. Reconstruct the voice form at the point before the
    // auxiliary, then let the regular voice rules reduce it.
    for connector in ["て", "で"] {
        for tail in TE_DE_AUXILIARIES
            .iter()
            .chain(TE_HOSHII_ENDINGS)
            .chain(TE_ARU_ENDINGS)
        {
            let suffix = format!("{connector}{tail}");
            if let Some(stem) = strip_question_ending(word, &suffix) {
                let passive = stem.strip_suffix('れ').filter(|passive_stem| {
                    passive_stem
                        .chars()
                        .last()
                        .is_some_and(|last| A_ROW.iter().any(|(kana, _)| *kana == last))
                });
                if let Some(passive_stem) = passive {
                    row_base(passive_stem, &A_ROW, out);
                }
                for auxiliary in ["せ", "せられ", "され"] {
                    if let Some(voice_stem) = stem.strip_suffix(auxiliary) {
                        row_base(voice_stem, &A_ROW, out);
                        if let Some(prefix) =
                            voice_stem.strip_suffix('さ').filter(|s| !s.is_empty())
                        {
                            out.push(format!("{prefix}する"));
                        }
                    }
                }
            }
        }
    }
}

fn bases(word: &str) -> Vec<String> {
    let mut out = Vec::new();
    push_godan_voice_bases(word, &mut out);
    push_tari_listing_bases(word, &mut out);
    push_yagaru_bases(word, &mut out);
    push_sae_candidates(word, &mut out);
    push_koso_candidates(word, &mut out);
    // These Japan Foundation negative-adverb patterns take a following
    // negative clause. Require a bounded negative marker before preserving the
    // clause, then let ordinary inflection rules reach its dictionary form.
    let has_negative_marker = [
        "ませんでした",
        "ありませんでした",
        "なかった",
        "ません",
        "ありません",
        "ない",
        "なく",
        "ず",
        "ぬ",
    ];
    for prefix in [
        "必ずしも",
        "かならずしも",
        "決して",
        "けっして",
        "あまり",
        "あんまり",
    ] {
        if let Some(clause) = word.strip_prefix(prefix)
            && !clause.is_empty()
            && has_negative_marker
                .iter()
                .any(|marker| clause.contains(marker))
        {
            out.push(clause.to_owned());
        }
    }
    // Sentence-final かな / かしら expresses light doubt or self-questioning.
    // Remove it only when the retained text ends in kana, which avoids
    // turning a na-adjective modifier such as 静かな into a false candidate 静.
    for ending in ["かなあ", "かしら", "かな"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().last().is_some_and(
                |last| matches!(last, '\u{3041}'..='\u{3096}' | '\u{30A1}'..='\u{30F6}'),
            )
        {
            out.push(stem.to_owned());
        }
    }
    // `みたい` can mark an inference or resemblance after a predicate or
    // noun. Unwrap only its listed copula, modifier, connective and question
    // forms; the retained clause is handled by the existing bounded rules.
    for ending in [
        "みたいではありませんでした",
        "みたいじゃありませんでした",
        "みたいではなかったです",
        "みたいじゃなかったです",
        "みたいではありません",
        "みたいじゃありません",
        "みたいではないです",
        "みたいじゃないです",
        "みたいではなかった",
        "みたいじゃなかった",
        "みたいでした",
        "みたいだった",
        "みたいです",
        "みたいだ",
        "みたいな",
        "みたいに",
        "みたいで",
        "みたい",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `かもしれません` attaches to a plain-form clause; the noun and
    // na-adjective copula `だ` is omitted before it. Unwrap only the common
    // kana and kanji spellings and leave the retained predicate to the normal
    // bounded morphology rules.
    for ending in [
        "かもしれません",
        "かもしれない",
        "かも知れません",
        "かも知れない",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `そう` can mark either an appearance predicate or hearsay. Remove only
    // the common bounded predicate endings; the retained clause then passes
    // through the regular verb/adjective rules below and the installed
    // dictionary remains authoritative. The question helper accepts a final
    // `か` only for these explicitly listed endings.
    for ending in [
        "そうではありませんでした",
        "そうじゃありませんでした",
        "そうではなかったです",
        "そうじゃなかったです",
        "そうではありません",
        "そうじゃありません",
        "そうではないです",
        "そうじゃないです",
        "そうではなかった",
        "そうじゃなかった",
        "そうでしょう",
        "そうだろう",
        "そうでした",
        "そうだった",
        "そうです",
        "そうだ",
        "そうで",
        "そうなら",
        "そうな",
        "そうに",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            stem_bases(stem, &I_ROW, &mut out);
            irregular(stem, "し", "する", &mut out);
            irregular(stem, "き", "くる", &mut out);
            if stem.ends_with('来') {
                out.push(format!("{stem}る"));
            }
            out.push(stem.to_owned());
            // Appearance predicates derived from i-adjectives use the
            // adjective stem plus `そう` (高そう). Keep its dictionary form
            // alongside the retained stem; unrelated candidates are filtered
            // by dictionary lookup.
            out.push(format!("{stem}い"));
        }
    }
    // `はず` expresses an expectation based on context. Remove only common
    // bounded copula forms, including the `な` and `の` connectors used by
    // na-adjectives and nouns. `に違いない` and its formal `に相違ない`
    // variants express a strong inference; retain the preceding predicate so
    // ordinary verb/adjective morphology can resolve it on the next pass.
    // These are lookup candidates only and never rewrite the selected text.
    let expectation_endings = [
        "ではありませんでした",
        "じゃありませんでした",
        "ではなかったです",
        "じゃなかったです",
        "ではありません",
        "じゃありません",
        "ではないです",
        "じゃないです",
        "ではなかった",
        "じゃなかった",
        "でしょう",
        "だろう",
        "であろう",
        "でした",
        "だった",
        "です",
        "だ",
        "で",
        "なら",
        "がありませんでした",
        "がなかったです",
        "がありません",
        "がなかった",
        "がないです",
        "がない",
        "",
    ];
    for connector in ["はず", "なはず", "のはず", "であるはず"] {
        for ending in expectation_endings {
            let suffix = format!("{connector}{ending}");
            if let Some(stem) = strip_question_ending(word, &suffix)
                && !stem.is_empty()
            {
                out.push(stem.to_owned());
            }
        }
    }
    for ending in [
        "に違いありませんでした",
        "にちがいありませんでした",
        "に相違ありませんでした",
        "にそういありませんでした",
        "に違いなかったです",
        "にちがいなかったです",
        "に相違なかったです",
        "にそういなかったです",
        "に違いありません",
        "にちがいありません",
        "に相違ありません",
        "にそういありません",
        "に違いないです",
        "にちがいないです",
        "に違いなかった",
        "にちがいなかった",
        "に相違なかった",
        "にそういなかった",
        "に違いない",
        "にちがいない",
        "に相違ない",
        "にそういない",
        "に違いなくて",
        "にちがいなくて",
        "に相違なくて",
        "にそういなくて",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    for ending in [
        "に決まっておりませんでした",
        "に決まっていませんでした",
        "に決まっておりました",
        "に決まっていました",
        "に決まっております",
        "に決まっています",
        "に決まっておった",
        "に決まっていた",
        "に決まっておる",
        "に決まっている",
        "にきまっておりませんでした",
        "にきまっていませんでした",
        "にきまっておりました",
        "にきまっていました",
        "にきまっております",
        "にきまっています",
        "にきまっておった",
        "にきまっていた",
        "にきまっておる",
        "にきまっている",
        "に決まってる",
        "にきまってる",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // Positive advice uses Vた + ほうが / 方が; the retained past form is
    // reduced by the existing bounded verb rules. Negative advice is handled
    // with the other negative-stem constructions below.
    for connector in ["ほうが", "方が"] {
        for ending in [
            "よかったです",
            "よかった",
            "良かったです",
            "良かった",
            "よいです",
            "よい",
            "いいです",
            "いい",
            "良いです",
            "良い",
        ] {
            for tail in ["", "よ", "ね", "と思います", "と思う"] {
                let suffix = format!("{connector}{ending}{tail}");
                if let Some(stem) = strip_question_ending(word, &suffix)
                    && !stem.is_empty()
                {
                    out.push(stem.to_owned());
                }
            }
        }
    }
    // `Vたらいい` asks for or gives advice, while `Vたらどうですか` makes a
    // suggestion. Strip only these bounded predicates and retain the complete
    // conditional clause; the existing conditional and verb-class rules then
    // recover dictionary-form candidates without changing the selected text.
    for ending in [
        "いいのではないでしょう",
        "いいのではないです",
        "いいんじゃないでしょう",
        "いいんじゃないです",
        "いいと思います",
        "よいと思います",
        "いいと思う",
        "よいと思う",
        "いいのに",
        "いいんです",
        "いいのです",
        "いいです",
        "いい",
        "よいでしょう",
        "よいです",
        "よい",
        "どうでしょう",
        "どうです",
        "どう",
        "いかがでしょう",
        "いかがです",
        "いかが",
    ] {
        if let Some(clause) = strip_question_ending(word, ending)
            && (clause.ends_with("たら") || clause.ends_with("だら"))
        {
            out.push(clause.to_owned());
        }
    }
    // `Vて / Vでよかった` expresses a favorable result or relief about an
    // action. Keep only a preceding te/de clause, allowing the Japanese comma
    // used in examples such as `行けて、よかったです`; later bounded rules
    // reduce that clause and exact dictionary lookup validates its headword.
    for ending in [
        "よかったんです",
        "よかったのです",
        "良かったんです",
        "良かったのです",
        "よかったんだ",
        "よかったのだ",
        "良かったんだ",
        "良かったのだ",
        "よかったですね",
        "良かったですね",
        "よかったです",
        "良かったです",
        "よかったね",
        "良かったね",
        "よかったなあ",
        "良かったなあ",
        "よかったな",
        "良かったな",
        "よかった",
        "良かった",
    ] {
        if let Some(stem) = strip_question_ending(word, ending) {
            let stem = stem.trim_end_matches(|ch| ch == ' ' || ch == '\u{3000}');
            let stem = stem
                .strip_suffix('、')
                .or_else(|| stem.strip_suffix('，'))
                .or_else(|| stem.strip_suffix(','))
                .unwrap_or(stem)
                .trim_end_matches(|ch| ch == ' ' || ch == '\u{3000}');
            if stem.chars().count() > 1 && looks_like_te_de_form(stem) {
                out.push(stem.to_owned());
            }
        }
    }
    // `Vばいい` and `Vばどうですか` are common suggestions. Remove only
    // these bounded predicate endings, retain the conditional form, then let
    // the ordinary `ば` rules recover godan, ichidan and irregular verbs.
    for ending in [
        "ばよかったのになあ",
        "ばよかったのに",
        "ばよかったんです",
        "ばよかったです",
        "ばよかったなあ",
        "ばよかったな",
        "ばよかった",
        "ばいいのではないでしょう",
        "ばいいんじゃないでしょう",
        "ばいいんじゃないです",
        "ばいいのに",
        "ばいいんです",
        "ばいいですよ",
        "ばいいですね",
        "ばいいです",
        "ばいい",
        "ばよいです",
        "ばよい",
        "ばどうでしょう",
        "ばどうです",
        "ばどう",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}ば"));
        }
    }
    // `Vやすい`, `Vにくい`, `Vがたい` and `Vづらい` attach to the verb's
    // masu-stem. Their inflected adjective forms first pass through the
    // ordinary i-adjective rules, then reach this bounded stem reduction.
    // `難い` and `辛い` are common kanji spellings of the latter two suffixes.
    // Do not split lexicalized `ありがたい` into the unrelated headword `ある`.
    for ending in ["やすい", "にくい", "がたい", "難い", "づらい", "辛い"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
            && !(stem == "あり" && matches!(ending, "がたい" | "難い"))
        {
            stem_bases(stem, &I_ROW, &mut out);
            irregular(stem, "し", "する", &mut out);
            if stem.ends_with('来') {
                out.push(format!("{stem}る"));
            }
        }
    }
    // Third-person desire uses the masu-stem + たい + がる. Generic verb
    // rules normalize inflected forms of がる before this base reduction.
    if let Some(stem) = word.strip_suffix("たがる")
        && !stem.is_empty()
    {
        stem_bases(stem, &I_ROW, &mut out);
        irregular(stem, "し", "する", &mut out);
        if stem.ends_with('来') {
            out.push(format!("{stem}る"));
        }
    }
    // `Vかた` / `V方` names the method of performing an action and attaches
    // to the masu-stem. Keep the ordinary verb candidates alongside any
    // lexicalized dictionary entry.
    for ending in ["かた", "方"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            stem_bases(stem, &I_ROW, &mut out);
            irregular(stem, "し", "する", &mut out);
            if stem.ends_with('来') {
                out.push(format!("{stem}る"));
            }
        }
    }
    // `Vがち` attaches to the masu-stem to describe a recurring tendency.
    if let Some(stem) = word.strip_suffix("がち")
        && !stem.is_empty()
    {
        stem_bases(stem, &I_ROW, &mut out);
        irregular(stem, "し", "する", &mut out);
        if stem.ends_with('来') {
            out.push(format!("{stem}る"));
        }
    }
    // Productive compound auxiliaries attach to a verb's masu-stem. Generic
    // conjugation rules first normalize inflected endings to this dictionary
    // form; this pass then recovers the preceding lexical verb. The inceptive
    // `かける` also has lexicalized readings, so these are only additional
    // dictionary candidates and never replace the literal compound lookup.
    for ending in [
        "始める",
        "はじめる",
        "出す",
        "だす",
        "続ける",
        "つづける",
        "かかる",
        "終わる",
        "おわる",
        "合う",
        "直す",
        "出る",
        "得る",
        "うる",
        "かねる",
        "兼ねる",
        "つける",
        "抜く",
        "通す",
        "切る",
        "きる",
        "尽くす",
        "終える",
        "慣れる",
        "まくる",
        "そびれる",
        "遅れる",
        "忘れる",
        "残す",
        "誤る",
        "あぐねる",
        "飽きる",
        // These documented failure / missed-action endings are productive
        // compound elements in Japanese reading material.
        "損なう",
        "そこなう",
        "損ねる",
        "そこねる",
        "損じる",
        "損ずる",
        "こなす",
        "かける",
        // The inceptive construction also appears as `Vます-stem + かけ`,
        // `かけだ`, and `かけの + noun`.
        "かけの",
        "かけだ",
        "かけ",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            stem_bases(stem, &I_ROW, &mut out);
            irregular(stem, "し", "する", &mut out);
            irregular(stem, "き", "くる", &mut out);
            if stem.ends_with('来') {
                out.push(format!("{stem}る"));
            }
        }
    }
    // `Vべき` attaches to a dictionary-form verb. The Japan Foundation also
    // records `する`'s shortened `すべき` form and common past/negative
    // copulas. Keep the retained verb as a candidate; the dictionary remains
    // the authority for lexicalized phrases and headword validity.
    for ending in [
        "べきではありませんでした",
        "べきじゃありませんでした",
        "べきではなかったです",
        "べきじゃなかったです",
        "べきではありません",
        "べきじゃありません",
        "べきではないです",
        "べきじゃないです",
        "べきではなかった",
        "べきじゃなかった",
        "べきであった",
        "べきである",
        "べきだった",
        "べきでした",
        "べきでしょう",
        "べきだろう",
        "べきです",
        "べきだ",
        "べきで",
        "べきな",
        "べきこと",
        "べき",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
            // Some suru-verbs omit the final `る` before `べき` (`勉強すべき`).
            if let Some(suru_stem) = stem.strip_suffix('す')
                && !suru_stem.is_empty()
            {
                out.push(format!("{suru_stem}する"));
            }
        }
    }
    // Classical `べし` also appears in its negative/prohibitive and
    // continuative forms (`べからず`, `べからぬ`, `べからざる`, `べく`).
    // Keep only a preceding dictionary-form verb; the installed dictionary
    // still decides whether it is a lexical headword or a valid compound.
    for ending in [
        "べからざるものではない",
        "べからざるもの",
        "べからざること",
        "べからざる",
        "べからず",
        "べからぬ",
        "べからない",
        "べくもない",
        "べく",
        "べし",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る'])
        {
            out.push(stem.to_owned());
            if stem == "す" {
                out.push("する".to_owned());
            } else if let Some(suru_stem) = stem.strip_suffix('す')
                && !suru_stem.is_empty()
            {
                out.push(format!("{suru_stem}する"));
            }
        }
    }
    // The attributive and inflected forms of classical negative auxiliary
    // `ず` use `ざる` after the verb's irrealis stem. Keep this separate from
    // the common `ざるを得ない` obligation phrase so dictionary lookup can
    // also resolve forms such as `読まざる`, `食べざりし`, and `書かざれど`.
    // NINJAL's corpus analysis identifies `ざる` as the auxiliary `ず` in its
    // adnominal form; the installed dictionary remains authoritative.
    for ending in [
        "ざるを得ませんでした",
        "ざるを得なかったです",
        "ざるを得なかった",
        "ざるを得ないでしょう",
        "ざるを得ないです",
        "ざるを得なくて",
        "ざるを得ません",
        "ざるを得ず",
        "ざるを得ない",
        "ざるをえませんでした",
        "ざるをえなかったです",
        "ざるをえなかった",
        "ざるをえないです",
        "ざるをえなくて",
        "ざるをえません",
        "ざるをえず",
        "ざるをえない",
        "ざれども",
        "ざりけり",
        "ざりませんでした",
        "ざりません",
        "ざりでした",
        "ざりだった",
        "ざりし",
        "ざりき",
        "ざらず",
        "ざらぬ",
        "ざらん",
        "ざらむ",
        "ざれば",
        "ざれど",
        "ざれ",
        "ざること",
        "ざるもの",
        "ざる",
        "ざり",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
            // Do not reinterpret the complete lexical verb `ござる` as a
            // one-kana irrealis stem plus the auxiliary.
            && stem != "ご"
        {
            negative_stem_bases(stem, &mut out);
        }
    }
    // Common obligation and compulsion phrases contain a negative verb stem,
    // followed by a predicate that is not part of the dictionary headword.
    // Reduce the complete phrase before generic suffix handling so both
    // ichidan and godan roots remain available to the installed dictionary.
    for ending in [
        "なくてはならない",
        "なくてはいけない",
        "なければならない",
        "なければいけない",
        "ないとならない",
        "ないといけない",
        "なくちゃならない",
        "なくちゃいけない",
        "なくっちゃならない",
        "なくっちゃいけない",
        "なきゃならない",
        "なきゃいけない",
        "ねばならない",
        "ねばならぬ",
        "ざるを得ない",
        "ずにはいられない",
        "ないではいられない",
        "なくても構わない",
        "なくても大丈夫",
        "なくてもよい",
        "なくてもいい",
        "なくてよい",
        "なくていい",
        "ないほうがよい",
        "ないほうがいい",
        "ない方がよい",
        "ない方がいい",
        "なかったですか",
        "なかったです",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            negative_stem_bases(stem, &mut out);
        }
    }
    // KOReader's Japanese deinflector recognizes the progressive/perfect
    // attachment `Vないでいる`. Unwrap common inflections of `いる` while
    // retaining the complete negative predicate for the normal verb rules.
    for ending in [
        "でいませんでした",
        "でいません",
        "でいました",
        "でいます",
        "でいれば",
        "でいて",
        "でいた",
        "でいる",
        "でおりませんでした",
        "でおりません",
        "でおりました",
        "でおります",
        "でおれば",
        "でおって",
        "でおった",
        "でおる",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.ends_with("ない")
            && stem.chars().count() > 2
        {
            out.push(stem.to_owned());
        }
    }
    // Classical/contemporary negative `Vずに` means performing the following
    // action without this verb. Its stem uses the same bounded negative-row
    // mapping, with the irregular する and ある stems handled explicitly.
    if let Some(stem) = word.strip_suffix("ずに")
        && !stem.is_empty()
    {
        negative_stem_bases(stem, &mut out);
    }
    // `V(dictionary form) + ことなく` expresses doing the following action
    // without performing V. Keep the preceding verb phrase intact so the
    // ordinary bounded morphology rules can recover its dictionary form.
    for ending in ["ことなくして", "事なくして", "ことなく", "事なく"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
            && stem.ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る'])
        {
            out.push(stem.to_owned());
        }
    }
    // The concessive/conditional particle も can follow a verb or i-adjective
    // te-form (読んでも, 高くても), and でも can follow a noun or na-adjective
    // (学生でも, 静かでも). Treat で as a verb te-form only after the common
    // godan んで/いで endings so a copula such as 静かで reaches the でも path.
    if let Some(stem) = word.strip_suffix('も') {
        if stem.ends_with('て')
            || stem
                .strip_suffix('で')
                .is_some_and(|verb_stem| verb_stem.ends_with(['ん', 'い']))
        {
            out.push(stem.to_owned());
        } else if let Some(stem) = word.strip_suffix("でも")
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // Permission and prohibition are commonly expressed with a verb's te-form.
    // Keep only explicitly listed predicates so arbitrary words ending in いい,
    // だめ or いけない are not stripped. The retained te/de form is passed to
    // the ordinary bounded conjugation rules below (e.g. 読んで -> 読む).
    for (ending, te_form) in [
        ("てもいいでしょう", "て"),
        ("でもいいでしょう", "で"),
        ("てもよいでしょう", "て"),
        ("でもよいでしょう", "で"),
        ("てもかまいません", "て"),
        ("でもかまいません", "で"),
        ("ても構いません", "て"),
        ("でも構いません", "で"),
        ("ても差し支えありません", "て"),
        ("でも差し支えありません", "で"),
        ("ても大丈夫です", "て"),
        ("でも大丈夫です", "で"),
        ("てもだいじょうぶです", "て"),
        ("でもだいじょうぶです", "で"),
        ("てもいいです", "て"),
        ("でもいいです", "で"),
        ("てもよいです", "て"),
        ("でもよいです", "で"),
        ("てもいい", "て"),
        ("でもいい", "で"),
        ("てもよい", "て"),
        ("でもよい", "で"),
        ("ても大丈夫", "て"),
        ("でも大丈夫", "で"),
        ("てもだいじょうぶ", "て"),
        ("でもだいじょうぶ", "で"),
        ("てもかまわない", "て"),
        ("でもかまわない", "で"),
        ("ても構わない", "て"),
        ("でも構わない", "で"),
        ("ても差し支えない", "て"),
        ("でも差し支えない", "で"),
        ("てもいいんです", "て"),
        ("でもいいんです", "で"),
        ("てもいいのです", "て"),
        ("でもいいのです", "で"),
        ("てもよろしいです", "て"),
        ("でもよろしいです", "で"),
        ("てもよろしい", "て"),
        ("でもよろしい", "で"),
        ("ていいです", "て"),
        ("でいいです", "で"),
        ("ていい", "て"),
        ("でいい", "で"),
        ("てよいです", "て"),
        ("でよいです", "で"),
        ("てよい", "て"),
        ("でよい", "で"),
        ("てはいけませんでした", "て"),
        ("ではいけませんでした", "で"),
        ("てはいけなかったです", "て"),
        ("ではいけなかったです", "で"),
        ("てはいけなかった", "て"),
        ("ではいけなかった", "で"),
        ("てはいけないです", "て"),
        ("ではいけないです", "で"),
        ("てはいけません", "て"),
        ("ではいけません", "で"),
        ("てはいけない", "て"),
        ("ではいけない", "で"),
        ("てはなりませんでした", "て"),
        ("ではなりませんでした", "で"),
        ("てはならなかった", "て"),
        ("ではならなかった", "で"),
        ("てはなりません", "て"),
        ("ではなりません", "で"),
        ("てはならない", "て"),
        ("ではならない", "で"),
        ("てはだめでした", "て"),
        ("ではだめでした", "で"),
        ("てはだめです", "て"),
        ("ではだめです", "で"),
        ("てはだめ", "て"),
        ("ではだめ", "で"),
        ("ては駄目でした", "て"),
        ("では駄目でした", "で"),
        ("ては駄目です", "て"),
        ("では駄目です", "で"),
        ("ては駄目", "て"),
        ("では駄目", "で"),
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}{te_form}"));
        }
    }
    // Casual contractions turn te-form + は into ちゃ (て) or じゃ (で).
    // Restore the corresponding te/de form before regular verb reduction.
    for (ending, te_form) in [
        ("ちゃいけませんでした", "て"),
        ("ちゃいけなかった", "て"),
        ("ちゃいけません", "て"),
        ("ちゃいけない", "て"),
        ("じゃいけませんでした", "で"),
        ("じゃいけなかった", "で"),
        ("じゃいけません", "で"),
        ("じゃいけない", "で"),
        ("ちゃだめ", "て"),
        ("じゃだめ", "で"),
        ("ちゃ駄目", "て"),
        ("じゃ駄目", "で"),
        ("ちゃならない", "て"),
        ("じゃならない", "で"),
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}{te_form}"));
        }
    }
    // Vことができる expresses ability or situational possibility. Strip
    // only the bounded nominalizer + particle + できる predicate, leaving the
    // preceding dictionary-form verb for the next lookup pass. The installed
    // dictionary remains the authority for the resulting headword.
    for noun in ["こと", "事"] {
        for particle in ["が", "は", "も"] {
            for predicate in [
                "できませんでした",
                "できなかった",
                "できません",
                "できました",
                "できない",
                "できれば",
                "できなくて",
                "できます",
                "できた",
                "できて",
                "できる",
                "出来ませんでした",
                "出来なかった",
                "出来ません",
                "出来ました",
                "出来ない",
                "出来れば",
                "出来なくて",
                "出来ます",
                "出来た",
                "出来て",
                "出来る",
            ] {
                let ending = format!("{noun}{particle}{predicate}");
                if let Some(stem) = strip_question_ending(word, &ending)
                    && !stem.is_empty()
                {
                    out.push(stem.to_owned());
                }
            }
        }
    }
    // Vたことがある expresses a past experience. Keep the inflected Vた
    // phrase so the existing bounded past rules can recover its headword;
    // common negative, polite, past and question endings are explicit.
    for noun in ["こと", "事"] {
        for particle in ["が", "は", "も"] {
            for predicate in [
                "ありませんでした",
                "なかったです",
                "ありません",
                "ありました",
                "なかった",
                "あります",
                "ないです",
                "あった",
                "ない",
                "ある",
            ] {
                let ending = format!("{noun}{particle}{predicate}");
                if let Some(stem) = strip_question_ending(word, &ending)
                    && !stem.is_empty()
                {
                    out.push(stem.to_owned());
                }
            }
        }
    }
    // The Japan Foundation documents Vるところ, Vているところ, and
    // Vたところ for the imminent, in-progress, and just-completed stages of
    // an action. Keep the preceding verb phrase intact so the existing
    // bounded conjugation rules can resolve its dictionary form. The same
    // temporal noun is used with へ/を/に/で in connected clauses; only these
    // explicitly bounded endings are removed, and dictionary lookup remains
    // the final check.
    for ending in [
        "ところではありませんでした",
        "ところじゃありませんでした",
        "ところではなかったです",
        "ところじゃなかったです",
        "ところではありません",
        "ところじゃありません",
        "ところではないです",
        "ところじゃないです",
        "ところではなかった",
        "ところじゃなかった",
        "ところだったのです",
        "ところだったんです",
        "ところだったんですよ",
        "ところですから",
        "ところだから",
        "ところなので",
        "ところなんで",
        "ところですが",
        "ところだけど",
        "ところなんですよ",
        "ところなのです",
        "ところなんです",
        "ところだった",
        "ところでした",
        "ところなんだ",
        "ところです",
        "ところだ",
        "ところへ",
        "ところを",
        "ところに",
        "ところで",
        "ところ",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `Vた / Vない`, `Aい`, `ANな` and `Nの + まま` describe an unchanged
    // state. Strip only listed `まま` continuations, then also remove the
    // required `な` / `の` connector where present before normal deconjugation.
    for ending in [
        "ままにしておいてください",
        "ままにしておきました",
        "ままにしておきます",
        "ままになっていませんでした",
        "ままになっていなかった",
        "ままになっていません",
        "ままになっていない",
        "ままになっていました",
        "ままになっております",
        "ままになっています",
        "ままになっていた",
        "ままになっている",
        "ままになった",
        "ままになって",
        "ままにしておいた",
        "ままにしておいて",
        "ままにしておく",
        "ままにしている",
        "ままにしました",
        "ままにします",
        "ままにした",
        "ままにする",
        "ままでした",
        "ままです",
        "ままだった",
        "ままなら",
        "ままで",
        "ままに",
        "ままの",
        "まま",
    ] {
        if let Some(stem) = strip_question_ending(word, ending) {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `Vてからでないと / でなければ` and their colloquial `じゃ` forms mark
    // a prerequisite. A selected clause can continue after the connector, so
    // find it inside the bounded text and retain only its preceding te/de form.
    // Exact dictionary entries still validate each resulting candidate.
    for connector in [
        "からでなければ",
        "からじゃなければ",
        "からでないと",
        "からじゃないと",
    ] {
        for (offset, _) in word.match_indices(connector).take(MAX_CANDIDATES) {
            let stem = &word[..offset];
            let remainder =
                word[offset + connector.len()..].trim_start_matches(|character: char| {
                    character.is_whitespace() || matches!(character, '、' | '。' | ',' | '.' | '…')
                });
            let result_clause = remainder
                .split(|character| matches!(character, '。' | '！' | '!' | '？' | '?' | '\n'))
                .next()
                .unwrap_or_default();
            let has_negative_result = [
                "ませんでした",
                "ません",
                "なかった",
                "ない",
                "なく",
                "なければ",
            ]
            .iter()
            .any(|ending| result_clause.contains(ending));
            if stem.len() <= super::super::MAX_WORD_BYTES
                && looks_like_te_de_form(stem)
                && (result_clause.is_empty()
                    || (result_clause.chars().count() <= 96 && has_negative_result))
            {
                out.push(stem.to_owned());
            }
        }
    }
    // `Vてから` marks the ordering of two actions. Keep the complete te/de
    // form so the established verb rules can resolve it. `Vた後で / 後に`
    // similarly keeps the past form; require its た/だ ending so ordinary
    // time nouns such as `仕事の後で` are not treated as verb inflections.
    for ending in ["からは", "からも", "からの", "から"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.ends_with(['て', 'で'])
        {
            out.push(stem.to_owned());
        }
    }
    // `うちに` describes a state or action continuing until a transition or
    // opportunity. The documented predicate forms include dictionary-form,
    // `ている`, `ない`, i-adjective, na-adjective and `Nの` attachments. Keep
    // only this bounded connector and let the normal conjugation rules handle
    // the retained predicate; the dictionary remains the final authority.
    for ending in ["うちには", "うちにも", "うちの", "うちに"] {
        if let Some(stem) = strip_question_ending(word, ending) {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `間に` describes an event inside a bounded interval. It accepts
    // dictionary-form verbs, `ている`, i-adjectives, na-adjectives and `Nの`
    // attachments. Unlike `うちに`, do not accept a negative `Vない` form.
    for ending in ["間には", "間にも", "間の", "間に"] {
        if let Some(stem) = strip_question_ending(word, ending) {
            let has_na_or_no_connector = stem.ends_with(['な', 'の']);
            let has_predicate_ending = stem
                .ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る'])
                || (stem.ends_with('い') && !stem.ends_with("ない"));
            if stem.chars().count() > 1 && (has_na_or_no_connector || has_predicate_ending) {
                push_na_no_connector_candidates(stem, &mut out);
            }
        }
    }
    // `とは限らない` expresses partial negation: a preceding predicate or
    // noun is not necessarily the case. Keep the full preceding clause so the
    // ordinary bounded rules can reduce its final predicate; exact installed
    // dictionary entries still decide which candidates are shown.
    for ending in [
        "とは限りませんでした",
        "とは限らなかったです",
        "とは限らなくても",
        "とは限らないでしょう",
        "とは限らないだろう",
        "とは限らなかった",
        "とは限りません",
        "とは限らないです",
        "とは限らない",
        "とは限らずに",
        "とは限らなくて",
        "とは限らず",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `かぎり / 限り` expresses an ongoing condition or the known scope of
    // information. The documented attachments include plain predicates,
    // `ANな` / `Nの`, and `Nである`; negative verbs remain intact for the
    // ordinary verb reducer (`あやまらない限り` -> `あやまる`). Keep the
    // direct stem candidate for time/quantity nouns such as `今日限り`, and
    // let enabled dictionaries validate every proposed headword.
    for ending in [
        "かぎりでは",
        "限りでは",
        "かぎりは",
        "限りは",
        "かぎりで",
        "限りで",
        "かぎり",
        "限り",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
            && !stem.ends_with('に')
        {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `N/V(dictionary form) + につれて / につれ` relates two changes. Keep
    // the preceding noun or verb intact for dictionary lookup; literal text
    // and lexicalized `連れて` readings are not rewritten.
    for ending in ["につれて", "につれ"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `N/V(dictionary form) + にしたがって / にしたがい` and the kanji
    // spellings `に従って / に従い` mark a related change or following a
    // standard. Preserve the preceding lexical unit for exact dictionary
    // validation; do not change the selected passage.
    for ending in ["にしたがって", "にしたがい", "に従って", "に従い"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `Nに伴って / Nに伴い` marks a change that accompanies the noun. Strip
    // the complete connector while retaining the preceding phrase for exact
    // dictionary lookup.
    for ending in ["に伴って", "に伴い", "にともなって", "にともない"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // The attributive `Nに伴う / Nに伴った` forms attach directly to a noun
    // in the following text, so the selected word itself ends at the verb.
    for ending in ["にともなった", "に伴った", "にともなう", "に伴う"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `うえに / 上に` adds another fact or property, while `Nの上に` can
    // also describe a physical location. Preserve only a bounded preceding
    // candidate; the installed dictionary decides whether it is useful for
    // this sense, and the selected passage is never changed.
    for ending in ["うえにも", "上にも", "うえに", "上に"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // The Japan Foundation documents `N / V(dictionary form) + とともに`
    // for simultaneous events and related changes, plus predicate forms such
    // as `Aい / ANである / Nである + とともに`. Keep the preceding lexical
    // form and unwrap only the explicit copula; installed dictionaries remain
    // authoritative for every candidate.
    for ending in ["とともに", "と共に", "と同時に"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            out.push(stem.to_owned());
            if let Some(predicate) = stem.strip_suffix("である")
                && !predicate.is_empty()
            {
                out.push(predicate.to_owned());
            }
        }
    }
    // These noun-attached constructions mark a point of view, topic, relation,
    // method, location, scope, target, comparison or contrast. Keep only their
    // lexical noun candidate; do not interpret arbitrary particles or rewrite
    // the selected passage.
    for ending in ["よりも", "よりは", "より"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // Japan Foundation grammar entries document approximate quantities and
    // times (`ぐらい / ごろ`) and scale or degree (`ほど`). Retain the lexical
    // phrase before common particles and kanji spellings; exact dictionary
    // lookup still decides whether the candidate is useful.
    for ending in [
        "ほどではありませんでした",
        "程ではありませんでした",
        "ほどじゃありませんでした",
        "程じゃありませんでした",
        "ほどではなかった",
        "程ではなかった",
        "ほどじゃなかった",
        "程じゃなかった",
        "ほどではありません",
        "程ではありません",
        "ほどじゃありません",
        "程じゃありません",
        "ほどではない",
        "程ではない",
        "ほどじゃない",
        "程じゃない",
        "ほどでした",
        "程でした",
        "ほどだった",
        "程だった",
        "ほどです",
        "程です",
        "ほどだ",
        "程だ",
        "ぐらいには",
        "くらいには",
        "ほどには",
        "程には",
        "ごろから",
        "ころから",
        "頃から",
        "ごろまで",
        "ころまで",
        "頃まで",
        "ぐらいの",
        "くらいの",
        "ほどの",
        "程の",
        "ごろには",
        "ころには",
        "頃には",
        "ぐらいは",
        "くらいは",
        "ほどは",
        "程は",
        "ぐらいも",
        "くらいも",
        "ほども",
        "程も",
        "ごろに",
        "ころに",
        "頃に",
        "ぐらい",
        "くらい",
        "ごろ",
        "ころ",
        "頃",
        "ほど",
        "程",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    for ending in [
        "にとりまして",
        "にとり",
        "にとっては",
        "にとっての",
        "にとって",
        "については",
        "についての",
        "についても",
        "について",
        "につきまして",
        "につき",
        "に関しては",
        "に関する",
        "に関して",
        "にかかわりなく",
        "に限らず",
        "に限って",
        "に限り",
        "におきまして",
        "においては",
        "における",
        "において",
        "に対しては",
        "に対する",
        "に対して",
        "に対し",
        "によっては",
        "によって",
        "によると",
        "による",
        "によれば",
        "により",
        "を通じて",
        "を通して",
        "をめぐって",
        "をめぐる",
        "をはじめとする",
        "をはじめとして",
        "をはじめ",
        "を問わず",
        "は問わず",
        "に比べると",
        "に比べて",
        "に比べ",
        "と比べると",
        "と比べて",
        "と比べ",
        "としては",
        "としても",
        "としての",
        "として",
        "とは違って",
        "とは違い",
        "と違って",
        "と違い",
        "向けだった",
        "向けでした",
        "向けではありませんでした",
        "向けではありません",
        "向けではない",
        "向けである",
        "向けだ",
        "向けに",
        "向けの",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            out.push(stem.to_owned());
        }
    }
    // `Nにもかかわらず / Nにかかわらず` can follow a one-character noun
    // such as `雨`. Keep the bounded noun candidate; exact dictionary lookup
    // prevents unsupported fragments from becoming definitions.
    for ending in ["にもかかわらず", "にかかわらず"] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `Nを除いて / Nを除き / Nを除けば` marks an exception. Include the
    // attributive `Nを除く` form, but avoid leaving sentence particles on the
    // candidate when a longer `除いては / 除いても` ending is present.
    let has_longer_particle_variant = strip_question_ending(word, "を除いては").is_some()
        || strip_question_ending(word, "を除いても").is_some();
    for ending in [
        "を除いては",
        "を除いても",
        "を除けば",
        "を除いて",
        "を除き",
        "を除く",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
            && !(ending == "を除いて" && has_longer_particle_variant)
        {
            out.push(stem.to_owned());
        }
    }
    // Japan Foundation's `上で` covers `Nの上で`, dictionary-form verbs,
    // `Vた上で`, and action nouns followed by `の上で`. Keep the lexical
    // portion for lookup, removing only the explicit `Nの` connector.
    for ending in [
        "うえでは",
        "上では",
        "うえでも",
        "上でも",
        "うえでの",
        "上での",
        "うえで",
        "上で",
        "うえの",
        "上の",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            out.push(stem.strip_suffix('の').unwrap_or(stem).to_owned());
        }
    }
    // `V(dictionary form) / Vた / Nの + ついでに` adds an incidental action
    // to the main action. Keep only explicit noun connectors or bounded verb
    // endings; demonstratives such as `そのついでに` remain literal.
    for ending in [
        "ついでには",
        "ついでにも",
        "ついでの",
        "ついでに",
        "序でには",
        "序でにも",
        "序での",
        "序でに",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
            && !matches!(stem, "この" | "その" | "あの" | "どの")
        {
            if let Some(noun) = stem.strip_suffix('の') {
                if noun.chars().count() > 1 {
                    out.push(noun.to_owned());
                }
            } else if stem.ends_with([
                'う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る', 'た', 'だ',
            ]) {
                out.push(stem.to_owned());
            }
        }
    }
    // `前に / まえに` attaches to a dictionary-form verb or `Nの` phrase.
    // Negative verbs take `うちに` instead, so do not derive `Vない前に`.
    // Require a visible verb ending or the explicit noun connector to avoid
    // treating words such as 名前 and 午前 as temporal constructions.
    for ending in ["前には", "前にも", "前に", "まえには", "まえにも", "まえに"]
    {
        if let Some(stem) = strip_question_ending(word, ending) {
            if let Some(noun) = stem.strip_suffix('の')
                && !noun.is_empty()
            {
                out.push(noun.to_owned());
            } else if stem.chars().count() > 1
                && !stem.ends_with("ない")
                && stem.ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る'])
            {
                out.push(stem.to_owned());
            }
        }
    }
    // `とき / 時` attaches to noun/na-adjective connectors and common plain
    // verb/adjective forms. Keep the phrase before the temporal noun, then use
    // ordinary verb, adjective or copula rules to find dictionary candidates.
    for ending in [
        "ときには",
        "ときにも",
        "ときに",
        "ときは",
        "ときも",
        "とき",
        "時には",
        "時にも",
        "時に",
        "時は",
        "時も",
        "時",
    ] {
        if let Some(stem) = strip_question_ending(word, ending) {
            let has_na_or_no_connector = stem.ends_with(['な', 'の']);
            let has_plain_predicate_ending = stem.ends_with([
                'う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る', 'い', 'た', 'だ',
            ]);
            if stem.chars().count() > 1 && (has_na_or_no_connector || has_plain_predicate_ending) {
                push_na_no_connector_candidates(stem, &mut out);
            }
        }
    }
    // Japan Foundation lists `際 / 際に / 際は` after plain verbs and `Nの`.
    // Retain only those bounded dictionary-form/past predicates or explicit
    // noun connectors; demonstratives such as `この際` are lexical phrases.
    for ending in ["際には", "際に", "際は", "際"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
            && !matches!(stem, "この" | "その" | "あの" | "どの")
        {
            if let Some(noun) = stem.strip_suffix('の') {
                if !noun.is_empty() {
                    out.push(noun.to_owned());
                }
            } else if stem.ends_with([
                'う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る', 'た', 'だ',
            ]) {
                out.push(stem.to_owned());
            }
        }
    }
    // Formal occasion constructions `N/V(dictionary form) + に際して` and
    // `N/V(dictionary form) + にあたって` mark an important event or stage.
    // Keep the preceding phrase as a bounded candidate; exact dictionary
    // entries decide whether it is a useful headword.
    for ending in [
        "に際しましては",
        "に際しましても",
        "に際しまして",
        "に際しては",
        "に際しても",
        "に際して",
        "に際し",
        "にあたりましては",
        "にあたりましても",
        "にあたりまして",
        "にあたっては",
        "にあたっても",
        "にあたって",
        "にあたり",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
        {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `V(dictionary form) / Nの + たびに / 度に` describes a repeated event.
    // Keep the verb intact for ordinary inflection reduction and remove only
    // the explicit noun connector; demonstrative `そのたびに` has no such
    // connector and therefore remains literal.
    for ending in ["たびには", "度には", "たびに", "度に"] {
        if let Some(stem) = strip_question_ending(word, ending) {
            if let Some(noun) = stem.strip_suffix('の') {
                // These demonstrative expressions are written without the
                // noun connector (`そのたびに`, `この度に`, etc.). Keep them
                // literal instead of proposing the final demonstrative kana.
                if !matches!(stem, "その" | "この" | "あの" | "どの") && !noun.is_empty() {
                    out.push(noun.to_owned());
                }
            } else if stem.chars().count() > 1
                && stem.ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る'])
            {
                out.push(stem.to_owned());
            }
        }
    }
    // The Japan Foundation's additive `だけでなく…も` and
    // `ばかりか / ばかりでなく` patterns accept plain predicates, nouns,
    // `ANな`, and `N/ANである`. Japan Foundation also documents particles
    // before or after `だけ`; retain the full phrase and a bounded noun
    // candidate for the supported `に`, `で` and `から` forms.
    for (ending, allows_case_particle) in [
        ("ばかりではなくて", false),
        ("ばかりじゃなくて", false),
        ("ばかりではなく", false),
        ("ばかりじゃなく", false),
        ("ばかりでなく", false),
        ("ばかりか", false),
        ("だけではなくて", true),
        ("だけじゃなくて", true),
        ("だけではなく", true),
        ("だけじゃなく", true),
        ("だけにでなく", true),
        ("だけからでなく", true),
        ("だけでなく", true),
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
        {
            let predicate = stem.strip_suffix("である").unwrap_or(stem);
            push_na_no_connector_candidates(predicate, &mut out);
            if allows_case_particle {
                for particle in ["に", "で", "から"] {
                    if let Some(noun) = stem.strip_suffix(particle)
                        && noun.chars().count() > 1
                    {
                        out.push(noun.to_owned());
                    }
                }
            }
        }
    }
    // `反面 / 半面` marks the contrasting side of a state or action. Accept
    // visible predicate connectors only; `その反面` is a discourse transition
    // and must not be split into a misleading one-character lookup candidate.
    for ending in ["反面", "半面"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
            && !matches!(stem, "この" | "その" | "あの" | "どの")
        {
            if let Some(predicate) = stem.strip_suffix("である") {
                if !predicate.is_empty() {
                    out.push(predicate.to_owned());
                }
            } else if let Some(noun) = stem.strip_suffix("の") {
                if !noun.is_empty() {
                    out.push(noun.to_owned());
                }
            } else if let Some(adjective) = stem.strip_suffix('な') {
                if !adjective.is_empty() {
                    out.push(adjective.to_owned());
                }
            } else if stem.ends_with([
                'う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る', 'い', 'た', 'だ',
            ]) {
                out.push(stem.to_owned());
            }
        }
    }
    // Japan Foundation examples include `Vかどうかは別として` and list the
    // noun-attached `Nは別として` form. Remove only these explicit connectors;
    // recursively generated candidates then use the existing verb rules.
    for ending in ["かどうかは別として", "は別として"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
            && !stem.ends_with("かどうか")
        {
            out.push(stem.to_owned());
        }
    }
    // The Japan Foundation lists `というより` as a clause-level reformulation
    // connector. Preserve the preceding phrase, including common `むしろ`
    // and topic-particle continuations, and expose a copula-free noun or
    // na-adjective candidate when it is explicit.
    for ending in [
        "というよりむしろ",
        "と言うよりむしろ",
        "というよりは",
        "と言うよりは",
        "というよりも",
        "と言うよりも",
        "というより",
        "と言うより",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            push_na_no_connector_candidates(stem, &mut out);
            for copula in ["である", "でした", "です", "だった", "だ"] {
                if let Some(predicate) = stem.strip_suffix(copula)
                    && !predicate.is_empty()
                {
                    out.push(predicate.to_owned());
                }
            }
        }
    }
    // Japan Foundation's `N/S + せいだ / せいで / せいか` patterns allow a
    // noun connector, a plain predicate, and a separate `せいにする`
    // construction. Retain the bounded preceding phrase and let existing
    // conjugation rules reduce its predicate. Dictionary lookup continues to
    // filter any phrase-level candidates.
    for ending in [
        "せいにしませんでした",
        "せいにしなかったです",
        "せいにしなかった",
        "せいにしません",
        "せいにしないです",
        "せいにしない",
        "せいにしていました",
        "せいにしていた",
        "せいにしています",
        "せいにしている",
        "せいにして",
        "せいにしました",
        "せいにした",
        "せいにします",
        "せいにする",
        "せいではありませんでした",
        "せいじゃありませんでした",
        "せいではなかったです",
        "せいじゃなかったです",
        "せいではありません",
        "せいじゃありません",
        "せいではないです",
        "せいじゃないです",
        "せいではなかった",
        "せいじゃなかった",
        "せいであった",
        "せいである",
        "せいだった",
        "せいでした",
        "せいでしょう",
        "せいだろう",
        "せいなんです",
        "せいなんだ",
        "せいです",
        "せいだ",
        "せいで",
        "せいか",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
        {
            push_na_no_connector_candidates(stem, &mut out);
            for copula in ["である", "でした", "です", "だった", "だ"] {
                if let Some(predicate) = stem.strip_suffix(copula)
                    && !predicate.is_empty()
                {
                    out.push(predicate.to_owned());
                }
            }
        }
    }
    // Japan Foundation documents plain noun/adjective/verb predicates before
    // `といっても / とはいえ`; nouns and na-adjectives may use a copula.
    // Keep the phrase and offer only the explicit copula-stripped candidate.
    for ending in ["といっても", "と言っても", "とはいえ", "とは言え"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
        {
            push_na_no_connector_candidates(stem, &mut out);
            for copula in ["である", "だ"] {
                if let Some(predicate) = stem.strip_suffix(copula)
                    && !predicate.is_empty()
                {
                    out.push(predicate.to_owned());
                }
            }
        }
    }
    // `Nをうけて / Nを受けて` is a noun-attached response/effect connector.
    // Preserve the noun phrase as a candidate and let the selected dictionary
    // decide whether it has an exact entry.
    for ending in ["をうけて", "を受けて"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() > 1
        {
            out.push(stem.to_owned());
        }
    }
    // `ものだ / ものではない` follows a plain predicate. Require a visible
    // predicate ending and reject `Nのものだ`, which is possessive rather than
    // the grammatical auxiliary; `ANな` also yields its lexical adjective.
    for ending in [
        "ものではありませんでした",
        "ものじゃありませんでした",
        "ものではなかったです",
        "ものじゃなかったです",
        "ものではありません",
        "ものじゃありません",
        "ものではないです",
        "ものじゃないです",
        "ものではなかった",
        "ものじゃなかった",
        "ものではない",
        "ものじゃない",
        "ものではなくて",
        "ものじゃなくて",
        "ものですよ",
        "ものですね",
        "ものだよ",
        "ものだね",
        "ものだった",
        "ものです",
        "ものだ",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.chars().count() > 1
            && !stem.ends_with('の')
            && stem.ends_with([
                'う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る', 'い', 'た', 'だ', 'な',
            ])
        {
            push_na_no_connector_candidates(stem, &mut out);
        }
    }
    // `言うまでもない / 言うまでもなく` is a fixed Japan Foundation
    // expression; expose its verb headword without trying to tokenize the
    // clause that may precede it.
    for (ending, base) in [
        ("言うまでもありません", "言う"),
        ("言うまでもない", "言う"),
        ("言うまでもなく", "言う"),
        ("いうまでもない", "いう"),
        ("いうまでもなく", "いう"),
    ] {
        if word.ends_with(ending) {
            out.push(base.to_owned());
        }
    }
    // Topic-setting `というと / といえば / といったら` attaches to the
    // expression being raised. Keep that bounded preceding phrase as a lookup
    // candidate without analyzing the rest of the sentence.
    for ending in [
        "と言ったら",
        "と言えば",
        "と言うと",
        "といったら",
        "といえば",
        "というと",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `NしかVません` limits the preceding noun and pairs it with a negative
    // predicate. When the selection contains the whole construction, retain
    // each side separately so ordinary verb morphology can still run.
    let negative_endings = [
        "ませんでした",
        "いませんでした",
        "なかったです",
        "なかった",
        "ありませんでした",
        "いません",
        "ません",
        "ありません",
        "ないです",
        "ない",
        "いない",
        "なくて",
        "なく",
    ];
    if let Some((noun_phrase, predicate)) = word.rsplit_once("しか")
        && !noun_phrase.is_empty()
        && negative_endings
            .iter()
            .any(|ending| predicate.ends_with(ending))
    {
        out.push(noun_phrase.to_owned());
        out.push(predicate.to_owned());
    }
    // `のに` joins a bounded predicate to a contrastive/concessive clause,
    // while nouns and na-adjectives use the `なのに` connection. Keep the
    // predicate intact for the normal verb, adjective and copula reducers.
    if let Some(stem) = word.strip_suffix("なのに")
        && !stem.is_empty()
    {
        out.push(stem.to_owned());
    } else if let Some(stem) = word.strip_suffix("のに")
        && stem.chars().count() > 1
    {
        out.push(stem.to_owned());
    }
    // `ものの` is a written contrastive connector after plain predicates;
    // na-adjectives and nouns use `なものの` and `であるものの`. The
    // discourse form `とはいうものの` keeps its preceding clause as well.
    for ending in [
        "とはいうものの",
        "とは言うものの",
        "であるものの",
        "なものの",
        "ものの",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
            break;
        }
    }
    for ending in [
        "後でも",
        "あとでも",
        "後で",
        "あとで",
        "後に",
        "あとに",
        "後",
        "あと",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.ends_with(['た', 'だ'])
        {
            out.push(stem.to_owned());
        }
    }
    // `Vたばかり` describes an action completed recently. It retains the
    // past verb form so the ordinary tense rules can recover its headword.
    // Keep `ばかりか` out of this list: that is a distinct additive
    // construction, not the recent-completion pattern.
    for ending in [
        "ばかりではありませんでした",
        "ばかりじゃありませんでした",
        "ばかりではなかったです",
        "ばかりじゃなかったです",
        "ばかりだったんです",
        "ばかりなので",
        "ばかりだから",
        "ばかりでした",
        "ばかりだった",
        "ばかりです",
        "ばかりだ",
        "ばかりで",
        "ばかり",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `Vてばかりいる` describes repeatedly or exclusively doing the action.
    // Remove only documented common forms of the auxiliary `いる`, and only
    // when the retained phrase ends at a te/de boundary. The normal verb
    // reducer then proposes the dictionary form (e.g. 遊んで -> 遊ぶ).
    // This stays separate from `Vたばかり`, which marks recent completion.
    for ending in [
        "ばかりいませんでした",
        "ばかりいなかった",
        "ばかりいません",
        "ばかりいない",
        "ばかりいなくて",
        "ばかりいなく",
        "ばかりいました",
        "ばかりいます",
        "ばかりいた",
        "ばかりいて",
        "ばかりいる",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.ends_with(['て', 'で'])
        {
            out.push(stem.to_owned());
        }
    }
    // `Vたとたん(に)` / `Vた途端(に)` marks an immediately following event.
    // Require the retained phrase to end in a past auxiliary so the noun
    // `途端` or an unrelated word ending in `とたん` stays literal.
    for ending in ["とたんに", "途端に", "とたん", "途端"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
            && stem.ends_with(['た', 'だ'])
        {
            out.push(stem.to_owned());
        }
    }
    // `Vた末(に)` / `Vたすえ(に)` retains the verb that precedes a final
    // outcome. Require the past form so `年末` and other lexicalized nouns
    // remain untouched.
    for ending in ["末に", "すえに", "末", "すえ"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.ends_with(['た', 'だ'])
        {
            out.push(stem.to_owned());
        }
    }
    // `Nの末(に)` / `Nのすえ(に)` records the same result after a noun.
    for ending in ["の末に", "のすえに", "の末", "のすえ"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `Vます-stem + 次第` means that the next action starts as soon as the
    // first one is complete. Require an i-row ending so noun `N次第` (depends
    // on N) remains literal; the normal verb candidates resolve the stem.
    for ending in ["次第", "しだい"] {
        if let Some(stem) = word.strip_suffix(ending)
            && (matches!(stem, "来" | "來")
                || stem
                    .chars()
                    .last()
                    .is_some_and(|last| I_ROW.iter().any(|(kana, _)| *kana == last)))
        {
            masu_stem_bases(stem, &mut out);
        }
    }
    // Decision and established-rule clauses put a dictionary or negative verb
    // before ことにする / ことになる. Remove only the bounded auxiliary
    // phrase so the next pass can handle that verb normally (e.g.
    // 手伝うことにしました -> 手伝う, しないことになっています -> しない).
    for ending in [
        "ことにしておりませんでした",
        "ことにしていませんでした",
        "ことにしておりました",
        "ことにしていました",
        "ことにしております",
        "ことにしています",
        "ことにしておった",
        "ことにしていた",
        "ことにしておる",
        "ことにしている",
        "ことにしていません",
        "ことにしていない",
        "ことにしてません",
        "ことにしなかったです",
        "ことにしませんでした",
        "ことにしなかった",
        "ことにしなければ",
        "ことにしません",
        "ことにしない",
        "ことにしましょう",
        "ことにしました",
        "ことにします",
        "ことにしよう",
        "ことにした",
        "ことにする",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    for ending in [
        "ことになってしまいました",
        "ことになってしまった",
        "ことになってしまう",
        "ことになっておりませんでした",
        "ことになっていませんでした",
        "ことになっておりました",
        "ことになっていました",
        "ことになっております",
        "ことになっています",
        "ことになっておった",
        "ことになっていた",
        "ことになっておる",
        "ことになっている",
        "ことにならなかったです",
        "ことになりませんでした",
        "ことにならなかった",
        "ことになりません",
        "ことにならない",
        "ことになりました",
        "ことになります",
        "ことになった",
        "ことになる",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // Vようにする expresses deliberate effort or habit; Vようになる
    // expresses a change in habit or ability. Both accept dictionary,
    // negative, and potential verbs, which the next bounded pass resolves.
    for ending in [
        "ようにしておりませんでした",
        "ようにしていませんでした",
        "ようにしておりました",
        "ようにしていました",
        "ようにしております",
        "ようにしています",
        "ようにしておった",
        "ようにしていた",
        "ようにしておる",
        "ようにしている",
        "ようにしなかったです",
        "ようにしませんでした",
        "ようにしなかった",
        "ようにしません",
        "ようにしない",
        "ようにしましょう",
        "ようにしてください",
        "ようにしました",
        "ようにします",
        "ようにしよう",
        "ようにした",
        "ようにする",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    for ending in [
        "ようになってしまいました",
        "ようになってしまった",
        "ようになってしまう",
        "ようになっておりませんでした",
        "ようになっていませんでした",
        "ようになっておりました",
        "ようになっていました",
        "ようになっております",
        "ようになっています",
        "ようになっておった",
        "ようになっていた",
        "ようになっておる",
        "ようになっている",
        "ようにならなかったです",
        "ようになりませんでした",
        "ようにならなかった",
        "ようになりません",
        "ようにならない",
        "ようになりました",
        "ようになります",
        "ようになった",
        "ようになる",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `ようだ` can present an inference or comparison based on evidence. Keep
    // these reductions after the more specific `ようになる` and `ようにする`
    // rules above, and retain the preceding predicate for normal morphology.
    for ending in [
        "なようではありませんでした",
        "のようではありませんでした",
        "ようではありませんでした",
        "なようじゃありませんでした",
        "のようじゃありませんでした",
        "ようじゃありませんでした",
        "なようではなかったです",
        "のようではなかったです",
        "ようではなかったです",
        "なようじゃなかったです",
        "のようじゃなかったです",
        "ようじゃなかったです",
        "なようではなかった",
        "のようではなかった",
        "ようではなかった",
        "なようじゃなかった",
        "のようじゃなかった",
        "ようじゃなかった",
        "なようではありません",
        "のようではありません",
        "ようではありません",
        "なようじゃありません",
        "のようじゃありません",
        "ようじゃありません",
        "なようではないです",
        "のようではないです",
        "ようではないです",
        "なようじゃないです",
        "のようじゃないです",
        "ようじゃないです",
        "なようではない",
        "のようではない",
        "ようではない",
        "なようじゃない",
        "のようじゃない",
        "ようじゃない",
        "なようだった",
        "のようだった",
        "ようだった",
        "なようでした",
        "のようでした",
        "ようでした",
        "なようでしょう",
        "のようでしょう",
        "ようでしょう",
        "なようだろう",
        "のようだろう",
        "ようだろう",
        "なようです",
        "のようです",
        "ようです",
        "なようだ",
        "のようだ",
        "ようだ",
        "なような",
        "のような",
        "ような",
        "なように",
        "のように",
        "ように",
        "なようで",
        "のようで",
        "ようで",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // Inferential らしい follows a plain predicate, noun or na-adjective.
    // A few common lexicalized adjectives end in the same kana; keep them
    // intact instead of treating らしい as a detachable auxiliary.
    for ending in [
        "らしくありませんでした",
        "らしくなかったです",
        "らしくありません",
        "らしくないです",
        "らしくなかった",
        "らしくなければ",
        "らしくなくて",
        "らしかったです",
        "らしいでしょう",
        "らしいだろう",
        "らしければ",
        "らしかった",
        "らしくて",
        "らしいです",
        "らしく",
        "らしい",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
            && !matches!(stem, "素晴" | "すば" | "いや")
        {
            out.push(stem.to_owned());
        }
    }
    // Informal `っぽい` inference and resemblance forms attach to nouns,
    // adjective stems, and verb dictionary/past/negative forms. Remove only
    // the bounded i-adjective inflections; dictionary lookup validates the
    // retained lexical candidate.
    for ending in [
        "っぽくはありませんでした",
        "っぽくもありませんでした",
        "っぽくはなかったです",
        "っぽくなかったです",
        "っぽくありませんでした",
        "っぽくはありません",
        "っぽくもありません",
        "っぽくありません",
        "っぽくないです",
        "っぽいでしょう",
        "っぽかったです",
        "っぽいです",
        "っぽくなかった",
        "っぽかった",
        "っぽくない",
        "っぽくて",
        "っぽく",
        "っぽい",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `わけではない` / `わけじゃない` softens a negative assertion. The
    // connector before わけ varies by predicate class: verbs and i-adjectives
    // attach directly, na-adjectives use な, and nouns commonly use という.
    // Strip only a bounded copula ending and one of these listed connectors.
    for copula in [
        "ではありませんでした",
        "じゃありませんでした",
        "ではなかったです",
        "じゃなかったです",
        "ではありません",
        "じゃありません",
        "ではないです",
        "じゃないです",
        "ではなかった",
        "じゃなかった",
        "ではない",
        "じゃない",
        "でした",
        "だった",
        "です",
        "だ",
    ] {
        if let Some(before_copula) = strip_question_ending(word, copula) {
            for connector in ["というわけ", "なわけ", "わけ"] {
                if let Some(stem) = before_copula.strip_suffix(connector)
                    && !stem.is_empty()
                {
                    out.push(stem.to_owned());
                }
            }
        }
    }
    for connector in ["というわけ", "なわけ", "わけ"] {
        if let Some(stem) = word.strip_suffix(connector)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // `わけがない` expresses an impossibility, while `わけにはいかない`
    // expresses a constraint on taking an action. Retain the bounded
    // predicate before the construction so normal verb and adjective rules
    // can find its dictionary headword.
    for ending in [
        "わけがありませんでした",
        "わけがなかったです",
        "わけがありません",
        "わけがなかった",
        "わけがないです",
        "わけがない",
        "わけもありませんでした",
        "わけもありません",
        "わけもなかった",
        "わけもない",
        "わけにはいきませんでした",
        "わけにはいかなかったです",
        "わけにはいきません",
        "わけにはいかなかった",
        "わけにはいかないです",
        "わけにはいかない",
        "わけにもいきませんでした",
        "わけにもいきません",
        "わけにもいかなかった",
        "わけにもいかない",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // Common colloquial negative forms use ねえ/ねぇ/ねー in place of ない.
    // Reduce first to the ordinary negative so the verb/adjective rules below
    // can handle the underlying lexical class without guessing it here.
    for ending in ["ねえ", "ねぇ", "ねー"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}ない"));
        }
    }
    // Casual long-e spellings can arise from vowel coalescence in common
    // i-adjectives. Keep this small set lexical and bounded: dictionary lookup
    // still decides whether each resulting standard spelling is a real entry.
    for ending in ["っせえ", "っせー", "っせぇ"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}るさい"));
        }
    }
    for (ending, base) in [
        ("げえ", "ごい"),
        ("げー", "ごい"),
        ("げぇ", "ごい"),
        ("せえ", "さい"),
        ("せー", "さい"),
        ("せぇ", "さい"),
        ("けえ", "かい"),
        ("けー", "かい"),
        ("けぇ", "かい"),
        ("べえ", "ばい"),
        ("べー", "ばい"),
        ("べぇ", "ばい"),
        ("めえ", "まい"),
        ("めー", "まい"),
        ("めぇ", "まい"),
        ("てえ", "たい"),
        ("てー", "たい"),
        ("てぇ", "たい"),
        ("れえ", "ろい"),
        ("れー", "ろい"),
        ("れぇ", "ろい"),
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            if ending.starts_with('せ') && stem.ends_with('っ') {
                continue;
            }
            out.push(format!("{stem}{base}"));
        }
    }
    for (surface, base) in [
        ("つええ", "つよい"),
        ("つえー", "つよい"),
        ("つえぇ", "つよい"),
        ("こええ", "こわい"),
        ("こえー", "こわい"),
        ("こえぇ", "こわい"),
        ("はええ", "はやい"),
        ("はえー", "はやい"),
        ("はえぇ", "はやい"),
        ("ちげえ", "ちがう"),
        ("ちげー", "ちがう"),
        ("ちげぇ", "ちがう"),
    ] {
        if let Some(stem) = word.strip_suffix(surface) {
            out.push(format!("{stem}{base}"));
        }
    }
    if let Some(stem) = word.strip_suffix("しげ")
        && !stem.is_empty()
    {
        // Many i-adjectives form a `-げ` appearance noun with their
        // continuative stem (`楽しげ`, `悲しげ`). Restore the ordinary
        // dictionary adjective as a candidate; exact lookup remains the
        // authority for lexicalized and ambiguous forms.
        out.push(format!("{stem}しい"));
    } else if let Some(stem) = word.strip_suffix('げ')
        && !stem.is_empty()
        && stem != "し"
    {
        // `げ` also follows na-adjective/noun bases (`不安げ`) and other
        // adjective stems (`賢げ`). Keep both bounded base interpretations;
        // the enabled dictionary filters unattested derivations.
        out.push(stem.to_owned());
        out.push(format!("{stem}い"));
    }
    // The productive adjective suffix さ turns an i-adjective into a noun
    // (e.g. 高い → 高さ). Retain the inverse candidate without asserting that
    // an arbitrary word ending in さ is an adjective; an installed dictionary
    // is still the authority on whether the candidate is a real headword.
    if let Some(stem) = word.strip_suffix('さ')
        && !stem.is_empty()
    {
        out.push(format!("{stem}い"));
    }
    // Common i-adjective derivatives form nouns with `-み` and approximate
    // forms with `-め` (e.g. 深み → 深い, 大きめ → 大きい). These are only
    // lookup candidates: dictionary presence filters lexicalized and
    // ambiguous endings such as 読み.
    for ending in ['み', 'め'] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}い"));
        }
    }
    if let Some(stem) = word.strip_suffix('き')
        && !stem.is_empty()
    {
        // Classical attributive adjectives (e.g. 美しき, 高き) retain the
        // ordinary dictionary adjective as a bounded lookup candidate.
        out.push(format!("{stem}い"));
    }
    // Productive colloquial contractions return the original te/de form.
    // A later bounded step applies the ordinary verb-class mappings below.
    // Candidates are checked against installed dictionaries, so ambiguities
    // remain visible rather than guessing the input's lexical class.
    for (ending, connector) in [
        // Inflected てしまう / でしまう forms contract across the auxiliary,
        // not just its dictionary, past and te forms. Normalize all common
        // polite, negative and aspect endings to the retained te/de form.
        ("ちゃいませんでした", "て"),
        ("ちゃいません", "て"),
        ("ちゃいました", "て"),
        ("ちゃいます", "て"),
        ("ちゃわなかった", "て"),
        ("ちゃわない", "て"),
        ("ちゃっていませんでした", "て"),
        ("ちゃっていません", "て"),
        ("ちゃっていました", "て"),
        ("ちゃっています", "て"),
        ("ちゃってなかった", "て"),
        ("ちゃってない", "て"),
        ("ちゃっていなかった", "て"),
        ("ちゃっていない", "て"),
        ("ちゃってました", "て"),
        ("ちゃってます", "て"),
        ("ちゃっていた", "て"),
        ("ちゃっている", "て"),
        ("ちゃってた", "て"),
        ("ちゃってる", "て"),
        ("じゃいませんでした", "で"),
        ("じゃいません", "で"),
        ("じゃいました", "で"),
        ("じゃいます", "で"),
        ("じゃわなかった", "で"),
        ("じゃわない", "で"),
        ("じゃっていませんでした", "で"),
        ("じゃっていません", "で"),
        ("じゃっていました", "で"),
        ("じゃっています", "で"),
        ("じゃってなかった", "で"),
        ("じゃってない", "で"),
        ("じゃっていなかった", "で"),
        ("じゃっていない", "で"),
        ("じゃってました", "で"),
        ("じゃってます", "で"),
        ("じゃっていた", "で"),
        ("じゃっている", "で"),
        ("じゃってた", "で"),
        ("じゃってる", "で"),
        ("ちゃう", "て"),
        ("ちゃった", "て"),
        ("ちゃって", "て"),
        ("ちまう", "て"),
        ("ちまった", "て"),
        ("ちまって", "て"),
        ("じゃう", "で"),
        ("じゃった", "で"),
        ("じゃって", "で"),
        ("じまう", "で"),
        ("じまった", "で"),
        ("じまって", "で"),
        ("とく", "て"),
        ("といた", "て"),
        ("といて", "て"),
        ("どく", "で"),
        ("どいた", "で"),
        ("どいて", "で"),
        ("とります", "て"),
        ("どります", "で"),
        ("とりました", "て"),
        ("どりました", "で"),
        ("とった", "て"),
        ("どった", "で"),
        ("とって", "て"),
        ("どって", "で"),
        ("とる", "て"),
        ("どる", "で"),
        ("てる", "て"),
        ("てた", "て"),
        ("てます", "て"),
        ("でる", "で"),
        ("でた", "で"),
        ("でます", "で"),
        ("たら", "た"),
        ("だら", "だ"),
        ("たり", "た"),
        ("だり", "だ"),
        ("なくちゃ", "ない"),
        ("なくっちゃ", "ない"),
        ("なきゃ", "ない"),
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}{connector}"));
        }
    }
    // The non-finite connectors つつ and ながら take the verb's 連用形.
    // Return dictionary-form candidates through the same godan/ichidan row
    // mapping used for other productive stems; an installed dictionary decides
    // which lexical reading is real.
    for ending in [
        "つつありました",
        "つつありませんでした",
        "つつありまして",
        "つつあります",
        "つつあった",
        "つつあって",
        "つつある",
        "つつあり",
        "ながらも",
        "ながら",
        "つつ",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            stem_bases(stem, &I_ROW, &mut out);
            irregular(stem, "し", "する", &mut out);
            if stem.ends_with('来') {
                out.push(format!("{stem}る"));
            }
        }
    }
    // Purpose clauses use a verb's i-stem before `に行く` / `に来る`
    // (買いに行く, 見に来る). Remove only listed movement-verb forms, then
    // apply the existing i-stem and irregular-verb candidates to the retained
    // action. Dictionary lookup remains authoritative for ambiguous stems.
    for ending in [
        "に行っておりませんでした",
        "に行っていませんでした",
        "に行っておりました",
        "に行っていました",
        "に行っております",
        "に行っています",
        "に行っておった",
        "に行っていた",
        "に行っておる",
        "に行っている",
        "に行ってた",
        "に行ってます",
        "に行ってきた",
        "に行って来た",
        "に行って",
        "に行きませんでした",
        "に行きません",
        "に行きました",
        "に行きます",
        "に行かなかった",
        "に行かない",
        "に行けば",
        "に行こう",
        "に行った",
        "に行く",
        "に来ていました",
        "に来ています",
        "に来ていた",
        "に来ている",
        "に来てた",
        "に来てます",
        "に来ませんでした",
        "に来ません",
        "に来ました",
        "に来ます",
        "に来なかった",
        "に来ない",
        "に来れば",
        "に来よう",
        "に来た",
        "に来て",
        "にきていました",
        "にきています",
        "にきていた",
        "にきている",
        "にきてた",
        "にきてます",
        "にきませんでした",
        "にきません",
        "にきました",
        "にきます",
        "にこなかった",
        "にこない",
        "にくれば",
        "にこよう",
        "にきた",
        "にきて",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            stem_bases(stem, &I_ROW, &mut out);
            irregular(stem, "し", "する", &mut out);
            irregular(stem, "き", "くる", &mut out);
            if stem.ends_with('来') {
                out.push(format!("{stem}る"));
            }
        }
    }
    // Te-form auxiliaries `Vていく` / `Vてくる` describe a change or action
    // unfolding toward or from the speaker's reference point. Strip only the
    // bounded inflected motion verb and leave the original te/de form for the
    // normal verb reducer. Japan Foundation BTS00084 documents forms such as
    // 変わってきました and 減っていく. It also calls out 持っていく／くる and
    // 連れていく／くる as lexicalized compounds, so retain those for literal
    // lookup rather than proposing 持つ or 連れる from this auxiliary rule.
    for ending in [
        "いっていませんでした",
        "いっておりませんでした",
        "いっていました",
        "いっております",
        "いっています",
        "いっていた",
        "いっている",
        "行っていませんでした",
        "行っておりませんでした",
        "行っていました",
        "行っております",
        "行っています",
        "行っていた",
        "行っている",
        "きていませんでした",
        "きておりませんでした",
        "きていました",
        "きております",
        "きています",
        "きていた",
        "きている",
        "来ていませんでした",
        "来ておりませんでした",
        "来ていました",
        "来ております",
        "来ています",
        "来ていた",
        "来ている",
        "いきませんでした",
        "いかなかった",
        "いかなければ",
        "いきました",
        "いきません",
        "いかないで",
        "いかない",
        "いきます",
        "いけば",
        "いかず",
        "いこう",
        "いった",
        "いって",
        "いく",
        "行きませんでした",
        "行かなかった",
        "行かなければ",
        "行きました",
        "行きません",
        "行かないで",
        "行かない",
        "行きます",
        "行けば",
        "行かず",
        "行こう",
        "行った",
        "行って",
        "行く",
        "きませんでした",
        "こなかった",
        "こなければ",
        "きました",
        "きません",
        "こない",
        "きます",
        "くれば",
        "こよう",
        "きた",
        "きて",
        "くる",
        "来ませんでした",
        "来なかった",
        "来なければ",
        "来ました",
        "来ません",
        "来ない",
        "来ます",
        "来れば",
        "来よう",
        "来た",
        "来て",
        "来る",
        // Common conversational contractions of ていく / でいく.
        "った",
        "く",
    ] {
        if let Some(te_form) = strip_question_ending(word, ending)
            && (te_form.ends_with("て") || te_form.ends_with("で"))
            && !matches!(te_form, "持って" | "もって" | "連れて" | "つれて")
        {
            out.push(te_form.to_owned());
        }
    }
    {
        let replace = |out: &mut Vec<String>, ending: &str, replacements: &[&str]| {
            if let Some(stem) = word.strip_suffix(ending) {
                for replacement in replacements {
                    // A bare auxiliary (して, した) is itself the form to unwrap, so its empty stem is kept.
                    if !stem.is_empty() || matches!(ending, "して" | "した") {
                        out.push(format!("{stem}{replacement}"));
                    }
                }
            }
        };
        // Productive tense/connection endings. The same surface ending may belong
        // to several verb classes, so none is guessed to be the one true base.
        for ending in ["った", "って"] {
            replace(&mut out, ending, &["う", "つ", "る"]);
        }
        for ending in ["んだ", "んで"] {
            replace(&mut out, ending, &["ぬ", "ぶ", "む"]);
        }
        // Restore the te/de verb form before the inflected progressive or
        // resultative auxiliary, then let the normal rules resolve its base.
        // This includes common negative, polite, question, and humble forms.
        push_te_iru_bases(word, &mut out);
        for ending in ["いた", "いて"] {
            replace(&mut out, ending, &["く"]);
        }
        for ending in ["いだ", "いで"] {
            replace(&mut out, ending, &["ぐ"]);
        }
        for ending in ["した", "して"] {
            replace(&mut out, ending, &["す", "する"]);
        }
        for ending in ["た", "て"] {
            replace(&mut out, ending, &["る"]);
        }
        for ending in [
            "くはございませんでしたか",
            "くございませんでしたか",
            "くはありませんでしたか",
            "くありませんでしたか",
            "くなさそうでしたか",
            "くはなかったですか",
            "くなかったですか",
            "くはございませんか",
            "くございませんか",
            "くはありませんか",
            "くありませんか",
            "くなさそうですか",
            "くないですか",
            "くはございませんでした",
            "くございませんでした",
            "くはありませんでした",
            "くもありませんでした",
            "くありませんでした",
            "くなさそうでした",
            "くなさそうだった",
            "くはなかったです",
            "くもなかったです",
            "くなかったです",
            "くはございません",
            "くございません",
            "くはありません",
            "くもありません",
            "くありません",
            "くなさそうです",
            "くなさそうだ",
            "くなさそうな",
            "くなさそうに",
            "くなさそうで",
            "くはないです",
            "くもないです",
            "くないです",
            "くはなくて",
            "くもなくて",
            "くなくて",
            "くはなかった",
            "くもなかった",
            "かったです",
            "かった",
            "くなさそう",
            "くはない",
            "くもない",
            "くない",
            "くなかった",
            "くて",
            "く",
            "ければ",
            "かろう",
        ] {
            replace(&mut out, ending, &["い"]);
        }
        // `いい` (also written `良い`) uses the historical `よ` stem for
        // most inflections. Compounds such as かっこいい commonly spell
        // that stem as よ, so retain both dictionary headword spellings.
        for ending in [
            "くはございませんでしたか",
            "くございませんでしたか",
            "くはありませんでしたか",
            "くありませんでしたか",
            "くなさそうでしたか",
            "くはなかったですか",
            "くなかったですか",
            "くはございませんか",
            "くございませんか",
            "くはありませんか",
            "くありませんか",
            "くなさそうですか",
            "くないですか",
            "くはございませんでした",
            "くございませんでした",
            "くはありませんでした",
            "くもありませんでした",
            "くありませんでした",
            "くなさそうでした",
            "くなさそうだった",
            "くはなかったです",
            "くもなかったです",
            "くなかったです",
            "くはございません",
            "くございません",
            "くはありません",
            "くもありません",
            "くありません",
            "くなさそうです",
            "くなさそうだ",
            "くなさそうな",
            "くなさそうに",
            "くなさそうで",
            "くはないです",
            "くもないです",
            "くないです",
            "くなくて",
            "くはなくて",
            "くもなくて",
            "くはなかった",
            "くもなかった",
            "くなかった",
            "くなさそう",
            "くはない",
            "くもない",
            "くない",
            "くて",
            "く",
            "ければ",
            "かったです",
            "かった",
            "さそう",
            "かろう",
        ] {
            if let Some(stem) = word.strip_suffix(ending) {
                if stem.ends_with('良') {
                    out.push(format!("{stem}い"));
                }
                if let Some(prefix) = stem.strip_suffix('よ') {
                    out.push(format!("{prefix}いい"));
                    out.push(format!("{prefix}よい"));
                }
            }
        }
        // Noun/na-adjective copulas are lookup forms of their predicate.
        for ending in [
            "ではありませんでしたか",
            "じゃありませんでしたか",
            "ではなかったですか",
            "じゃなかったですか",
            "ではありませんか",
            "じゃありませんか",
            "ではないですか",
            "じゃないですか",
            "ではなかったか",
            "じゃなかったか",
            "でしたか",
            "だったか",
            "でしょうか",
            "だろうか",
            "ではありませんでした",
            "じゃありませんでした",
            "ではなかったです",
            "じゃなかったです",
            "ではありません",
            "じゃありません",
            "ではないです",
            "じゃないです",
            "ではなかった",
            "じゃなかった",
            "ではない",
            "じゃない",
            "だったでしょう",
            "だっただろう",
            "だったです",
            "であった",
            "である",
            "でしょう",
            "だろう",
            "でした",
            "だった",
            "です",
            "ならば",
            "なら",
        ] {
            replace(&mut out, ending, &[""]);
        }
    }
    for ending in [
        "ませんでしたか",
        "ませんでした",
        "ませんか",
        "ましたか",
        "ました",
        "ましょうか",
        "ましょう",
        "ますか",
        "ます",
    ] {
        if let Some(stem) = word.strip_suffix(ending) {
            stem_bases(stem, &I_ROW, &mut out);
            honorific_suru_stem_bases(stem, &mut out);
            irregular(stem, "し", "する", &mut out);
            irregular(stem, "き", "くる", &mut out);
            // Common honorific godan verbs have a polite i-stem that does
            // not map back through the ordinary i-row rules.
            for (surface, base) in [
                ("っしゃい", "っしゃる"),
                ("らっしゃい", "らっしゃる"),
                ("ください", "くださる"),
                ("なさい", "なさる"),
                ("ござい", "ござる"),
            ] {
                irregular(stem, surface, base, &mut out);
            }
            if stem.ends_with('来') {
                out.push(format!("{stem}る"));
            }
        }
    }
    // Causative and causative-passive godan forms change the final verb kana
    // through its a-row before adding the voice suffix. Spell those endings
    // explicitly so a dictionary-form candidate is available without guessing
    // that the whole surface is an ichidan verb. Ambiguous `させる` families
    // retain plausible `す`, `する` and ichidan candidates; the dictionary is
    // still responsible for confirming a lexical entry.
    for (ending, base) in [
        ("かせられる", "く"),
        ("がせられる", "ぐ"),
        ("たせられる", "つ"),
        ("なせられる", "ぬ"),
        ("ばせられる", "ぶ"),
        ("ませられる", "む"),
        ("らせられる", "る"),
        ("わせられる", "う"),
        ("かされる", "く"),
        ("がされる", "ぐ"),
        ("たされる", "つ"),
        ("なされる", "ぬ"),
        ("ばされる", "ぶ"),
        ("まされる", "む"),
        ("らされる", "る"),
        ("わされる", "う"),
        ("かせる", "く"),
        ("がせる", "ぐ"),
        ("たせる", "つ"),
        ("なせる", "ぬ"),
        ("ばせる", "ぶ"),
        ("ませる", "む"),
        ("らせる", "る"),
        ("わせる", "う"),
        ("させる", "す"),
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}{base}"));
        }
    }
    if let Some(stem) = word.strip_suffix("させられる") {
        if stem.is_empty() {
            out.push("する".to_owned());
        } else {
            out.push(format!("{stem}る"));
            out.push(format!("{stem}す"));
            out.push(format!("{stem}する"));
        }
    }
    // Normalize inflections attached to the passive/cause-passive auxiliary
    // before applying the bounded voice rules above. This covers polite,
    // past, negative and connective endings without maintaining a separate
    // copy of each verb-class combination.
    for ending in [
        "ませんでした",
        "なかったです",
        "ません",
        "ました",
        "なかった",
        "なければ",
        "なくて",
        "ないです",
        "ない",
        "ます",
        "れば",
        "よう",
        "て",
        "た",
        "ず",
        "ぬ",
        "ん",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && (stem.ends_with("られ") || stem.ends_with("され"))
        {
            out.push(format!("{stem}る"));
        }
    }
    // Common respectful requests and humble benefactive phrases keep the
    // lexical verb as an お/ご-prefixed i-stem before ください or いただく.
    // Strip only the auxiliary when the required honorific prefix is present;
    // ordinary ください/いただく lookups therefore remain literal.
    for ending in [
        "くださいませんでしたか",
        "くださいませんか",
        "くださいますか",
        "くださいませんでした",
        "くださいません",
        "くださいましたら",
        "くださいました",
        "ください",
        "くださいます",
        "くださった",
        "くださって",
        "くださる",
        "いただけませんでしたか",
        "いただけませんか",
        "いただけましたか",
        "いただけますか",
        "いただけませんでした",
        "いただけません",
        "いただけましたら",
        "いただけました",
        "いただけます",
        "いただけない",
        "いただけなかった",
        "いただければ",
        "いただきませんでした",
        "いただきません",
        "いただきましたら",
        "いただきました",
        "いただいて",
        "いただいた",
        "いただく",
    ] {
        if let Some(stem) = word.strip_suffix(ending) {
            honorific_verb_stem_bases(stem, &mut out);
        }
    }
    // The independently documented humble construction お/ご + verb stem or
    // verbal noun + いたす has its own auxiliary before the lexical action.
    // Strip only listed inflections and retain a dictionary-validated action
    // candidate; do not import the bundled KOReader/Yomichan rule table.
    for ending in [
        "いたしませんでした",
        "いたしません",
        "いたしましたら",
        "いたしました",
        "いたしましょう",
        "いたします",
        "いたして",
        "いたした",
        "いたさなかった",
        "いたさない",
        "いたさず",
        "いたす",
    ] {
        if let Some(stem) = strip_question_ending(word, ending) {
            honorific_ita_stem_bases(stem, &mut out);
        }
    }
    // The formal humble pattern お/ご + lexical stem + 申し上げる is also
    // productive in reading text (for example ご説明申し上げます). Keep it
    // distinct from いたす: ご-marked verbal nouns take する, while お-marked
    // verb stems use the regular bounded stem reducer. Dictionary lookup still
    // decides whether a proposed headword exists.
    for ending in [
        "申し上げておりませんでした",
        "申し上げておりません",
        "申し上げておりました",
        "申し上げております",
        "申し上げていました",
        "申し上げています",
        "申し上げている",
        "申し上げていた",
        "申し上げませんでした",
        "申し上げません",
        "申し上げましたら",
        "申し上げました",
        "申し上げましょう",
        "申し上げます",
        "申し上げなかった",
        "申し上げない",
        "申し上げれば",
        "申し上げず",
        "申し上げて",
        "申し上げた",
        "申し上げる",
    ] {
        if let Some(stem) = strip_question_ending(word, ending) {
            honorific_moshiage_stem_bases(stem, &mut out);
        }
    }
    // Respectful おVなさる / ごNなさる uses the same lexical stems as
    // おVになる, but conjugates the honorific auxiliary なさる. The
    // Cultural Affairs Agency and Japan Foundation both document this form.
    for ending in [
        "なさいませんでした",
        "なさいません",
        "なさいましたら",
        "なさいました",
        "なさいましょう",
        "なさいます",
        "なさらなかった",
        "なさらない",
        "なさって",
        "なさった",
        "なさる",
        "なさい",
    ] {
        if let Some(stem) = strip_question_ending(word, ending) {
            honorific_nasaru_stem_bases(stem, &mut out);
        }
    }
    // Respectful お/ご + verb-stem + になる phrases retain the lexical
    // verb's i-stem under the polite auxiliary. This independently-authored
    // grammar path does not use KOReader's bundled Yomichan rule table.
    for ending in [
        "になっていらっしゃいませんでした",
        "になっていらっしゃいません",
        "になっていらっしゃらなかった",
        "になっていらっしゃらない",
        "になっていらっしゃいました",
        "になっていらっしゃいます",
        "になっていらっしゃった",
        "になっていらっしゃって",
        "になっていらっしゃる",
        "になっていました",
        "になっております",
        "になっています",
        "になり",
        "になりませんでしたか",
        "になりませんか",
        "になりましたか",
        "になりますか",
        "になられました",
        "になられた",
        "になりましたら",
        "になっていた",
        "になっている",
        "になりました",
        "にならない",
        "になりません",
        "になった",
        "になって",
        "になります",
        "になる",
    ] {
        if let Some(stem) = word.strip_suffix(ending) {
            honorific_verb_stem_bases(stem, &mut out);
        }
    }
    // `ぬ` is also the negative auxiliary on an irrealis verb stem (e.g.
    // `読まぬ`). It can be confused with the homographic completive auxiliary,
    // so this only proposes candidates and leaves exact lookup authoritative.
    for ending in [
        "なかったですか",
        "なかったです",
        "なくありませんでした",
        "なくはありませんでした",
        "なくありません",
        "なくはありません",
        "ないで",
        "ないです",
        "なかった",
        "なくて",
        "なければ",
        "ないですか",
        "ない",
        "ず",
        "ぬ",
        "ん",
    ] {
        if let Some(stem) = word.strip_suffix(ending) {
            negative_stem_bases(stem, &mut out);
        }
    }
    // Intent clauses use a verb volitional followed by とおもう / と思う.
    // Remove only the inflected thinking auxiliary; the next bounded pass
    // reduces the retained volitional to its dictionary form (e.g.
    // 読もうと思っていました -> 読もう -> 読む). The installed dictionary
    // remains the authority on whether that candidate is a real headword.
    for ending in [
        "と思っておりませんでした",
        "と思っておりません",
        "と思っていませんでした",
        "と思っていません",
        "と思っておりました",
        "と思っていました",
        "と思っております",
        "と思っています",
        "と思っておった",
        "と思っていた",
        "と思っておる",
        "と思っている",
        "と思ってた",
        "と思ってます",
        "と思いました",
        "と思います",
        "と思いませんでした",
        "と思いません",
        "と思わなかったです",
        "と思わなかった",
        "と思わない",
        "と思わず",
        "と思ってなかったです",
        "と思ってなかった",
        "と思ってない",
        "と思った",
        "と思う",
        "とおもっておりませんでした",
        "とおもっておりません",
        "とおもっていませんでした",
        "とおもっていません",
        "とおもっておりました",
        "とおもっていました",
        "とおもっております",
        "とおもっています",
        "とおもっておった",
        "とおもっていた",
        "とおもっておる",
        "とおもっている",
        "とおもってた",
        "とおもってます",
        "とおもいました",
        "とおもいます",
        "とおもった",
        "とおもう",
        "とおもいませんでした",
        "とおもいません",
        "とおもわなかったです",
        "とおもわなかった",
        "とおもわない",
        "とおもわず",
        "とおもってなかったです",
        "とおもってなかった",
        "とおもってない",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // V-る / V-ない + つもり expresses intention. The nominal phrase can
    // take a bounded set of copula, negative, past and question endings; retain
    // only the verb phrase so the next pass can resolve its dictionary form.
    // These independently-authored candidates do not assert whether an
    // ambiguous spelling is actually a verb.
    for ending in [
        "つもりではありませんでした",
        "つもりじゃありませんでした",
        "つもりはありませんでした",
        "つもりではなかったです",
        "つもりじゃなかったです",
        "つもりはなかったです",
        "つもりではありません",
        "つもりじゃありません",
        "つもりはありません",
        "つもりではなかった",
        "つもりじゃなかった",
        "つもりはなかった",
        "つもりではないです",
        "つもりじゃないです",
        "つもりはないです",
        "つもりではない",
        "つもりじゃない",
        "つもりはない",
        "つもりでした",
        "つもりだった",
        "つもりです",
        "つもりだ",
        "つもりで",
        "つもり",
    ] {
        if let Some(stem) = strip_question_ending(word, ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // A verb volitional followed by とする means to try or be about to do
    // something. Remove only the following auxiliary so the next bounded
    // pass can normalize the volitional itself (e.g. 読もうとしていた → 読もう).
    for ending in [
        "としておりませんでした",
        "としていませんでした",
        "としておりません",
        "としていません",
        "としておりました",
        "としていました",
        "としております",
        "としています",
        "としておった",
        "としていた",
        "としておる",
        "としている",
        "としてた",
        "として",
        "としなかったです",
        "としませんでした",
        "としなかった",
        "としません",
        "としました",
        "としなければ",
        "としない",
        "とした",
        "とします",
        "とする",
        "とし",
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
    // Aspect, trial, motion, benefactive, request and desiderative auxiliaries
    // can follow a te/de form. Return that form for the next bounded
    // deconjugation step.
    // This is independently-authored grammar coverage rather than KOReader's
    // bundled GPL rule table.
    for &ending in TE_DE_AUXILIARIES
        .iter()
        .chain(TE_HOSHII_ENDINGS.iter())
        .chain(TE_ARU_ENDINGS.iter())
    {
        if let Some(stem) = strip_question_ending(word, ending)
            && stem.ends_with(['て', 'で'])
            && !matches!(stem, "持って" | "もって" | "連れて" | "つれて")
        {
            out.push(stem.to_owned());
        }
    }
    for ending in ["られる", "させる"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            out.push(format!("{stem}る"));
        }
    }
    for ending in ["れば", "よう", "ろ", "よ"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            // Do not treat compound suru imperatives as ichidan `-ろ/-よ`
            // forms; their lexical base is supplied by the irregular rules
            // below (`勉強しろ` / `勉強せよ` -> `勉強する`).
            // A causative stem keeps its a-row syllable before せ
            // (`書かせよ`, `食べさせよ` -> `書かせる`, `食べさせる`).
            if (ending == "ろ" && stem.ends_with('し'))
                || (ending == "よ" && stem.ends_with('せ') && !after_a_row(stem, 'せ'))
                || (ending == "よう" && matches!(stem.chars().last(), Some('し' | 'こ')))
            {
                // `話せよ` is the godan imperative `話せ` with the particle よ.
                if ending == "よ" && stem.chars().count() > 1 {
                    row_base(stem, &E_ROW, &mut out);
                }
                continue;
            }
            out.push(format!("{stem}る"));
        }
    }
    // Godan imperative endings use the e-row syllable followed by the
    // corresponding dictionary-row ending. The lexical stem commonly ends
    // in kanji, so this maps the surface suffix directly.
    for (ending, base) in [
        ("え", "う"),
        ("け", "く"),
        ("げ", "ぐ"),
        ("せ", "す"),
        ("て", "つ"),
        ("ね", "ぬ"),
        ("べ", "ぶ"),
        ("め", "む"),
        ("れ", "る"),
    ] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
            && !stem.starts_with('っ')
        {
            out.push(format!("{stem}{base}"));
        }
    }
    if let Some(stem) = word.strip_suffix('ば') {
        row_base(stem, &E_ROW, &mut out);
    }
    if let Some(stem) = word.strip_suffix('う') {
        row_base(stem, &O_ROW, &mut out);
    }
    // Desiderative endings attach to the same stem as polite -masu.
    for ending in ["たい", "たかった", "たくない", "たくなかった", "たくて"] {
        if let Some(stem) = word.strip_suffix(ending) {
            masu_stem_bases(stem, &mut out);
        }
    }
    // Polite imperatives and excess/appearance predicates use the same
    // i-row stems as polite verbs. Adjective and nominal readings remain
    // possible alongside the verb readings when the dictionary has them.
    for ending in ["なさい", "すぎる", "過ぎる", "そう"] {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            stem_bases(stem, &I_ROW, &mut out);
            irregular(stem, "し", "する", &mut out);
            irregular(stem, "き", "くる", &mut out);
            if ending != "なさい" {
                out.push(format!("{stem}い"));
                if ending == "そう" {
                    out.push(stem.to_owned());
                }
            }
        }
    }
    // The common ら抜き potential of 来る has kana, simplified-kanji and
    // traditional-kanji spellings. Preserve the source spelling in each
    // dictionary candidate and unwrap common finite forms without treating
    // unrelated e-row verbs as 来る.
    for (ending, base) in [
        ("これませんでした", "くる"),
        ("これません", "くる"),
        ("これました", "くる"),
        ("これます", "くる"),
        ("これなかった", "くる"),
        ("これない", "くる"),
        ("これれば", "くる"),
        ("これて", "くる"),
        ("これた", "くる"),
        ("これる", "くる"),
        ("来れませんでした", "来る"),
        ("来れません", "来る"),
        ("来れました", "来る"),
        ("来れます", "来る"),
        ("来れなかった", "来る"),
        ("来れない", "来る"),
        ("来れれば", "来る"),
        ("来れて", "来る"),
        ("来れた", "来る"),
        ("来れる", "来る"),
        ("來れませんでした", "來る"),
        ("來れません", "來る"),
        ("來れました", "來る"),
        ("來れます", "來る"),
        ("來れなかった", "來る"),
        ("來れない", "來る"),
        ("來れれば", "來る"),
        ("來れて", "來る"),
        ("來れた", "來る"),
        ("來れる", "來る"),
    ] {
        if let Some(prefix) = strip_question_ending(word, ending) {
            out.push(format!("{prefix}{base}"));
        }
    }
    for (surface, base) in [
        ("される", "する"),
        ("させる", "する"),
        ("こさせる", "くる"),
        ("できる", "する"),
        ("こられる", "くる"),
        ("来られる", "来る"),
        ("来よう", "来る"),
        ("来れば", "来る"),
        ("来い", "来る"),
        ("きた", "くる"),
        ("きて", "くる"),
        ("すれば", "する"),
        ("しよう", "する"),
        ("しろ", "する"),
        ("せよ", "する"),
        ("くれば", "くる"),
        ("こよう", "くる"),
        ("こい", "くる"),
    ] {
        if let Some(stem) = word.strip_suffix(surface) {
            out.push(format!("{stem}{base}"));
        }
    }
    // `ずる` has a common `じる` surface variant in past, te, negative,
    // polite, conditional and imperative forms. Keep it alongside the
    // productive `じる` candidate; the installed dictionary resolves which
    // lexical entry exists.
    for ending in [
        "じなさい",
        "じませんでした",
        "じましょう",
        "じすぎる",
        "じません",
        "じました",
        "じます",
        "じなかった",
        "じなければ",
        "じなくて",
        "じない",
        "じれば",
        "じよう",
        "じそう",
        "じろ",
        "じよ",
        "ざれる",
        "ぜられる",
        "ぜる",
        "じて",
        "じた",
        "じず",
    ] {
        if let Some(stem) = word.strip_suffix(ending) {
            out.push(format!("{stem}ずる"));
        }
    }
    if let Some(stem) = word.strip_suffix("じる") {
        out.push(format!("{stem}ずる"));
    }
    if let Some(stem) = word.strip_suffix("ずる") {
        out.push(format!("{stem}じる"));
    }
    // Older dictionaries retain 為る as the headword spelling for する.
    // Recognize its common inflections without rewriting the selected text.
    for ending in [
        "為しませんでした",
        "為しません",
        "為しましょう",
        "為しました",
        "為します",
        "為さなかった",
        "為さない",
        "為さず",
        "為される",
        "為させる",
        "為せば",
        "為そう",
        "為しよう",
        "為しろ",
        "為せよ",
        "為して",
        "為した",
        "為せる",
    ] {
        if let Some(stem) = word.strip_suffix(ending) {
            out.push(format!("{stem}為る"));
        }
    }
    for ending in ["れる", "せる"] {
        if let Some(stem) = word.strip_suffix(ending) {
            row_base(stem, &A_ROW, &mut out);
        }
    }
    if let Some(stem) = word.strip_suffix('る') {
        row_base(stem, &E_ROW, &mut out);
    }
    for (surface, base) in [
        ("した", "する"),
        ("して", "する"),
        ("きた", "くる"),
        ("きて", "くる"),
        ("こない", "くる"),
        ("できる", "する"),
    ] {
        if word == surface {
            out.push(base.into());
        }
    }
    for ending in ["った", "って"] {
        if let Some(stem) = word.strip_suffix(ending)
            && (stem.ends_with('行') || stem.ends_with('い'))
        {
            out.push(format!("{stem}く"));
        }
    }
    // A few common literary and dialectal godan-u verbs retain the older
    // うた/うて past and connective forms rather than shifting to った/って.
    for ending in ["うた", "うて"] {
        if let Some(stem) = word.strip_suffix(ending) {
            out.push(format!("{stem}う"));
        }
    }
    // The negative imperative is a dictionary verb followed by な. Restrict
    // this to kana-final verb spellings to avoid stripping the sentence-final
    // particle from ordinary nouns and names.
    if let Some(verb) = word.strip_suffix('な')
        && verb.chars().last().is_some_and(|last| {
            matches!(
                last,
                'る' | 'う' | 'く' | 'ぐ' | 'す' | 'つ' | 'ぬ' | 'ぶ' | 'む'
            )
        })
    {
        out.push(verb.to_owned());
    }
    // The formal passive of a suru verb (`愛せられる`, `勉強せられる`). A
    // godan causative passive (`書かせられる`) keeps its a-row syllable and
    // is reduced by the voice rules instead.
    if let Some(stem) = word.strip_suffix("せられる")
        && !stem.is_empty()
        && !after_a_row(word, 'せ')
    {
        out.push(format!("{stem}する"));
    }
    // A bare continuative (masu) stem names the verb on its own (`書き`,
    // `食べ`) and starts compounds such as `食べすぎ`. KOReader's table has
    // the same reduction; the installed dictionary still decides the entry.
    // Keep it bounded: a kanji followed by one stem kana, or a known
    // auxiliary stem, so lone kana, fragments and finished words such as
    // `ください` or `ほしい` gain no invented verbs.
    if continuative_stem(word) {
        masu_stem_bases(word, &mut out);
    }
    out.retain(|base| !base.is_empty() && base != word);
    out
}

/// Whether `word` reads as a verb's continuative stem: a kanji and one
/// i-row or e-row kana, or a stem ending in a known auxiliary's stem.
fn continuative_stem(word: &str) -> bool {
    let mut chars = word.chars().rev();
    let (Some(last), Some(before)) = (chars.next(), chars.next()) else {
        return false;
    };
    let stem_kana = I_ROW
        .iter()
        .chain(E_ROW.iter())
        .any(|(kana, _)| *kana == last);
    if stem_kana && matches!(before, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}') {
        return true;
    }
    if [
        "すぎ",
        "過ぎ",
        "させ",
        "られ",
        "ちゃい",
        "じゃい",
        "ちまい",
        "じまい",
        "とき",
        "どき",
    ]
    .iter()
    .any(|ending| word.len() > ending.len() && word.ends_with(ending))
    {
        return true;
    }
    // A godan causative or passive stem keeps its a-row syllable (`書かせ`,
    // `読まれ`).
    matches!(last, 'せ' | 'れ')
        && A_ROW.iter().any(|(kana, _)| *kana == before)
        && chars.next().is_some()
}

/// Whether the syllable before the last `marker` in `text` is an a-row kana.
fn after_a_row(text: &str, marker: char) -> bool {
    text.rfind(marker).is_some_and(|at| {
        text[..at]
            .chars()
            .last()
            .is_some_and(|last| A_ROW.iter().any(|(kana, _)| *kana == last))
    })
}

/// Strip a known Japanese predicate ending with an optional sentence-final
/// question particle. The ending is always supplied by a bounded grammar rule;
/// this does not blindly remove `か` from arbitrary dictionary headwords.
fn strip_question_ending<'a>(word: &'a str, ending: &str) -> Option<&'a str> {
    word.strip_suffix(ending).or_else(|| {
        word.strip_suffix('か')
            .and_then(|without_question| without_question.strip_suffix(ending))
    })
}

fn push_na_no_connector_candidates(stem: &str, out: &mut Vec<String>) {
    if stem.is_empty() {
        return;
    }
    out.push(stem.to_owned());
    for connector in ['な', 'の'] {
        if let Some(stem) = stem.strip_suffix(connector)
            && !stem.is_empty()
        {
            out.push(stem.to_owned());
        }
    }
}

const I_ROW: [(char, char); 9] = [
    ('い', 'う'),
    ('き', 'く'),
    ('ぎ', 'ぐ'),
    ('し', 'す'),
    ('ち', 'つ'),
    ('に', 'ぬ'),
    ('び', 'ぶ'),
    ('み', 'む'),
    ('り', 'る'),
];
const A_ROW: [(char, char); 9] = [
    ('わ', 'う'),
    ('か', 'く'),
    ('が', 'ぐ'),
    ('さ', 'す'),
    ('た', 'つ'),
    ('な', 'ぬ'),
    ('ば', 'ぶ'),
    ('ま', 'む'),
    ('ら', 'る'),
];
const O_ROW: [(char, char); 9] = [
    ('お', 'う'),
    ('こ', 'く'),
    ('ご', 'ぐ'),
    ('そ', 'す'),
    ('と', 'つ'),
    ('の', 'ぬ'),
    ('ぼ', 'ぶ'),
    ('も', 'む'),
    ('ろ', 'る'),
];
const E_ROW: [(char, char); 9] = [
    ('え', 'う'),
    ('け', 'く'),
    ('げ', 'ぐ'),
    ('せ', 'す'),
    ('て', 'つ'),
    ('ね', 'ぬ'),
    ('べ', 'ぶ'),
    ('め', 'む'),
    ('れ', 'る'),
];

fn stem_bases(stem: &str, row: &[(char, char)], out: &mut Vec<String>) {
    if stem.is_empty() {
        return;
    }
    out.push(format!("{stem}る")); // ichidan
    row_base(stem, row, out);
}

fn negative_stem_bases(stem: &str, out: &mut Vec<String>) {
    if stem == "あら" {
        out.push("ある".into());
        return;
    }
    stem_bases(stem, &A_ROW, out);
    irregular(stem, "し", "する", out);
    irregular(stem, "こ", "くる", out);
    if let Some(prefix) = stem.strip_suffix('せ')
        && !prefix
            .chars()
            .last()
            .is_some_and(|last| A_ROW.iter().any(|(kana, _)| *kana == last))
    {
        // `勉強せず` is a negative form of the verbal noun 勉強する, while
        // a godan causative such as `行かせず` must keep 行かせる.
        out.push(format!("{prefix}する"));
    }
    if stem.ends_with('来') {
        out.push(format!("{stem}る"));
    }
}

fn masu_stem_bases(stem: &str, out: &mut Vec<String>) {
    stem_bases(stem, &I_ROW, out);
    if matches!(stem, "き" | "来" | "來") {
        out.push("くる".to_owned());
        out.push(
            match stem {
                "來" => "來る",
                _ => "来る",
            }
            .to_owned(),
        );
    }
    if let Some(prefix) = stem.strip_suffix('し') {
        out.push(format!("{prefix}する"));
    }
}

fn honorific_verb_stem_bases(stem: &str, out: &mut Vec<String>) {
    let Some(stem) = honorific_prefix_stem(stem) else {
        return;
    };

    stem_bases(stem, &I_ROW, out);
    // Compound verbal nouns can take する after ご (e.g. ご利用). Avoid
    // inventing that reading for an ordinary verb i-stem such as 読み.
    if !I_ROW.iter().any(|(kana, _)| stem.ends_with(*kana)) {
        out.push(format!("{stem}する"));
    }
}

fn honorific_ita_stem_bases(stem: &str, out: &mut Vec<String>) {
    let Some(prefixed) = honorific_prefix_stem(stem) else {
        return;
    };
    if stem.starts_with('ご') {
        // The documented ごNいたす construction takes a verbal noun; keep
        // only its する candidate and let an installed dictionary validate it.
        out.push(format!("{prefixed}する"));
        return;
    }
    // The Japan Foundation lists these verbs as exceptions to おVいたす.
    // Suppress their otherwise valid dictionary candidates instead of
    // presenting an ungrammatical honorific reduction.
    if matches!(prefixed, "あげ" | "もらい" | "言い" | "し" | "見") {
        return;
    }
    honorific_verb_stem_bases(stem, out);
}

fn honorific_moshiage_stem_bases(stem: &str, out: &mut Vec<String>) {
    let Some(prefixed) = honorific_prefix_stem(stem) else {
        return;
    };
    if stem.starts_with('ご') {
        out.push(format!("{prefixed}する"));
    } else {
        honorific_verb_stem_bases(stem, out);
    }
}

fn honorific_nasaru_stem_bases(stem: &str, out: &mut Vec<String>) {
    let Some(prefixed) = honorific_prefix_stem(stem) else {
        return;
    };
    if stem.starts_with('ご') {
        out.push(format!("{prefixed}する"));
    } else {
        honorific_verb_stem_bases(stem, out);
    }
}

fn honorific_suru_stem_bases(stem: &str, out: &mut Vec<String>) {
    let Some(stem) = honorific_prefix_stem(stem) else {
        return;
    };
    let stem = stem.strip_suffix('し').unwrap_or(stem);
    stem_bases(stem, &I_ROW, out);
    if !I_ROW.iter().any(|(kana, _)| stem.ends_with(*kana)) {
        out.push(format!("{stem}する"));
    }
}

fn honorific_prefix_stem(stem: &str) -> Option<&str> {
    stem.strip_prefix('お')
        .or_else(|| stem.strip_prefix('ご'))
        .filter(|stem| !stem.is_empty())
}

fn row_base(stem: &str, row: &[(char, char)], out: &mut Vec<String>) {
    let Some(last) = stem.chars().last() else {
        return;
    };
    if let Some((_, ending)) = row.iter().find(|(kana, _)| *kana == last) {
        let prefix = &stem[..stem.len() - last.len_utf8()];
        out.push(format!("{prefix}{ending}"));
    }
}
fn irregular(stem: &str, ending: &str, base: &str, out: &mut Vec<String>) {
    if let Some(prefix) = stem.strip_suffix(ending) {
        out.push(format!("{prefix}{base}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_tari_listings_offer_each_completed_verb() {
        for (surface, expected) in [
            ("食べたり飲んだりします", &["食べる", "飲む"][..]),
            ("読んだり書いたりしました", &["読む", "書く"][..]),
            ("見たり聞いたりしていました", &["見る", "聞く"][..]),
            ("食べたり", &["食べる"][..]),
            ("飲んだり", &["飲む"][..]),
        ] {
            let found = candidates(surface);
            for &base in expected {
                assert!(
                    found.iter().any(|(candidate, _)| candidate == base),
                    "{surface} should propose {base}: {found:?}"
                );
            }
            assert!(found.len() <= MAX_CANDIDATES);
        }

        for surface in ["たりする", "だりする"] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| matches!(candidate.as_str(), "食べる" | "飲む")),
                "an unanchored listing marker must not invent a verb: {surface}"
            );
        }
    }

    #[test]
    fn te_kara_de_naito_prerequisite_forms_reach_the_preceding_verb() {
        for (surface, base) in [
            ("確認してからでないと使えません", "確認する"),
            ("提出してからでなければ審査に進めません", "提出する"),
            ("調べてからじゃないと答えられない", "調べる"),
            ("聞いてからじゃなければ決められない", "聞く"),
        ] {
            let found = candidates(surface);
            assert!(
                found.iter().any(|(candidate, _)| candidate == base),
                "{surface} should propose {base}: {found:?}"
            );
            assert!(found.len() <= MAX_CANDIDATES);
        }

        for noun_phrase in ["昼からでないと間に合わない", "駅からじゃないと行けない"]
        {
            assert!(
                !candidates(noun_phrase)
                    .iter()
                    .any(|(candidate, _)| matches!(candidate.as_str(), "昼" | "駅")),
                "a noun followed by から must not be reduced as a verb: {noun_phrase}"
            );
        }
        assert!(
            !candidates("確認してからでないと実行します")
                .iter()
                .any(|(candidate, _)| candidate == "確認する"),
            "the construction should require its negative result clause"
        );
        assert!(
            !candidates("確認してからでないと実行します。あとで困らない")
                .iter()
                .any(|(candidate, _)| candidate == "確認する"),
            "a later sentence must not supply the prerequisite's negative result"
        );
    }

    #[test]
    fn te_bakari_iru_forms_propose_the_underlying_verb() {
        for (surface, base) in [
            ("遊んでばかりいる", "遊ぶ"),
            ("ゲームしてばかりいます", "ゲームする"),
            ("食べてばかりいた", "食べる"),
            ("働いてばかりいませんでした", "働く"),
            ("読んでばかりいませんか", "読む"),
        ] {
            let found = candidates(surface);
            assert!(
                found.iter().any(|(candidate, _)| candidate == base),
                "{surface} should propose {base}: {found:?}"
            );
            assert!(found.len() <= MAX_CANDIDATES);
        }

        for surface in ["本ばかりいる", "ばかりいる", "ばかりいました"] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == "本" || candidate.is_empty()),
                "{surface} must not produce an unanchored candidate"
            );
        }
    }

    #[test]
    fn colloquial_long_e_forms_reach_bounded_dictionary_candidates() {
        for (surface, base) in [
            ("すげえ", "すごい"),
            ("すげー", "すごい"),
            ("うるせえ", "うるさい"),
            ("うっせぇ", "うるさい"),
            ("やべえ", "やばい"),
            ("たけえ", "たかい"),
            ("うめえ", "うまい"),
            ("おもしれえ", "おもしろい"),
            ("つええ", "つよい"),
            ("こええ", "こわい"),
            ("はええ", "はやい"),
            ("ちげえ", "ちがう"),
            ("見てえ", "見る"),
        ] {
            assert!(
                candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == base),
                "missing colloquial dictionary candidate for {surface}: {base}"
            );
        }
        assert!(
            candidates("っせえ").is_empty(),
            "unexpected candidates for an unanchored fragment: {:?}",
            candidates("っせえ")
        );
    }

    #[test]
    fn appearance_ge_suffix_keeps_bounded_dictionary_candidates() {
        for (surface, base) in [
            ("悲しげ", "悲しい"),
            ("楽しげ", "楽しい"),
            ("不安げ", "不安"),
            ("賢げ", "賢い"),
            ("寒げ", "寒い"),
        ] {
            assert!(
                candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == base),
                "missing appearance-form candidate for {surface}: {base}"
            );
        }
        assert!(candidates("げ").is_empty());
        let fragment = candidates("しげ");
        assert!(
            !fragment.iter().any(|(candidate, _)| candidate == "しい"),
            "unexpected appearance candidate for a one-kana fragment: {fragment:?}"
        );
    }

    #[test]
    fn verb_difficulty_compounds_reach_bounded_dictionary_candidates() {
        for (surface, base) in [
            ("読みがたい", "読む"),
            ("食べがたかった", "食べる"),
            ("理解し難い", "理解する"),
            ("読みづらい", "読む"),
            ("食べづらかった", "食べる"),
            ("待ち辛い", "待つ"),
        ] {
            let found = candidates(surface);
            assert!(
                found.iter().any(|(candidate, _)| candidate == base),
                "{surface} should propose {base}: {found:?}"
            );
            assert!(found.len() <= MAX_CANDIDATES);
        }

        for surface in ["がたい", "難い", "づらい", "辛い", "ありがたかった"] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == "ある"),
                "{surface} must not produce an unrelated `ある` candidate"
            );
        }
    }

    #[test]
    fn focus_particle_sae_keeps_noun_and_verb_candidates_bounded() {
        for (surface, base) in [
            ("あなたさえ", "あなた"),
            ("会社でさえ", "会社"),
            ("彼にさえ相談しなかった", "彼"),
            ("大学にさえ入れれば", "大学"),
            ("大学にさえ入れれば、お金持ちになれる", "大学"),
            ("暇さえあれば", "暇"),
            ("ことさえあれば何とかなる", "こと"),
            ("ひとさえいれば大丈夫", "ひと"),
            ("人さえいれば何も怖くない", "人"),
            ("クラシック音楽さえ聞いていれば", "クラシック音楽"),
            ("クラシック音楽さえ聞いていれば幸せだ", "クラシック音楽"),
            (
                "あなたさえ一緒にいてくれれば、何も怖くはありません",
                "あなた",
            ),
            ("食べさえすれば", "食べる"),
            ("書きさえすれば", "書く"),
            ("勉強しさえすれば", "勉強する"),
            ("大学に入れさえすれば", "入れる"),
            ("大学に入れさえすれば", "入る"),
            ("守ってさえいれば", "守る"),
            ("返してさえくれれば", "返す"),
        ] {
            assert!(
                candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == base),
                "missing focus-particle candidate for {surface}: {base}"
            );
        }
        assert!(
            !candidates("押さえ込み")
                .iter()
                .any(|(candidate, _)| candidate == "押")
        );
        for lexical_conditional in [
            "押さえれば",
            "今は押さえれば大丈夫",
            "押さえこめば",
            "今は押さえこめば大丈夫",
            "押さえられれば",
        ] {
            assert!(
                !candidates(lexical_conditional)
                    .iter()
                    .any(|(candidate, _)| candidate == "押" || candidate.ends_with("押")),
                "lexical さえ inside {lexical_conditional} must not create a focus-particle candidate"
            );
        }
    }

    #[test]
    fn focus_particle_koso_keeps_emphasis_and_reason_candidates_bounded() {
        for (surface, base) in [
            ("今度こそは", "今度"),
            ("彼こそ日本を代表する作家です", "彼"),
            ("あなたにこそこの本を読んでほしい", "あなた"),
            ("こちらこそよろしく", "こちら"),
            ("見てこそ、そのすばらしさがわかる", "見る"),
            ("友達だからこそ", "友達"),
            ("忙しいからこそ", "忙しい"),
            ("学生であればこそ", "学生"),
        ] {
            assert!(
                candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == base),
                "missing focus-particle candidate for {surface}: {base}"
            );
        }
        assert!(
            !candidates("起こそう")
                .iter()
                .any(|(candidate, _)| candidate == "起")
        );
    }

    #[test]
    fn godan_voice_forms_reduce_through_finite_and_te_form_auxiliaries() {
        for (surface, base) in [
            ("書かれた", "書く"),
            ("読まれませんでした", "読む"),
            ("泳がれなくて", "泳ぐ"),
            ("話させました", "話す"),
            ("書かせられた", "書く"),
            ("読まされた", "読む"),
            ("読まれています", "読む"),
            ("読まれてしまった", "読む"),
        ] {
            let found = candidates(surface);
            assert!(
                found.iter().any(|(candidate, _)| candidate == base),
                "{surface} should propose {base}: {found:?}"
            );
            assert!(found.len() <= MAX_CANDIDATES);
        }
    }

    #[test]
    fn yagaru_auxiliary_forms_reduce_to_the_underlying_verb() {
        for (surface, base) in [
            ("読みやがった", "読む"),
            ("書きやがります", "書く"),
            ("食べていやがりました", "食べる"),
            ("飲んでやがらなかった", "飲む"),
            ("勉強しやがれば", "勉強する"),
            ("泳いでいやがります", "泳ぐ"),
            // These are also dictionary headwords in their own right.
            ("やがった", "やがる"),
            ("いやがりました", "いやがる"),
        ] {
            let found = candidates(surface);
            assert!(
                found.iter().any(|(candidate, _)| candidate == base),
                "{surface} should propose {base}: {found:?}"
            );
            assert!(found.len() <= MAX_CANDIDATES);
        }
    }

    #[test]
    fn factual_conjugations_and_composed_auxiliaries_are_bounded() {
        let mut missing = Vec::new();
        for (surface, base) in [
            ("食べました", "食べる"),
            ("食べますか", "食べる"),
            ("これる", "くる"),
            ("これますか", "くる"),
            ("これなかった", "くる"),
            ("来れる", "来る"),
            ("来れました", "来る"),
            ("来れない", "来る"),
            ("來れれば", "來る"),
            ("持って来れた", "持って来る"),
            ("読まなかったですか", "読む"),
            ("読まないでいる", "読む"),
            ("食べないでいました", "食べる"),
            ("話さないでいませんでしたか", "話す"),
            ("開けないでいて", "開ける"),
            ("読んでいただけませんか", "読む"),
            ("読んでくれませんでしたか", "読む"),
            ("読んでみませんか", "読む"),
            ("読んでおきませんか", "読む"),
            ("行けて、よかったです", "行く"),
            (
                "いろいろなところに行けて、よかったです",
                "いろいろなところに行く",
            ),
            ("会えてよかった", "会う"),
            ("助けて良かったんですか", "助ける"),
            ("読んでよかったね", "読む"),
            ("見なくてよかった", "見る"),
            ("見てほしい", "見る"),
            ("見て欲しい", "見る"),
            ("読んでほしかった", "読む"),
            ("食べてほしくない", "食べる"),
            ("聞いて欲しくなかったです", "聞く"),
            ("教えてほしいんですが", "教える"),
            ("書いてほしいですか", "書く"),
            ("読んでほしくありませんでした", "読む"),
            ("貼ってある", "貼る"),
            ("貼ってありました", "貼る"),
            ("置いてあります", "置く"),
            ("調べてありますか", "調べる"),
            ("置いてあった", "置く"),
            ("消してありました", "消す"),
            ("並べてあります", "並べる"),
            ("お読みになりますか", "読む"),
            ("ご確認くださいませんか", "確認する"),
            ("高くないですか", "高い"),
            ("静かではありませんか", "静か"),
            ("読みませんでした", "読む"),
            ("話した", "話す"),
            ("書いて", "書く"),
            ("泳いだ", "泳ぐ"),
            ("買った", "買う"),
            ("待って", "待つ"),
            ("帰った", "帰る"),
            ("遊んだ", "遊ぶ"),
            ("死んで", "死ぬ"),
            ("行った", "行く"),
            ("勉強しました", "勉強する"),
            ("来ました", "来る"),
            ("こなかった", "くる"),
            ("高くなかった", "高い"),
            ("高さ", "高い"),
            ("優しさ", "優しい"),
            ("深み", "深い"),
            ("強み", "強い"),
            ("大きめ", "大きい"),
            ("早め", "早い"),
            ("高くありませんでした", "高い"),
            ("高くはありませんでした", "高い"),
            ("高くございませんでした", "高い"),
            ("高かろう", "高い"),
            ("よかろう", "よい"),
            ("よくはなかった", "よい"),
            ("高く", "高い"),
            ("早く", "早い"),
            ("良く", "良い"),
            ("よく", "よい"),
            ("かっこよく", "かっこいい"),
            ("高くなかったです", "高い"),
            ("高くなさそう", "高い"),
            ("高くなさそうでした", "高い"),
            ("かっこよくなさそう", "かっこいい"),
            ("よくなさそう", "よい"),
            ("高くないです", "高い"),
            ("高かったです", "高い"),
            ("静かでした", "静か"),
            ("静かではありませんでした", "静か"),
            ("静かじゃないです", "静か"),
            ("静かでしょう", "静か"),
            ("静かであった", "静か"),
            ("読んでいた", "読む"),
            ("読んでいませんでした", "読む"),
            ("食べていなくて", "食べる"),
            ("話していましたか", "話す"),
            ("泳いでおりました", "泳ぐ"),
            ("勉強していないです", "勉強する"),
            ("読むつもりです", "読む"),
            ("読むつもりだった", "読む"),
            ("食べないつもりです", "食べる"),
            ("食べないつもりですか", "食べる"),
            ("読むつもりはないです", "読む"),
            ("読むつもりはありませんでした", "読む"),
            ("読もうとしていた", "読む"),
            ("泳ぐことができます", "泳ぐ"),
            ("泳ぐことができませんでした", "泳ぐ"),
            ("食べることはできない", "食べる"),
            ("書くこともできた", "書く"),
            ("話す事が出来ますか", "話す"),
            ("利用することができるようになった", "利用する"),
            ("食べようとしました", "食べる"),
            ("しようとしている", "する"),
            ("来ようとした", "来る"),
            ("読みながら", "読む"),
            ("読みながらも", "読む"),
            ("読みつつ", "読む"),
            ("読みつつあります", "読む"),
            ("読みつつあった", "読む"),
            ("食べられました", "食べる"),
            ("読ませました", "読む"),
            ("読めなかった", "読む"),
            ("読めば", "読む"),
            ("読めばいい", "読む"),
            ("読めばいいですか", "読む"),
            ("行けばよかったな", "行く"),
            ("話せばよかったなあ", "話す"),
            ("食べればよかったのに", "食べる"),
            ("勉強していればよかったのに", "勉強する"),
            ("もっと勉強していればよかったのに", "もっと勉強する"),
            ("買わなければよかった", "買う"),
            ("話せばどうですか", "話す"),
            ("書けばよい", "書く"),
            ("泳げばいいですよ", "泳ぐ"),
            ("食べればいいのではないでしょうか", "食べる"),
            ("行ったらどうですか", "行く"),
            ("行ってみたらどうでしょう", "行く"),
            ("食べたらいいですか", "食べる"),
            ("書いたらよいでしょうか", "書く"),
            ("泳いだらいかがですか", "泳ぐ"),
            ("勉強していたらどうですか", "勉強する"),
            ("買わなかったらどうですか", "買う"),
            ("勉強すればいい", "勉強する"),
            ("読もう", "読む"),
            ("食べよう", "食べる"),
            ("食べろ", "食べる"),
            ("読め", "読む"),
            ("書け", "書く"),
            ("泳げ", "泳ぐ"),
            ("勉強しろ", "勉強する"),
            ("勉強せよ", "勉強する"),
            ("持って来い", "持って来る"),
            ("勉強しよう", "勉強する"),
            ("行こうかな", "行く"),
            ("食べようかな", "食べる"),
            ("勉強しようかな", "勉強する"),
            ("読もうかなあ", "読む"),
            ("読もうかしら", "読む"),
            ("読んでみようかしら", "読む"),
            ("チケット取れるかなあ", "チケット取る"),
            ("読みに行きました", "読む"),
            ("見に来ました", "見る"),
            ("食べに行ってきた", "食べる"),
            ("勉強しに来ます", "勉強する"),
            ("遊びにきませんでした", "遊ぶ"),
            ("増えてきました", "増える"),
            ("変わってきた", "変わる"),
            ("減っていく", "減る"),
            ("食べて行きます", "食べる"),
            ("読んで来た", "読む"),
            ("読んでこなかった", "読む"),
            ("増えていかなかった", "増える"),
            ("読んでいっている", "読む"),
            ("読んでく", "読む"),
            ("読んでった", "読む"),
            ("降ったみたいです", "降る"),
            ("食べないみたいでした", "食べる"),
            ("静かみたいだ", "静か"),
            ("子どもみたいでした", "子ども"),
            ("雨が降ったようです", "雨が降る"),
            ("雨が降ったようでしたか", "雨が降る"),
            ("雨が降らないようだ", "雨が降る"),
            ("静かなようだ", "静か"),
            ("子どものようでした", "子ども"),
            ("降ったらしいです", "降る"),
            ("読まないらしかった", "読む"),
            ("静からしいです", "静か"),
            ("子どもらしい", "子ども"),
            ("読むはずです", "読む"),
            ("読まないはずでした", "読む"),
            ("食べたはずだった", "食べる"),
            ("静かなはずですか", "静か"),
            ("子どものはずでした", "子ども"),
            ("子どもであるはずです", "子ども"),
            ("読むはずがありません", "読む"),
            ("雨が降ったに違いありません", "雨が降る"),
            ("雨が降らないにちがいなかったです", "雨が降る"),
            ("高いに違いない", "高い"),
            ("静かに相違ありませんでした", "静か"),
            ("読むに決まっている", "読む"),
            ("読まないに決まっています", "読む"),
            ("食べたにきまっていた", "食べる"),
            ("子供っぽい", "子供"),
            ("食べたっぽい", "食べる"),
            ("食べないっぽかった", "食べる"),
            ("子供っぽくなかったです", "子供"),
            ("食べないわけではない", "食べる"),
            ("高いわけじゃありませんでした", "高い"),
            ("静かなわけではないです", "静か"),
            ("本というわけではない", "本"),
            ("食べるわけがありません", "食べる"),
            ("読んだわけがなかった", "読む"),
            ("高いわけもない", "高い"),
            ("読むわけにはいきませんでした", "読む"),
            ("食べないわけにはいかない", "食べる"),
            ("こい", "くる"),
            ("読みたくなかった", "読む"),
            ("食べさせられました", "食べる"),
            ("勉強された", "勉強する"),
            ("勉強させた", "勉強する"),
            ("勉強させられました", "勉強する"),
            ("書かせる", "書く"),
            ("泳がせた", "泳ぐ"),
            ("話させる", "話す"),
            ("書かせられる", "書く"),
            ("読まされる", "読む"),
            ("読まされました", "読む"),
            ("書かされた", "書く"),
            ("話させられました", "話す"),
            ("勉強させられませんでした", "勉強する"),
            ("食べさせられた", "食べる"),
            ("いらっしゃいました", "いらっしゃる"),
            ("おっしゃいます", "おっしゃる"),
            ("くださいました", "くださる"),
            ("なさいます", "なさる"),
            ("ございます", "ござる"),
            ("お読みします", "読む"),
            ("お読みしました", "読む"),
            ("お読みになりました", "読む"),
            ("お読みになっていました", "読む"),
            ("お読みください", "読む"),
            ("お読みくださいました", "読む"),
            ("ご確認ください", "確認する"),
            ("ご確認いただきました", "確認する"),
            ("ご利用いただけませんでした", "利用する"),
            ("お読みいただけます", "読む"),
            ("ご利用になりました", "利用する"),
            ("お待ちいたします", "待つ"),
            ("お待ちいたしました", "待つ"),
            ("お読みいたしませんでしたか", "読む"),
            ("お知らせいたして", "知らせる"),
            ("お電話いたしました", "電話する"),
            ("ご案内いたします", "案内する"),
            ("ご報告いたさず", "報告する"),
            ("お読み申し上げます", "読む"),
            ("お読み申し上げております", "読む"),
            ("ご案内申し上げます", "案内する"),
            ("ご説明申し上げました", "説明する"),
            ("お読みなさいます", "読む"),
            ("お読みなさいました", "読む"),
            ("ご確認なさいます", "確認する"),
            ("お読みになっていらっしゃいます", "読む"),
            ("持ってきた", "持ってくる"),
            ("勉強できる", "勉強する"),
            ("こられた", "くる"),
            ("食べちゃった", "食べる"),
            ("食べちゃいました", "食べる"),
            ("読んじゃいませんでした", "読む"),
            ("買っちゃわなかった", "買う"),
            ("書いちゃっています", "書く"),
            ("読んじゃっていない", "読む"),
            ("泳いじゃっていました", "泳ぐ"),
            ("読んじゃう", "読む"),
            ("書いちまった", "書く"),
            ("読んじまった", "読む"),
            ("書いとく", "書く"),
            ("読んどいた", "読む"),
            ("食べてる", "食べる"),
            ("読んでた", "読む"),
            ("食べてしまった", "食べる"),
            ("読んでおいた", "読む"),
            ("読んでみたかった", "読む"),
            ("書いておきたかった", "書く"),
            ("書いておけば", "書く"),
            ("書いておこう", "書く"),
            ("読んでしまいたい", "読む"),
            ("読んだら", "読む"),
            ("食べたり", "食べる"),
            ("読まなきゃ", "読む"),
            ("読まなかったです", "読む"),
            ("食べなかったです", "食べる"),
            ("読まないで", "読む"),
            ("読まないでください", "読む"),
            ("食べなくてもいい", "食べる"),
            ("使わなくてもよい", "使う"),
            ("食べずに", "食べる"),
            ("読まずに", "読む"),
            ("読まぬ", "読む"),
            ("食べぬ", "食べる"),
            ("勉強せぬ", "勉強する"),
            ("来ぬ", "来る"),
            ("あらぬ", "ある"),
            ("行かずに", "行く"),
            ("勉強せずに", "勉強する"),
            ("こずに", "くる"),
            ("来ずに", "来る"),
            ("あらずに", "ある"),
            ("立ったままでした", "立つ"),
            ("そらないまま", "そる"),
            ("美しいまま", "美しい"),
            ("静かなまま", "静か"),
            ("ワイシャツのまま", "ワイシャツ"),
            ("開けたままになっている", "開ける"),
            ("つけたままに", "つける"),
            ("そのままにしておいてください", "その"),
            ("いるうちに", "いる"),
            ("明るいうちに", "明るい"),
            ("元気なうちに", "元気"),
            ("朝のうちに", "朝"),
            ("降らないうちに", "降る"),
            ("乗っているうちに", "乗る"),
            ("散歩するうちに", "散歩する"),
            ("研究しているうちに", "研究する"),
            ("教えないうちに", "教える"),
            ("終わらないうちに", "終わる"),
            ("夏の間に", "夏"),
            ("若い間に", "若い"),
            ("元気な間に", "元気"),
            ("いる間に", "いる"),
            ("乗っている間に", "乗る"),
            ("泳ぐ間に", "泳ぐ"),
            ("寝るまえに", "寝る"),
            ("入る前に", "入る"),
            ("旅行の前に", "旅行"),
            ("授業のまえに", "授業"),
            ("電話するまえに", "電話する"),
            ("歩くとき", "歩く"),
            ("歩いているとき", "歩く"),
            ("歩いた時に", "歩く"),
            ("降らないとき", "降る"),
            ("高いとき", "高い"),
            ("元気なとき", "元気"),
            ("学生の時", "学生"),
            ("申し込む際に", "申し込む"),
            ("訪問した際は", "訪問する"),
            ("帰国の際には", "帰国"),
            ("利用の際", "利用"),
            ("卒業に際して", "卒業"),
            ("出発するに際し", "出発する"),
            ("開会に際しまして", "開会"),
            ("契約に際しては", "契約"),
            ("移転に際しても", "移転"),
            ("入学にあたって", "入学"),
            ("留学するにあたり", "留学する"),
            ("申し込みにあたっては", "申し込み"),
            ("開店にあたりまして", "開店"),
            ("見るたびに", "見る"),
            ("繰り返す度に", "繰り返す"),
            ("旅行のたびには", "旅行"),
            ("帰国の度に", "帰国"),
            ("お茶だけでなく", "お茶"),
            ("勉強するだけでなく", "勉強する"),
            ("静かなだけではなく", "静か"),
            ("子どもにだけでなく", "子ども"),
            ("子どもだけにでなく", "子ども"),
            ("アジアでだけでなく", "アジア"),
            ("学生であるばかりか", "学生"),
            ("日本語ばかりでなく", "日本語"),
            ("食べたばかりでなく", "食べる"),
            ("便利になった反面", "便利になる"),
            ("増える半面", "増える"),
            ("学生である反面", "学生"),
            ("便利な反面", "便利"),
            ("実現できるかどうかは別として", "実現できる"),
            ("給料は別として", "給料"),
            ("日本語教育といっても", "日本語教育"),
            ("静かだと言っても", "静か"),
            ("小学生とはいえ", "小学生"),
            ("簡単だとはいえ", "簡単"),
            ("学生というよりむしろ", "学生"),
            ("静かだと言うより", "静か"),
            ("食べているというよりは", "食べる"),
            ("飲んだせいで", "飲む"),
            ("有名なせいか", "有名"),
            ("学生であるせいだろう", "学生"),
            ("部下のせいにした", "部下"),
            ("決して忘れません", "忘れる"),
            ("必ずしも高くない", "高い"),
            ("けっして行かない", "行く"),
            ("あまり広くありません", "広い"),
            ("あんまり食べません", "食べる"),
            ("犯罪の増加を受けて", "犯罪の増加"),
            ("影響をうけて", "影響"),
            ("減りつつある", "減る"),
            ("増えつつあります", "増える"),
            ("勉強しつつありました", "勉強する"),
            ("勉強しつつあって", "勉強する"),
            ("聞くものだよ", "聞く"),
            ("教えたものだ", "教える"),
            ("旅行するものではない", "旅行する"),
            ("危険なものだ", "危険"),
            ("言うまでもない", "言う"),
            ("言うまでもなく", "言う"),
            ("いうまでもなく", "いう"),
            ("今度こそは", "今度"),
            ("あなたにこそ", "あなた"),
            ("見てこそ", "見る"),
            ("思えばこそ", "思う"),
            ("春といえば", "春"),
            ("日本と言うと", "日本"),
            ("今年の夏より", "今年の夏"),
            ("今よりも", "今"),
            ("田中さんしか来ませんでした", "田中さん"),
            ("田中さんしか来ませんでした", "来る"),
            ("静かだったとき", "静か"),
            ("生きている限りは", "生きる"),
            ("あやまらない限り", "あやまる"),
            ("知るかぎりでは", "知る"),
            ("見たかぎりでは", "見る"),
            ("人間である限り", "人間"),
            ("元気な限り", "元気"),
            ("力の限り", "力"),
            ("今日限り", "今日"),
            ("行くとは限らない", "行く"),
            ("行ったとは限らない", "行く"),
            ("行くとは限りませんか", "行く"),
            ("学生とは限りませんでした", "学生"),
            ("正しいとは限らなかったです", "正しい"),
            ("行くとは限らなくても", "行く"),
            ("行くとは限らず", "行く"),
            ("たつにつれて", "たつ"),
            ("近づくにつれ", "近づく"),
            ("発展につれて", "発展"),
            ("高まるにしたがって", "高まる"),
            ("成長に従って", "成長"),
            ("進むに従い", "進む"),
            ("多機能化に伴って", "多機能化"),
            ("人口増加にともない", "人口増加"),
            ("人口増加に伴う", "人口増加"),
            ("経済成長にともなった", "経済成長"),
            ("休むことなく", "休む"),
            ("捨て去ることなく", "捨て去る"),
            ("勉強する事なくして", "勉強する"),
            ("安いうえに", "安い"),
            ("静かなうえに", "静か"),
            ("全米でベストセラーになった上に", "全米でベストセラーになる"),
            ("地図の上にも", "地図"),
            ("時代とともに", "時代"),
            ("卒業するとともに", "卒業する"),
            ("進歩すると共に", "進歩する"),
            ("うれしいとともに", "うれしい"),
            ("母親であるとともに", "母親"),
            ("始まると同時に", "始まる"),
            ("母親であると同時に", "母親"),
            ("大学生にとっては", "大学生"),
            ("お父さんにとっての", "お父さん"),
            ("日本文学についても", "日本文学"),
            ("試験について", "試験"),
            ("去年に比べて", "去年"),
            ("女性と比べ", "女性"),
            ("学生としては", "学生"),
            ("趣味としても", "趣味"),
            ("会社としての", "会社"),
            ("会社にとりまして", "会社"),
            ("習慣について", "習慣"),
            ("日本のアニメに関しては", "日本のアニメ"),
            ("先生の質問に対して", "先生の質問"),
            ("常識と違って", "常識"),
            ("地震によって", "地震"),
            ("日本において", "日本"),
            ("21世紀における", "21世紀"),
            ("両国の貿易摩擦をめぐって", "両国の貿易摩擦"),
            ("日本語をはじめとする", "日本語"),
            ("インターネットを通じて", "インターネット"),
            ("子ども向けの", "子ども"),
            ("年齢に限らず", "年齢"),
            ("お客様に限り", "お客様"),
            ("この日に限って", "この日"),
            ("年齢にかかわらず", "年齢"),
            ("雨にもかかわらず", "雨"),
            ("結果にかかわりなく", "結果"),
            ("国籍を問わず", "国籍"),
            ("学歴は問わず", "学歴"),
            ("日曜日を除いて", "日曜日"),
            ("私を除いては", "私"),
            ("那覇を除く", "那覇"),
            ("一部商品を除き", "一部商品"),
            ("飛行機代を除けば", "飛行機代"),
            ("中田先生を除く", "中田先生"),
            ("利用する上で", "利用する"),
            ("考えた上で", "考える"),
            ("相談の上で", "相談"),
            ("地図の上では", "地図"),
            ("考えた上での", "考える"),
            ("散歩するついでに", "散歩する"),
            ("行ったついでに", "行く"),
            ("出かけるついでには", "出かける"),
            ("買い物のついでにも", "買い物"),
            ("買い物の序でに", "買い物"),
            ("描いてから", "描く"),
            ("読んでから", "読む"),
            ("勉強してから", "勉強する"),
            ("食べた後で", "食べる"),
            ("読んだあとに", "読む"),
            ("出した後", "出す"),
            ("寝坊したのに", "寝坊する"),
            ("高くないのに", "高い"),
            ("静かなのに", "静か"),
            ("学生なのに", "学生"),
            ("読むのに", "読む"),
            ("勉強したものの", "勉強する"),
            ("安いものの", "安い"),
            ("有名なものの", "有名"),
            ("学生であるものの", "学生"),
            ("勉強したとはいうものの", "勉強する"),
            ("読んでもいいですか", "読む"),
            ("食べても", "食べる"),
            ("読んでも", "読む"),
            ("泳いでも", "泳ぐ"),
            ("話しても", "話す"),
            ("食べなくても", "食べる"),
            ("高くても", "高い"),
            ("静かでも", "静か"),
            ("山でも", "山"),
            ("食べてもよろしいですか", "食べる"),
            ("泳いでも構いません", "泳ぐ"),
            ("撮っても大丈夫です", "撮る"),
            ("見てはいけません", "見る"),
            ("読んではいけません", "読む"),
            ("話してはならない", "話す"),
            ("走っちゃだめ", "走る"),
            ("読んじゃいけません", "読む"),
            ("読まないほうがいい", "読む"),
            ("食べない方がよい", "食べる"),
            ("読みなさい", "読む"),
            ("勉強しなさい", "勉強する"),
            ("高すぎる", "高い"),
            ("読みすぎる", "読む"),
            ("静かそう", "静か"),
            ("読むそうです", "読む"),
            ("読んだそうです", "読む"),
            ("読まないそうです", "読む"),
            ("読むそうでしたか", "読む"),
            ("降りそうな", "降る"),
            ("高そうです", "高い"),
            ("高そうでしたか", "高い"),
            ("行くかもしれません", "行く"),
            ("行ったかもしれません", "行く"),
            ("食べないかもしれない", "食べる"),
            ("高いかもしれない", "高い"),
            ("静かかもしれません", "静か"),
            ("行ったことがあります", "行く"),
            ("食べたことがある", "食べる"),
            ("読んだことがありません", "読む"),
            ("見たことはない", "見る"),
            ("行った事もありますか", "行く"),
            ("読んだことがありました", "読む"),
            ("飲むところです", "飲む"),
            ("出かけるところなんです", "出かける"),
            ("食べているところだから", "食べる"),
            ("しているところですから", "する"),
            ("起きたところでした", "起きる"),
            ("したところで", "する"),
            ("食べたばかり", "食べる"),
            ("買ったばかりです", "買う"),
            ("読んだばかりなので", "読む"),
            ("負け始めたとたん", "負け始める"),
            ("立ち上がったとたんに", "立ち上がる"),
            ("家に着いた途端", "家に着く"),
            ("電話したとたん", "電話する"),
            ("考えた末に", "考える"),
            ("一晩考えたすえ", "一晩考える"),
            ("議論の末に", "議論"),
            ("試行錯誤のすえに", "試行錯誤"),
            ("届き次第", "届く"),
            ("分かりしだい", "分かる"),
            ("判明し次第", "判明する"),
            ("き次第", "くる"),
            ("来次第", "来る"),
            ("來次第", "來る"),
            ("読まなくてはならない", "読む"),
            ("食べなければいけない", "食べる"),
            ("勉強しないといけない", "勉強する"),
            ("読まなきゃならない", "読む"),
            ("食べなくっちゃいけない", "食べる"),
            ("動かしやすい", "動かす"),
            ("使いにくい", "使う"),
            ("勉強しやすい", "勉強する"),
            ("見やすかった", "見る"),
            ("書きにくくない", "書く"),
            ("持って行ったほうがいい", "持って行く"),
            ("開けた方がいいですか", "開ける"),
            ("帰ったほうがよかった", "帰る"),
            ("書いたほうがいいと思います", "書く"),
            ("食べた方が良かった", "食べる"),
            ("飲み始めました", "飲む"),
            ("書き続けている", "書く"),
            ("使い終わった", "使う"),
            ("泣き出した", "泣く"),
            ("話し合った", "話す"),
            ("買い直した", "買う"),
            ("流れ出た", "流れる"),
            ("起こり得ない", "起こる"),
            ("あり得た", "ある"),
            ("読みかねた", "読む"),
            ("読み兼ねた", "読む"),
            ("殺されかかる", "殺す"),
            ("読みきった", "読む"),
            ("食べ過ぎました", "食べる"),
            ("乗りこなした", "乗る"),
            ("読みそこなった", "読む"),
            ("食べそこねました", "食べる"),
            ("書き損じた", "書く"),
            ("書き損ずる", "書く"),
            ("食べそこなう", "食べる"),
            ("見そこねる", "見る"),
            ("歩かせ続ける", "歩く"),
            ("お忘れになりかける", "忘れる"),
            ("食べてしまいかける", "食べる"),
            ("読ませてしまいかけました", "読む"),
            ("呼びつけた", "呼ぶ"),
            ("読み抜いた", "読む"),
            ("書き通した", "書く"),
            ("使い切った", "使う"),
            ("やり尽くした", "やる"),
            ("読み終えた", "読む"),
            ("見慣れた", "見る"),
            ("走りまくった", "走る"),
            ("言いそびれた", "言う"),
            ("乗り遅れた", "乗る"),
            ("書き忘れた", "書く"),
            ("食べ残した", "食べる"),
            ("読み誤った", "読む"),
            ("考えあぐねた", "考える"),
            ("聞き飽きた", "聞く"),
            ("書き損なった", "書く"),
            ("言い損ねている", "言う"),
            ("勉強し損じました", "勉強する"),
            ("読みかける", "読む"),
            ("読みかけた", "読む"),
            ("読みかけている", "読む"),
            ("読みかけ", "読む"),
            ("読みかけだ", "読む"),
            ("読みかけの", "読む"),
            ("勉強しかけている", "勉強する"),
            ("行きたがっています", "行く"),
            ("食べたがった", "食べる"),
            ("勉強したがる", "勉強する"),
            ("書き方", "書く"),
            ("使いかた", "使う"),
            ("食べ方", "食べる"),
            ("休みがち", "休む"),
            ("遅れがち", "遅れる"),
            ("勉強しがち", "勉強する"),
            ("譲るべきだ", "譲る"),
            ("行くべきではない", "行く"),
            ("行くべきじゃない", "行く"),
            ("勉強するべきだった", "勉強する"),
            ("勉強すべきではなかった", "勉強する"),
            ("話すべきですか", "話す"),
            ("話し合うべきこと", "話し合う"),
            ("欠くべからざるもの", "欠く"),
            ("行くべからず", "行く"),
            ("読むべからぬ", "読む"),
            ("帰るべく", "帰る"),
            ("読むべし", "読む"),
            ("勉強すべからず", "勉強する"),
            ("すべからず", "する"),
            ("読まずにはいられない", "読む"),
            ("食べないではいられない", "食べる"),
            ("使わざるを得ない", "使う"),
        ] {
            let found = candidates(surface);
            if !found.iter().any(|(word, _)| word == base) {
                missing.push(format!("{surface} -> {base}: {found:?}"));
            }
            assert!(found.len() <= MAX_CANDIDATES);
        }
        assert!(
            missing.is_empty(),
            "missing candidates:\n{}",
            missing.join("\n")
        );
        let ambiguous = candidates("読んだ");
        let rank = |word| ambiguous.iter().find(|(s, _)| s == word).unwrap().1;
        assert_eq!(rank("読む"), rank("読ぶ"));
        for word in ["中文", "English", "", "ます", "ない"] {
            assert!(!candidates(word).iter().any(|(base, _)| base.is_empty()));
        }
        let unanchored = ["ください", "を除いて", "いただく", "ほしい", "欲しい"]
            .into_iter()
            .filter_map(|surface| {
                let found = candidates(surface);
                (!found.is_empty()).then_some(format!("{surface}: {found:?}"))
            })
            .collect::<Vec<_>>();
        assert!(
            unanchored.is_empty(),
            "unanchored candidates: {unanchored:?}"
        );
        assert!(
            !candidates("私を除いては")
                .iter()
                .any(|(candidate, _)| candidate == "私は"),
            "the longer exception ending must not leave は on the noun candidate"
        );
        assert!(
            !candidates("素晴らしい")
                .iter()
                .any(|(candidate, _)| candidate == "素晴"),
            "the lexicalized adjective 素晴らしい must not be reduced as an inferential らしい"
        );
        assert!(
            !candidates("読み申し上げます")
                .iter()
                .any(|(candidate, _)| candidate == "読む"),
            "the 申し上げる reducer requires an お/ご honorific prefix"
        );
        assert!(
            !candidates("読みなさいます")
                .iter()
                .any(|(candidate, _)| candidate == "読む"),
            "the なさる reducer requires an お/ご honorific prefix"
        );
        for (surface, excluded) in [
            ("おあげいたします", "あげる"),
            ("おもらいいたします", "もらう"),
            ("お言いいたします", "言う"),
            ("おしいたします", "する"),
            ("お見いたします", "見る"),
        ] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == excluded),
                "invalid humble construction {surface} proposed {excluded}"
            );
        }
        assert!(candidates("つもり").is_empty());
        for (surface, false_candidate) in [("高いでいる", "高い"), ("学生でいます", "学生")]
        {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == false_candidate),
                "the negative progressive reducer must not strip a copula/adjective: {surface}"
            );
        }
        assert!(
            !candidates("天気次第")
                .iter()
                .any(|(candidate, _)| candidate == "天気する"),
            "noun 次第 must not be treated as a verbal masu-stem",
        );
        assert!(
            !candidates("年末")
                .iter()
                .any(|(candidate, _)| candidate == "年"),
            "lexicalized 年末 must not be split by the outcome construction",
        );
        assert!(
            !candidates("お客様に限り")
                .iter()
                .any(|(candidate, _)| candidate == "お客様に"),
            "the noun-attached に限り rule must not retain its case particle"
        );
        assert!(
            !candidates("とは限らない")
                .iter()
                .any(|(candidate, _)| candidate.is_empty()),
            "the partial-negation suffix must not produce an empty headword"
        );
        for (surface, false_base) in [
            ("この際", "こ"),
            ("その際に", "そ"),
            ("あの際は", "あ"),
            ("どの際に", "ど"),
            ("そのたびに", "そ"),
            ("そのついでに", "そ"),
            ("このついでには", "こ"),
            ("あのついでにも", "あ"),
            ("この度には", "こ"),
            ("あのたびに", "あ"),
            ("どの度に", "ど"),
            ("一度に", "一"),
        ] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == false_base),
                "lexicalized demonstrative phrase {surface} must not produce {false_base}"
            );
        }
        for (surface, literal) in [
            ("そのついでに", "その"),
            ("このついでには", "この"),
            ("あのついでにも", "あの"),
        ] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == literal),
                "demonstrative {surface} must not be split into {literal}"
            );
        }
        assert!(
            !candidates("その反面")
                .iter()
                .any(|(candidate, _)| candidate == "その"),
            "discourse transition その反面 must stay literal"
        );
        assert!(
            !candidates("私のものだ")
                .iter()
                .any(|(candidate, _)| candidate == "私"),
            "possessive `Nのものだ` must not be reduced as a predicate auxiliary"
        );
        for surface in ["この反面", "あの反面", "どの反面"] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate.chars().count() == 1),
                "demonstrative expression {surface} must not be split"
            );
        }
        let movement_conflicts = [
            ("持っていく", "持つ"),
            ("持ってきた", "持つ"),
            ("連れて行った", "連れる"),
            ("連れてきた", "連れる"),
        ]
        .into_iter()
        .filter_map(|(surface, false_base)| {
            let direct = bases(surface);
            let found = candidates(surface);
            found
                .iter()
                .any(|(candidate, _)| candidate == false_base)
                .then_some(format!(
                    "{surface} -> {false_base}: direct={direct:?}; all={found:?}"
                ))
        })
        .collect::<Vec<_>>();
        assert!(
            movement_conflicts.is_empty(),
            "lexicalized movement compounds: {movement_conflicts:?}"
        );
        assert!(
            !candidates("静かな")
                .iter()
                .any(|(candidate, _)| candidate == "静")
        );
        assert!(
            !candidates("子ども")
                .iter()
                .any(|(candidate, _)| candidate == "子ど")
        );
        assert!(
            !candidates("行かせずに")
                .iter()
                .any(|(candidate, _)| candidate == "行かする")
        );
        assert!(
            !candidates("ものに")
                .iter()
                .any(|(candidate, _)| candidate == "も")
        );
        assert!(
            !candidates("うちに")
                .iter()
                .any(|(candidate, _)| candidate.is_empty())
        );
        for (surface, false_candidate) in [
            ("仲間に", "仲"),
            ("行かない間に", "行く"),
            ("食べていない間に", "食べる"),
            ("食べないまえに", "食べる"),
            ("名前に", "名"),
            ("午前に", "午"),
            ("何時に", "何"),
        ] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == false_candidate),
                "unexpected `間に` candidate {surface} -> {false_candidate}"
            );
        }
        assert!(
            candidates("読んだばかりか")
                .iter()
                .any(|(candidate, _)| candidate == "読む"),
            "additive ばかりか must not be confused with the separate recent-completion rule"
        );
        assert!(
            !candidates("勉強しろ")
                .iter()
                .any(|(candidate, _)| candidate == "勉強しる")
        );
        for (surface, false_candidate) in [
            ("しよう", "しる"),
            ("勉強しよう", "勉強しる"),
            ("こよう", "こる"),
            ("持ってこよう", "持ってこる"),
        ] {
            assert!(
                !candidates(surface)
                    .iter()
                    .any(|(candidate, _)| candidate == false_candidate),
                "unexpected false candidate {surface} -> {false_candidate}"
            );
        }
    }

    #[test]
    fn classical_zaru_negative_forms_reach_dictionary_candidates() {
        for (surface, base) in [
            ("読まざる", "読む"),
            ("食べざる", "食べる"),
            ("勉強せざる", "勉強する"),
            ("行かせざる", "行かせる"),
            ("来ざる", "来る"),
            ("あらざる", "ある"),
            ("書かざりし", "書く"),
            ("読まざれども", "読む"),
            ("知らざらん", "知る"),
            ("読まざれ", "読む"),
            ("読まざるを得なかった", "読む"),
            ("勉強せざるをえませんでした", "勉強する"),
        ] {
            let found = candidates(surface);
            assert!(
                found.iter().any(|(candidate, _)| candidate == base),
                "{surface} should propose {base}: {found:?}"
            );
            assert!(found.len() <= MAX_CANDIDATES);
        }

        assert!(candidates("ざる").is_empty());
        assert!(
            !candidates("ござる")
                .iter()
                .any(|(candidate, _)| candidate == "ごる"),
            "the lexical verb ござる must remain a literal lookup"
        );
        assert!(
            !candidates("行かざる")
                .iter()
                .any(|(candidate, _)| candidate == "行かする"),
            "a godan causative must not become a suru compound"
        );
    }
}
