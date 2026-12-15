use super::*;
use crate::{Engine, Probe, Settings, test_fixture};

fn foreign_fixture() -> (Book, String, Source) {
    let mut book = Book::open(&test_fixture("harbor-continuation.fb3")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let source = book.chapter_source(&chapter, &xhtml).unwrap();
    (book, chapter, source)
}

#[test]
fn cross_part_candidate_keeps_the_foreign_source_revision_and_anchor_keys() {
    let path = test_fixture("harbor-continuation.fb3");
    let before = std::fs::read(&path).unwrap();
    let (mut book, chapter, host) = foreign_fixture();
    let plan = prepare(&mut book, &chapter, &host).unwrap();
    assert_eq!(plan.notes.len(), 1);
    assert_eq!(plan.links.len(), 1);
    let note = &plan.notes[plan.links[0].note];
    assert_eq!(note.id, "later-note");
    assert_eq!(note.chapter, "fb3-section-2.xhtml");
    assert_eq!(note.book, book.revision());
    let phrase = "The note records a calm sea";
    let block = note
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains(phrase))
        .unwrap();
    assert!(note.blocks.contains(&block.key));
    let offset = block.text.find(phrase).unwrap();
    let index = book.chapter_index(&note.chapter).unwrap();
    let probe = Probe::open(
        &path,
        Engine::Parley,
        &[test_fixture("fonts/NotoSans-Regular.ttf")],
        Settings::default(),
        index,
    )
    .unwrap();
    let anchor = probe.matches(phrase).pop().unwrap();
    assert_eq!(anchor.book, note.book);
    assert_eq!(anchor.chapter, note.chapter);
    assert_eq!(anchor.revision, note.source.revision);
    assert_eq!((anchor.block, anchor.offset), (block.key, offset));
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn cross_part_candidates_are_bounded_and_only_explicit_body_links_count() {
    let (mut book, chapter, _) = foreign_fixture();
    let link = "<a epub:type=\"noteref\" href=\"fb3-section-2.xhtml#later-note\">note</a>";
    let xhtml = format!(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><body><p>{}</p><aside epub:type=\"footnote\"><p>{link}</p></aside></body></html>",
        link.repeat(MAX_REFERENCES)
    );
    let host = Source::parse(&xhtml).unwrap();
    let plan = prepare(&mut book, &chapter, &host).unwrap();
    assert_eq!(plan.notes.len(), 1);
    assert_eq!(plan.links.len(), MAX_REFERENCES);
    assert!(plan.links.iter().all(|link| link.note == 0));
    let host_block = host
        .blocks
        .iter()
        .find(|block| block.key == plan.links[0].host_block)
        .unwrap();
    assert_eq!(&host_block.text[plan.links[0].bytes.clone()], "note");

    let overflow = xhtml.replace("</p>", &format!("{link}</p>"));
    assert!(prepare(&mut book, &chapter, &Source::parse(&overflow).unwrap()).is_none());

    let ordinary = xhtml.replace("epub:type=\"noteref\"", "epub:type=\"link\"");
    assert!(prepare(&mut book, &chapter, &Source::parse(&ordinary).unwrap()).is_none());
}

fn note(xhtml: &str) -> (Source, usize) {
    let xml = format!(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><body><p>Body text.</p><aside id=\"n\" epub:type=\"footnote\">{xhtml}</aside></body></html>"
    );
    let source = Source::parse(&xml).unwrap();
    let root = source.fragment_owner("n").unwrap();
    (source, root)
}

#[test]
fn cross_part_note_roots_use_epub_type_and_aria_role_tokens() {
    let mut styles = crate::user_styles::Data::default();
    styles
        .choose(1, "footnote-inpage_epub", Some(true))
        .unwrap();
    let styles = styles.snapshot(1).unwrap();
    for (tag, attributes, wrapper, supported) in [
        ("aside", "epub:type='footnote'", "", true),
        ("section", "epub:type='chapter footnote'", "", true),
        ("div", "role='doc-footnote'", "", true),
        ("li", "role='doc-endnote'", "<ol>", true),
        ("div", "role='doc-noteref'", "", false),
        ("div", "role='footnote'", "", false),
        ("div", "epub:type='noteref'", "", false),
    ] {
        let close_wrapper = if wrapper.is_empty() { "" } else { "</ol>" };
        let xml = format!(
            "<html xmlns='http://www.w3.org/1999/xhtml' xmlns:epub='http://www.idpf.org/2007/ops'><body>{wrapper}<{tag} id='n' {attributes}><p>Readable note text.</p></{tag}>{close_wrapper}</body></html>"
        );
        let source = Source::parse(&xml).unwrap();
        let root = source.fragment_owner("n").unwrap();
        assert_eq!(
            is_epub_note_root(&source.elements[root]),
            supported,
            "{tag} {attributes}"
        );
        assert_eq!(
            simple_note(&source, root, "n").is_some(),
            supported,
            "{tag} {attributes}"
        );
        assert_eq!(
            super::super::in_page::Targets::detached_epub(&source, root, &styles).is_some(),
            supported,
            "{tag} {attributes}"
        );
    }
}

#[test]
fn cross_part_candidate_rejects_rich_empty_nested_and_overlarge_notes() {
    let (source, root) = note("<p>Simple <em>text</em> and a <a href=\"#back\">backlink</a>.</p>");
    assert!(simple_note(&source, root, "n").is_some());
    let (source, root) = note(
        "<div><p>Styled <abbr title='short form'>text</abbr> with <code>inline code</code>.</p></div>",
    );
    assert!(simple_note(&source, root, "n").is_some());
    for content in [
        "<p>Nested <a epub:type=\"noteref\" href=\"#other\">note</a>.</p>",
        "<p> </p>",
    ] {
        let (source, root) = note(content);
        assert!(simple_note(&source, root, "n").is_none(), "{content}");
    }
    let (source, root) = note(&format!("<p>{}</p>", "x".repeat(MAX_NOTE_BYTES + 1)));
    assert!(simple_note(&source, root, "n").is_none());
}

#[test]
fn bounded_nested_lists_keep_their_source_owned_markers_in_cross_part_notes() {
    let (source, root) =
        note("<ol start='3'><li>First<ul><li>Nested</li></ul></li><li value='8'>Last</li></ol>");
    let blocks = simple_note(&source, root, "n").unwrap();
    let items: Vec<_> = source
        .blocks
        .iter()
        .filter(|block| blocks.contains(&block.key))
        .filter_map(|block| block.list_item)
        .map(|item| (item.ordinal, item.depth, item.first))
        .collect();
    assert_eq!(items, [(3, 1, true), (1, 2, true), (8, 1, true)]);
}

#[test]
fn cross_part_native_tables_require_complete_ownership_inside_the_note() {
    let (source, root) = note(
        "<table><thead><tr><th>Station</th></tr></thead><tbody><tr><td>North gauge</td></tr></tbody></table>",
    );
    assert!(simple_note(&source, root, "n").is_some());
    let roots = native_table_roots(&source, root).unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(source.table_cells.len(), 2);

    let outside = Source::parse(
        "<html xmlns='http://www.w3.org/1999/xhtml' xmlns:epub='http://www.idpf.org/2007/ops'><body><table><tr><td><aside id='n' epub:type='footnote'><p>Note inside a host cell.</p></aside></td></tr></table></body></html>",
    )
    .unwrap();
    let root = outside.fragment_owner("n").unwrap();
    assert!(native_table_roots(&outside, root).is_none());
}

#[test]
fn cross_part_candidate_keeps_small_bounded_data_images() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let encoded = STANDARD.encode(include_bytes!("../../../icon.png"));
    let image = format!("<img src='data:image/png;base64,{encoded}' alt='Map'/>");
    let (source, root) = note(&format!("<p>{image} Note text.</p>"));
    assert!(simple_note(&source, root, "n").is_some());
    let mut book = Book::open(&test_fixture("harbor-continuation.fb3")).unwrap();
    assert!(note_images_bounded(
        &mut book,
        "unused.xhtml",
        &source,
        root
    ));

    let too_many = format!("<p>{}</p>", image.repeat(MAX_NOTE_IMAGES + 1));
    let (source, root) = note(&too_many);
    assert!(simple_note(&source, root, "n").is_none());
    assert!(!note_images_bounded(
        &mut book,
        "unused.xhtml",
        &source,
        root
    ));
}

