//! An EPUB `<hr>` must draw a visible line between its paragraphs on the real reading screen.
use super::tests::{Fixture, capture_test_screen};
use super::*;
use std::io::Write;

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const PACKAGE: &str = r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">primitiveos-horizontal-rule</dc:identifier><dc:title>Ruled pages</dc:title><dc:language>en</dc:language></metadata><manifest><item id="book" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="book"/></spine></package>"#;

fn write_epub(path: &Path, body: &str) {
    let xhtml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Ruled</title></head><body>{body}</body></html>"
    );
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, text) in [
        ("mimetype", "application/epub+zip"),
        ("META-INF/container.xml", CONTAINER),
        ("OPS/book.opf", PACKAGE),
        ("OPS/chapter.xhtml", xhtml.as_str()),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// Rows holding a run of dark pixels at least `min_run` wide; text glyphs never form runs that long.
fn rule_rows(pixels: &[u8], min_run: usize) -> Vec<(usize, usize, usize)> {
    let width = WIDTH as usize;
    let mut rows = Vec::new();
    // The footer's progress track is a full-width line; look above the footer only.
    for (y, row) in pixels.chunks(width).enumerate().take(HEIGHT as usize * 9 / 10) {
        let (mut best, mut best_start, mut run, mut start) = (0, 0, 0, 0);
        for (x, &pixel) in row.iter().enumerate() {
            if pixel < 200 {
                if run == 0 {
                    start = x;
                }
                run += 1;
                if run > best {
                    best = run;
                    best_start = start;
                }
            } else {
                run = 0;
            }
        }
        if best >= min_run {
            rows.push((y, best_start, best));
        }
    }
    rows
}

fn rendered(body: &str, capture: &str) -> Vec<u8> {
    let fixture = Fixture::new();
    write_epub(&fixture.book, body);
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.system_theme = None;
    app.open_path(&fixture.book).unwrap();
    assert_eq!(app.screen, Screen::Book);
    capture_test_screen(&app, &fonts, capture, false);
    let paths: Vec<_> = fonts.iter().map(|p| p.display().to_string()).collect();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &paths).unwrap();
    primitive_app::frame(&app, &mut canvas, false)
}

#[test]
fn epub_horizontal_rule_draws_a_line_between_its_paragraphs() {
    let pixels = rendered(
        "<p>Before the rule.</p><hr/><p>After the rule.</p>",
        "READER_HR_DEFAULT_CAPTURE",
    );
    let rows = rule_rows(&pixels, WIDTH as usize / 3);
    assert!(!rows.is_empty(), "no visible rule on the page");
}

#[test]
fn epub_half_width_rule_is_centered_and_about_half_the_text_width() {
    let pixels = rendered(
        "<p>Before the rule.</p><hr style=\"width:50%\"/><p>After the rule.</p>",
        "READER_HR_HALF_CAPTURE",
    );
    let rows = rule_rows(&pixels, WIDTH as usize / 6);
    let &(_, start, run) = rows.first().expect("no visible half-width rule");
    let center = start + run / 2;
    assert!(
        center.abs_diff(WIDTH as usize / 2) < 24,
        "rule centred at {center}"
    );
    assert!(run < WIDTH as usize * 6 / 10, "rule spans {run} px");
}

/// Columns where a row holds a dark run at least `min_run` wide, and the leftmost dark pixel of each tall dark column.
fn vertical_edges(pixels: &[u8], min_height: usize) -> Vec<usize> {
    let width = WIDTH as usize;
    let height = HEIGHT as usize * 9 / 10;
    (0..width)
        .filter(|&x| {
            let mut run = 0;
            let mut best = 0;
            for y in 0..height {
                if pixels[y * width + x] < 200 {
                    run += 1;
                    best = best.max(run);
                } else {
                    run = 0;
                }
            }
            best >= min_height
        })
        .collect()
}

#[test]
fn epub_bordered_boxes_draw_their_frames() {
    let pixels = rendered(
        concat!(
            "<p>Before the box.</p>",
            "<div style=\"border:2px solid black;padding:8px\"><p>Boxed sidebar text.</p></div>",
            "<p>Between the boxes.</p>",
            "<div style=\"border:2px solid black;height:40px\"></div>",
            "<p>After the boxes.</p>",
        ),
        "READER_BOX_CAPTURE",
    );
    assert!(
        rule_rows(&pixels, WIDTH as usize / 2).len() >= 4,
        "no top and bottom frame edges for both boxes"
    );
    assert!(
        vertical_edges(&pixels, 30).len() >= 2,
        "no side frame edges"
    );
}

#[test]
fn a_rule_keeps_its_declared_width_and_a_boxed_note_keeps_its_frame_and_margins() {
    // Seen beside the pinned runtime (2026-12-19): KOReader draws `hr { width:
    // 30% }` centred at that width, and a note with a border, a background and
    // side margins keeps its frame inside those margins.
    let pixels = rendered(
        concat!(
            "<p>Above the rule.</p>",
            "<hr style=\"width:30%;margin:1em auto\"/>",
            "<p>Below the rule.</p>",
        ),
        "READER_RULE_WIDTH_CAPTURE",
    );
    let longest = rule_rows(&pixels, 40)
        .into_iter()
        .map(|(_, _, run)| run)
        .max()
        .expect("the rule draws");
    let width = WIDTH as usize;
    assert!(
        longest < width / 2 && longest > width / 6,
        "rule run {longest} of {width}"
    );

    let pixels = rendered(
        concat!(
            "<p>Before the note.</p>",
            "<div style=\"border:2px solid black;padding:8px;margin:1em 3em;background:#ddd\">",
            "<p>Note: the ferry leaves at seven every morning, except on Sundays.</p></div>",
            "<p>After the note.</p>",
        ),
        "READER_BOXED_NOTE_CAPTURE",
    );
    let edges = vertical_edges(&pixels, 30);
    assert!(edges.len() >= 2, "the frame's sides draw over the background: {edges:?}");
    let left = *edges.iter().min().unwrap();
    let right = *edges.iter().max().unwrap();
    assert!(left > 100, "the frame sits inside the note's left margin: {left}");
    assert!(right < width - 100, "the frame sits inside the note's right margin: {right}");
}
