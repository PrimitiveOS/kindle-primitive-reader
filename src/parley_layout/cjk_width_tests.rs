use super::*;
use std::path::Path;

#[test]
#[ignore = "requires a directory of numbered original reflow books"]
fn inventory_cjk_source_characters() {
    let dir = std::env::var_os("READER_CJK_CORPUS").unwrap();
    let mut results = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u16>().ok())
        else {
            continue;
        };
        let Ok(mut book) = Book::open(&path) else {
            continue;
        };
        let mut samples = Vec::new();
        let mut total = 0;
        let mut readable = 0;
        let mut characters = 0;
        for index in 0..book.chapters.len() {
            let Ok(xml) = book.chapter(index) else {
                continue;
            };
            let Ok(source) = Source::parse(&xml) else {
                continue;
            };
            readable += 1;
            let mut count = 0;
            let mut largest = 0;
            let mut key = 0;
            for block in &source.blocks {
                characters += block.text.chars().count();
                let eligible = block
                    .text
                    .chars()
                    .filter(|c| cjk_width::eligible(*c))
                    .count();
                count += eligible;
                if eligible > largest {
                    largest = eligible;
                    key = block.key;
                }
            }
            total += count;
            if count > 0 {
                samples.push((index, count, key, largest));
            }
        }
        results.push(serde_json::json!({"id":id,"count":total,"parsed":readable,"characters":characters,"chapters":samples}));
    }
    let out = std::env::var_os("READER_CJK_REPORT").unwrap();
    std::fs::write(out, serde_json::to_vec(&results).unwrap()).unwrap();
}

fn paragraph<'a>(probe: &'a crate::Probe, key: usize) -> &'a Layout<PaintBrush> {
    let crate::Renderer::Parley(chapter) = &probe.renderer else {
        panic!("Expected horizontal text")
    };
    &chapter
        .paragraphs
        .iter()
        .find(|p| p.key == key)
        .unwrap()
        .layout
}

fn shaped_japanese_cjk(text: &str, width: f32) -> Layout<PaintBrush> {
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut fonts = crate::font_context(std::slice::from_ref(&font)).unwrap();
    let mut context: LayoutContext<PaintBrush> = LayoutContext::new();
    let mut builder = context.ranged_builder(&mut fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(40.0));
    let mut layout = builder.build(text);
    layout.set_cluster_cjk_characters(text, &cjk_width::character_ranges(text));

    let language = Language::parse("ja").ok();
    let runs = [crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let adjustments =
        cjk_width::punctuation_adjustments_with_curly_quotes(text, language, &runs, &[], &[]);
    let justification = cjk_width::justification_candidates(text, language, &runs, &[]);
    layout.set_cluster_justification_ranges(text, &justification);
    assert!(layout.set_cluster_shrink_percent_with_adjustment_modes(
        text,
        &adjustments,
        &[]
    ));
    layout.break_all_lines(Some(width));
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn glyph_origins(layout: &Layout<PaintBrush>) -> Vec<(u32, i32)> {
    let mut result = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                result.extend(
                    run.positioned_glyphs()
                        .map(|g| (g.id, (g.x * 4.).round() as i32)),
                );
            }
        }
    }
    result
}

#[test]
fn cjk_ranges_and_fullwidth_quotes_follow_the_selected_shape() {
    for s in [
        "港",
        "한",
        "ｶ",
        "Ａ",
        "“",
        "‘",
        "𠀀",
        "港\u{e0100}",
        "か\u{3099}",
    ] {
        assert_eq!(cjk_width::extra(s, 42., 42., 150), 21, "{s}");
    }
    for s in [
        "A",
        "0",
        ".",
        "é",
        "\u{1100}",
        "\u{e0100}",
        "\u{fe0f}",
        "\u{e000}",
    ] {
        assert_eq!(cjk_width::extra(s, 42., 42., 150), 0, "{s}");
    }
    assert!(cjk_width::policy("Latin “quote”", 150).is_none());
    assert!(cjk_width::policy("港", 100).is_none());
    assert_eq!(cjk_width::extra("“", 22., 42., 150), 0);
    assert_eq!(cjk_width::extra("ｶ", 21., 42., 125), 5);
    assert_eq!(cjk_width::extra("港", 42., 42., 101), 0);
    assert_eq!(cjk_width::extra("港", 0., 42., 150), 0);
    assert!(
        Settings {
            cjk_width_percent: 151,
            ..Settings::default()
        }
        .validate()
        .is_err()
    );
    let old: crate::library::BookPreferences = serde_json::from_str("{}").unwrap();
    assert_eq!(old.cjk_width_percent, None);
    assert!(
        !serde_json::to_string(&old)
            .unwrap()
            .contains("cjk_width_percent")
    );
}