#[test]
fn cross_part_candidate_preflights_package_images_and_rejects_nested_svg_assets() {
    let mut book = Book::open(&test_fixture("signal-guide.epub")).unwrap();
    let chapter = "EPUB/chapters/legend.xhtml";
    let (raster, root) = note("<p><img src='../images/shore.png' alt='Shore map'/> Note text.</p>");
    assert!(simple_note(&raster, root, "n").is_some());
    assert!(note_images_bounded(&mut book, chapter, &raster, root));

    let (svg, root) =
        note("<p><img src='../images/beacon.svg' alt='Beacon diagram'/> Note text.</p>");
    assert!(simple_note(&svg, root, "n").is_some());
    assert!(note_images_bounded(&mut book, chapter, &svg, root));

    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let vector = r##"
        <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <rect width="10" height="10" fill="#222"/>
        </svg>
    "##;
    let svg_uri = format!("data:image/svg+xml;base64,{}", STANDARD.encode(vector));
    let (svg_data, root) = note(&format!("<p><img src='{svg_uri}'/> Note text.</p>"));
    assert!(note_images_bounded(&mut book, chapter, &svg_data, root));

    let linked_vector = format!(
        r#"
            <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
                <image href="data:image/png;base64,{}" width="10" height="10"/>
            </svg>
        "#,
        STANDARD.encode(include_bytes!("../../../icon.png"))
    );
    let linked_svg_uri = format!(
        "data:image/svg+xml;base64,{}",
        STANDARD.encode(linked_vector)
    );
    let (linked_svg, root) = note(&format!("<p><img src='{linked_svg_uri}'/> Note text.</p>"));
    assert!(!note_images_bounded(&mut book, chapter, &linked_svg, root));
}

#[test]
fn cross_part_candidate_keeps_bounded_ruby_source_and_annotation_ranges() {
    let (source, root) =
        note("<p>Read <ruby>base<rp>(</rp><rt>reading</rt><rp>)</rp></ruby> here.</p>");
    let blocks = simple_note(&source, root, "n").unwrap();
    let block = source
        .blocks
        .iter()
        .find(|block| blocks.contains(&block.key))
        .unwrap();
    assert_eq!(block.ruby.len(), 1);
    assert_eq!(block.ruby[0].annotation, "reading");

    let ruby = "<ruby>x<rt>r</rt></ruby>".repeat(MAX_NOTE_RUBY + 1);
    let (source, root) = note(&format!("<p>{ruby}</p>"));
    assert!(simple_note(&source, root, "n").is_none());

    let (source, root) = note(&format!(
        "<p><ruby>x<rt>{}</rt></ruby></p>",
        "r".repeat(MAX_NOTE_RUBY_BYTES + 1)
    ));
    assert!(simple_note(&source, root, "n").is_none());
}

#[test]
fn cross_part_candidate_rejects_links_beyond_the_listing_budget() {
    let link = "<a href=\"#back\">return</a> ";
    let (supported, root) = note(&format!("<p>{}</p>", link.repeat(MAX_NOTE_LINKS)));
    assert!(simple_note(&supported, root, "n").is_some());
    let (overflow, root) = note(&format!("<p>{}</p>", link.repeat(MAX_NOTE_LINKS + 1)));
    assert!(simple_note(&overflow, root, "n").is_none());
}

#[test]
fn cross_part_candidate_keeps_same_part_references_in_ordinary_flow() {
    let mut book = Book::open(&test_fixture("harbor-survey.fb3")).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    assert!(prepare(&mut book, &chapter, &host).is_none());
}

struct Temporary(std::path::PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn quiet_fixture_with_replacement(target: &str, replacement: &str) -> Temporary {
    use std::io::{Read, Write};
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = Temporary(std::env::temp_dir().join(format!(
        "reader-fb3-foreign-note-{}-{unique}.fb3",
        std::process::id()
    )));
    let original = std::fs::File::open(test_fixture("cross-note-quiet.fb3")).unwrap();
    let mut input = zip::ZipArchive::new(original).unwrap();
    let output = std::fs::File::create(&path.0).unwrap();
    let mut output = zip::ZipWriter::new(output);
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "body.xml" {
            let body = String::from_utf8(bytes).unwrap();
            assert_eq!(body.matches(target).count(), 1);
            bytes = body.replace(target, replacement).into_bytes();
        }
        output.start_file(name, options).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap();
    path
}

/// Keep a real narrative fixture for both collision and successful placement
/// checks. The explicit break leaves a known blank page area for the bounded
/// foreign band without changing the implementation's no-overpaint rule.
fn epub_with_room_for_cross_spine_band() -> Temporary {
    let original = test_fixture("in-page-cross-spine.epub");
    epub_with_room_for_cross_spine_band_from(&original, 7)
}

fn epub_with_room_for_cross_spine_band_from(
    original: &std::path::Path,
    before_paragraph: usize,
) -> Temporary {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);
    let unique = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
    let path = Temporary(std::env::temp_dir().join(format!(
        "reader-epub-cross-spine-room-{}-{unique}.epub",
        std::process::id()
    )));
    let original = std::fs::File::open(original).unwrap();
    let mut input = zip::ZipArchive::new(original).unwrap();
    let output = std::fs::File::create(&path.0).unwrap();
    let mut output = zip::ZipWriter::new(output);
    let paragraph = format!(
        "<p>Narrative paragraph {before_paragraph} continues the chapter with enough words to fill a reading page on the device and keep the layout steady.</p>"
    );
    let replacement = paragraph.replace("<p>", "<p style=\"break-before:page\">");
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "chapter.xhtml" {
            let chapter = String::from_utf8(bytes).unwrap();
            assert_eq!(chapter.matches(&paragraph).count(), 1);
            bytes = chapter.replace(&paragraph, &replacement).into_bytes();
        }
        output.start_file(name, options).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap();
    path
}

fn epub_with_long_cross_spine_chapter() -> Temporary {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);
    let unique = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
    let path = Temporary(std::env::temp_dir().join(format!(
        "reader-epub-cross-spine-long-{}-{unique}.epub",
        std::process::id()
    )));
    let original = std::fs::File::open(test_fixture("in-page-cross-spine.epub")).unwrap();
    let mut input = zip::ZipArchive::new(original).unwrap();
    let output = std::fs::File::create(&path.0).unwrap();
    let mut output = zip::ZipWriter::new(output);
    let marker = "<p>The cross-spine reference sits here.";
    let lead_in = (1..=72)
        .map(|index| {
            format!(
                "<p>Long chapter paragraph {index} follows the harbor survey and records the changing tide, weather, and safe route for the returning crew.</p>"
            )
        })
        .collect::<String>();
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "chapter.xhtml" {
            let chapter = String::from_utf8(bytes).unwrap();
            assert_eq!(chapter.matches(marker).count(), 1);
            bytes = chapter
                .replacen(marker, &format!("{lead_in}{marker}"), 1)
                .into_bytes();
        }
        output.start_file(name, options).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap();
    path
}

fn epub_with_rtl_spine_progression(original: &std::path::Path) -> Temporary {
    use std::io::{Read, Write};
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = Temporary(std::env::temp_dir().join(format!(
        "reader-epub-cross-spine-rtl-{}-{unique}.epub",
        std::process::id()
    )));
    let original = std::fs::File::open(original).unwrap();
    let mut input = zip::ZipArchive::new(original).unwrap();
    let output = std::fs::File::create(&path.0).unwrap();
    let mut output = zip::ZipWriter::new(output);
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "book.opf" {
            let package = String::from_utf8(bytes).unwrap();
            assert_eq!(package.matches("<spine>").count(), 1);
            bytes = package
                .replace("<spine>", "<spine page-progression-direction=\"rtl\">")
                .into_bytes();
        }
        output.start_file(name, options).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap();
    path
}

fn epub_manifest_note_outside_spine_fixture() -> Temporary {
    use std::io::{Read, Write};
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = Temporary(std::env::temp_dir().join(format!(
        "reader-epub-manifest-note-{}-{unique}.epub",
        std::process::id()
    )));
    let room_fixture = epub_with_room_for_cross_spine_band();
    let original = std::fs::File::open(&room_fixture.0).unwrap();
    let mut input = zip::ZipArchive::new(original).unwrap();
    let output = std::fs::File::create(&path.0).unwrap();
    let mut output = zip::ZipWriter::new(output);
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "book.opf" {
            let package = String::from_utf8(bytes).unwrap();
            assert_eq!(package.matches("<itemref idref=\"notes\"/>").count(), 1);
            bytes = package
                .replace("<itemref idref=\"notes\"/>", "")
                .into_bytes();
        }
        output.start_file(name, options).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap();
    path
}

fn epub_with_note_markup_fixture(markup: &str) -> Temporary {
    use std::io::{Read, Write};
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = Temporary(std::env::temp_dir().join(format!(
        "reader-epub-table-note-{}-{unique}.epub",
        std::process::id()
    )));
    let original = std::fs::File::open(test_fixture("in-page-cross-spine.epub")).unwrap();
    let mut input = zip::ZipArchive::new(original).unwrap();
    let output = std::fs::File::create(&path.0).unwrap();
    let mut output = zip::ZipWriter::new(output);
    let replacement = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>Notes</title></head><body><aside epub:type=\"footnote\" id=\"n1\">{markup}</aside></body></html>"
    );
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "notes.xhtml" {
            bytes = replacement.as_bytes().to_vec();
        }
        output.start_file(name, options).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap();
    path
}

