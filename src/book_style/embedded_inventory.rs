//! Check the book's declared font resources independently of the active chapter and switch.
use super::{Book, BookStyle, FontContext, FontFace, Parser, SheetItem};
use super::{MAX_CSS_BYTES, MAX_FACE_RULES};
use crate::source::{Source, Stylesheet};
use std::{collections::HashSet, sync::Arc};

pub(crate) const MAX_INVENTORY_SHEETS: usize = 64;
const MAX_INVENTORY_CHAPTERS: usize = 96;
const MAX_CHAPTER_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
struct Inventory {
    checked_sheets: HashSet<String>,
    faces: Vec<FontFace>,
    imports: usize,
    css_bytes: usize,
    media_context: Option<super::MediaContext>,
}

impl Inventory {
    fn full(&self) -> bool {
        self.faces.len() >= MAX_FACE_RULES || self.css_bytes >= MAX_CSS_BYTES
    }

    fn read_sheet(&mut self, book: &mut Book, path: String, depth: usize) {
        if self.full()
            || self.checked_sheets.len() >= MAX_INVENTORY_SHEETS
            || !self.checked_sheets.insert(path.clone())
        {
            return;
        }
        let remaining = MAX_CSS_BYTES - self.css_bytes;
        if let Ok(bytes) = book.resource_limited(&path, remaining)
            && let Some(text) =
                super::css_encoding::decode(&bytes, super::MAX_SHEET_BYTES.min(remaining))
        {
            self.read_styles(book, &path, &text, depth);
        }
    }

    fn register_faces(&self, book: &mut Book) -> BookStyle {
        let mut style = BookStyle::default();
        if !self.faces.is_empty() {
            style.register_fonts(book, &self.faces, &mut FontContext::default(), None);
        }
        style
    }

    fn contains_valid_font(&self, book: &mut Book) -> bool {
        !self.register_faces(book).registered_faces().is_empty()
    }

    fn read_styles(&mut self, book: &mut Book, base: &str, text: &str, depth: usize) {
        if self.full() || text.len() > MAX_CSS_BYTES - self.css_bytes {
            return;
        }
        self.css_bytes += text.len();
        let mut input = Parser::new(text);
        for item in super::media::publisher_items_with_context(&mut input, self.media_context) {
            match item {
                SheetItem::Font(declarations) => {
                    if let Some(face) = FontFace::from_rule(base, declarations) {
                        self.faces.push(face);
                        if self.faces.len() == MAX_FACE_RULES {
                            break;
                        }
                    }
                }
                SheetItem::Import(href)
                    if depth < super::MAX_IMPORT_DEPTH && self.imports < super::MAX_IMPORTS =>
                {
                    let Ok(path) = Book::resolve(base, &href) else {
                        continue;
                    };
                    if !path
                        .rsplit_once('.')
                        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("css"))
                        || self.checked_sheets.contains(&path)
                        || self.checked_sheets.len() >= MAX_INVENTORY_SHEETS
                    {
                        continue;
                    }
                    self.imports += 1;
                    self.read_sheet(book, path, depth + 1);
                }
                _ => {}
            }
        }
    }
}

pub(super) fn chapter_has_fonts(
    book: &mut Book,
    chapter: usize,
    media_context: Option<super::MediaContext>,
) -> bool {
    let mut inventory = Inventory {
        media_context,
        ..Inventory::default()
    };
    book.may_have_embedded_fonts()
        && read_chapter(&mut inventory, book, chapter, MAX_CHAPTER_BYTES) > 0
        && inventory.contains_valid_font(book)
}

pub(super) fn has_fonts(
    book: &mut Book,
    active: usize,
    media_context: Option<super::MediaContext>,
) -> bool {
    if !book.may_have_embedded_fonts() {
        return false;
    }
    let mut inventory = Inventory {
        media_context,
        ..Inventory::default()
    };
    for path in book.publisher_stylesheets().to_vec() {
        inventory.read_sheet(book, path, 0);
    }
    if inventory.contains_valid_font(book) {
        return true;
    }
    let known_faces = inventory.faces.len();
    read_chapters(&mut inventory, book, active);
    inventory.faces.len() != known_faces && inventory.contains_valid_font(book)
}

