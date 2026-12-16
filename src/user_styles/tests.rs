use super::*;

#[test]
fn every_published_preset_reaches_its_expected_snapshot_effect() {
    let mut checked = 0;

    for preset in PRESETS {
        let mut data = Data::default();
        data.choose(7, preset.id, Some(true))
            .unwrap_or_else(|error| panic!("{} could not be enabled: {error}", preset.id));
        let snapshot = data
            .snapshot(7)
            .unwrap_or_else(|error| panic!("{} could not build a snapshot: {error}", preset.id));
        let layout = snapshot.layout_tweaks();

        match preset.effect {
            Effect::Css(css) => assert!(
                snapshot.css().contains(css),
                "{} did not contribute its CSS",
                preset.id
            ),
            Effect::NativeTableWidth(css) => {
                assert!(
                    layout.native_table_widths,
                    "{} did not enable native table widths",
                    preset.id
                );
                assert!(
                    snapshot.css().contains(css),
                    "{} lost its table CSS",
                    preset.id
                );
            }
            Effect::VerticalMargins(value) => {
                assert_eq!(layout.vertical_margins, Some(value), "{}", preset.id)
            }
            Effect::TailorCjk => assert!(layout.cjk_tailored, "{}", preset.id),
            Effect::Monochrome => assert!(layout.monochrome, "{}", preset.id),
            Effect::BrowserParagraphs => assert!(layout.browser_paragraphs, "{}", preset.id),
            Effect::ParagraphSpacing(value) => {
                assert_eq!(layout.paragraph_spacing, value, "{}", preset.id)
            }
            Effect::LinkInk(value) => assert_eq!(layout.link_ink, Some(value), "{}", preset.id),
            Effect::IgnoreTableHints => assert!(layout.ignore_table_hints, "{}", preset.id),
            Effect::IgnoreFontHints => assert!(layout.ignore_font_hints, "{}", preset.id),
            Effect::DisableGeneratedContent => {
                assert!(layout.disable_generated_content, "{}", preset.id)
            }
            Effect::DisableFirstLetter => assert!(layout.disable_first_letter, "{}", preset.id),
            Effect::DisableFirstLine => assert!(layout.disable_first_line, "{}", preset.id),
            Effect::NormalLineHeight(value) => {
                assert_eq!(
                    layout.normal_line_height_percent,
                    Some(value),
                    "{}",
                    preset.id
                )
            }
            Effect::SteadyLineHeights => assert!(layout.steady_line_heights, "{}", preset.id),
            Effect::RubyInline => assert!(layout.ruby_inline, "{}", preset.id),
            Effect::DocFragmentPageBreakBeforeAvoid => {
                assert!(layout.docfragment_page_break_before_avoid, "{}", preset.id)
            }
            Effect::InPageEpubFootnotes => {
                assert!(snapshot.notes.explicit_epub, "{}", preset.id);
                assert_eq!(
                    snapshot.notes.epub_size,
                    Some(FootnoteSize::Legacy),
                    "{}",
                    preset.id
                );
            }
            Effect::FullWidthImages => {
                assert!(layout.full_width_images, "{}", preset.id);
                assert!(
                    snapshot.css().contains("img {width:100% !important;}"),
                    "{}",
                    preset.id
                );
            }
            Effect::InPageClassicFootnotes => assert!(snapshot.notes.classic_epub, "{}", preset.id),
            Effect::InPageWikipediaFootnotes => {
                assert!(snapshot.notes.wikipedia_epub, "{}", preset.id)
            }
            Effect::InPageFb2Footnotes => assert!(snapshot.notes.fb2_footnotes, "{}", preset.id),
            Effect::InPageFb2Endnotes => assert!(snapshot.notes.fb2_endnotes, "{}", preset.id),
            Effect::Fb2RegularNoteSize => assert!(snapshot.notes.fb2_regular_size, "{}", preset.id),
            Effect::ExtendNote(value) => {
                assert_eq!(snapshot.notes.extension, value, "{}", preset.id)
            }
            Effect::RemoveNoteIndentation => {
                assert!(snapshot.notes.formatting.no_indent, "{}", preset.id)
            }
            Effect::JustifyNotes => assert!(snapshot.notes.formatting.justify, "{}", preset.id),
            Effect::RemoveNoteBlockSpacing => {
                assert!(snapshot.notes.formatting.no_block_spacing, "{}", preset.id)
            }
            Effect::RemoveNoteInlineSpacing => {
                assert!(snapshot.notes.formatting.no_inline_spacing, "{}", preset.id)
            }
            Effect::InlineAllFootnoteContent => {
                assert!(snapshot.notes.formatting.inline_all, "{}", preset.id)
            }
            Effect::RegularizeNoteText => {
                assert!(snapshot.notes.formatting.regularize, "{}", preset.id)
            }
            Effect::CombineNonlinearNotes => {
                assert!(snapshot.notes.combine_nonlinear, "{}", preset.id)
            }
        }
        checked += 1;
    }

    assert_eq!(
        checked,
        PRESETS.len(),
        "every published preset must be checked"
    );
}