fn epub_with_local_and_cross_spine_notes_fixture(local_note_paragraph: usize) -> Temporary {
    use std::io::{Read, Write};
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = Temporary(std::env::temp_dir().join(format!(
        "reader-epub-mixed-notes-{}-{unique}.epub",
        std::process::id()
    )));
    let room_fixture = epub_with_room_for_cross_spine_band();
    let original = std::fs::File::open(&room_fixture.0).unwrap();
    let mut input = zip::ZipArchive::new(original).unwrap();
    let output = std::fs::File::create(&path.0).unwrap();
    let mut output = zip::ZipWriter::new(output);
    let target = format!(
        "<p>Narrative paragraph {local_note_paragraph} continues the chapter with enough words to fill a reading page on the device and keep the layout steady.</p>"
    );
    let replacement = format!(
        "<p>Narrative paragraph {local_note_paragraph} continues the chapter with enough words to fill a reading page on the device and keep the layout steady. <a epub:type=\"noteref\" href=\"#local-note\" id=\"local-ref\">L</a></p>"
    );
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "chapter.xhtml" {
            let chapter = String::from_utf8(bytes).unwrap();
            assert_eq!(chapter.matches(&target).count(), 1);
            bytes = chapter
                .replace(&target, &replacement)
                .replace(
                    "</body>",
                    "<aside epub:type=\"footnote\" id=\"local-note\"><p>Chapter-local note text.</p><a href=\"#local-ref\">Return to local reference.</a></aside></body>",
                )
                .into_bytes();
        }
        output.start_file(name, options).unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap();
    path
}

#[test]
fn cross_part_native_table_caption_notes_keep_caption_and_cell_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<table><caption>Gauge readings at dusk</caption><thead><tr><th>Station</th><th>Level</th></tr></thead><tbody><tr><td>North</td><td>Flood gauge five</td></tr></tbody></table>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let anchors = ["Gauge readings at dusk", "Flood gauge five"].map(|text| {
        note.source
            .blocks
            .iter()
            .find(|block| block.text.contains(text))
            .expect("caption and cell text are in the retained note source")
            .key
    });
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("captioned native tables should keep the in-page note band");

    for target in anchors {
        let hit = layout.lines.iter().any(|line| {
            line.block == target
                && (line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32).any(|y| {
                    (0..settings.text_width()).any(|x| {
                        layout
                            .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                            .is_some_and(|anchor| anchor.block == target)
                    })
                })
        });
        assert!(
            hit,
            "caption or cell text keeps its foreign source hit target"
        );
    }
}

#[test]
fn cross_part_native_table_notes_render_and_keep_cell_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<table><thead><tr><th>Station</th><th>Level</th></tr></thead><tbody><tr><td>North</td><td>Flood gauge five</td></tr><tr><td>South</td><td><a href=\"chapter.xhtml#r1\">Return to the passage.</a></td></tr></tbody></table>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let target = note
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("Flood gauge five"))
        .unwrap()
        .key;
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("a bounded native table should use the standard table renderer");
    assert!(layout.extent < settings.text_height() as f32);
    let mut found = false;
    for line in layout.lines.iter().filter(|line| line.block == target) {
        for y in line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32 {
            for x in 0..settings.text_width() {
                if layout
                    .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                    .is_some_and(|anchor| anchor.block == target)
                {
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        if found {
            break;
        }
    }
    assert!(found, "table cell text keeps its source hit target");
}

#[test]
fn cross_part_repaired_css_table_notes_keep_cell_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<div style='display:table'><div style='display:table-row'><div style='display:table-cell'>North gauge</div><div style='display:table-cell'>Flood level five</div></div></div>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        repair_css_tables: true,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let target = note
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("Flood level five"))
        .unwrap()
        .key;
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("a bounded repaired CSS table should use the standard table renderer");
    let hit = layout.lines.iter().any(|line| {
        line.block == target
            && (line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32).any(|y| {
                (0..settings.text_width()).any(|x| {
                    layout
                        .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                        .is_some_and(|anchor| anchor.block == target)
                })
            })
    });
    assert!(hit, "repaired table cell text keeps its source hit target");
}

#[test]
fn cross_part_repaired_css_table_caption_notes_keep_caption_and_cell_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<div style='display:table'><div style='display:table-caption'>Gauge readings at dusk</div><div style='display:table-row'><div style='display:table-cell'>North gauge</div><div style='display:table-cell'>Flood level five</div></div></div>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        repair_css_tables: true,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let anchors = ["Gauge readings at dusk", "Flood level five"].map(|text| {
        note.source
            .blocks
            .iter()
            .find(|block| block.text.contains(text))
            .expect("caption and cell text are in the retained note source")
            .key
    });
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("repaired CSS captions should compose with a foreign note table");

    for target in anchors {
        let hit = layout.lines.iter().any(|line| {
            line.block == target
                && (line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32).any(|y| {
                    (0..settings.text_width()).any(|x| {
                        layout
                            .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                            .is_some_and(|anchor| anchor.block == target)
                    })
                })
        });
        assert!(
            hit,
            "caption or cell text keeps its foreign source hit target"
        );
    }
}

#[test]
fn cross_part_nested_css_table_caption_notes_keep_caption_and_cell_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<div style='display:table'><div style='display:table-row'><div style='display:table-cell'>Outer record<div style='display:table'><div style='display:table-caption'>Nested gauge readings</div><div style='display:table-row'><div style='display:table-cell'>North gauge</div><div style='display:table-cell'>Flood level five</div></div></div></div></div></div>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        repair_css_tables: true,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let anchors = ["Nested gauge readings", "Flood level five"].map(|text| {
        note.source
            .blocks
            .iter()
            .find(|block| block.text.contains(text))
            .expect("nested caption and cell text are in the retained note source")
            .key
    });
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("nested repaired CSS captions should compose with a foreign note table");
    for target in anchors {
        let hit = layout.lines.iter().any(|line| {
            line.block == target
                && (line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32).any(|y| {
                    (0..settings.text_width()).any(|x| {
                        layout
                            .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                            .is_some_and(|anchor| anchor.block == target)
                    })
                })
        });
        assert!(
            hit,
            "nested caption or cell text keeps its source hit target"
        );
    }
}

#[test]
fn cross_part_nested_native_table_caption_notes_keep_joined_source_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<table style='display:inline-table;width:100%;border-spacing:0'><tr><td><p>Introductory prose comes before the nested tables.</p><table style='width:190px;border:2px solid #000;border-collapse:collapse;margin:0 0 8px 0'><caption style='padding:3px;border:1px solid #404040'>Gauge readings at dusk</caption><tr><td>North gauge</td><td>Flood level five</td></tr></table><p>Closing prose follows the nested table.</p></td></tr></table>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        repair_css_tables: true,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let targets = ["Gauge readings at dusk", "North gauge", "Flood level five"].map(|phrase| {
        let block = note
            .source
            .blocks
            .iter()
            .find(|block| block.text.contains(phrase))
            .expect("the joined caption and cell retain their source text");
        (block.key, block.text.clone(), phrase)
    });
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("nested inline-table captions should retain a foreign note band");
    assert!(layout.renderer.uses_joined_notes());

    for (target, source_text, phrase) in targets {
        let mut hit = false;
        for line in &layout.lines {
            for y in line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32 {
                for x in 0..settings.text_width() {
                    if layout
                        .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                        .is_some_and(|anchor| {
                            anchor.block == target
                                && source_text
                                    .get(anchor.offset..)
                                    .is_some_and(|text| text.starts_with(phrase))
                        })
                    {
                        hit = true;
                        break;
                    }
                }
                if hit {
                    break;
                }
            }
            if hit {
                break;
            }
        }
        assert!(
            hit,
            "joined caption or cell text maps back to its source: {phrase}"
        );
    }

    // Exercise the same note through the Kindle-sized reading session so the
    // regression covers foreign-band placement and the final composed frame,
    // not only the detached note renderer.
    use crate::session::{BookConfig, PAGE_HEIGHT, Reading, ReadingViewport};
    use primitive_app::WIDTH;
    let notes_fixture = epub_with_note_markup_fixture(
        "<table style='display:inline-table;width:100%;border-spacing:0'><tr><td><table style='width:560px;border:2px solid #000;border-collapse:collapse;margin:0 0 8px 0'><caption style='padding:3px;border:1px solid #404040'>Gauge readings at dusk</caption><tr><td>North gauge</td><td>Flood level five</td></tr></table></td></tr></table>",
    );
    let room_fixture = epub_with_room_for_cross_spine_band_from(&notes_fixture.0, 2);
    let mut data = crate::user_styles::Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let config = BookConfig {
        viewport: ReadingViewport::PORTRAIT,
        user_hyphenation: Default::default(),
        user_styles: data.snapshot(1).unwrap(),
        chapter_offsets: Default::default(),
        quote_prefixes: Default::default(),
        screen_pages: Default::default(),
        eager_layouts: Default::default(),
        folder_snapshot: None,
        engine: Engine::Parley,
        book: room_fixture.0.clone(),
        fonts: vec![test_fixture("fonts/NotoSans-Regular.ttf")],
        font_roles: Default::default(),
        settings: Settings {
            width: WIDTH,
            height: PAGE_HEIGHT,
            font_size: 42.0,
            in_page_footnotes: true,
            ..Default::default()
        },
        scroll: false,
        facing_pages: false,
        hide_nonlinear: false,
        hidden_flows: Default::default(),
    };
    let mut reading = Reading::restore(config, 0, 0, None).unwrap();
    let band_page =
        (0..reading.probe.page_count()).find(|&page| reading.probe.foreign_band(page).is_some());
    let band_page = band_page.expect("the table caption note composes into a Kindle reading page");
    let band = reading
        .probe
        .foreign_band(band_page)
        .expect("the table caption note composes into the Kindle reading page");
    assert!(band.layout.renderer.uses_joined_notes());
    let pixels = reading.probe.capture(band_page).unwrap();
    assert_eq!(pixels.len(), WIDTH as usize * PAGE_HEIGHT as usize);
    assert!(
        pixels.iter().any(|&pixel| pixel < 240),
        "the Kindle frame contains rendered text"
    );
    if let Some(directory) = std::env::var_os("READER_IN_PAGE_FOOTNOTE_CAPTURES") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        image::save_buffer(
            directory.join("reader-cross-spine-joined-caption.png"),
            &pixels,
            WIDTH,
            PAGE_HEIGHT,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn cross_part_nested_repaired_css_table_notes_keep_cell_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<div style='display:table'><div style='display:table-row'><div style='display:table-cell'>Outer cell <div style='display:table'><div style='display:table-row'><div style='display:table-cell'>Nested source text</div></div></div></div></div></div>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        repair_css_tables: true,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let target = note
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("Nested source text"))
        .unwrap()
        .key;
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("nested repaired CSS grids should use the shared table renderer");
    let hit = layout.lines.iter().any(|line| {
        line.block == target
            && (line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32).any(|y| {
                (0..settings.text_width()).any(|x| {
                    layout
                        .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                        .is_some_and(|anchor| anchor.block == target)
                })
            })
    });
    assert!(hit, "nested table text remains mapped to its source block");
}