pub(super) fn catalog(
    book: &mut Book,
    active: usize,
    media_context: Option<super::MediaContext>,
) -> Vec<Arc<str>> {
    if !book.may_have_embedded_fonts() {
        return Vec::new();
    }
    let mut inventory = Inventory {
        media_context,
        ..Inventory::default()
    };
    // A sheet that another sheet imports is reached through that import, which
    // keeps its media condition; scanning it directly would list its fonts at
    // every screen size. Stand-alone sheets are still scanned for unused fonts.
    let sheets = book.publisher_stylesheets().to_vec();
    let imported = imported_sheets(book, &sheets);
    for path in sheets {
        if !imported.contains(&path) {
            inventory.read_sheet(book, path, 0);
        }
    }
    read_chapters(&mut inventory, book, active);
    inventory
        .register_faces(book)
        .registered_faces
        .into_values()
        .collect()
}

/// Manifest stylesheets that some manifest stylesheet names in an `@import`.
fn imported_sheets(book: &mut Book, sheets: &[String]) -> HashSet<String> {
    let mut imported = HashSet::new();
    for path in sheets.iter().take(MAX_INVENTORY_SHEETS) {
        let Ok(bytes) = book.resource_limited(path, super::MAX_SHEET_BYTES) else {
            continue;
        };
        let Some(text) = super::css_encoding::decode(&bytes, super::MAX_SHEET_BYTES) else {
            continue;
        };
        let mut parser = Parser::new(&text);
        while let Ok(token) = parser.next() {
            let cssparser::Token::AtKeyword(name) = token else {
                continue;
            };
            if !name.eq_ignore_ascii_case("import") {
                continue;
            }
            let href = match parser.next() {
                Ok(cssparser::Token::QuotedString(href) | cssparser::Token::UnquotedUrl(href)) => {
                    Some(href.to_string())
                }
                Ok(cssparser::Token::Function(name)) if name.eq_ignore_ascii_case("url") => parser
                    .parse_nested_block(|inner| {
                        inner
                            .expect_string()
                            .map(|href| href.to_string())
                            .map_err(cssparser::ParseError::<()>::from)
                    })
                    .ok(),
                _ => None,
            };
            if let Some(target) = href.and_then(|href| Book::resolve(path, &href).ok()) {
                imported.insert(target);
            }
        }
    }
    imported
}

fn read_chapters(inventory: &mut Inventory, book: &mut Book, active: usize) {
    let mut chapter_bytes = 0;
    let first_chapters = 0..book.chapters.len().min(MAX_INVENTORY_CHAPTERS);
    for index in std::iter::once(active).chain(first_chapters.filter(|&index| index != active)) {
        if inventory.full() || chapter_bytes >= MAX_CHAPTER_BYTES {
            break;
        }
        chapter_bytes += read_chapter(inventory, book, index, MAX_CHAPTER_BYTES - chapter_bytes);
    }
}

fn read_chapter(
    inventory: &mut Inventory,
    book: &mut Book,
    index: usize,
    remaining: usize,
) -> usize {
    let Ok(xhtml) = book.chapter(index) else {
        return 0;
    };
    let len = xhtml.len();
    if len > remaining {
        return len;
    }
    let href = book.chapters[index].href.clone();
    let Ok(source) = Source::parse_with_language(&xhtml, book.language) else {
        return len;
    };
    for (sheet, media) in source
        .stylesheets
        .into_iter()
        .zip(source.stylesheet_media.into_iter())
    {
        if media.as_deref().is_some_and(|condition| {
            super::media::stylesheet_nonmatching_with_context(condition, inventory.media_context)
        }) {
            continue;
        }
        match sheet {
            Stylesheet::Linked(link) => {
                if let Ok(path) = Book::resolve(&href, &link) {
                    inventory.read_sheet(book, path, 0);
                }
            }
            Stylesheet::Inline(text) => inventory.read_styles(book, &href, &text, 0),
            Stylesheet::ReaderTxtAutoLayout => {}
        }
    }
    len
}
