use crate::{Anchor, Book, Engine, Probe, Renderer, Settings, user_styles};

const FIXTURE: &str = include_str!("../../tests/fixtures/pseudo-generated.xhtml");
const TWEAK: &str = "no_pseudo_element_before_after";

fn open(markup: &str, settings: Settings, snapshot: &user_styles::Snapshot) -> Probe {
    Probe::from_book_with_rules(
        Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap(),
        Engine::Parley,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        settings,
        0,
        Some(markup.into()),
        &Default::default(),
        snapshot,
    )
    .unwrap()
}

fn rendered(probe: &Probe, key: usize) -> Option<&str> {
    let Renderer::Parley(chapter) = &probe.renderer else {
        unreachable!()
    };
    chapter
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.key == key)?
        .inline_text
        .as_ref()
        .map(|content| content.text.as_str())
}

#[test]
fn pseudo_generated_publisher_geometry_preserves_source_search_copy_links_and_anchors() {
    let settings = Settings {
        width: 617,
        height: 780,
        margin: 30,
        font_size: 30.,
        ..Settings::default()
    };
    let mut styles = user_styles::Data::default();
    let mut decorated = open(FIXTURE, settings, &styles.snapshot(1).unwrap());
    styles.choose(1, TWEAK, Some(true)).unwrap();
    let mut plain = open(FIXTURE, settings, &styles.snapshot(1).unwrap());
    styles.choose(1, TWEAK, Some(false)).unwrap();
    let mut restored = open(FIXTURE, settings, &styles.snapshot(1).unwrap());
    let anchor = decorated.fragment("alpha").unwrap();
    assert_eq!(plain.fragment("alpha").unwrap(), anchor);
    assert_eq!(restored.fragment("alpha").unwrap(), anchor);
    assert_eq!(plain.restore_anchor(&anchor), Some(anchor.clone()));
    let composite = rendered(&decorated, anchor.block).unwrap();
    assert!(
        composite.starts_with("[Chart seven] Alpha tide"),
        "{composite:?}"
    );
    assert!(composite.contains("(amber)"), "{composite:?}");
    assert!(composite.contains("SIGNAL follows"), "{composite:?}");
    assert!(composite.ends_with(" END"), "{composite:?}");
    assert!(!composite.contains("SECRET") && !composite.contains("IGNORE"));
    assert!(rendered(&plain, anchor.block).is_none());

    let geometry = |probe: &Probe, start: &Anchor, word: &str| {
        let page = probe.page_for(start).unwrap();
        let end = Anchor {
            raw_caret: None,
            offset: start.offset + word.len(),
            ..start.clone()
        };
        let selection = probe.select_range(start, &end).unwrap();
        assert_eq!(selection.text, word);
        probe.selection_rects(page, &selection)[0]
    };
    let original = "Alpha tide amber follows the pilings.";
    let end = Anchor {
        raw_caret: None,
        offset: anchor.offset + original.len(),
        ..anchor.clone()
    };
    for probe in [&decorated, &plain, &restored] {
        let selection = probe.select_range(&anchor, &end).unwrap();
        assert_eq!(selection.text, original);
        assert_eq!(probe.matches(original), vec![anchor.clone()]);
        assert!(probe.matches("Chart seven").is_empty());
        assert!(probe.matches("SIGNAL").is_empty());
        assert!(probe.matches("tide (amber)").is_empty());
        let trail = probe.fragment("trail").unwrap();
        assert_eq!(Some(trail.clone()), plain.fragment("trail"));
        let hit = geometry(probe, &trail, "follows");
        let (x, y) = (
            (hit.x + hit.width / 2) as f32,
            (hit.y + hit.height / 2) as f32,
        );
        let page = probe.page_for(&trail).unwrap();
        assert_eq!(probe.word_at(page, x, y).unwrap().start, trail);
        assert!(probe.link_at(page, x, y).is_some());
    }
    let shifted = geometry(&decorated, &anchor, "Alpha");
    let ordinary = geometry(&plain, &anchor, "Alpha");
    assert!(shifted.x > ordinary.x + 100);
    let y = (shifted.y + shifted.height / 2) as f32;
    assert!(decorated.word_at(0, 55., y).is_none());
    assert!(decorated.text_position_at(0, 55., y).is_none());
    assert_eq!(geometry(&restored, &anchor, "Alpha"), shifted);
    let decorated_frame = decorated.capture(0).unwrap();
    let plain_frame = plain.capture(0).unwrap();
    assert_ne!(plain_frame, decorated_frame);
    assert_eq!(restored.capture(0).unwrap(), decorated_frame);

    #[cfg(feature = "kindle")]
    if let Some(directory) = std::env::var_os("READER_PSEUDO_GENERATED_CAPTURES") {
        for (name, frame) in [("publisher", decorated_frame), ("off", plain_frame)] {
            primitive_app::write_png(
                &std::path::Path::new(&directory)
                    .join(format!("reader-pseudo-generated-{name}.png")),
                settings.width,
                settings.height,
                &frame,
            )
            .unwrap();
        }
    }
}