#[test]
fn cross_part_float_notes_keep_geometry_and_source_text_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<div style='float:left;width:35%;height:90px;margin:0;padding:0;background:#ddd'>Float label</div><p style='margin:0'>Neighbor text wraps beside the float and remains connected to its foreign source.</p>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        float_mode: crate::FloatMode::PublisherHeight,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let target = note
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("Neighbor text"))
        .unwrap()
        .key;
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("a bounded float note should use the shared float renderer");
    assert!(layout.renderer.uses_float_geometry());
    assert!(
        layout.extent >= 90.0,
        "the band includes the float's height"
    );
    let hit = layout.lines.iter().any(|line| {
        line.block == target
            && (line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32).any(|y| {
                (0..settings.text_width()).any(|x| {
                    layout
                        .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                        .is_some_and(|anchor| anchor.block == target)
                })
            })
    });
    assert!(
        hit,
        "text wrapping beside the float retains its source anchor"
    );
}

#[test]
fn cross_part_nested_list_notes_keep_markers_and_renderer_anchors() {
    use crate::user_styles::Data;

    let path = epub_with_note_markup_fixture(
        "<ol start='3'><li>First entry<ul><li>Nested entry</li></ul></li><li value='8'>Last entry</li></ol>",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let note = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let target = note
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("Nested entry"))
        .unwrap()
        .key;
    let layout = note
        .layout(
            &mut book,
            crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap(),
            settings,
            &styles,
            &Default::default(),
        )
        .expect("bounded nested lists should use the standard list renderer");
    assert!(layout.lines.iter().any(|line| line.block == target));
    let hit = layout
        .lines
        .iter()
        .filter(|line| line.block == target)
        .any(|line| {
            (line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32).any(|y| {
                (0..settings.text_width()).any(|x| {
                    layout
                        .anchor_at(x as f32 + 0.5, y as f32 + 0.5)
                        .is_some_and(|anchor| anchor.block == target)
                })
            })
        });
    assert!(
        hit,
        "nested list text remains linked to its canonical source"
    );
}

#[test]
#[cfg(feature = "kindle")]
fn an_epub_manifest_note_outside_the_spine_can_supply_an_in_page_band() {
    use crate::session::{BookConfig, PAGE_HEIGHT, Reading, ReadingViewport};
    use primitive_app::WIDTH;

    let path = epub_manifest_note_outside_spine_fixture();
    let before = std::fs::read(&path.0).unwrap();
    let mut book = Book::open(&path.0).unwrap();
    assert_eq!(
        book.chapters.len(),
        1,
        "the EPUB reading order stays intact"
    );
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();

    let plan = prepare_for_settings(&mut book, &chapter, &host, Settings::default())
        .expect("a manifest-only explicit note should make a bounded candidate");
    assert_eq!(plan.notes.len(), 1);
    assert_eq!(plan.links.len(), 1);
    let note = &plan.notes[plan.links[0].note];
    assert_eq!(note.chapter, "notes.xhtml");
    assert!(note.source.blocks.iter().any(|block| {
        note.blocks.contains(&block.key) && block.text.contains("Cross-spine note text lives")
    }));
    assert_eq!(book.chapter_index("chapter.xhtml"), Some(0));
    assert!(book.chapter_index("notes.xhtml").is_some());
    assert!(book.chapters[book.chapter_index("notes.xhtml").unwrap()].nonlinear);

    let mut styles = crate::user_styles::Data::default();
    styles
        .choose(1, "footnote-inpage_epub", Some(true))
        .unwrap();
    let reading = Reading::restore(
        BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: styles.snapshot(1).unwrap(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book: path.0.clone(),
            fonts: vec![test_fixture("fonts/NotoSans-Regular.ttf")],
            font_roles: Default::default(),
            settings: Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                font_size: 42.0,
                in_page_footnotes: true,
                ..Default::default()
            },
            scroll: false,
            facing_pages: false,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        },
        0,
        0,
        None,
    )
    .unwrap();
    assert_eq!(
        reading.probe.foreign_band(0).unwrap().layout.note.chapter,
        "notes.xhtml",
        "the manifest-only note must reach the actual page-band renderer"
    );
    assert_eq!(std::fs::read(&path.0).unwrap(), before);
}

#[test]
fn cross_part_candidate_uses_effective_language_and_embedded_tag_policy() {
    let path = quiet_fixture_with_replacement(
        "<notebody id=\"rain-note\">",
        "<notebody id=\"rain-note\" xml:lang=\"fr\">",
    );
    let mut book = Book::open(&path.0).unwrap();
    let chapter = book.chapters[0].href.clone();
    let xhtml = book.chapter(0).unwrap();
    let host = book.chapter_source(&chapter, &xhtml).unwrap();
    let mut settings = Settings::default();
    settings.typography.main = crate::TypographyLocale::parse("de");
    settings.typography.respect_embedded = true;
    let embedded = prepare_for_settings(&mut book, &chapter, &host, settings)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    let language = |note: &Note| {
        note.source
            .blocks
            .iter()
            .find(|block| block.text.contains("Rainfall reached"))
            .and_then(|block| block.language)
            .map(|language| language.as_str().to_owned())
    };
    assert_eq!(language(&embedded).as_deref(), Some("fr"));
    let mut without_embedded = settings;
    without_embedded.typography.respect_embedded = false;
    let main = prepare_for_settings(&mut book, &chapter, &host, without_embedded)
        .unwrap()
        .notes
        .pop()
        .unwrap();
    assert_eq!(language(&main).as_deref(), Some("de"));

    let mut data = crate::user_styles::Data::default();
    data.choose(1, crate::user_styles::FB2_FOOTNOTES, Some(true))
        .unwrap();
    let styles = data.snapshot(1).unwrap();
    let fonts = || crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    assert!(
        embedded
            .layout(
                &mut book,
                fonts(),
                without_embedded,
                &styles,
                &Default::default()
            )
            .is_none()
    );
    assert!(
        main.layout(
            &mut book,
            fonts(),
            without_embedded,
            &styles,
            &Default::default()
        )
        .is_some()
    );
}

#[test]
fn cross_part_layout_falls_back_for_margin_bleed_modes() {
    let (mut book, chapter, host) = foreign_fixture();
    let mut data = crate::user_styles::Data::default();
    data.choose(1, crate::user_styles::FB2_FOOTNOTES, Some(true))
        .unwrap();
    let styles = data.snapshot(1).unwrap();
    for settings in [
        Settings {
            publisher_signed_horizontal_margins: true,
            ..Settings::default()
        },
        Settings {
            fit_content: crate::FitContentMode::Web,
            ..Settings::default()
        },
        Settings {
            hanging_punctuation: true,
            ..Settings::default()
        },
    ] {
        let note = prepare_for_settings(&mut book, &chapter, &host, settings)
            .unwrap()
            .notes
            .pop()
            .unwrap();
        let fonts = crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
        assert!(
            note.layout(&mut book, fonts, settings, &styles, &Default::default())
                .is_none()
        );
        // The canonical target remains available for ordinary link navigation.
        assert!(book.chapter_index("fb3-section-2.xhtml").is_some());
    }
}

