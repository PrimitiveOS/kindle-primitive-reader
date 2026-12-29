use std::{
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use reader::epub::Book;
use reader::{Anchor, Engine, Probe, Settings};

fn fixture(name: &str) -> PathBuf {
    std::env::var_os("READER_TEST_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"))
        .join(name)
}

#[test]
fn publisher_styles_off_changes_rendering_without_losing_anchors_links_or_images() {
    let book = fixture("field-notes-epub3.epub");
    let fonts = [fixture("fonts/Silkscreen-Regular.ttf")];
    let settings = Settings {
        width: 650,
        height: 760,
        margin: 25,
        ..Settings::default()
    };
    let mut styled = Probe::open(&book, Engine::Parley, &fonts, settings, 0).unwrap();
    let mut plain = Probe::open(
        &book,
        Engine::Parley,
        &fonts,
        Settings {
            publisher_styles: false,
            ..settings
        },
        0,
    )
    .unwrap();
    assert_ne!(styled.capture(0).unwrap(), plain.capture(0).unwrap());
    assert_eq!(styled.coverage(), plain.coverage());
    for name in ["shore", "tide-a", "tide-b", "note-ref", "tide-note"] {
        let saved = styled.fragment(name).unwrap();
        assert_eq!(plain.fragment(name).as_ref(), Some(&saved));
        assert!(plain.page_for(&saved).is_some());
    }
    let start = plain.matches("[1]").remove(0);
    let end = Anchor {
        raw_caret: None,
        offset: start.offset + "[1]".len(),
        ..start.clone()
    };
    let selection = plain.select_range(&start, &end).unwrap();
    let page = plain.page_for(&start).unwrap();
    let rect = plain.selection_rects(page, &selection)[0];
    let link = plain
        .link_at(
            page,
            rect.x as f32 + rect.width as f32 / 2.0,
            rect.y as f32 + rect.height as f32 / 2.0,
        )
        .unwrap();
    assert_eq!(link.fragment.as_deref(), Some("tide-note"));
    assert!(
        plain
            .open_illustration(&book, "EPUB/images/shore.png")
            .is_ok()
    );
}

#[test]
fn repeated_text_resolves_to_the_same_passages_after_reflow() {
    let font = fixture("fonts/Silkscreen-Regular.ttf");
    let settings = Settings {
        width: 650,
        height: 760,
        font_size: 34.0,
        margin: 25,
        ..Settings::default()
    };
    for engine in [Engine::Blitz, Engine::Parley] {
        for book in ["field-notes-epub2.epub", "field-notes-epub3.epub"] {
            let book = fixture(book);
            let mut initial =
                Probe::open(&book, engine, std::slice::from_ref(&font), settings, 0).unwrap();
            assert_eq!(initial.chapter_count(), 2);
            let matches = initial.matches("The tide keeps its own time.");
            assert_eq!(matches.len(), 2);
            assert_eq!(initial.fragment("tide-a").as_ref(), Some(&matches[0]));
            assert_eq!(initial.fragment("tide-b").as_ref(), Some(&matches[1]));
            assert_ne!(matches[0], matches[1]);
            let first = initial.page_for(&matches[0]).unwrap();
            let last = initial.page_for(&matches[1]).unwrap();
            assert!(first <= last);
            let mut package = Book::open(&book).unwrap();
            let xhtml = package.chapter(0).unwrap();
            let document = roxmltree::Document::parse(&xhtml).unwrap();
            let reference = document
                .descendants()
                .find(|node| node.attribute("id") == Some("note-ref"))
                .unwrap();
            let note_href = reference.attribute("href").unwrap();
            assert_eq!(
                Book::resolve(&initial.chapter, note_href).unwrap(),
                initial.chapter
            );
            let note_id = note_href.strip_prefix('#').unwrap();
            let note = initial.fragment(note_id).unwrap();
            assert!(initial.page_for(&note).is_some());
            let return_href = document
                .descendants()
                .find(|node| node.attribute("id") == Some(note_id))
                .unwrap()
                .descendants()
                .find(|node| node.has_tag_name("a"))
                .unwrap()
                .attribute("href")
                .unwrap();
            assert_eq!(
                Book::resolve(&initial.chapter, return_href).unwrap(),
                initial.chapter
            );
            let returned = initial
                .fragment(return_href.strip_prefix('#').unwrap())
                .unwrap();
            assert!(initial.page_for(&returned).is_some());
            let frame = initial.capture(first).unwrap();
            assert_eq!(frame.len(), (settings.width * settings.height) as usize);
            assert!(frame.iter().any(|&value| value < 240));
            let (covered, total) = initial.coverage();
            assert_eq!(covered, total, "{engine:?}, {book:?}");
            drop(initial);

            let changed = Settings {
                width: 760,
                height: 650,
                font_size: 48.0,
                margin: 46,
                line_height: 1.6,
                ..settings
            };
            let mut reopened =
                Probe::open(&book, engine, std::slice::from_ref(&font), changed, 0).unwrap();
            for original in &matches {
                let saved = serde_json::to_vec(original).unwrap();
                let restored: Anchor = serde_json::from_slice(&saved).unwrap();
                assert!(
                    reopened
                        .matches("The tide keeps its own time.")
                        .contains(&restored)
                );
                let page = reopened.page_for(&restored).unwrap();
                assert!(
                    reopened
                        .capture(page)
                        .unwrap()
                        .iter()
                        .any(|&value| value < 240)
                );
            }
        }
    }
}