#[test]
fn pseudo_generated_wrapped_prefix_and_suffix_pages_are_painted_and_unselectable() {
    let text = "Isolated decoration ".repeat(26);
    let markup = format!(
        r#"<html><head><style>p::before {{content:"{text}"}}</style></head><body>
      <p id="canonical">The tidal gate is open.</p></body></html>"#
    );
    let settings = Settings {
        width: 340,
        height: 240,
        margin: 30,
        font_size: 30.,
        ..Settings::default()
    };
    for side in ["before", "after"] {
        let mut probe = open(
            &markup.replace("::before", &format!("::{side}")),
            settings,
            &Default::default(),
        );
        assert!(probe.page_count() > 2);
        let anchor = probe.fragment("canonical").unwrap();
        assert_eq!(anchor.offset, 0);
        let source_page = probe.page_for(&anchor).unwrap();
        let generated_page = if side == "before" {
            0
        } else {
            probe.page_count() - 1
        };
        assert_ne!(source_page, generated_page);
        assert!(
            !probe
                .capture(generated_page)
                .unwrap()
                .iter()
                .all(|&pixel| pixel == 255)
        );
        assert!(probe.matches("Isolated decoration").is_empty());
        for y in (settings.margin..settings.height - settings.margin).step_by(12) {
            for x in (settings.margin + 7..settings.width - settings.margin).step_by(16) {
                assert!(probe.word_at(generated_page, x as f32, y as f32).is_none());
                assert!(
                    probe
                        .text_position_at(generated_page, x as f32, y as f32)
                        .is_none()
                );
            }
        }
    }
}

#[test]
fn nested_table_generated_box_keeps_cell_text_source_mapped_and_painted() {
    let settings = Settings {
        width: 900,
        height: 1010,
        margin: 35,
        font_size: 34.,
        ..Settings::default()
    };
    let markup = r#"
        <html><head><style>
        .outer, .inner { display:inline-table; border-collapse:collapse }
        #badge::before {
            content:"A deliberately wide generated label reserves nested cell width";
            display:inline-block; padding:5px; border:3px solid #404040; background:#a0a0a0
        }
        </style></head><body><table class="outer"><tr><td>
        <p>Host start</p>
        <table class="inner"><tr><td><span id="badge">Cell</span></td></tr></table>
        <p id="after">Host end</p>
        </td></tr></table></body></html>
    "#;
    let mut decorated = open(markup, settings, &Default::default());
    let mut plain = open(
        &markup.replace(
            "padding:5px; border:3px solid #404040; background:#a0a0a0",
            "padding:0; border:0; background:transparent",
        ),
        settings,
        &Default::default(),
    );
    let Renderer::Parley(chapter) = &decorated.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());

    let source = decorated.fragment("badge").unwrap();
    let plain_source = plain.fragment("badge").unwrap();
    assert_eq!(plain_source.chapter, source.chapter);
    assert_eq!(plain_source.offset, source.offset);
    let selection = decorated
        .select_range(
            &source,
            &Anchor {
                raw_caret: None,
                offset: source.offset + "Cell".len(),
                ..source.clone()
            },
        )
        .unwrap();
    assert_eq!(selection.text, "Cell");
    assert!(
        decorated
            .matches("deliberately wide generated label")
            .is_empty()
    );
    let page = decorated.page_for(&source).unwrap();
    let rect = decorated.selection_rects(page, &selection)[0];
    let hit = decorated
        .word_at(
            page,
            (rect.x + rect.width / 2) as f32,
            (rect.y + rect.height / 2) as f32,
        )
        .expect("the source cell remains tappable after its generated box");
    assert_eq!(hit.text, "Cell");
    assert_eq!(hit.start.block, source.block);

    let decorated_frame = decorated.capture(page).unwrap();
    let plain_frame = plain.capture(page).unwrap();
    assert_eq!(
        decorated_frame.len(),
        (settings.width * settings.height) as usize
    );
    assert!(
        decorated_frame
            .iter()
            .zip(&plain_frame)
            .filter(|(a, b)| a != b)
            .count()
            > 200,
        "the nested pseudo box background and border are visible"
    );

    #[cfg(feature = "kindle")]
    if let Some(directory) = std::env::var_os("READER_PSEUDO_GENERATED_CAPTURES") {
        let directory = std::path::Path::new(&directory);
        std::fs::create_dir_all(directory).unwrap();
        primitive_app::write_png(
            &directory.join("reader-nested-table-generated-box.png"),
            settings.width,
            settings.height,
            &decorated_frame,
        )
        .unwrap();
        primitive_app::write_png(
            &directory.join("reader-nested-table-generated-box-plain.png"),
            settings.width,
            settings.height,
            &plain_frame,
        )
        .unwrap();
    }
}