#[test]
fn inline_ruby_preset_reaches_the_layout_and_changes_the_snapshot_identity() {
    let mut data = Data::default();
    let before = data.snapshot(1).unwrap();

    data.choose(1, "ruby_inline", Some(true)).unwrap();
    let enabled = data.snapshot(1).unwrap();
    assert!(enabled.layout_tweaks().ruby_inline);
    assert!(enabled.css().is_empty());
    assert!(!enabled.css().contains("display:inline"));
    assert_ne!(enabled.digest, before.digest);

    let saved: Data = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(saved.snapshot(1).unwrap().layout_tweaks().ruby_inline);

    data.choose(1, "ruby_inline", Some(false)).unwrap();
    let disabled = data.snapshot(1).unwrap();
    assert!(!disabled.layout_tweaks().ruby_inline);
    assert_eq!(disabled, before);
}

#[test]
fn live_defaults_keep_three_states_and_resolve_book_conflicts_without_deleting_global_choices() {
    let mut data = Data::default();
    data.make_global(11, "paragraph-align-left", true).unwrap();
    assert!(data.enabled(11, "paragraph-align-left"));
    assert!(data.enabled(12, "paragraph-align-left"));
    data.choose(12, "paragraph-align-left", Some(false))
        .unwrap();
    assert!(!data.enabled(12, "paragraph-align-left"));
    data.choose(11, "paragraph-align-justify", Some(true))
        .unwrap();
    assert!(data.enabled(11, "paragraph-align-justify"));
    assert!(!data.enabled(11, "paragraph-align-left"));
    assert!(data.global.contains("paragraph-align-left"));
    data.choose(11, "paragraph-align-left", None).unwrap();
    assert!(data.enabled(11, "paragraph-align-left"));
    assert!(!data.enabled(11, "paragraph-align-justify"));
    data.make_global(11, "paragraph-align-justify", true)
        .unwrap();
    assert!(!data.global.contains("paragraph-align-left"));
    assert!(data.enabled(12, "paragraph-align-justify"));
    assert_eq!(
        data.books[&12].choices.get("paragraph-align-left"),
        Some(&false)
    );
    let restored: Data = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(restored, data);
}

#[test]
fn reusable_css_tweaks_support_all_books_defaults_and_per_book_overrides() {
    let mut data = Data::default();
    let id = format!("user-{}", "1".repeat(32));
    data.add_user_tweak(
        id.clone(),
        "Comfortable paragraphs".into(),
        "p { text-indent: 0 !important; }".into(),
    )
    .unwrap();

    assert!(!data.enabled(1, &id));
    assert!(!data.snapshot(1).unwrap().css().contains("text-indent: 0"));
    data.make_global(1, &id, true).unwrap();
    assert!(data.enabled(1, &id));
    assert!(data.enabled(2, &id));
    assert!(data.snapshot(2).unwrap().css().contains("text-indent: 0"));

    data.choose(2, &id, Some(false)).unwrap();
    assert!(data.enabled(1, &id));
    assert!(!data.enabled(2, &id));
    data.choose(2, &id, None).unwrap();
    assert!(data.enabled(2, &id));

    data.add_user_tweak(
        id.clone(),
        "Comfortable paragraphs".into(),
        "p { line-height: 1.5 !important; }".into(),
    )
    .unwrap();
    assert!(!data.snapshot(1).unwrap().css().contains("text-indent: 0"));
    assert!(data.snapshot(1).unwrap().css().contains("line-height: 1.5"));

    let restored: Data = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(restored, data);
    assert!(restored.validate().is_ok());
}