struct InlineTableBook(PathBuf);

impl Drop for InlineTableBook {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn inline_table_book() -> InlineTableBook {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "reader-inline-table-{}-{}.epub",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in [
        ("mimetype", "application/epub+zip"),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        ),
        (
            "OEBPS/content.opf",
            r#"<?xml version="1.0"?><package version="2.0" unique-identifier="id" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">reader-inline-table-test</dc:identifier><dc:title>Inline table</dc:title><dc:language>en</dc:language></metadata><manifest><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="chapter"/></spine></package>"#,
        ),
        (
            "OEBPS/chapter.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Inline table</title><style>table.inline { display:inline-table; border-collapse:collapse }</style></head><body><p id="host"><span id="before">Before</span> <table class="inline" id="grid"><tr><td id="first"><span>Pier</span></td><td id="second"><span>Boat</span></td></tr></table> <span id="after">After</span></p></body></html>"#,
        ),
    ] {
        archive.start_file(name, stored).unwrap();
        archive.write_all(bytes.as_bytes()).unwrap();
    }
    archive.finish().unwrap();
    InlineTableBook(path)
}

#[test]
fn inline_table_keeps_surrounding_text_and_fragment_anchors() {
    let book = inline_table_book();
    let font = fixture("fonts/NotoSans-Regular.ttf");
    let settings = Settings {
        width: 1264,
        height: 1606,
        margin: 54,
        render_dpi: 96,
        font_size: 40.0,
        ..Settings::default()
    };
    let mut probe = Probe::open(&book.0, Engine::Parley, &[font], settings, 0).unwrap();
    let text_rect = |id: &str, text: &str| {
        let start = probe.fragment(id).expect("fragment anchor is retained");
        let mut end = start.clone();
        end.offset += text.len();
        let selection = probe.select_range(&start, &end).unwrap();
        assert_eq!(selection.text, text);
        let page = probe.page_for(&start).unwrap();
        probe.selection_rects(page, &selection)[0]
    };
    let before = text_rect("before", "Before");
    let first = text_rect("first", "Pier");
    let second = text_rect("second", "Boat");
    let after = text_rect("after", "After");
    let pixels = probe.capture(0).unwrap();
    let ink_bottom = |x: i32, y: i32, width: i32, height: i32| {
        let x = usize::try_from(x).unwrap();
        let x_end = x.saturating_add(width as usize).min(1264);
        let y = usize::try_from(y).unwrap();
        let y_end = y.saturating_add(height as usize).min(1606);
        (y..y_end)
            .rev()
            .find(|&row| (x..x_end).any(|column| pixels[row * 1264 + column] < 160))
            .expect("selected text has visible ink")
    };
    let baseline = ink_bottom(first.x, first.y, first.width, first.height);
    assert!(
        ink_bottom(before.x, before.y, before.width, before.height).abs_diff(baseline) <= 1,
        "preceding host text shares the table baseline within one pixel"
    );
    assert!(
        ink_bottom(second.x, second.y, second.width, second.height).abs_diff(baseline) <= 1,
        "single-row cells share their baseline within one pixel"
    );
    assert!(
        ink_bottom(after.x, after.y, after.width, after.height).abs_diff(baseline) <= 1,
        "following text resumes on the table baseline within one pixel"
    );
    assert!(before.x < first.x && first.x < second.x && second.x < after.x);
}