#[test]
fn cjk_line_fit_classification_uses_cre_ranges() {
    let text = "A港。‘𠀀︵︶︗︘︙﹐﹑﹒﹔﹕﹖﹗︐︑︒︓︔︕︖";
    assert_eq!(
        cjk_width::character_ranges(text)
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["港", "。", "𠀀", "︵", "︶"]
    );
}

#[test]
fn non_target_cjk_punctuation_uses_cre_other_context_class() {
    let japanese = Language::parse("ja").ok();
    let cases: [(&str, [(&str, u8, u8); 1]); 2] =
        [("﹁「", [("「", 75, 1)]), ("、﹂", [("、", 50, 1)])];
    for (text, expected) in cases {
        let runs = [crate::source::StyledText {
            bytes: 0..text.len(),
            element: 0,
            language: None,
            hyphenation_language: None,
            preserve_whitespace: false,
        }];
        let actual = cjk_width::punctuation_adjustments(text, japanese, &runs)
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected.to_vec(), "context for {text}");
    }
}

#[test]
fn cjk_punctuation_reduction_uses_language_tagged_source_ranges() {
    let text = "日本語、文章。 (English)";
    let ja = Language::parse("ja").ok();
    let en = Language::parse("en").ok();
    let runs = vec![
        crate::source::StyledText {
            bytes: 0.."日本語、文章。".len(),
            element: 0,
            language: None,
            hyphenation_language: None,
            preserve_whitespace: false,
        },
        crate::source::StyledText {
            bytes: "日本語、文章。 ".len()..text.len(),
            element: 0,
            language: en,
            hyphenation_language: None,
            preserve_whitespace: false,
        },
    ];

    let japanese = cjk_width::punctuation_adjustments(text, ja, &runs);
    assert_eq!(
        japanese
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>(),
        [("、", 50, 1), ("。", 75, 1)]
    );
    let english = cjk_width::punctuation_adjustments(text, en, &runs);
    assert_eq!(
        english
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>(),
        [("、", 50, 1), ("。", 50, 1)]
    );

    let text = "甲。乙";
    let untagged_runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    assert_eq!(
        cjk_width::punctuation_adjustments(text, None, &untagged_runs)
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>(),
        [("。", 50, 1)]
    );
}

#[test]
fn chinese_and_korean_fullwidth_punctuation_get_bounded_line_fit_candidates() {
    let text = "汉字，文章。 （注）";
    let chinese = Language::parse("zh-Hans").ok();
    let korean = Language::parse("ko").ok();
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let han = cjk_width::punctuation_adjustments(text, chinese, &runs);
    assert_eq!(
        han.iter()
            .map(|(range, minimum, _)| (&text[range.clone()], *minimum))
            .collect::<Vec<_>>(),
        [("，", 50), ("。", 75), ("（", 75), ("）", 50)]
    );
    let korean = cjk_width::punctuation_adjustments(text, korean, &runs);
    assert_eq!(
        korean
            .iter()
            .map(|(range, minimum, _)| (&text[range.clone()], *minimum))
            .collect::<Vec<_>>(),
        [("，", 50), ("。", 75), ("（", 75), ("）", 50)]
    );
}

#[test]
fn cjk_punctuation_limits_recompute_for_line_edges() {
    let text = "漢「字」";
    let language = Language::parse("ja").ok();
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let limits = cjk_width::punctuation_adjustments_with_edge_context(text, language, &runs, &[]);
    assert_eq!(
        limits
            .iter()
            .map(|(range, minimum, priority, line_start, line_end)| {
                (
                    &text[range.clone()],
                    (*minimum, *priority),
                    *line_start,
                    *line_end,
                )
            })
            .collect::<Vec<_>>(),
        [
            ("「", (75, 1), Some((50, 0)), None),
            ("」", (75, 1), None, Some((50, 0))),
        ]
    );
}

