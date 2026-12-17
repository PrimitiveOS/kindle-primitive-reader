//! Japanese word forms compared with KOReader's deinflector on a conjugation table.
//!
//! The fixture lists inflected forms built from standard conjugation tables for
//! ichidan, godan, suru and kuru verbs and i-adjectives, with the dictionary form
//! and whether the pinned KOReader deinflector (japanese.koplugin at 9192014d,
//! run headless on its own runtime) offers that dictionary form. Reader must
//! offer every dictionary form KOReader offers.

use super::WordForms;

const TABLE: &str = include_str!("../../../tests/fixtures/japanese-word-forms/conjugations.tsv");

fn rows() -> impl Iterator<Item = (&'static str, &'static str, &'static str, bool)> {
    TABLE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut fields = line.split('\t');
            let surface = fields.next().unwrap();
            let lemma = fields.next().unwrap();
            let form = fields.next().unwrap();
            let koreader = fields.next().unwrap() == "yes";
            (surface, lemma, form, koreader)
        })
}

#[test]
fn japanese_word_forms_cover_every_conjugation_koreader_deinflects() {
    let mut checked = 0;
    let mut missing = Vec::new();
    for (surface, lemma, form, koreader) in rows() {
        if !koreader {
            continue;
        }
        checked += 1;
        if WordForms::for_word(surface).rank(lemma).is_none() {
            missing.push(format!("{surface} -> {lemma} ({form})"));
        }
    }
    assert!(checked > 800, "the table lost rows: {checked}");
    assert!(
        missing.is_empty(),
        "{} of {checked} forms KOReader deinflects are missing:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

#[test]
fn japanese_word_forms_report_forms_beyond_koreader() {
    // Forms KOReader's table does not reduce; Reader's own rules may. This
    // records the count so a regression in those rules shows up.
    let beyond = rows()
        .filter(|(surface, lemma, _, koreader)| {
            !koreader && WordForms::for_word(surface).rank(lemma).is_some()
        })
        .count();
    let total = rows().filter(|row| !row.3).count();
    eprintln!("Reader reduces {beyond} of {total} forms KOReader does not");
    assert!(beyond <= total);
}

/// Every variant in KOReader's rule table run forwards from real dictionary
/// forms, one and two rules deep; KOReader's deinflector finds the dictionary
/// form of every row. The file is derived from KOReader's GPL rule table, so it
/// lives outside the repo; `JA_KOREADER_RULE_FORMS` names it.
fn rule_rows(table: &str) -> Vec<(&str, &str, &str)> {
    table
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut fields = line.split('\t');
            (
                fields.next().unwrap(),
                fields.next().unwrap(),
                fields.next().unwrap(),
            )
        })
        .collect()
}

/// Rows Reader leaves out on purpose. KOReader's table is a list of suffix
/// swaps, so running it forwards also builds strings that are not Japanese,
/// and Reader keeps lone stems and auxiliaries from inventing verbs.
fn decided_exclusion(surface: &str, lemma: &str) -> Option<&'static str> {
    if (surface.contains("っちゃ") || surface.contains("っちま")) && lemma != "行く" {
        return Some("only 行く takes っちゃう/っちまう after a く stem");
    }
    if surface.contains("せさせ") {
        return Some("no せさせる causative of する");
    }
    if lemma == "信ずる"
        && ["信じさ", "信ぜさ", "信ざ"]
            .iter()
            .any(|s| surface.starts_with(s))
    {
        return Some("zuru passive built from the wrong stem");
    }
    if lemma == "ない" && surface.starts_with("ないで") {
        return Some("ない is an adjective; it has no progressive");
    }
    if matches!((surface, lemma), ("ねえ", "ない") | ("ええ", "いい")) {
        return Some("a lone colloquial ending reads as an interjection");
    }
    if ["させ", "され", "せられ", "これ"]
        .iter()
        .any(|s| surface.starts_with(s))
        || matches!(surface, "い" | "き" | "来")
    {
        return Some("a lone stem or auxiliary with no lexical word before it");
    }
    None
}

#[test]
#[ignore = "needs JA_KOREADER_RULE_FORMS, a table derived from KOReader's GPL rules"]
fn japanese_word_forms_follow_koreader_rule_table() {
    let path = std::env::var("JA_KOREADER_RULE_FORMS")
        .expect("JA_KOREADER_RULE_FORMS names the rule-forms table");
    let table = std::fs::read_to_string(path).expect("rule-forms table");
    let mut one_rule = (0, Vec::new());
    let mut two_rules = (0, Vec::new());
    for (surface, lemma, rules) in rule_rows(&table) {
        let bucket = if rules.contains(" + ") {
            &mut two_rules
        } else {
            &mut one_rule
        };
        bucket.0 += 1;
        if WordForms::for_word(surface).rank(lemma).is_none()
            && decided_exclusion(surface, lemma).is_none()
        {
            bucket.1.push(format!("{surface} -> {lemma} ({rules})"));
        }
    }
    eprintln!(
        "one rule: {} of {} missing; two rules: {} of {} missing",
        one_rule.1.len(),
        one_rule.0,
        two_rules.1.len(),
        two_rules.0
    );
    for line in one_rule.1.iter().chain(two_rules.1.iter()) {
        eprintln!("MISS {line}");
    }
    assert!(one_rule.0 > 600 && two_rules.0 > 5000);
    assert!(
        one_rule.1.is_empty() && two_rules.1.is_empty(),
        "forms KOReader deinflects are missing"
    );
}