#[test]
fn cross_part_separator_follows_rtl_majority_and_keeps_left_for_a_tie() {
    let original = "<p>Rainfall reached six millimeters overnight. <a l:href=\"#dispatch\">Return to dispatch</a>.</p>";
    let cases = [
        (
            "<p xml:lang=\"ar\">تسجل الملاحظات موج البحر والهواء.</p>",
            true,
        ),
        (
            "<p xml:lang=\"ar\">تسجل الملاحظات موج البحر.</p><p xml:lang=\"en\">The paired line is calm.</p>",
            false,
        ),
    ];
    for (replacement, right) in cases {
        let path = quiet_fixture_with_replacement(original, replacement);
        let mut book = Book::open(&path.0).unwrap();
        let chapter = book.chapters[0].href.clone();
        let xhtml = book.chapter(0).unwrap();
        let host = book.chapter_source(&chapter, &xhtml).unwrap();
        let settings = Settings {
            width: 720,
            height: 480,
            margin: 32,
            font_size: 25.0,
            line_height: 1.2,
            ..Settings::default()
        };
        let mut data = crate::user_styles::Data::default();
        data.choose(1, crate::user_styles::FB2_FOOTNOTES, Some(true))
            .unwrap();
        let note = prepare_for_settings(&mut book, &chapter, &host, settings)
            .unwrap()
            .notes
            .pop()
            .unwrap();
        let fonts = crate::font_context(&[
            test_fixture("fonts/NotoSans-Regular.ttf"),
            test_fixture("fonts/NotoSansArabic-Regular.ttf"),
        ])
        .unwrap();
        let layout = note
            .layout(
                &mut book,
                fonts,
                settings,
                &data.snapshot(1).unwrap(),
                &Default::default(),
            )
            .unwrap();
        assert_eq!(layout.lines.len(), if right { 1 } else { 2 });
        assert_eq!(layout.separator_on_right, right);
        let mut pixels = vec![255; settings.width as usize * settings.height as usize];
        let mut band = Band::new(0, layout, &pixels).unwrap();
        assert!(band.paint(&mut pixels).unwrap());
        let width = settings.width as usize;
        let y = (settings.top_margin() + band.placements[0].separator.unwrap().0) as usize;
        let row = &pixels[y * width..(y + 1) * width];
        let rule = |left: usize| row[left..left + width / 7].iter().all(|&ink| ink == 85);
        assert_eq!(rule(settings.left_margin() as usize), !right);
        assert_eq!(
            rule(width - settings.right_margin() as usize - width / 7),
            right
        );
    }
}

#[test]
fn cross_part_layout_uses_fictionbook_size_and_canonical_foreign_anchors() {
    use crate::user_styles::{Data, FB2_FOOTNOTES, FB2_REGULAR_NOTE_SIZE};

    let (mut book, chapter, host) = foreign_fixture();
    let path = test_fixture("harbor-continuation.fb3");
    let before = std::fs::read(&path).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        ..Settings::default()
    };
    let fonts = || crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let style = |regular: bool| {
        let mut data = Data::default();
        data.choose(1, FB2_FOOTNOTES, Some(true)).unwrap();
        if regular {
            data.choose(1, FB2_REGULAR_NOTE_SIZE, Some(true)).unwrap();
        }
        data.snapshot(1).unwrap()
    };
    let make = |book: &mut Book, regular| {
        let note = prepare(book, &chapter, &host).unwrap().notes.pop().unwrap();
        note.layout(
            book,
            fonts(),
            settings,
            &style(regular),
            &Default::default(),
        )
        .unwrap()
    };
    let mut small = make(&mut book, false);
    let regular = make(&mut book, true);
    assert!((small.root_scale - 0.75).abs() < 0.001);
    assert!((regular.root_scale - 1.0).abs() < 0.001);
    assert!(small.extent < regular.extent);
    assert!(!small.lines.is_empty());
    let pixels = small.renderer.capture(0.0..small.extent, settings).unwrap();
    assert!(pixels.iter().any(|&pixel| pixel < 128));
    let line = &small.lines[0];
    let mut anchor = None;
    for y in line.top.floor().max(0.0) as usize..line.bottom.ceil() as usize {
        for x in 0..settings.text_width() as usize {
            if let Some(found) = small.anchor_at(x as f32 + 0.5, y as f32 + 0.5) {
                anchor = Some(found);
                break;
            }
        }
        if anchor.is_some() {
            break;
        }
    }
    let anchor = anchor.expect("foreign note must expose source hit testing");
    assert_eq!(anchor.chapter, small.note.chapter);
    assert_eq!(anchor.revision, small.note.source.revision);
    let target = book.chapter_index(&small.note.chapter).unwrap();
    let probe = Probe::open(
        &path,
        Engine::Parley,
        &[test_fixture("fonts/NotoSans-Regular.ttf")],
        settings,
        target,
    )
    .unwrap();
    assert_eq!(probe.restore_anchor(&anchor), Some(anchor));
    let block = small
        .note
        .source
        .blocks
        .iter()
        .find(|block| block.key == small.note.blocks[0])
        .unwrap();
    assert!(
        small
            .flow
            .view(&small.note.source, block)
            .unwrap()
            .source_is_present(0)
    );
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn cross_part_layout_rejects_note_extension_and_inline_all() {
    use crate::user_styles::{Data, EXTEND_NOTES, FB2_FOOTNOTES, INLINE_ALL_FOOTNOTE_CONTENT};

    let (mut book, chapter, host) = foreign_fixture();
    for extra in [EXTEND_NOTES, INLINE_ALL_FOOTNOTE_CONTENT] {
        let mut data = Data::default();
        data.choose(1, FB2_FOOTNOTES, Some(true)).unwrap();
        data.choose(1, extra, Some(true)).unwrap();
        let note = prepare(&mut book, &chapter, &host)
            .unwrap()
            .notes
            .pop()
            .unwrap();
        let fonts = crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
        assert!(
            note.layout(
                &mut book,
                fonts,
                Settings::default(),
                &data.snapshot(1).unwrap(),
                &Default::default()
            )
            .is_none()
        );
    }
}