#[test]
fn cjk_punctuation_width_modes_keep_forced_and_optional_targets_distinct() {
    let text = "）A，B";
    let language = Language::parse("zh-Hans").ok();
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let modes = cjk_width::punctuation_adjustments_with_edge_modes(text, language, &runs, &[]);
    assert_eq!(
        modes
            .iter()
            .map(
                |(range, minimum, priority, immediate, line_start, line_end)| {
                    (
                        &text[range.clone()],
                        (*minimum, *priority, *immediate),
                        *line_start,
                        *line_end,
                    )
                }
            )
            .collect::<Vec<_>>(),
        [
            ("）", (50, 1, false), None, Some((50, 0, true))),
            ("，", (50, 1, false), None, Some((50, 0, true))),
        ]
    );
}

#[test]
fn japanese_terminal_closing_bracket_fits_without_lending_width_to_the_next_glyph() {
    let text = "漢」文";
    let natural = shaped_japanese_cjk(text, 2_000.0);
    let first = parley::Cluster::from_byte_index(&natural, 0).unwrap().advance();
    let closing_at = "漢".len();
    let closing = parley::Cluster::from_byte_index(&natural, closing_at)
        .unwrap()
        .advance();
    let closing_capacity = (closing.round() * 0.5).floor();
    assert!(closing_capacity > 0.0);

    // The first two glyphs fit only after the Japanese line-end reduction.
    // The final glyph must not inherit that reduction and therefore wraps.
    let width = first + closing - closing_capacity / 2.0;
    let fitted = shaped_japanese_cjk(text, width);
    let lines: Vec<_> = fitted.lines().map(|line| line.text_range()).collect();
    assert_eq!(lines, [0.."漢」".len(), "漢」".len()..text.len()]);
    let terminal = parley::Cluster::from_byte_index(&fitted, closing_at).unwrap();
    assert!(
        (terminal.glyph_x_scale() - 0.5).abs() < 0.01,
        "scale={}, natural=({first}, {closing}), capacity={closing_capacity}, width={width}, lines={lines:?}",
        terminal.glyph_x_scale(),
    );
}

#[test]
fn cjk_optional_punctuation_uses_one_deferred_admission_class() {
    let text = "甲・乙，丙・丁";
    let language = Language::parse("zh-Hans").ok();
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::punctuation_adjustments(text, language, &runs);
    assert_eq!(
        candidates
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>(),
        [("・", 50, 1), ("，", 50, 1), ("・", 50, 1)]
    );
}

#[test]
fn cjk_width_adjustments_use_bounded_punctuation_categories() {
    let japanese = Language::parse("ja").ok();
    let chinese = Language::parse("zh-Hans").ok();
    let cases = [
        ("甲・乙", chinese, vec![("・", 50, 1)]),
        ("甲·乙", chinese, vec![]),
        ("甲：乙", japanese, vec![("：", 50, 1)]),
        ("甲:乙", chinese, vec![]),
        // CRE classifies the prime-style CJK quote marks by their Unicode
        // opening/closing roles, even though they are uncommon in modern text.
        ("甲〝語", japanese, vec![("〝", 75, 1)]),
        ("甲〞乙", japanese, vec![("〞", 75, 1)]),
        ("甲〟乙", japanese, vec![("〟", 75, 1)]),
        ("甲︕乙", japanese, vec![]),
        ("甲︵乙", japanese, vec![]),
        ("甲︶乙", japanese, vec![]),
        ("甲｢乙", japanese, vec![]),
        ("甲｣乙", japanese, vec![]),
        ("甲･乙", japanese, vec![]),
        ("甲︙乙", japanese, vec![]),
        ("甲﹐乙", japanese, vec![]),
        ("甲｡乙", japanese, vec![]),
        // Fullwidth straight quotes stay ambiguous.
        ("、＂語", japanese, vec![]),
    ];
    for (text, language, expected) in cases {
        let runs = vec![crate::source::StyledText {
            bytes: 0..text.len(),
            element: 0,
            language: None,
            hyphenation_language: None,
            preserve_whitespace: false,
        }];
        let actual = cjk_width::punctuation_adjustments(text, language, &runs)
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{text:?}");
    }

    let text = "、‘語";
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let unmeasured = cjk_width::punctuation_adjustments(text, japanese, &runs);
    assert!(
        !unmeasured
            .iter()
            .any(|(range, _, _)| &text[range.clone()] == "‘")
    );
    let quote = cjk_width::curly_quote_ranges(text);
    let measured =
        cjk_width::punctuation_adjustments_with_curly_quotes(text, japanese, &runs, &[], &quote);
    assert_eq!(
        measured
            .iter()
            .filter(|(range, _, _, _, _, _)| &text[range.clone()] == "‘")
            .map(|(_, minimum, priority, _, _, _)| (*minimum, *priority))
            .collect::<Vec<_>>(),
        [(50, 0)]
    );
}

