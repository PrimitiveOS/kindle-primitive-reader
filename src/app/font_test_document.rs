//! Build the readable, per-face font comparison document offered by KOReader.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use primitive_app::with_storage;
use skrifa::{FontRef, MetadataProvider, string::StringId};

const MAX_FONT_BYTES: u64 = 12 * 1024 * 1024;
const MAX_SAMPLE_BYTES: u64 = 16 * 1024;
const MAX_FACES: usize = 256;
const CUSTOM_SAMPLE: &str = "font-test-sample.html";

const DEFAULT_SAMPLE: &str = r#"
<p><b>The quick brown fox jumps over the lazy dog.</b> 0123456789
À Á Â Ã Ä Å Æ Ç È É Ê Ë Ì Í Î Ï Ñ Ò Ó Ô Õ Ö Ø Œ Ù Ú Û Ü Ý ß.</p>
<p>Ligatures: office, affinity, efficient. Punctuation: “quotes”,
‘apostrophes’, — em dash, … ellipsis, and (1IlLi) (oO0).</p>
<p lang="el">Ελληνικά: Καλημέρα κόσμε · νους · ειδος · λογος</p>
<p lang="ru">Русский: Съешь ещё этих мягких французских булок.</p>
<p lang="ar" dir="rtl">العَرَبِيَّةُ: الْحَمْدُ لِلَّهِ · 123 456</p>
<p lang="he" dir="rtl">עברית: שלום עולם · 123 456</p>
<p lang="hi">हिन्दी: नमस्ते दुनिया · क्ष त्र ज्ञ</p>
<p lang="th">ภาษาไทย: ภาษาและการอ่าน</p>
<p lang="vi">Tiếng Việt: ă â ê ô ơ ư đ</p>
<p lang="ja">日本語：ひらがな・カタカナ・漢字</p>
<p lang="zh-Hans">简体中文：天地玄黄，宇宙洪荒。</p>
<p lang="zh-Hant">繁體中文：天地玄黃，宇宙洪荒。</p>
<p lang="ko">한국어: 바른 글꼴과 한글 조합 테스트</p>
<p>Math and symbols: ∑ ∫ ∞ ≠ ≤ ≥ → × ÷ ° § © ™ € £ ¥</p>
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FontFace {
    pub(crate) label: String,
    family: String,
}

impl FontFace {
    pub(crate) fn from_path(label: Option<String>, path: &Path, face_index: u32) -> Option<Self> {
        let bytes = with_storage(|| {
            let size = fs::metadata(path)?.len();
            if size > MAX_FONT_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Font is too large for the test document",
                ));
            }
            fs::read(path)
        })
        .ok()?;
        Self::from_bytes(label, &bytes, face_index)
    }

    pub(crate) fn from_reference(directory: &Path, reference: &str, label: String) -> Option<Self> {
        let path = crate::reading_fonts::resolve(directory, reference).ok()?;
        Self::from_path(
            Some(label),
            &path,
            crate::reading_fonts::face_index(reference).unwrap_or(0),
        )
    }

    fn from_bytes(label: Option<String>, bytes: &[u8], face_index: u32) -> Option<Self> {
        let face = FontRef::from_index(bytes, face_index).ok()?;
        let family = face
            .localized_strings(StringId::FAMILY_NAME)
            .english_or_first()
            .map(|name| clean_name(&name.to_string()))
            .filter(|name| !name.is_empty())?;
        let label = label
            .or_else(|| {
                face.localized_strings(StringId::FULL_NAME)
                    .english_or_first()
                    .map(|name| clean_name(&name.to_string()))
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| family.clone());
        Some(Self { label, family })
    }
}

/// Create a new HTML file without replacing a document the user already owns.
/// A custom sample in the Reader data folder takes precedence over the built-in sample.
pub(crate) fn generate(documents: &Path, data: &Path, faces: &[FontFace]) -> io::Result<PathBuf> {
    let sample = load_sample(data)?;
    let document = build_document(&sample, &faces[..faces.len().min(MAX_FACES)]);
    let (path, mut file) = create_document(documents)?;
    if let Err(error) = with_storage(|| file.write_all(document.as_bytes())) {
        drop(file);
        let _ = with_storage(|| fs::remove_file(&path));
        return Err(error);
    }
    Ok(path)
}

fn load_sample(data: &Path) -> io::Result<String> {
    let path = data.join(CUSTOM_SAMPLE);
    let metadata = match with_storage(|| fs::metadata(&path)) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(DEFAULT_SAMPLE.to_owned());
        }
        Err(error) => return Err(error),
    };
    if !metadata.is_file() || metadata.len() > MAX_SAMPLE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Custom font sample must be a file no larger than 16 KiB",
        ));
    }
    let bytes = with_storage(|| fs::read(path))?;
    String::from_utf8(bytes).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Custom font sample must use UTF-8 encoding",
        )
    })
}

fn create_document(documents: &Path) -> io::Result<(PathBuf, fs::File)> {
    for index in 1..=1000 {
        let name = if index == 1 {
            "Font Test.html".to_owned()
        } else {
            format!("Font Test {index}.html")
        };
        let path = documents.join(name);
        match with_storage(|| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
        }) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Could not find an unused font test filename",
    ))
}