#[test]
fn cell_local_generated_box_keeps_its_offset_inside_host_prose() {
    let settings = Settings {
        width: 900,
        height: 1010,
        margin: 35,
        font_size: 34.,
        ..Settings::default()
    };
    let markup = r#"
        <html><head><style>
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        #badge::before {
            content:"TAG "; display:inline-block; padding:5px;
            border:3px solid #404040; background:#a0a0a0
        }
        </style></head><body><p>
        Outside <span class="grid"><span class="row"><span class="cell">
        lead <span id="badge">word</span> tail
        </span></span></span> trailing.
        </p></body></html>
    "#;
    let mut decorated = open(markup, settings, &Default::default());
    let mut plain = open(
        &markup.replace(
            "padding:5px;\n            border:3px solid #404040; background:#a0a0a0",
            "padding:0; border:0; background:transparent",
        ),
        settings,
        &Default::default(),
    );
    let Renderer::Parley(chapter) = &decorated.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(chapter.uses_joined_notes());

    let source = decorated.fragment("badge").unwrap();
    let selection = decorated
        .select_range(
            &source,
            &Anchor {
                raw_caret: None,
                offset: source.offset + "word".len(),
                ..source.clone()
            },
        )
        .unwrap();
    assert_eq!(selection.text, "word");
    assert!(decorated.matches("TAG").is_empty());
    let page = decorated.page_for(&source).unwrap();
    let rect = decorated.selection_rects(page, &selection)[0];
    let hit = decorated
        .word_at(
            page,
            (rect.x + rect.width / 2) as f32,
            (rect.y + rect.height / 2) as f32,
        )
        .expect("cell-local pseudo placement preserves the host word hit target");
    assert_eq!(hit.text, "word");
    assert_eq!(hit.start.block, source.block);

    let decorated_frame = decorated.capture(page).unwrap();
    let plain_frame = plain.capture(page).unwrap();
    assert!(
        decorated_frame
            .iter()
            .zip(&plain_frame)
            .filter(|(a, b)| a != b)
            .count()
            > 200,
        "the cell-offset pseudo box paints separately from surrounding host prose"
    );
    #[cfg(feature = "kindle")]
    if let Some(directory) = std::env::var_os("READER_PSEUDO_GENERATED_CAPTURES") {
        let directory = std::path::Path::new(&directory);
        std::fs::create_dir_all(directory).unwrap();
        primitive_app::write_png(
            &directory.join("reader-cell-local-generated-box.png"),
            settings.width,
            settings.height,
            &decorated_frame,
        )
        .unwrap();
        primitive_app::write_png(
            &directory.join("reader-cell-local-generated-box-plain.png"),
            settings.width,
            settings.height,
            &plain_frame,
        )
        .unwrap();
    }
}