#[test]
fn cjk_punctuation_widths_follow_neighbor_sensitive_language_tables() {
    let japanese = Language::parse("ja").ok();
    let traditional = Language::parse("zh-Hant-TW").ok();
    let traditional_tw = Language::parse("zh-TW").ok();
    let traditional_hk = Language::parse("zh-HK").ok();
    let traditional_mo = Language::parse("zh-MO").ok();
    let simplified = Language::parse("zh-Hans").ok();
    let simplified_tw = Language::parse("zh-Hans-TW").ok();
    let simplified_hk = Language::parse("zh-Hans-HK").ok();
    let simplified_mo = Language::parse("zh-Hans-MO").ok();
    let literary = Language::parse("lzh").ok();
    let literary_hant = Language::parse("lzh-Hant").ok();
    let cases = [("「語」", japanese, vec![("「", 50, 0), ("」", 50, 1)])];
    for (text, language, expected) in cases {
        let runs = vec![crate::source::StyledText {
            bytes: 0..text.len(),
            element: 0,
            language: None,
            hyphenation_language: None,
            preserve_whitespace: false,
        }];
        let actual = cjk_width::punctuation_adjustments(text, language, &runs)
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }

    let curly_cases = [
        (traditional, 75),
        (traditional_tw, 75),
        (traditional_hk, 75),
        (traditional_mo, 75),
        (simplified, 50),
        // CRE's explicit script choice takes priority over region suffixes.
        (simplified_tw, 50),
        (simplified_hk, 50),
        (simplified_mo, 50),
        (literary, 75),
        (literary_hant, 75),
    ];
    let text = "漢‘字";
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let quote = cjk_width::curly_quote_ranges(text);
    for (language, expected) in curly_cases {
        let actual = cjk_width::punctuation_adjustments_with_curly_quotes(
            text,
            language,
            &runs,
            &[],
            &quote,
        )
        .iter()
        .filter(|(range, _, _, _, _, _)| &text[range.clone()] == "‘")
        .map(|(_, minimum, priority, _, _, _)| (*minimum, *priority))
        .collect::<Vec<_>>();
        assert_eq!(actual, [(expected, 1)]);
    }
}

#[test]
fn cjk_punctuation_uses_non_cjk_punctuation_as_pair_context_only() {
    let japanese = Language::parse("ja").ok();
    let cases = [
        ("，（", vec![("（", 50, 0)]),
        ("A（", vec![("（", 75, 1)]),
        ("（(", vec![("（", 50, 0)]),
        ("，,", vec![("，", 50, 0)]),
        ("，A", vec![("，", 50, 1)]),
    ];
    for (text, expected) in cases {
        let runs = vec![crate::source::StyledText {
            bytes: 0..text.len(),
            element: 0,
            language: None,
            hyphenation_language: None,
            preserve_whitespace: false,
        }];
        let actual = cjk_width::punctuation_adjustments(text, japanese, &runs)
            .iter()
            .map(|(range, minimum, priority)| (&text[range.clone()], *minimum, *priority))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{text:?}");
    }
}