#[test]
fn reusable_css_tweaks_reject_unsafe_ids_invalid_css_and_overlong_names() {
    let mut data = Data::default();
    let valid_id = format!("user-{}", "a".repeat(32));
    assert!(
        data.add_user_tweak(
            "user-../escape".into(),
            "Bad".into(),
            "p{color:black}".into()
        )
        .is_err()
    );
    assert!(
        data.add_user_tweak(
            valid_id.clone(),
            "Bad CSS".into(),
            "p{position:fixed}".into()
        )
        .is_err()
    );
    assert!(
        data.add_user_tweak(valid_id.clone(), "x".repeat(129), "p{color:black}".into())
            .is_err()
    );
    data.user_tweaks.insert(
        valid_id,
        UserTweak {
            title: "Large".into(),
            css: "x".repeat(MAX_BOOK_CSS + 1),
        },
    );
    assert!(data.validate().is_err());
}

#[test]
fn book_and_reusable_css_accept_the_32_kib_bound() {
    let prefix = "p{color:black;}";
    let css = format!("{prefix}{}", " ".repeat(MAX_BOOK_CSS - prefix.len()));
    assert_eq!(css.len(), MAX_BOOK_CSS);

    let mut book = Data::default();
    book.books.entry(7).or_default().custom = Some(css.clone());
    book.validate().unwrap();

    let id = format!("user-{}", "a".repeat(32));
    let mut reusable = Data::default();
    reusable
        .add_user_tweak(id.clone(), "Large but bounded".into(), css)
        .unwrap();
    reusable.global.insert(id);
    let snapshot = reusable.snapshot(7).unwrap();
    assert!(snapshot.css().len() <= MAX_CSS);
}