#[test]
fn cell_local_generated_box_composes_with_image_ruby_and_paragraph_gap() {
    let settings = Settings {
        width: 900,
        height: 1010,
        margin: 35,
        font_size: 34.,
        ..Settings::default()
    };
    let markup = r#"
        <html><head><style>
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell }
        #badge::before {
            content:"TAG "; display:inline-block; padding:5px;
            border:3px solid #404040; background:#a0a0a0
        }
        .cell p { margin: 12px 0 }
        </style></head><body><div id="host">
        Outside <span class="grid"><span class="row"><span class="cell">
        <p id="first">Lead <span id="badge">word</span>
        <img id="map" width="84" alt="Map" src="../images/shore.png"/>
        <ruby id="ruby">harbor<rt>harbor</rt></ruby> tail.</p>
        <p id="following">Following paragraph keeps its own source position and cell spacing.</p>
        </span></span></span> trailing.
        </div></body></html>
    "#;
    let mut decorated = open(markup, settings, &Default::default());
    let mut plain = open(
        &markup.replace(
            "content:\"TAG \"; display:inline-block; padding:5px;\n            border:3px solid #404040; background:#a0a0a0",
            "content:normal; display:inline-block; padding:0; border:0; background:transparent",
        ),
        settings,
        &Default::default(),
    );

    let Renderer::Parley(chapter) = &decorated.renderer else {
        panic!("expected Parley renderer");
    };
    assert!(
        !chapter.note_table_fit_failed,
        "the inline table keeps fitting with cell-local generated content"
    );

    let badge = decorated.fragment("badge").unwrap();
    let word = decorated
        .select_range(
            &badge,
            &Anchor {
                raw_caret: None,
                offset: badge.offset + "word".len(),
                ..badge.clone()
            },
        )
        .unwrap();
    assert_eq!(word.text, "word");
    assert!(decorated.matches("TAG").is_empty());

    let ruby_anchor = decorated
        .matches("harbor")
        .into_iter()
        .next()
        .expect("the ruby base remains searchable");
    let nested_overlays = chapter
        .paragraphs
        .iter()
        .filter_map(|paragraph| paragraph.inline_text.as_ref())
        .flat_map(|inline| inline.nested_ruby_overlays())
        .collect::<Vec<_>>();
    let paragraph_overlays = chapter
        .paragraphs
        .iter()
        .flat_map(|paragraph| paragraph.ruby.iter())
        .collect::<Vec<_>>();
    assert_eq!(
        nested_overlays.len() + paragraph_overlays.len(),
        1,
        "the cell keeps one ruby annotation (nested={}, paragraph={})",
        nested_overlays.len(),
        paragraph_overlays.len()
    );
    let overlay = nested_overlays
        .first()
        .copied()
        .or_else(|| paragraph_overlays.first().copied())
        .unwrap();
    assert!(overlay.painted && overlay.bottom > overlay.top);
    let ruby_end = Anchor {
        raw_caret: None,
        offset: ruby_anchor.offset + "harbor".len(),
        ..ruby_anchor.clone()
    };
    let ruby_selection = decorated.select_range(&ruby_anchor, &ruby_end).unwrap();
    assert_eq!(ruby_selection.text, "harbor");
    assert!(!decorated
        .selection_rects(decorated.page_for(&ruby_anchor).unwrap(), &ruby_selection)
        .is_empty());

    let page = decorated.page_for(&badge).unwrap();
    let image = chapter
        .illustrations
        .iter()
        .find(|image| image.label == "Map")
        .expect("the inline cell image is placed");
    let image_x = settings.margin as f32 + image.x.expect("inline image has an x position") as f32;
    let image_y = settings.top_margin() as f32 + image.y;
    assert_eq!(
        decorated.illustration_at(page, image_x + 1.0, image_y + 1.0),
        image.path.as_deref(),
        "the image keeps its hit target beside the generated box and ruby"
    );

    let decorated_frame = decorated.capture(page).unwrap();
    let plain_frame = plain.capture(page).unwrap();
    #[cfg(feature = "kindle")]
    if let Some(directory) = std::env::var_os("READER_PSEUDO_GENERATED_CAPTURES") {
        let directory = std::path::Path::new(&directory);
        std::fs::create_dir_all(directory).unwrap();
        primitive_app::write_png(
            &directory.join("reader-cell-local-generated-box.png"),
            settings.width,
            settings.height,
            &decorated_frame,
        )
        .unwrap();
        primitive_app::write_png(
            &directory.join("reader-cell-local-generated-box-plain.png"),
            settings.width,
            settings.height,
            &plain_frame,
        )
        .unwrap();
    }
    let tail = decorated
        .matches("tail")
        .into_iter()
        .next()
        .expect("the first paragraph tail remains searchable");
    let following = decorated.fragment("following").unwrap();
    let position = |probe: &Probe, anchor: &Anchor, text: &str| {
        let end = Anchor {
            raw_caret: None,
            offset: anchor.offset + text.len(),
            ..anchor.clone()
        };
        let selection = probe.select_range(anchor, &end).unwrap();
        probe.selection_rects(probe.page_for(anchor).unwrap(), &selection)[0]
    };
    let tail_box = position(&decorated, &tail, "tail");
    let following_box = position(&decorated, &following, "Following");
    let visible_ink_rows = |x: i32, width: i32, rows: std::ops::Range<usize>| {
        let left = x.clamp(0, settings.width as i32) as usize;
        let right = x
            .saturating_add(width)
            .clamp(0, settings.width as i32) as usize;
        rows.filter(|&y| {
            (left..right).any(|x| {
                decorated_frame
                    .get(y * settings.width as usize + x)
                    .is_some_and(|&gray| gray < 200)
            })
        })
        .collect::<Vec<_>>()
    };
    let tail_ink = visible_ink_rows(
        tail_box.x,
        tail_box.width,
        0..following_box.y.max(0) as usize,
    );
    let following_ink = visible_ink_rows(
        following_box.x,
        following_box.width,
        following_box.y.max(0) as usize..settings.height as usize,
    );
    let tail_bottom = *tail_ink.last().expect("the tail is painted on the page");
    let following_top = *following_ink
        .first()
        .expect("the following paragraph is painted on the page");
    assert!(
        following_top > tail_bottom,
        "the captured page paints the next paragraph below the tail: rows {tail_bottom} / {following_top}"
    );

    assert!(
        decorated_frame
            .iter()
            .zip(&plain_frame)
            .filter(|(a, b)| a != b)
            .count()
            > 200,
        "the generated box remains painted while image, ruby, and paragraph flow are composed"
    );
}