#[test]
fn cjk_pair_context_skips_only_cre_collapsed_spaces_and_ignored_controls() {
    let japanese = Language::parse("ja").ok();
    let cases = [
        // NBSP and ideographic space are not collapsed; they mask the comma
        // that follows them as non-CJK, non-punctuation context.
        ("）\u{00a0}，", (75, 1)),
        ("）　，", (75, 1)),
        // CRE retains the first ordinary space and skips only following
        // collapsed spaces, so the next context is still that ordinary space.
        ("）  ，", (75, 1)),
        // Its bidi embedding/isolate controls are ignored while scanning.
        ("）\u{202a}，", (50, 0)),
        // Soft hyphen and word joiner are not in CRE's ignored-character set.
        ("）\u{00ad}，", (75, 1)),
        ("）\u{2060}，", (75, 1)),
    ];
    for (text, expected) in cases {
        let runs = vec![crate::source::StyledText {
            bytes: 0..text.len(),
            element: 0,
            language: None,
            hyphenation_language: None,
            preserve_whitespace: false,
        }];
        let actual = cjk_width::punctuation_adjustments_with_protected(text, japanese, &runs, &[])
            .iter()
            .find(|(range, _, _)| &text[range.clone()] == "）")
            .map(|(_, minimum, priority)| (*minimum, *priority));
        assert_eq!(actual, Some(expected), "{text:?}");
    }

    let text = "）  ，";
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: true,
    }];
    let preserved =
        cjk_width::punctuation_adjustments_with_protected(text, japanese, &runs, &[0..text.len()]);
    let close = preserved
        .iter()
        .find(|(range, _, _)| &text[range.clone()] == "）")
        .unwrap();
    assert_eq!((close.1, close.2), (75, 1)); // Preserve both spaces as non-punctuation context.
}