struct TightLineBook(PathBuf);

impl Drop for TightLineBook {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Ordinary prose under `body { line-height: 1.2em }`, as many trade EPUBs ship it. The
/// line box is shorter than Noto Serif's ascent plus descent, so neighbouring lines' glyph
/// areas overlap even though their line boxes only touch.
fn tight_line_book() -> TightLineBook {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "reader-tight-lines-{}-{}.epub",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let sentence = "The river kept its own counsel as the boats went past the quiet town, \
                    and every evening the lamps came on one by one along the water. ";
    let mut body = String::new();
    for index in 0..40 {
        body.push_str(&format!("<p id=\"p{index}\">"));
        // One paragraph is longer than a page, as in real books' long passages.
        let sentences = if index == 20 { 60 } else { 5 };
        for _ in 0..sentences {
            body.push_str(sentence);
        }
        body.push_str("</p>");
    }
    let chapter = format!(
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Tight lines</title><style>body {{ line-height: 1.2em }} p {{ margin: 0; text-indent: 1em; text-align: justify }}</style></head><body>{body}</body></html>"#
    );
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in [
        ("mimetype", "application/epub+zip".to_string()),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_string(),
        ),
        (
            "OEBPS/content.opf",
            r#"<?xml version="1.0"?><package version="2.0" unique-identifier="id" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">reader-tight-lines-test</dc:identifier><dc:title>Tight lines</dc:title><dc:language>en</dc:language></metadata><manifest><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="chapter"/></spine></package>"#.to_string(),
        ),
        ("OEBPS/chapter.xhtml", chapter),
    ] {
        archive.start_file(name, stored).unwrap();
        archive.write_all(bytes.as_bytes()).unwrap();
    }
    archive.finish().unwrap();
    TightLineBook(path)
}

#[test]
fn tight_publisher_line_height_paginates_between_lines() {
    let book = tight_line_book();
    let settings = Settings {
        width: 1264,
        height: 1606,
        margin: 54,
        render_dpi: 96,
        font_size: 40.0,
        ..Settings::default()
    };
    let mut probe = Probe::open(
        &book.0,
        Engine::Parley,
        &[fixture("fonts/NotoSerif-Regular.ttf")],
        settings,
        0,
    )
    .expect("a chapter of ordinary prose with line-height 1.2em must open");
    let pages = probe.page_count();
    assert!(pages > 5, "40 long paragraphs fill several pages, got {pages}");
    let (covered, total) = probe.coverage();
    assert_eq!(covered, total, "every source character reaches a page");
    // Pages break between lines, not between whole paragraphs: every full page is
    // inked into its bottom tenth instead of leaving a paragraph-sized gap.
    // Set READER_TEST_CAPTURE_DIR to save the pages for a visual check of page edges.
    let capture_dir = std::env::var_os("READER_TEST_CAPTURE_DIR").map(PathBuf::from);
    for page in 0..pages - 1 {
        let pixels = probe.capture(page).unwrap();
        let rows = pixels.len() / 1264;
        if let Some(dir) = &capture_dir {
            image::GrayImage::from_raw(1264, rows as u32, pixels.clone())
                .unwrap()
                .save(dir.join(format!("tight-lines-page-{page:02}.png")))
                .unwrap();
        }
        let lowest = (0..rows)
            .rev()
            .find(|&row| pixels[row * 1264..][..1264].iter().any(|&tone| tone < 128))
            .expect("a full page has text");
        assert!(
            lowest >= rows * 9 / 10,
            "page {page} of {pages} stops at row {lowest} of {rows}"
        );
    }
}