#[test]
fn cross_part_band_never_covers_host_pixels_and_uses_foreign_link_base() {
    use crate::user_styles::{Data, FB2_FOOTNOTES};

    let (mut book, chapter, host) = foreign_fixture();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        ..Settings::default()
    };
    let mut data = Data::default();
    data.choose(1, FB2_FOOTNOTES, Some(true)).unwrap();
    let styles = data.snapshot(1).unwrap();
    let make = |book: &mut Book| {
        let note = prepare(book, &chapter, &host).unwrap().notes.pop().unwrap();
        let fonts = crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
        note.layout(book, fonts, settings, &styles, &Default::default())
            .unwrap()
    };
    let mut host_pixels = vec![255; settings.width as usize * settings.height as usize];
    let mut band = Band::new(3, make(&mut book), &host_pixels).unwrap();
    assert!(band.add_page(5, &host_pixels));
    assert!(band.displays(3) && band.displays(5));
    let mut occupied = host_pixels.clone();
    let occupied_at =
        (settings.top_margin() + band.placements[0].clear_from) as usize * settings.width as usize;
    occupied[occupied_at] = 0;
    assert!(!band.add_page(7, &occupied));
    band.remove_page(3);
    assert!(!band.displays(3) && band.displays(5));
    assert!(band.add_page(3, &host_pixels));
    assert!(band.paint(&mut host_pixels).unwrap());
    assert!(host_pixels.iter().any(|&pixel| pixel < 128));
    let top = settings.top_margin() + band.y_offset(3);
    assert!(band.contains(3, 0.0, top as f32));
    assert!(!band.contains(2, 0.0, top as f32));
    assert!(band.coordinates(3, 0.0, top as f32).is_none());

    let line = &band.layout.lines[0];
    let mut found = None;
    for y in line.top.floor().max(0.0) as u32..line.bottom.ceil() as u32 {
        for x in settings.left_margin()..settings.width - settings.right_margin() {
            if let Some(link) = band.link_at(3, x as f32 + 0.5, (top + y) as f32 + 0.5) {
                found = Some((link.0.to_owned(), link.1.to_owned()));
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let (base, href) = found.expect("backlink must hit in the foreign note");
    assert_eq!(base, "fb3-section-2.xhtml");
    let target = Book::resolve_link(&base, &href).unwrap();
    assert_eq!(target.path, "document.xhtml");
    assert_eq!(target.fragment.as_deref(), Some("opening"));

    let mut changed = vec![255; host_pixels.len()];
    let mut unpainted = Band::new(0, make(&mut book), &changed).unwrap();
    let collision = (settings.top_margin() + unpainted.placements[0].clear_from) as usize
        * settings.width as usize;
    changed[collision] = 0;
    let before = changed.clone();
    assert!(!unpainted.paint(&mut changed).unwrap());
    assert_eq!(changed, before);
    assert!(Band::new(0, make(&mut book), &changed).is_none());
}

#[test]
fn cross_part_multiple_reference_pages_keep_original_note_sources() {
    use crate::user_styles::{Data, FB2_FOOTNOTES};
    let path = test_fixture("cross-note-multiple.fb3");
    let before = std::fs::read(&path).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 28.0,
        line_height: 1.2,
        ..Settings::default()
    };
    let open = |separate| {
        let mut data = Data::default();
        data.choose(1, FB2_FOOTNOTES, Some(true)).unwrap();
        if separate {
            let book = data.books.entry(1).or_default();
            book.custom = Some("#later, #again { break-before: page !important; }".into());
            book.custom_enabled = true;
        }
        let mut book = Some(Book::open(&path).unwrap());
        Probe::layout_opened_book(
            &mut book,
            Engine::Parley,
            settings,
            0,
            None,
            &Default::default(),
            &data.snapshot(1).unwrap(),
            || crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]),
        )
        .unwrap()
    };
    let mut same = open(false);
    let first = same.matches("rain one").pop().unwrap();
    let other = same.matches("snow note").pop().unwrap();
    let shared_page = same.page_for(&first).unwrap();
    assert_eq!(same.page_for(&other), Some(shared_page));
    let bands = same.foreign_bands(shared_page);
    assert_eq!(bands.len(), 2, "both distinct notes must be stacked once");
    assert_eq!(bands[0].layout.note.id, "rain-note");
    assert_eq!(bands[1].layout.note.id, "snow-note");
    assert!(bands[0].y_offset(shared_page) < bands[1].y_offset(shared_page));
    assert!(
        bands
            .iter()
            .all(|band| !band.layout.note_links().is_empty())
    );
    for band in &bands {
        let (_, href, rects) = band.layout.note_links().into_iter().next().unwrap();
        let rect = rects.first().unwrap();
        let x = (rect.x + rect.width / 2) as f32;
        let y = (rect.y + band.y_offset(shared_page) as i32 + rect.height / 2) as f32;
        let destination = same.link_at(shared_page, x, y).unwrap();
        assert_eq!(
            destination,
            Book::resolve_link(&band.layout.note.chapter, href).unwrap()
        );
        let selection = same.word_at(shared_page, x, y).unwrap();
        assert_eq!(selection.start.chapter, band.layout.note.chapter);
        assert!(!same.selection_rects(shared_page, &selection).is_empty());
    }
    assert_eq!(same.foreign_bands(shared_page).len(), 2);
    assert!(same.capture(shared_page).is_ok());
    assert_eq!(same.foreign_bands(shared_page).len(), 2);

    let mut separate = open(true);
    let first = separate.matches("rain one").pop().unwrap();
    let repeat = separate.matches("rain two").pop().unwrap();
    let other = separate.matches("snow note").pop().unwrap();
    let again = separate.matches("rain three").pop().unwrap();
    let rain_page = separate.page_for(&first).unwrap();
    let snow_page = separate.page_for(&other).unwrap();
    let again_page = separate.page_for(&again).unwrap();
    assert_eq!(separate.page_for(&repeat), Some(rain_page));
    assert_ne!(rain_page, snow_page);
    assert_ne!(again_page, snow_page);
    assert_ne!(again_page, rain_page);
    let rain = separate
        .foreign_band(rain_page)
        .expect("repeated note must appear once");
    let snow = separate
        .foreign_band(snow_page)
        .expect("different page must show its note");
    assert_eq!(rain.layout.note.id, "rain-note");
    assert_eq!(snow.layout.note.id, "snow-note");
    assert_eq!(
        separate.foreign_band(again_page).unwrap().layout.note.id,
        "rain-note"
    );
    assert_eq!(rain.layout.note.chapter, snow.layout.note.chapter);
    let block = rain
        .layout
        .note
        .source
        .blocks
        .iter()
        .find(|block| block.text.contains("Rainfall"))
        .unwrap();
    let start = Anchor {
        raw_caret: None,
        book: rain.layout.note.book,
        chapter: rain.layout.note.chapter.clone(),
        revision: rain.layout.note.source.revision,
        block: block.key,
        offset: block.text.find("Rainfall").unwrap(),
        illustration: None,
        side_bias: None,
    };
    let mut end = start.clone();
    end.offset += "Rainfall".len();
    assert!(separate.select_range(&start, &end).is_some());
    assert_ne!(
        separate.capture(rain_page).unwrap(),
        separate.capture(snow_page).unwrap()
    );
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn cross_part_probe_displays_a_quiet_page_without_changing_progress_or_anchors() {
    use crate::user_styles::{Data, FB2_FOOTNOTES, FB2_REGULAR_NOTE_SIZE};

    let path = test_fixture("cross-note-quiet.fb3");
    let before = std::fs::read(&path).unwrap();
    let settings = Settings {
        width: 720,
        height: 480,
        margin: 32,
        font_size: 25.0,
        line_height: 1.2,
        ..Settings::default()
    };
    let open = |enabled, regular| {
        let mut data = Data::default();
        if enabled {
            data.choose(1, FB2_FOOTNOTES, Some(true)).unwrap();
        }
        if regular {
            data.choose(1, FB2_REGULAR_NOTE_SIZE, Some(true)).unwrap();
        }
        let mut book = Some(Book::open(&path).unwrap());
        Probe::layout_opened_book(
            &mut book,
            Engine::Parley,
            settings,
            0,
            None,
            &Default::default(),
            &data.snapshot(1).unwrap(),
            || crate::font_context(&[test_fixture("fonts/NotoSans-Regular.ttf")]),
        )
        .unwrap()
    };
    let mut plain = open(false, false);
    let mut on = open(true, false);
    let mut regular = open(true, true);
    let reference = plain.matches("Read the rain note").pop().unwrap();
    let page = plain.page_for(&reference).unwrap();
    assert_eq!(on.page_for(&reference), Some(page));
    assert_eq!(on.page_count(), plain.page_count());
    assert_eq!(on.page_anchor(page), plain.page_anchor(page));
    assert!(plain.foreign_band(page).is_none());
    let off = plain.capture(page).unwrap();
    let with_note = on.capture(page).unwrap();
    assert_eq!(regular.page_count(), plain.page_count());
    assert_eq!(regular.page_anchor(page), plain.page_anchor(page));
    let regular_note = regular.capture(page).unwrap();
    assert!(regular.foreign_band(page).is_some());
    assert_ne!(with_note, off);
    assert_ne!(regular_note, with_note);
    if let Some(directory) = std::env::var_os("READER_IN_PAGE_FOOTNOTE_CAPTURES") {
        let directory = std::path::PathBuf::from(directory);
        for (name, pixels) in [
            ("reader-fb3-cross-quiet-note-off.png", &off),
            ("reader-fb3-cross-quiet-note-on.png", &with_note),
            ("reader-fb3-cross-quiet-note-regular.png", &regular_note),
        ] {
            image::save_buffer(
                directory.join(name),
                pixels,
                settings.width,
                settings.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }
    let band = on
        .foreign_band(page)
        .expect("quiet host should show a complete foreign note");
    assert_eq!(band.layout.note.chapter, "fb3-section-3.xhtml");
    let note_y = band.y_offset(page) as i32;
    let (_, href, rects) = band
        .layout
        .note_links()
        .into_iter()
        .find(|(label, _, _)| label.contains("Return to dispatch"))
        .expect("foreign backlink must be listed");
    assert!(href.ends_with("#dispatch"));
    let rect = rects[0];
    let x = (rect.x + rect.width / 2) as f32;
    let y = (rect.y + note_y + rect.height / 2) as f32;
    let target = on.link_at(page, x, y).unwrap();
    assert_eq!(target.path, "document.xhtml");
    assert_eq!(target.fragment.as_deref(), Some("dispatch"));
    let selected = on.word_at(page, x, y).unwrap();
    assert_eq!(selected.start.chapter, "fb3-section-3.xhtml");
    assert_eq!(selected.start.revision, band.layout.note.source.revision);
    assert_eq!(
        on.select_range(&selected.start, &selected.end),
        Some(selected.clone())
    );
    assert!(!on.selection_rects(page, &selected).is_empty());
    assert_eq!(
        on.text_position_at(page, x, y).unwrap().chapter,
        selected.start.chapter
    );
    assert!(
        on.links_on_page(page)
            .iter()
            .any(|(_, link)| link == &target)
    );
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn an_epub_cross_spine_note_gets_a_band_only_with_the_in_page_epub_preset() {
    use crate::session::{BookConfig, PAGE_HEIGHT, Reading, ReadingViewport};
    use primitive_app::WIDTH;
    use std::path::PathBuf;
    let config = |book: PathBuf, enabled: bool, facing_pages: bool| {
        let mut data = crate::user_styles::Data::default();
        if enabled {
            data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
        }
        BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: data.snapshot(1).unwrap(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book,
            fonts: vec![test_fixture("fonts/NotoSans-Regular.ttf")],
            font_roles: Default::default(),
            settings: Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                font_size: 42.0,
                in_page_footnotes: true,
                ..Default::default()
            },
            scroll: false,
            facing_pages,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        }
    };
    let room_fixture = epub_with_room_for_cross_spine_band();
    let with_preset =
        Reading::restore(config(room_fixture.0.clone(), true, false), 0, 0, None).unwrap();
    assert!(with_preset.probe.foreign_band(0).is_some());
    let without_preset =
        Reading::restore(config(room_fixture.0.clone(), false, false), 0, 0, None).unwrap();
    assert!(without_preset.probe.foreign_band(0).is_none());

    // Facing-page leaves use the same band compositor at half-width. Verify
    // both the foreign note's selectable source and its backlink in the full
    // spread frame, not only in the single-page Probe capture.
    let facing_fixture =
        epub_with_room_for_cross_spine_band_from(&test_fixture("in-page-cross-spine.epub"), 1);
    let facing =
        Reading::restore(config(facing_fixture.0.clone(), true, true), 0, 0, None).unwrap();
    assert!(facing.uses_facing_pages());
    let band_page = (0..facing.probe.page_count())
        .find(|&page| facing.probe.foreign_band(page).is_some())
        .expect("a facing-page leaf should retain the foreign note band");
    let facing = Reading::restore(
        config(facing_fixture.0.clone(), true, true),
        0,
        band_page,
        None,
    )
    .unwrap();
    assert!(facing.uses_facing_pages());
    assert_eq!(facing.frame_for_test().width, WIDTH);
    assert_eq!(facing.frame_for_test().height, PAGE_HEIGHT);
    let mut note_word = None;
    'scan: for y in (PAGE_HEIGHT / 2..PAGE_HEIGHT).step_by(4) {
        for x in (0..WIDTH).step_by(4) {
            if let Some(word) = facing.word_at(x as f32, y as f32)
                && word.start.chapter == "notes.xhtml"
            {
                note_word = Some(word);
                break 'scan;
            }
        }
    }
    assert!(
        note_word.is_some(),
        "the spread frame should hit-test note text"
    );
    assert!(
        facing
            .page_link_selections()
            .iter()
            .any(|selection| selection.text == "Return to the reference.")
    );
    let mut backlink_point = None;
    'links: for y in (0..PAGE_HEIGHT).step_by(3) {
        for x in (0..WIDTH).step_by(3) {
            if facing.link_context_at(x as f32 + 0.5, y as f32 + 0.5)
                == Some(("notes.xhtml", "chapter.xhtml#r1"))
            {
                backlink_point = Some((x as f32 + 0.5, y as f32 + 0.5));
                break 'links;
            }
        }
    }
    let backlink_point = backlink_point.expect("the spread frame should hit-test its backlink");
    let backlink = facing
        .link_at(backlink_point.0, backlink_point.1)
        .expect("the note backlink should navigate from a facing spread");
    assert_eq!(backlink.path, "chapter.xhtml");
    assert_eq!(backlink.fragment.as_deref(), Some("r1"));
    #[cfg(feature = "kindle")]
    if let Some(path) = std::env::var_os("READER_CROSS_SPINE_FACING_CAPTURE") {
        image::GrayImage::from_raw(
            facing.frame_for_test().width,
            facing.frame_for_test().height,
            facing.frame_for_test().pixels.clone(),
        )
        .expect("the facing spread has the expected dimensions")
        .save(path)
        .unwrap();
    }

    // A dense host page keeps its original note link available rather than
    // painting a foreign note over the final lines of the page.
    let dense = Reading::restore(
        config(test_fixture("in-page-cross-spine.epub"), true, false),
        0,
        0,
        None,
    )
    .unwrap();
    assert!(dense.probe.foreign_band(0).is_none());
    assert!(dense.probe.links_on_page(0).iter().any(|(_, target)| {
        target.path == "notes.xhtml" && target.fragment.as_deref() == Some("n1")
    }));

    // KOReader's continuous draw path renders the reading flow directly; it
    // does not paint the paginated in-page footnote band. Keep the EPUB
    // reference as an ordinary, navigable link in Reader's scroll view too.
    let mut continuous_config = config(room_fixture.0.clone(), true, false);
    continuous_config.scroll = true;
    let continuous = Reading::restore(continuous_config, 0, 0, None).unwrap();
    assert!(continuous.is_continuous());
    assert!(continuous.probe.in_page_notes.is_none());
    assert!(continuous.probe.foreign_note_bands.is_empty());
    let visible = continuous.visible_text();
    assert!(visible.contains("The cross-spine reference sits here."));
    assert!(!visible.contains("Cross-spine note text"));
    let reference = continuous
        .page_link_selections()
        .into_iter()
        .find(|selection| {
            continuous.link_href_in_selection(selection).as_deref() == Some("notes.xhtml#n1")
        })
        .expect("the continuous screen retains the source reference link");
    let rect = continuous
        .highlight_rects(&reference)
        .into_iter()
        .next()
        .expect("the continuous reference has a visible hit rectangle");
    let target = continuous
        .link_at(
            rect.x as f32 + rect.width as f32 / 2.0,
            rect.y as f32 + rect.height as f32 / 2.0,
        )
        .expect("the continuous reference remains tappable");
    assert_eq!(target.path, "notes.xhtml");
    assert_eq!(target.fragment.as_deref(), Some("n1"));
    #[cfg(feature = "kindle")]
    if let Some(path) = std::env::var_os("READER_CROSS_SPINE_SCROLL_CAPTURE") {
        image::GrayImage::from_raw(
            continuous.frame_for_test().width,
            continuous.frame_for_test().height,
            continuous.frame_for_test().pixels.clone(),
        )
        .expect("the continuous frame has the expected dimensions")
        .save(path)
        .unwrap();
    }
}