#[test]
fn cjk_justification_candidates_keep_pair_gaps_clear_of_bracket_interiors() {
    let text = "甲乙「丙」丁。";
    let japanese = Language::parse("ja").ok();
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::justification_candidates(text, japanese, &runs, &[]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["甲", "乙", "」"]
    );

    let english = Language::parse("en").ok();
    assert_eq!(
        cjk_width::justification_candidates(text, english, &runs, &[])
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["甲", "乙", "」"]
    );

    let curly = "甲“語”乙";
    let curly_runs = vec![crate::source::StyledText {
        bytes: 0..curly.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::justification_candidates(curly, japanese, &curly_runs, &[]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &curly[range.clone()])
            .collect::<Vec<_>>(),
        ["甲", "語"]
    );
    let fullwidth_quotes = cjk_width::curly_quote_ranges(curly);
    let candidates = cjk_width::justification_candidates_with_curly_quotes(
        curly,
        japanese,
        &curly_runs,
        &[],
        &fullwidth_quotes,
        true,
    );
    assert_eq!(
        candidates
            .iter()
            .map(|range| &curly[range.clone()])
            .collect::<Vec<_>>(),
        ["甲", "”"]
    );
    let candidates = cjk_width::justification_candidates_with_curly_quotes(
        curly,
        japanese,
        &curly_runs,
        &[],
        &fullwidth_quotes,
        false,
    );
    assert_eq!(
        candidates
            .iter()
            .map(|range| &curly[range.clone()])
            .collect::<Vec<_>>(),
        ["甲", "“", "語", "”"]
    );

    let punctuation = "甲，語。乙";
    let punctuation_runs = vec![crate::source::StyledText {
        bytes: 0..punctuation.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::justification_candidates_with_curly_quotes(
        punctuation,
        japanese,
        &punctuation_runs,
        &[],
        &[],
        false,
    );
    assert_eq!(
        candidates
            .iter()
            .map(|range| &punctuation[range.clone()])
            .collect::<Vec<_>>(),
        ["甲", "，", "語", "。"]
    );

    let punctuation = "甲，乙。丙　丁戊";
    let punctuation_runs = vec![crate::source::StyledText {
        bytes: 0..punctuation.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates =
        cjk_width::justification_candidates(punctuation, japanese, &punctuation_runs, &[]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &punctuation[range.clone()])
            .collect::<Vec<_>>(),
        ["，", "。", "丁"]
    );
}

#[test]
fn cjk_western_boundaries_receive_cre_quarter_em_gaps_only_for_plain_text() {
    let text = "A甲乙B";
    assert_eq!(
        cjk_width::inter_script_spacing(text, 1, "甲", 24.0, &[], &[]),
        (6.0, 0.0)
    );
    assert_eq!(
        cjk_width::inter_script_spacing(text, "A甲".len(), "乙", 24.0, &[], &[]),
        (0.0, 6.0)
    );
    assert_eq!(
        cjk_width::inter_script_spacing(text, 1, "甲", 15.0, &[], &[]),
        (3.0, 0.0)
    );

    let punctuation = "A,甲。B";
    assert_eq!(
        cjk_width::inter_script_spacing(punctuation, "A,".len(), "甲", 24.0, &[], &[]),
        (0.0, 0.0)
    );
    assert_eq!(
        cjk_width::inter_script_spacing(punctuation, "A,甲".len(), "。", 24.0, &[], &[]),
        (0.0, 0.0)
    );
    assert_eq!(
        cjk_width::inter_script_spacing(punctuation, "A,甲。".len(), "B", 24.0, &[], &[]),
        (0.0, 0.0)
    );

    let protected = 0..1;
    assert_eq!(
        cjk_width::inter_script_spacing(text, 1, "甲", 24.0, &[protected], &[]),
        (0.0, 0.0)
    );
    assert_eq!(
        cjk_width::inter_script_spacing(text, 1, "甲", 24.0, &[], &[1]),
        (0.0, 0.0)
    );
    assert_eq!(
        cjk_width::inter_script_spacing(text, 1, "甲", 24.0, &[], &["A甲".len()]),
        (0.0, 0.0)
    );
}

#[test]
fn cjk_justification_candidates_respect_language_ranges_and_preformatted_text() {
    let text = "甲乙한글";
    let japanese = Language::parse("ja").ok();
    let korean = Language::parse("ko").ok();
    let runs = vec![
        crate::source::StyledText {
            bytes: 0.."甲乙".len(),
            element: 0,
            language: Some(japanese.unwrap()),
            hyphenation_language: None,
            preserve_whitespace: false,
        },
        crate::source::StyledText {
            bytes: "甲乙".len()..text.len(),
            element: 1,
            language: Some(korean.unwrap()),
            hyphenation_language: None,
            preserve_whitespace: false,
        },
    ];
    let all = cjk_width::justification_candidates(text, None, &runs, &[]);
    assert_eq!(
        all.iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["甲", "乙", "한"]
    );
    let protected = cjk_width::justification_candidates(text, None, &runs, &[0.."甲乙".len()]);
    assert_eq!(
        protected
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["한"]
    );

    let protected =
        cjk_width::justification_candidates(text, None, &runs, &["甲".len().."甲乙".len()]);
    assert_eq!(
        protected
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["한"]
    );
}

#[test]
fn cjk_justification_covers_mixed_script_edges_and_defaults() {
    let language = Language::parse("en").ok();
    let text = "A\u{301}甲B";
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::justification_candidates(text, language, &runs, &[]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["A\u{301}", "甲"]
    );

    let text = "(甲)";
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::justification_candidates(text, None, &runs, &[]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["甲"]
    );
}

#[test]
fn cjk_justification_candidates_keep_attached_marks_with_the_shaped_glyph() {
    let japanese = Language::parse("ja").ok();
    let text = "か\u{3099}甲";
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::justification_candidates(text, japanese, &runs, &[]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["か\u{3099}"]
    );

    let text = "港\u{e0100}乙丙";
    let runs = vec![crate::source::StyledText {
        bytes: 0..text.len(),
        element: 0,
        language: None,
        hyphenation_language: None,
        preserve_whitespace: false,
    }];
    let candidates = cjk_width::justification_candidates(text, japanese, &runs, &[]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["港\u{e0100}", "乙"]
    );

    let variation_selector = "港".len().."港\u{e0100}".len();
    let candidates =
        cjk_width::justification_candidates(text, japanese, &runs, &[variation_selector]);
    assert_eq!(
        candidates
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["乙"]
    );
}

#[test]
fn japanese_justification_distributes_space_between_glyphs_and_not_after_line_end() {
    let fixture = crate::test_fixture("harbour-cjk-width.epub");
    let regular = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut probe = crate::Probe::open(
        &fixture,
        crate::Engine::Parley,
        std::slice::from_ref(&regular),
        Settings {
            width: 610,
            height: 900,
            margin: 30,
            font_size: 42.,
            alignment: crate::TextAlignment::Start,
            ..Settings::default()
        },
        0,
    )
    .unwrap();
    let fragment = probe.fragment("t1").unwrap();
    let crate::Renderer::Parley(chapter) = &mut probe.renderer else {
        panic!("Expected horizontal text")
    };
    let layout = &mut chapter
        .paragraphs
        .iter_mut()
        .find(|paragraph| paragraph.key == fragment.block)
        .unwrap()
        .layout;
    assert!(layout.lines().count() > 1);
    let first_line_origins = |layout: &Layout<PaintBrush>| {
        layout
            .lines()
            .next()
            .unwrap()
            .items()
            .filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => Some(
                    run.positioned_glyphs()
                        .map(|glyph| (glyph.id, (glyph.x * 4.).round() as i32))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>()
    };
    let natural = first_line_origins(layout);
    layout.align(Alignment::Justify, AlignmentOptions::default());
    let justified = first_line_origins(layout);
    assert_eq!(
        natural.iter().map(|glyph| glyph.0).collect::<Vec<_>>(),
        justified.iter().map(|glyph| glyph.0).collect::<Vec<_>>()
    );
    assert!(
        natural
            .windows(2)
            .zip(justified.windows(2))
            .any(|(before, after)| after[1].1 - after[0].1 > before[1].1 - before[0].1),
        "an interior CJK line should distribute free width between glyphs"
    );
}

#[test]
fn embedded_cjk_width_reflows_repositions_ink_and_preserves_source_ranges() {
    let fixture = crate::test_fixture("harbour-cjk-width.epub");
    let regular = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let settings = Settings {
        width: 610,
        height: 900,
        margin: 30,
        font_size: 42.,
        alignment: crate::TextAlignment::Start,
        ..Settings::default()
    };
    let open = |percent| {
        crate::Probe::open(
            &fixture,
            crate::Engine::Parley,
            std::slice::from_ref(&regular),
            Settings {
                cjk_width_percent: percent,
                ..settings
            },
            0,
        )
        .unwrap()
    };
    let mut normal = open(100);
    let mut wide = open(150);
    assert_eq!(normal.missing_glyphs(), 0);
    assert_eq!(wide.missing_glyphs(), 0);
    let sample = normal.fragment("sample").unwrap();
    let latin = normal.fragment("latin").unwrap();
    let sample_text = "港波朝空海川山光";
    let mut measured = Vec::new();
    for (probe, expected) in [(&normal, 42.), (&wide, 63.)] {
        let layout = paragraph(probe, sample.block);
        assert_eq!(layout.lines().count(), 1);
        let positions = glyph_origins(layout);
        assert_eq!(positions.len(), 8);
        for offset in sample_text.char_indices().map(|(at, _)| at) {
            let cluster = parley::Cluster::from_byte_index(layout, offset).unwrap();
            assert!((cluster.advance() - expected).abs() < 0.1);
        }
        assert!((layout.calculate_content_widths().max - 8. * expected).abs() < 1.);
        measured.push(positions);
    }
    for (i, ((a, x), (b, y))) in measured[0].iter().zip(&measured[1]).enumerate() {
        assert_eq!(a, b);
        assert_eq!(
            y - x,
            4 * (10 + 21 * i as i32),
            "shape centered in measured advance"
        );
    }
    assert_eq!(
        glyph_origins(paragraph(&normal, latin.block)),
        glyph_origins(paragraph(&wide, latin.block))
    );
    let text = normal.matches("小さな船");
    assert_eq!(text, wide.matches("小さな船"));
    assert!(wide.page_count() > normal.page_count());
    let target = text.last().unwrap();
    let p0 = normal.page_for(target).unwrap();
    let p1 = wide.page_for(target).unwrap();
    assert!(p1 > p0);
    let mut end = sample.clone();
    end.offset = sample.offset + "港".len();
    let selected = normal.select_range(&sample, &end).unwrap();
    let a = normal.selection_rects(0, &selected);
    let b = wide.selection_rects(0, &selected);
    assert_eq!(a.len(), 1);
    assert_eq!(b.len(), 1);
    assert_eq!(a[0].x, b[0].x);
    assert_eq!(b[0].width - a[0].width, 21);
    let light = normal.capture(0).unwrap();
    let spread = wide.capture(0).unwrap();
    let mut ink = 0;
    for y in a[0].y..a[0].y + a[0].height {
        let s = y as usize * settings.width as usize + a[0].x as usize;
        let w = a[0].width as usize;
        assert_eq!(light[s..s + w], spread[s + 10..s + 10 + w]);
        ink += light[s..s + w].iter().filter(|p| **p < 128).count();
    }
    assert!(ink > 50);
    if let Some(dir) = std::env::var_os("READER_CJK_CAPTURES") {
        #[cfg(feature = "kindle")]
        for (name, pixels) in [("normal", light), ("wide", spread)] {
            primitive_app::write_png(
                &Path::new(&dir).join(format!("cjk-{name}.png")),
                settings.width,
                settings.height,
                &pixels,
            )
            .unwrap();
        }
    }
}

#[test]
#[ignore = "requires the original public or private publication"]
fn original_publication_width_and_source_positions() {
    let path = std::env::var_os("READER_CJK_BOOK").unwrap();
    let chapter = std::env::var("READER_CJK_CHAPTER")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let mut fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    if let Some(path) = std::env::var_os("READER_CJK_FONT") {
        fonts.push(path.into());
    }
    let target = std::env::var("READER_CJK_QUERY").unwrap();
    let positive = std::env::var("READER_CJK_EXPECT").unwrap() == "wider";
    let open = |percent| {
        crate::Probe::open(
            Path::new(&path),
            crate::Engine::Parley,
            &fonts,
            Settings {
                width: 610,
                height: 900,
                font_size: 42.,
                margin: 30,
                cjk_width_percent: percent,
                ..Default::default()
            },
            chapter,
        )
        .unwrap()
    };
    let mut normal = open(100);
    let mut wide = open(150);
    let hits = normal.matches(&target);
    assert!(!hits.is_empty());
    assert_eq!(hits, wide.matches(&target));
    let mut pairs = Vec::new();
    for h in hits.iter().take(40) {
        let mut end = h.clone();
        end.offset += target.len();
        let selected = normal.select_range(h, &end).unwrap();
        assert_eq!(selected.text, target);
        let (p0, p1) = (normal.page_for(h).unwrap(), wide.page_for(h).unwrap());
        let measure = |p: &crate::Probe, page: usize| {
            p.selection_rects(page, &selected)
                .iter()
                .map(|r| r.width)
                .sum::<i32>()
        };
        let a = measure(&normal, p0);
        let b = measure(&wide, p1);
        if a > 0 && b > 0 {
            pairs.push((a, b, p0, p1));
        }
    }
    assert!(!pairs.is_empty());
    let changes = pairs.iter().filter(|v| v.1 > v.0).count();
    if positive {
        assert!(changes > 0);
        assert_ne!(normal.capture(0).unwrap(), wide.capture(0).unwrap());
    } else {
        assert!(pairs.iter().all(|v| v.0 == v.1 && v.2 == v.3));
        assert_eq!(normal.page_count(), wide.page_count());
        assert_eq!(normal.capture(0).unwrap(), wide.capture(0).unwrap());
    }
    let data = serde_json::json!({"source_hits":hits.len(),"span_pairs":pairs,"wider_pairs":changes,"normal_pages":normal.page_count(),"wide_pages":wide.page_count(),"source_anchor_preserved":true});
    std::fs::write(
        std::env::var_os("READER_CJK_REPORT").unwrap(),
        serde_json::to_vec(&data).unwrap(),
    )
    .unwrap();
}