fn build_document(sample: &str, faces: &[FontFace]) -> String {
    let mut html = String::from(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\n<title>Available fonts test document</title>\n<style>body{margin:1em}h1{font-size:1.35em;page-break-before:always;margin:1em 0 .5em}h1:first-child{page-break-before:auto}nav{margin:1em 0 2em}nav li{margin:.35em 0}section{margin:0 0 2em}</style>\n</head><body>\n<h1>AVAILABLE FONTS</h1>\n",
    );
    if faces.is_empty() {
        html.push_str("<p>No readable font faces were found.</p>\n");
        return finish_document(html);
    }

    html.push_str("<nav><ol>\n");
    for (index, face) in faces.iter().enumerate() {
        let id = format!("font-{index}");
        html.push_str("<li><a href=\"#");
        html.push_str(&id);
        html.push_str("\">");
        html.push_str(&escape_html(&face.label));
        html.push_str("</a></li>\n");
    }
    html.push_str("</ol></nav>\n");

    for (index, face) in faces.iter().enumerate() {
        let id = format!("font-{index}");
        let style = escape_html_attribute(&format!("font-family: {};", css_string(&face.family)));
        html.push_str("<section id=\"");
        html.push_str(&id);
        html.push_str("\"><h1>");
        html.push_str(&escape_html(&face.label));
        html.push_str("</h1><div style=\"");
        html.push_str(&style);
        html.push_str("\">\n");
        html.push_str(sample);
        html.push_str("\n</div></section>\n");
    }
    finish_document(html)
}

fn finish_document(mut html: String) -> String {
    html.push_str("</body></html>\n");
    html
}

fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|character| !character.is_control())
        .take(128)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn css_string(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' | '"' => {
                output.push('\\');
                output.push(character);
            }
            character if character.is_control() => {
                output.push('\\');
                output.push_str(&format!("{:x} ", character as u32));
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        let entity = match character {
            '&' => Some("&amp;"),
            '<' => Some("&lt;"),
            '>' => Some("&gt;"),
            '"' => Some("&quot;"),
            '\'' => Some("&#39;"),
            _ => None,
        };
        if let Some(entity) = entity {
            escaped.push_str(entity);
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn escape_html_attribute(value: &str) -> String {
    escape_html(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "reader-font-test-document-{}-{id}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn face(label: &str, family: &str) -> FontFace {
        FontFace {
            label: label.to_owned(),
            family: family.to_owned(),
        }
    }

    #[test]
    fn default_document_lists_each_font_and_compares_multiscript_text() {
        let fixture = Fixture::new();
        let output = generate(
            &fixture.0,
            &fixture.0,
            &[
                face("Reader Sans", "Reader Sans"),
                face("Serif", "Reader Serif"),
            ],
        )
        .unwrap();
        let html = fs::read_to_string(&output).unwrap();

        assert!(html.contains("Reader Sans"));
        assert!(html.contains("Reader Serif"));
        assert!(html.contains("lang=\"ja\""));
        assert!(html.contains("العَرَبِيَّةُ"));
        assert!(html.contains("font-family: &quot;Reader Sans&quot;"));
    }

    #[test]
    fn custom_sample_is_used_and_existing_documents_are_preserved() {
        let fixture = Fixture::new();
        let existing = fixture.0.join("Font Test.html");
        fs::write(&existing, "user document").unwrap();
        fs::write(
            fixture.0.join(CUSTOM_SAMPLE),
            "<p>My custom sample: <b>reading</b></p>",
        )
        .unwrap();

        let output = generate(&fixture.0, &fixture.0, &[face("Sans", "Sans")]).unwrap();
        let filename = output.file_name().unwrap().to_string_lossy();
        let html = fs::read_to_string(&output).unwrap();

        assert_eq!(fs::read_to_string(existing).unwrap(), "user document");
        assert_eq!(filename, "Font Test 2.html");
        assert!(html.contains("My custom sample: <b>reading</b>"));
        assert!(!html.contains("quick brown fox"));
    }

    #[test]
    fn names_are_escaped_in_navigation_and_css() {
        let fixture = Fixture::new();
        let output = generate(
            &fixture.0,
            &fixture.0,
            &[face("<Script> & \"Bold\"", "Serif\\\"; color:red")],
        )
        .unwrap();
        let html = fs::read_to_string(output).unwrap();

        assert!(html.contains("&lt;Script&gt; &amp; &quot;Bold&quot;"));
        let escaped_slashes = "\\".repeat(3);
        assert!(html.contains(&format!(
            "font-family: &quot;Serif{escaped_slashes}&quot;; color:red&quot;"
        )));
        assert!(!html.contains("<Script>"));
    }

    #[test]
    fn empty_font_lists_and_oversized_custom_samples_are_handled() {
        let fixture = Fixture::new();
        let output = generate(&fixture.0, &fixture.0, &[]).unwrap();
        assert!(
            fs::read_to_string(output)
                .unwrap()
                .contains("No readable font faces were found")
        );

        fs::write(
            fixture.0.join(CUSTOM_SAMPLE),
            vec![b'x'; MAX_SAMPLE_BYTES as usize + 1],
        )
        .unwrap();
        assert_eq!(
            generate(&fixture.0, &fixture.0, &[]).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