#[test]
fn a_cross_spine_reference_stays_navigable_after_scrolling_a_long_epub_chapter() {
    use crate::session::{BookConfig, PAGE_HEIGHT, Reading, ReadingViewport};
    use primitive_app::WIDTH;

    let fixture = epub_with_long_cross_spine_chapter();
    let mut data = crate::user_styles::Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let config = BookConfig {
        viewport: ReadingViewport::PORTRAIT,
        user_hyphenation: Default::default(),
        user_styles: data.snapshot(1).unwrap(),
        chapter_offsets: Default::default(),
        quote_prefixes: Default::default(),
        screen_pages: Default::default(),
        eager_layouts: Default::default(),
        folder_snapshot: None,
        engine: Engine::Parley,
        book: fixture.0.clone(),
        fonts: vec![test_fixture("fonts/NotoSans-Regular.ttf")],
        font_roles: Default::default(),
        settings: Settings {
            width: WIDTH,
            height: PAGE_HEIGHT,
            font_size: 42.0,
            in_page_footnotes: true,
            ..Default::default()
        },
        scroll: true,
        facing_pages: false,
        hide_nonlinear: false,
        hidden_flows: Default::default(),
    };
    let mut reading = Reading::restore(config, 0, 0, None).unwrap();
    assert!(reading.is_continuous());
    assert!(reading.visible_text().contains("Long chapter paragraph 1"));
    assert!(
        !reading
            .visible_text()
            .contains("The cross-spine reference sits here.")
    );

    let mut scrolls = 0;
    while scrolls < 20
        && !reading
            .visible_text()
            .contains("The cross-spine reference sits here.")
    {
        reading.drag_scroll(1_000.0).unwrap();
        scrolls += 1;
    }
    assert!(
        scrolls >= 4,
        "the reference should require several viewport scrolls in the long chapter; got {scrolls}"
    );
    // Keep the target comfortably inside the captured viewport after the
    // larger repeated swipes above, as a real reader would after a short pan.
    reading.drag_scroll(500.0).unwrap();
    let visible = reading.visible_text();
    assert!(visible.contains("The cross-spine reference sits here."));
    assert!(!visible.contains("Cross-spine note text"));
    assert!(reading.probe.foreign_note_bands.is_empty());

    let reference = reading
        .page_link_selections()
        .into_iter()
        .find(|selection| {
            reading.link_href_in_selection(selection).as_deref() == Some("notes.xhtml#n1")
        })
        .expect("the scrolled viewport retains the cross-spine link selection");
    let rect = reading
        .highlight_rects(&reference)
        .into_iter()
        .next()
        .expect("the visible cross-spine link has a hit rectangle");
    let destination = reading
        .link_at(
            rect.x as f32 + rect.width as f32 / 2.0,
            rect.y as f32 + rect.height as f32 / 2.0,
        )
        .expect("the cross-spine link remains tappable after long scrolling");
    assert_eq!(destination.path, "notes.xhtml");
    assert_eq!(destination.fragment.as_deref(), Some("n1"));

    #[cfg(feature = "kindle")]
    if let Some(path) = std::env::var_os("READER_CROSS_SPINE_LONG_SCROLL_CAPTURE") {
        image::GrayImage::from_raw(
            reading.frame_for_test().width,
            reading.frame_for_test().height,
            reading.frame_for_test().pixels.clone(),
        )
        .expect("the long-scroll frame has the expected dimensions")
        .save(path)
        .unwrap();
    }
}