#[test]
fn long_chapter_pages_reach_the_end_without_losing_source_text() {
    let font = fixture("fonts/Silkscreen-Regular.ttf");
    let settings = Settings {
        width: 650,
        height: 760,
        font_size: 34.0,
        margin: 25,
        ..Settings::default()
    };
    for engine in [Engine::Blitz, Engine::Parley] {
        let mut probe = Probe::open(
            &fixture("long-chapter.epub"),
            engine,
            std::slice::from_ref(&font),
            settings,
            0,
        )
        .unwrap();
        assert!(probe.page_count() > 10, "{engine:?}");
        let (covered, total) = probe.coverage();
        assert_eq!(covered, total, "{engine:?}");
        let last = probe.page_count() - 1;
        let anchor = probe.page_anchor(last).unwrap();
        assert_eq!(probe.page_for(&anchor), Some(last));
        let first = probe.capture(0).unwrap();
        let end = probe.capture(last).unwrap();
        assert!(end.iter().any(|&value| value < 240));
        assert_ne!(first, end, "{engine:?}");
        assert!(probe.capture(last + 1).is_err());
    }
}

#[test]
fn vertical_pages_keep_links_selection_and_source_anchors() {
    let font = fixture("fonts/Silkscreen-Regular.ttf");
    let book = fixture("vertical-chapters.epub");
    let settings = Settings {
        width: 650,
        height: 760,
        font_size: 26.0,
        margin: 25,
        ..Settings::default()
    };
    let fonts = std::slice::from_ref(&font);
    let mut probe = Probe::open(&book, Engine::Parley, fonts, settings, 1).unwrap();
    let (covered, total) = probe.coverage();
    assert_eq!(covered, total);
    let word = probe.matches("office").remove(0);
    let end = Anchor {
        raw_caret: None,
        offset: word.offset + "office".len(),
        ..word.clone()
    };
    let selection = probe.select_range(&word, &end).unwrap();
    let page = probe.page_for(&word).unwrap();
    let bounds = probe.selection_rects(page, &selection);
    let rect = bounds.first().unwrap();
    assert!(rect.height > rect.width);
    let x = rect.x as f32 + rect.width as f32 / 2.0;
    let y = rect.y as f32 + rect.height as f32 / 2.0;
    assert_eq!(probe.word_at(page, x, y), Some(selection));
    assert_eq!(
        probe.link_at(page, x, y),
        Some(reader::epub::Destination {
            path: "EPUB/chapters/home.xhtml".into(),
            fragment: Some("landing".into()),
        })
    );

    let last = probe.fragment("entry-24").unwrap();
    let later_page = probe.page_for(&last).unwrap();
    assert!(later_page > page);
    assert!(
        probe
            .capture(later_page)
            .unwrap()
            .iter()
            .any(|&pixel| pixel < 200)
    );
    let reflowed = Probe::open(
        &book,
        Engine::Parley,
        fonts,
        Settings {
            font_size: 38.0,
            ..settings
        },
        1,
    )
    .unwrap();
    assert_eq!(reflowed.fragment("entry-24"), Some(last.clone()));
    assert!(reflowed.page_for(&last).is_some());
}

struct JapaneseWrapBook(PathBuf);