#[test]
fn master_off_retains_css_and_unknown_ids_without_changing_immutable_snapshots() {
    let mut data = Data::default();
    data.global.insert("future-preset".into());
    data.global.insert("link-bold".into());
    let book = data.books.entry(3).or_default();
    book.custom = Some("p{font-weight:300!important}".into());
    book.custom_enabled = true;
    data.validate().unwrap();
    let snapshot = data.snapshot(3).unwrap();
    assert!(!snapshot.is_empty());
    data.books.get_mut(&3).unwrap().enabled = false;
    assert!(data.snapshot(3).unwrap().is_empty());
    assert!(data.books[&3].custom.is_some());
    assert!(snapshot.css().contains("font-weight:300"));
    assert_ne!(snapshot.digest, Snapshot::default().digest);
    assert!(data.global.contains("future-preset"));
}
#[test]
fn configurations_reject_bad_versions_ids_and_disabled_invalid_css_without_truncation() {
    let mut data = Data::default();
    data.version = 9;
    assert!(data.validate().is_err());
    data.version = 1;
    data.global.insert("../bad".into());
    assert!(data.validate().is_err());
    data.global.clear();
    // `display:block` is supported now; flex layout is not.
    data.books.entry(1).or_default().custom = Some("p{display:flex}".into());
    assert!(data.validate().is_err());
    data.books.get_mut(&1).unwrap().custom = Some(" ".repeat(MAX_BOOK_CSS + 1));
    assert!(data.validate().is_err());
}
#[cfg(feature = "kindle")]
#[test]
fn atomic_store_failures_and_unknown_files_preserve_the_existing_bytes_and_model() {
    struct Directory(std::path::PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = Directory(std::env::temp_dir().join(format!(
            "reader-style-store-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
    std::fs::create_dir(&root.0).unwrap();
    let path = root.0.join(FILE);
    let mut store = storage::Store::load(path.clone());
    let mut next = Data::default();
    next.make_global(1, "link-bold", true).unwrap();
    store.save(next.clone()).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(storage::Store::load(path.clone()).data, next);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let mut changed = next.clone();
    changed.global.clear();
    assert!(store.save(changed).is_err());
    assert_eq!(store.data, next);
    assert!(path.is_dir());
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, b"{\"version\":9,\"global\":[],\"books\":{}}").unwrap();
    let mut unreadable = storage::Store::load(path.clone());
    assert!(unreadable.problem.is_some());
    let old = std::fs::read(&path).unwrap();
    assert!(unreadable.save(Data::default()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), old);
    std::fs::remove_file(&path).unwrap();
    let outside = root.0.join("retained.json");
    std::fs::write(&outside, &bytes).unwrap();
    std::os::unix::fs::symlink(&outside, &path).unwrap();
    assert!(storage::Store::load(path).problem.is_some());
    assert_eq!(std::fs::read(outside).unwrap(), bytes);
}

#[cfg(feature = "kindle")]
#[test]
fn a_missing_store_seeds_footnote_defaults_once_and_saved_choices_take_precedence() {
    struct Directory(std::path::PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = Directory(std::env::temp_dir().join(format!(
        "reader-style-defaults-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    std::fs::create_dir(&root.0).unwrap();
    let path = root.0.join(FILE);
    let mut store = storage::Store::load(path.clone());
    assert!(store.data.global.contains(EPUB_FOOTNOTES));
    assert!(store.data.global.contains(FB2_FOOTNOTES));
    assert_eq!(store.data.footnote_size, FootnoteSize::Legacy);
    assert!(store.data.snapshot(1).unwrap().in_page_epub_footnotes());

    let mut saved = store.data.clone();
    saved.make_global(1, EPUB_FOOTNOTES, false).unwrap();
    store.save(saved.clone()).unwrap();
    assert_eq!(storage::Store::load(path).data, saved);
    assert!(!saved.enabled(1, EPUB_FOOTNOTES));
    assert!(saved.enabled(1, FB2_FOOTNOTES));
}

#[test]
fn in_page_footnote_effect_preserves_version_one_inheritance() {
    let legacy = "{\"version\":1,\"global\":[\"link-bold\"],\"books\":{}}";
    let mut data: Data = serde_json::from_str(legacy).unwrap();
    let baseline = data.snapshot(1).unwrap();
    assert!(!baseline.in_page_epub_footnotes());

    data.choose(1, EPUB_FOOTNOTES, Some(false)).unwrap();
    data.make_global(1, EPUB_FOOTNOTES, true).unwrap();
    assert_eq!(data.snapshot(1).unwrap(), baseline);
    let inherited = data.snapshot(2).unwrap();
    assert!(inherited.in_page_epub_footnotes());
    assert_eq!(inherited.css(), baseline.css());
    assert_ne!(inherited, baseline);

    data.choose(2, EPUB_FOOTNOTES, Some(true)).unwrap();
    data.books.get_mut(&2).unwrap().enabled = false;
    assert_eq!(data.snapshot(2).unwrap(), Snapshot::default());
    assert!(data.enabled(2, EPUB_FOOTNOTES));
    data.books.get_mut(&2).unwrap().enabled = true;
    let serialized = serde_json::to_vec(&data).unwrap();
    data = serde_json::from_slice(&serialized).unwrap();
    assert_eq!(data.snapshot(2).unwrap(), inherited);

    data.make_global(1, EPUB_FOOTNOTES, false).unwrap();
    assert!(!data.books[&1].choices.contains_key(EPUB_FOOTNOTES));
    assert!(data.snapshot(2).unwrap().in_page_epub_footnotes());
}

#[test]
fn horizontal_margin_tweaks_inherit_and_resolve_conflicts_per_book() {
    let mut data = Data::default();
    data.make_global(1, "margin_horizontal_all_0", true)
        .unwrap();
    assert!(data.enabled(2, "margin_horizontal_all_0"));
    data.choose(2, "paragraph_no_horizontal_margin", Some(true))
        .unwrap();
    assert!(!data.enabled(2, "margin_horizontal_all_0"));
    assert!(data.enabled(2, "paragraph_no_horizontal_margin"));
    assert!(data.enabled(1, "margin_horizontal_all_0"));
    let book_css = data.snapshot(2).unwrap();
    assert!(book_css.css().contains("p, li {margin-left:0 !important"));
    assert!(!book_css.css().contains("* {margin-left:0 !important"));
    let saved: Data = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(saved, data);
    data.choose(2, "paragraph_no_horizontal_margin", Some(false))
        .unwrap();
    data.choose(2, "margin_horizontal_all_0", None).unwrap();
    assert!(data.enabled(2, "margin_horizontal_all_0"));
    assert!(!data.enabled(2, "paragraph_no_horizontal_margin"));
}