#[test]
fn epub_cross_spine_bands_compose_with_local_notes_and_keep_collision_fallbacks() {
    use crate::session::{BookConfig, PAGE_HEIGHT, Reading, ReadingViewport};
    use primitive_app::WIDTH;
    use std::path::PathBuf;

    let config = |book: PathBuf| {
        let mut data = crate::user_styles::Data::default();
        data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
        BookConfig {
            viewport: ReadingViewport::PORTRAIT,
            user_hyphenation: Default::default(),
            user_styles: data.snapshot(1).unwrap(),
            chapter_offsets: Default::default(),
            quote_prefixes: Default::default(),
            screen_pages: Default::default(),
            eager_layouts: Default::default(),
            folder_snapshot: None,
            engine: Engine::Parley,
            book,
            fonts: vec![test_fixture("fonts/NotoSans-Regular.ttf")],
            font_roles: Default::default(),
            settings: Settings {
                width: WIDTH,
                height: PAGE_HEIGHT,
                font_size: 42.0,
                in_page_footnotes: true,
                ..Default::default()
            },
            scroll: false,
            facing_pages: false,
            hide_nonlinear: false,
            hidden_flows: Default::default(),
        }
    };

    // A local note on a later page must not suppress a cross-spine band on an
    // earlier, otherwise-empty page in the same chapter.
    let later_local_note = epub_with_local_and_cross_spine_notes_fixture(24);
    let mut reading = Reading::restore(config(later_local_note.0.clone()), 0, 0, None).unwrap();
    let local_pages = reading.probe.in_page_notes.as_ref().unwrap();
    assert!(local_pages.iter().any(|page| page.parts.len() > 1));
    assert!(reading.probe.foreign_band(0).is_some());
    let pixels = reading.probe.capture(0).unwrap();
    let band = reading
        .probe
        .foreign_band(0)
        .expect("the composed host page leaves room for the cross-spine note");
    assert_eq!(band.layout.note.chapter, "notes.xhtml");
    assert!(
        !band.host_is_blank(0, &pixels),
        "the band is painted into the frame"
    );

    // When a local note occupies the same page, keep that composition and the
    // original source link instead of painting a foreign band over it.
    let overlapping_local_note = epub_with_local_and_cross_spine_notes_fixture(1);
    let mut reading =
        Reading::restore(config(overlapping_local_note.0.clone()), 0, 0, None).unwrap();
    let local_pages = reading.probe.in_page_notes.as_ref().unwrap();
    assert!(local_pages[0].parts.len() > 1);
    assert!(reading.probe.foreign_band(0).is_none());
    let links = reading.probe.links_on_page(0);
    assert!(links.iter().any(|(_, target)| {
        target.path == "notes.xhtml" && target.fragment.as_deref() == Some("n1")
    }));
    let pixels = reading.probe.capture(0).unwrap();
    assert_eq!(pixels.len(), WIDTH as usize * PAGE_HEIGHT as usize);
}

#[test]
fn a_tap_in_an_epub_cross_spine_band_selects_the_note_source() {
    use crate::session::{BookConfig, PAGE_HEIGHT, Reading, ReadingViewport};
    use primitive_app::WIDTH;
    let room_fixture = epub_with_room_for_cross_spine_band();
    let mut data = crate::user_styles::Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let config = BookConfig {
        viewport: ReadingViewport::PORTRAIT,
        user_hyphenation: Default::default(),
        user_styles: data.snapshot(1).unwrap(),
        chapter_offsets: Default::default(),
        quote_prefixes: Default::default(),
        screen_pages: Default::default(),
        eager_layouts: Default::default(),
        folder_snapshot: None,
        engine: Engine::Parley,
        book: room_fixture.0.clone(),
        fonts: vec![test_fixture("fonts/NotoSans-Regular.ttf")],
        font_roles: Default::default(),
        settings: Settings {
            width: WIDTH,
            height: PAGE_HEIGHT,
            font_size: 42.0,
            in_page_footnotes: true,
            ..Default::default()
        },
        scroll: false,
        facing_pages: false,
        hide_nonlinear: false,
        hidden_flows: Default::default(),
    };
    let reading = Reading::restore(config, 0, 0, None).unwrap();
    assert!(reading.probe.foreign_band(0).is_some());
    let mut hit = None;
    'scan: for y in (PAGE_HEIGHT / 2..PAGE_HEIGHT).step_by(4) {
        for x in (0..WIDTH).step_by(4) {
            if reading
                .probe
                .foreign_band_at(0, x as f32, y as f32)
                .is_none()
            {
                continue;
            }
            if let Some(word) = reading.word_at(x as f32, y as f32) {
                hit = Some(word);
                break 'scan;
            }
        }
    }
    let word = hit.expect("a band word should be selectable");
    assert_eq!(word.start.chapter, "notes.xhtml");
    let band = reading.probe.foreign_band(0).unwrap();
    let note_link = band
        .layout
        .note_link_selections()
        .into_iter()
        .find(|(selection, _)| selection.text == "Return to the reference.")
        .expect("the cross-spine note exposes its backlink as selectable text");
    assert_eq!(
        reading.link_context_in_selection(&note_link.0),
        Some(("notes.xhtml".into(), "chapter.xhtml#r1".into()))
    );
    assert!(reading.page_link_selections().contains(&note_link.0));
    let link_hit = band
        .layout
        .note_links()
        .into_iter()
        .find(|(label, _, _)| label == "Return to the reference.")
        .and_then(|(_, href, rects)| {
            let rect = rects.first()?;
            (rect.y + band.y_offset(0) as i32..rect.y + band.y_offset(0) as i32 + rect.height)
                .find_map(|y| {
                    (rect.x..rect.x + rect.width).find_map(|x| {
                        let point = (x as f32 + 0.5, y as f32 + 0.5);
                        (reading.link_context_at(point.0, point.1) == Some(("notes.xhtml", href)))
                            .then_some(point)
                    })
                })
        })
        .expect("the cross-spine note backlink is hittable on its band");
    let target = reading.link_at(link_hit.0, link_hit.1).unwrap();
    assert_eq!(target.path, "chapter.xhtml");
    assert_eq!(target.fragment.as_deref(), Some("r1"));
}

#[test]
fn an_epub_cross_spine_note_keeps_its_band_and_backlink_in_rtl_progression() {
    use crate::session::{BookConfig, PAGE_HEIGHT, Reading, ReadingViewport};
    use primitive_app::WIDTH;

    let room_fixture = epub_with_room_for_cross_spine_band();
    let rtl_fixture = epub_with_rtl_spine_progression(&room_fixture.0);
    let mut data = crate::user_styles::Data::default();
    data.choose(1, "footnote-inpage_epub", Some(true)).unwrap();
    let config = BookConfig {
        viewport: ReadingViewport::PORTRAIT,
        user_hyphenation: Default::default(),
        user_styles: data.snapshot(1).unwrap(),
        chapter_offsets: Default::default(),
        quote_prefixes: Default::default(),
        screen_pages: Default::default(),
        eager_layouts: Default::default(),
        folder_snapshot: None,
        engine: Engine::Parley,
        book: rtl_fixture.0.clone(),
        fonts: vec![test_fixture("fonts/NotoSans-Regular.ttf")],
        font_roles: Default::default(),
        settings: Settings {
            width: WIDTH,
            height: PAGE_HEIGHT,
            font_size: 42.0,
            in_page_footnotes: true,
            ..Default::default()
        },
        scroll: false,
        facing_pages: false,
        hide_nonlinear: false,
        hidden_flows: Default::default(),
    };
    let mut reading = Reading::restore(config, 0, 0, None).unwrap();
    assert!(reading.probe.spine_rtl);
    assert!(reading.probe.page_count() > 1);
    let band = reading
        .probe
        .foreign_band(0)
        .expect("the RTL host page keeps its cross-spine note band");
    assert_eq!(band.layout.note.chapter, "notes.xhtml");
    assert!(
        band.layout
            .note
            .source
            .blocks
            .iter()
            .any(|block| block.text.contains("Cross-spine note text"))
    );

    let note_link = band
        .layout
        .note_link_selections()
        .into_iter()
        .find(|(selection, _)| selection.text == "Return to the reference.")
        .expect("the RTL note band retains its backlink");
    assert_eq!(
        reading.link_context_in_selection(&note_link.0),
        Some(("notes.xhtml".into(), "chapter.xhtml#r1".into()))
    );
    assert!(reading.page_link_selections().contains(&note_link.0));

    #[cfg(feature = "kindle")]
    if let Some(path) = std::env::var_os("READER_CROSS_SPINE_RTL_CAPTURE") {
        image::GrayImage::from_raw(
            reading.frame_for_test().width,
            reading.frame_for_test().height,
            reading.frame_for_test().pixels.clone(),
        )
        .expect("the simulator frame has the expected dimensions")
        .save(path)
        .unwrap();
    }

    let initial_page = reading.page;
    reading.turn_for_test(1).unwrap();
    assert_eq!(reading.chapter, 0);
    assert_ne!(reading.page, initial_page);
    reading.turn_for_test(-1).unwrap();
    assert_eq!(reading.page, 0);
    assert!(reading.probe.foreign_band(0).is_some());
}