impl Drop for JapaneseWrapBook {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn japanese_wrap_book(content: &str, line_break: &str) -> JapaneseWrapBook {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "reader-japanese-wrap-{}-{}.epub",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let chapter = format!(
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" lang="ja" xml:lang="ja" dir="ltr"><head><title>Japanese wrapping</title><style>body {{ margin: 0; writing-mode: horizontal-tb; direction: ltr }} p {{ margin: 0; text-indent: 0; writing-mode: horizontal-tb; direction: ltr; text-align: left; line-break: {line_break} }}</style></head><body><p id="sample" lang="ja" xml:lang="ja" dir="ltr" style="margin: 0; text-indent: 0; writing-mode: horizontal-tb; direction: ltr; text-align: left; line-break: {line_break}">{content}</p></body></html>"#
    );
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in [
        ("mimetype", "application/epub+zip".to_string()),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_string(),
        ),
        (
            "OEBPS/content.opf",
            r#"<?xml version="1.0"?><package version="2.0" unique-identifier="id" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">reader-japanese-wrap-test</dc:identifier><dc:title>Japanese wrapping</dc:title><dc:language>ja</dc:language></metadata><manifest><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="chapter"/></spine></package>"#.to_string(),
        ),
        ("OEBPS/chapter.xhtml", chapter),
    ] {
        archive.start_file(name, stored).unwrap();
        archive.write_all(bytes.as_bytes()).unwrap();
    }
    archive.finish().unwrap();
    JapaneseWrapBook(path)
}

fn japanese_selection_bounds(probe: &Probe, text: &str) -> (i32, i32, i32, i32) {
    let start = probe.matches(text).remove(0);
    let end = Anchor {
        raw_caret: None,
        offset: start.offset + text.len(),
        ..start.clone()
    };
    let selection = probe.select_range(&start, &end).unwrap();
    assert_eq!(selection.text, text);
    let page = probe.page_for(&start).unwrap();
    let rects = probe.selection_rects(page, &selection);
    assert_eq!(rects.len(), 1, "{text:?} has one selection rectangle");
    let rect = rects[0];
    (rect.x, rect.y, rect.width, rect.height)
}

