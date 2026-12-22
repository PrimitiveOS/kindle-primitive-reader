use super::*;
use std::fs;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use zip::{ZipWriter, write::SimpleFileOptions};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "reader-odt-whitespace-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn actual_odt_spaces_tabs_and_selection_use_the_original_characters() {
    let scratch = Scratch::new();
    let path = scratch.0.join("spaces.odt");
    let xml = format!(
        r#"<office:document-content xmlns:office="{OFFICE}" xmlns:text="{TEXT}"><office:body><office:text><text:p>Alpha<text:s text:c="3"/><text:tab/>Beta</text:p></office:text></office:body></office:document-content>"#
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("mimetype", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"application/vnd.oasis.opendocument.text")
        .unwrap();
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
    let settings = crate::Settings {
        width: 240,
        height: 360,
        margin: 12,
        font_size: 24.0,
        ..crate::Settings::default()
    };
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut probe = crate::Probe::open(&path, crate::Engine::Parley, &fonts, settings, 0).unwrap();
    let block = &probe.source.blocks[0];
    assert_eq!(block.text, "Alpha   \tBeta");
    assert_eq!(
        block
            .styled_text
            .iter()
            .filter(|run| run.preserve_whitespace)
            .count(),
        2
    );
    let (key, end) = (block.key, block.text.len());
    let selected = probe
        .select_range(&probe.anchor(key, 0), &probe.anchor(key, end))
        .unwrap();
    assert_eq!(selected.text, "Alpha   \tBeta");
    let pixels = probe.capture(0).unwrap();
    if let Some(path) = std::env::var_os("READER_ODT_WHITESPACE_CAPTURE") {
        image::save_buffer(
            path,
            &pixels,
            settings.width,
            settings.height,
            image::ColorType::L8,
        )
        .unwrap();
    }
}

#[test]
fn long_odt_space_run_wraps_instead_of_forcing_a_no_break_line() {
    let scratch = Scratch::new();
    let path = scratch.0.join("wrap.odt");
    let xml = format!(
        r#"<office:document-content xmlns:office="{OFFICE}" xmlns:text="{TEXT}"><office:body><office:text><text:p>A<text:s text:c="1024"/>B</text:p></office:text></office:body></office:document-content>"#
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("mimetype", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"application/vnd.oasis.opendocument.text")
        .unwrap();
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
    let settings = crate::Settings {
        width: 240,
        height: 360,
        margin: 12,
        font_size: 24.0,
        ..crate::Settings::default()
    };
    let fonts = [crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let probe = crate::Probe::open(&path, crate::Engine::Parley, &fonts, settings, 0).unwrap();
    assert_eq!(
        probe.source.blocks[0].text,
        format!("A{}B", " ".repeat(1024))
    );
    assert!(probe.page_count() > 1);
}

#[test]
fn text_decorations_alignment_and_notes_follow_cre_odt_import() {
    let xml = format!(
        r#"<office:document-content xmlns:office="{OFFICE}" xmlns:text="{TEXT}" xmlns:style="{STYLE}" xmlns:fo="{FO}">
        <office:automatic-styles>
          <style:style style:name="Under" style:family="text"><style:text-properties style:text-underline-style="solid"/></style:style>
          <style:style style:name="Struck" style:family="text"><style:text-properties style:text-line-through-style="solid"/></style:style>
          <style:style style:name="Up" style:family="text"><style:text-properties style:text-position="super 58%"/></style:style>
          <style:style style:name="Down" style:family="text" style:parent-style-name="Base"><style:text-properties/></style:style>
          <style:style style:name="Base" style:family="text"><style:text-properties style:text-position="sub 58%"/></style:style>
          <style:style style:name="Centre" style:family="paragraph"><style:paragraph-properties fo:text-align="center" fo:break-before="page"/></style:style>
        </office:automatic-styles>
        <office:body><office:text>
          <text:p text:style-name="Centre">Middle</text:p>
          <text:p><text:span text:style-name="Under">under</text:span> <text:span text:style-name="Struck">gone</text:span> H<text:span text:style-name="Down">2</text:span>O x<text:span text:style-name="Up">2</text:span>
            note<text:note text:id="ftn0" text:note-class="footnote"><text:note-citation>1</text:note-citation><text:note-body><text:p>The note text.</text:p></text:note-body></text:note>
            end<text:note text:id="edn1" text:note-class="endnote"><text:note-citation>i</text:note-citation><text:note-body><text:p>Closing remark.</text:p></text:note-body></text:note>
            after</text:p>
        </office:text></office:body></office:document-content>"#
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("mimetype", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"application/vnd.oasis.opendocument.text")
        .unwrap();
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let document = open(Cursor::new(&bytes), bytes.len() as u64, "Notes").unwrap();
    let xhtml = &document.xhtml;
    assert!(
        xhtml.contains(r#"<p style="text-align:center;page-break-before:always;">Middle</p>"#),
        "{xhtml}"
    );
    assert!(
        xhtml.contains("<u>under</u> <s>gone</s> H<sub>2</sub>O x<sup>2</sup>"),
        "{xhtml}"
    );
    assert!(
        xhtml.contains(r##"note<a href="#ftn0" type="note" role="doc-noteref"><sup>1</sup></a>"##),
        "{xhtml}"
    );
    assert!(
        xhtml
            .contains(r##"end<a href="#edn1" type="comment" role="doc-noteref"><sup>i</sup></a>"##),
        "{xhtml}"
    );
    // The bodies leave the paragraph and follow the text, footnotes first.
    assert!(!xhtml.contains("note text.</p>\n"), "{xhtml}");
    let text_end = xhtml.find("after</p>").unwrap();
    let footnote = xhtml
        .find(r#"<div style="page-break-before: always"><section id="ftn0" role="doc-footnote"><p><sup>1</sup>The note text.</p></section></div>"#)
        .expect(xhtml);
    let endnote = xhtml
        .find(r#"<div style="page-break-before: always"><section id="edn1" role="doc-rearnote"><p><sup>i</sup>Closing remark.</p></section></div>"#)
        .expect(xhtml);
    assert!(text_end < footnote && footnote < endnote, "{xhtml}");
}