#[test]
fn japanese_terminal_reduction_does_not_override_a_saved_space_wrap() {
    let font = std::env::var_os("READER_TEST_CJK_FONT")
        .map(PathBuf::from)
        .unwrap_or_else(|| fixture("fonts/NotoSans-Regular.ttf"));
    let typography = reader::TypographyLanguages {
        main: Some(reader::TypographyLocale::parse("ja").unwrap()),
        ..reader::TypographyLanguages::default()
    };
    let settings = |width| Settings {
        width,
        height: 480,
        margin: 20,
        // A 100 px em gives both the bundled fallback (0.6 em) and
        // full-width CJK glyphs whole-pixel advances for the wrap comparison.
        font_size: 100.0,
        alignment: reader::TextAlignment::Start,
        typography,
        ..Settings::default()
    };
    let capture_dir = std::env::var_os("READER_TEST_CJK_FONT")
        .and_then(|_| std::env::var_os("READER_TEST_CAPTURE_DIR"))
        .map(PathBuf::from);

    let wide_book = japanese_wrap_book("漢」文", "strict");
    let wide = Probe::open(
        &wide_book.0,
        Engine::Parley,
        std::slice::from_ref(&font),
        settings(1024),
        0,
    )
    .unwrap();
    let natural_han = japanese_selection_bounds(&wide, "漢");
    let natural_bracket = japanese_selection_bounds(&wide, "」");
    let natural_next = japanese_selection_bounds(&wide, "文");
    assert_eq!(
        natural_han.1, natural_bracket.1,
        "the natural-width control stays on one line: {natural_han:?} / {natural_bracket:?}"
    );
    assert_eq!(natural_han.1, natural_next.1);
    let natural_pair_span = natural_bracket.0 + natural_bracket.2 - natural_han.0;
    assert!(natural_pair_span > 1);
    // Force a one-pixel overflow with either set of glyph metrics.
    let text_width = u32::try_from(natural_pair_span - 1).unwrap();
    // Pad the margins to reach the minimum viewport without widening the column.
    let side = settings(1024)
        .margin
        .max(160u32.saturating_sub(text_width).div_ceil(2));
    let narrow_width = text_width + 2 * side;
    let narrow = Settings {
        margin_sides: Some(side),
        ..settings(narrow_width)
    };

    let unspaced_book = japanese_wrap_book("漢」文", "strict");
    let mut unspaced = Probe::open(
        &unspaced_book.0,
        Engine::Parley,
        std::slice::from_ref(&font),
        narrow,
        0,
    )
    .unwrap();
    let unspaced_han = japanese_selection_bounds(&unspaced, "漢");
    let unspaced_bracket = japanese_selection_bounds(&unspaced, "」");
    let unspaced_next = japanese_selection_bounds(&unspaced, "文");
    assert_eq!(
        unspaced_han.1, unspaced_bracket.1,
        "an unspaced terminal bracket fits after its Japanese line-end reduction: width={narrow_width}, natural_span={natural_pair_span}, Han={unspaced_han:?}, bracket={unspaced_bracket:?}"
    );
    assert!(
        unspaced_bracket.2 < natural_bracket.2,
        "the fitted terminal bracket is reduced: fitted={unspaced_bracket:?}, natural={natural_bracket:?}"
    );
    assert!(
        unspaced_next.1 > unspaced_bracket.1,
        "the next CJK glyph does not borrow the terminal reduction: bracket={unspaced_bracket:?}, next={unspaced_next:?}"
    );

    // `anywhere` makes the boundary before the closing bracket a valid saved
    // wrap opportunity; strict Japanese line breaking forbids starting a line
    // with that bracket, even when a space precedes it.
    let spaced_book = japanese_wrap_book("漢 」文", "anywhere");
    let mut spaced = Probe::open(
        &spaced_book.0,
        Engine::Parley,
        std::slice::from_ref(&font),
        narrow,
        0,
    )
    .unwrap();
    let spaced_han = japanese_selection_bounds(&spaced, "漢");
    let spaced_bracket = japanese_selection_bounds(&spaced, "」");
    let spaced_next = japanese_selection_bounds(&spaced, "文");
    assert!(
        spaced_bracket.1 > spaced_han.1,
        "the saved regular-space wrap keeps the bracket on the following line: {spaced_han:?} / {spaced_bracket:?}"
    );
    assert!(
        spaced_bracket.2.abs_diff(natural_bracket.2) <= 1,
        "saved regular-space wrap keeps the bracket at natural width within raster rounding: spaced={spaced_bracket:?}, natural={natural_bracket:?}"
    );
    assert!(
        spaced_next.1 > spaced_bracket.1,
        "the full-width saved-wrap bracket does not lend width to the next glyph: bracket={spaced_bracket:?}, next={spaced_next:?}"
    );

    let hard_break_book = japanese_wrap_book("漢<br />」文", "strict");
    let mut hard_break = Probe::open(
        &hard_break_book.0,
        Engine::Parley,
        std::slice::from_ref(&font),
        narrow,
        0,
    )
    .unwrap();
    let hard_break_bracket = japanese_selection_bounds(&hard_break, "」");
    assert_eq!(spaced_bracket, hard_break_bracket);

    if let Some(dir) = capture_dir {
        std::fs::create_dir_all(&dir).unwrap();
        for (name, probe) in [
            ("japanese-saved-space-wrap", &mut spaced),
            ("japanese-terminal-shrink", &mut unspaced),
            ("japanese-hard-break", &mut hard_break),
        ] {
            let pixels = probe.capture(0).unwrap();
            assert!(pixels.iter().any(|&value| value < 240));
            image::GrayImage::from_raw(narrow_width, 480, pixels)
                .unwrap()
                .save(dir.join(format!("{name}.png")))
                .unwrap();
        }
    }
}
