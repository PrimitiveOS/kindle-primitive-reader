//! An offline external-link dialog over the reading page. The Kindle reference
//! offers an address, local clipboard and QR transfer on devices without an OS URL handler.

use super::navigation_layout::NavigationLayout;
use super::*;
use primitive_ui::TextStyle;
use qrcodegen::{QrCode, QrCodeEcc};
use std::cell::Cell;
use std::path::{Path, PathBuf};

const PANEL: Rect = Rect::new(72, 505, 1120, 416);
const WIKIPEDIA_PANEL: Rect = Rect::new(72, 505, 1120, 520);
const QR_PANEL: Rect = Rect::new(72, 270, 1120, 1060);
const ADDRESS: Rect = Rect::new(114, 619, 1036, 145);
const CLOSE: Rect = Rect::new(980, 527, 176, 75);
const QR_CLOSE: Rect = Rect::new(980, 294, 176, 75);
const COPY: Rect = Rect::new(114, 805, 240, 84);
const CODE: Rect = Rect::new(378, 805, 242, 84);
const PREV: Rect = Rect::new(736, 805, 179, 84);
const NEXT: Rect = Rect::new(931, 805, 219, 84);
const READ_EPUB: Rect = Rect::new(114, 900, 500, 84);
const READ_ONLINE: Rect = Rect::new(114, 900, 1036, 84);
const READ_ONLINE_WITH_EPUB: Rect = Rect::new(650, 900, 500, 84);
pub(super) const PASTE: Rect = Rect::new(900, LIST_Y + 170, 316, 72);

pub(super) struct LinkPopup {
    address: String,
    page: usize,
    pages: Cell<usize>,
    qr: Option<QrCode>,
    message: Option<&'static str>,
    /// A file on the device that the Read button opens, instead of an address to copy.
    document: Option<super::link_taps::LocalTarget>,
    wikipedia: Option<super::link_taps::WikipediaTarget>,
    saved_wikipedia_epub: Option<PathBuf>,
}

impl LinkPopup {
    fn panel(&self) -> Rect {
        if self.wikipedia.is_some() {
            WIKIPEDIA_PANEL
        } else {
            PANEL
        }
    }
}

impl LinkPopup {
    pub(super) fn draw(
        &self,
        canvas: &mut Canvas,
        language: super::interface_language::InterfaceLanguage,
    ) {
        let layout = NavigationLayout::new(canvas.bounds().w, canvas.bounds().h);
        let place = |rect| layout.centered(rect);
        if let Some(code) = &self.qr {
            canvas.popup(place(QR_PANEL));
            canvas.text(
                place(Rect::new(114, 294, 814, 75)),
                language.navigation_popup_text("Scan link"),
                TextStyle::new(41).bold(),
            );
            canvas.button(
                place(QR_CLOSE),
                language.navigation_popup_text("Back"),
                false,
                false,
            );
            // Model 2 QR codes require four light modules on each side.
            let scale = 848 / (code.size() + 8);
            let size = scale * (code.size() + 8);
            let area = place(Rect::new(
                (WIDTH as i32 - size) / 2,
                405 + (848 - size) / 2,
                size,
                size,
            ));
            let (x0, y0) = (area.x, area.y);
            canvas.fill(area, 255);
            for y in 0..code.size() {
                for x in 0..code.size() {
                    if code.get_module(x, y) {
                        canvas.fill(
                            Rect::new(x0 + (x + 4) * scale, y0 + (y + 4) * scale, scale, scale),
                            0,
                        );
                    }
                }
            }
            return;
        }
        canvas.popup(place(self.panel()));
        let title = if self.document.is_some() {
            "Local document"
        } else {
            "Link address"
        };
        canvas.text(
            place(Rect::new(114, 527, 814, 75)),
            language.navigation_popup_text(title),
            TextStyle::new(41).bold(),
        );
        canvas.button(
            place(CLOSE),
            language.navigation_popup_text("Close"),
            false,
            false,
        );
        let style = TextStyle::new(34).lines(3).break_long_words();
        let address = if self.saved_wikipedia_epub.is_some() {
            Rect::new(114, 619, 1036, 122)
        } else {
            ADDRESS
        };
        let pages = canvas.text_pages(place(address), &self.address, style);
        self.pages.set(pages.len().max(1));
        if let Some(range) = pages.get(self.page) {
            canvas.text(place(address), &self.address[range.clone()], style);
        }
        let action = if self.document.is_some() {
            "Read"
        } else {
            "Copy"
        };
        canvas.button(
            place(COPY),
            language.navigation_popup_text(action),
            false,
            false,
        );
        if self.document.is_none() {
            canvas.button(
                place(CODE),
                language.navigation_popup_text("QR code"),
                false,
                false,
            );
        }
        if self.pages.get() > 1 {
            canvas.button(
                place(PREV),
                language.navigation_popup_text("Back"),
                false,
                false,
            );
            canvas.button(
                place(NEXT),
                language.navigation_popup_text("Next"),
                false,
                false,
            );
        }
        if self.wikipedia.is_some() {
            if self.saved_wikipedia_epub.is_some() && self.message.is_none() {
                canvas.text(
                    place(Rect::new(114, 748, 1036, 48)),
                    language.navigation_popup_text("This article has a saved EPUB in Documents."),
                    CAPTION,
                );
                canvas.button(
                    place(READ_EPUB),
                    language.navigation_popup_text("Read saved EPUB"),
                    false,
                    false,
                );
            }
            canvas.button(
                place(if self.saved_wikipedia_epub.is_some() {
                    READ_ONLINE_WITH_EPUB
                } else {
                    READ_ONLINE
                }),
                language.navigation_popup_text("Read online"),
                false,
                false,
            );
        }
        if let Some(message) = self.message {
            canvas.text(place(Rect::new(114, 750, 1038, 53)), message, CAPTION);
        }
    }

    fn turn(&mut self, step: isize) {
        self.page = self
            .page
            .saturating_add_signed(step)
            .min(self.pages.get().saturating_sub(1));
    }
}

pub(super) fn draw_paste(canvas: &mut Canvas) {
    canvas.button(PASTE, "Paste", false, false);
}

impl Reader {
    pub(super) fn show_link_address(&mut self, address: String) -> Change {
        let wikipedia = super::link_taps::wikipedia_target(&address);
        let saved_wikipedia_epub = wikipedia
            .as_ref()
            .and_then(|target| self.saved_wikipedia_epub(target));
        self.link_popup = Some(LinkPopup {
            address,
            page: 0,
            pages: Cell::new(1),
            qr: None,
            message: None,
            document: None,
            wikipedia,
            saved_wikipedia_epub,
        });
        self.sync_auto_turn(Instant::now());
        Change::Partial
    }

    /// Offer a file on the device for reading. Read opens it; Close keeps the book open.
    pub(super) fn show_local_document(&mut self, target: super::link_taps::LocalTarget) -> Change {
        self.link_popup = Some(LinkPopup {
            address: target.path.display().to_string(),
            page: 0,
            pages: Cell::new(1),
            qr: None,
            message: None,
            document: Some(target),
            wikipedia: None,
            saved_wikipedia_epub: None,
        });
        self.sync_auto_turn(Instant::now());
        Change::Partial
    }

    /// Read a local document and follow a supported KOReader `?pos=` target.
    pub(super) fn read_local_target(&mut self, target: super::link_taps::LocalTarget) -> Change {
        if let Err(error) = self.open_path(&target.path) {
            return self.report(error);
        }
        if let (Some(page), Some(_)) = (target.page, self.fixed.as_ref())
            && let Err(error) = self.activate(Action::FixedPage(page - 1))
        {
            return self.report(error);
        }
        if let Some(xpointer) = target.xpointer.as_deref()
            && let Some(active) = self.active.as_ref().filter(|active| {
                active.entry.format == DocumentFormat::Epub
                    || active.entry.format.supports_alternate_reflow_engine()
            })
        {
            let resolved = with_storage(|| {
                let mut book = active
                    .reading
                    .config
                    .open_book()
                    .map_err(std::io::Error::other)?;
                crate::cre_pointer::resolve_link_position(&mut book, xpointer)
                    .map_err(std::io::Error::other)
            });
            let resolved = match resolved {
                Ok(position) => position,
                Err(error) => return self.report(error.to_string()),
            };
            let Some(active) = self.active.as_mut() else {
                return self.report("The linked document is no longer open");
            };
            let previous = position(&active.reading);
            if let Err(error) = active
                .reading
                .jump_to_anchor(resolved.chapter, &resolved.anchor)
            {
                return self.report(error);
            }
            self.finish_link_jump(previous);
        }
        Change::Partial
    }

    fn saved_wikipedia_epub(&self, target: &super::link_taps::WikipediaTarget) -> Option<PathBuf> {
        let filename = wikipedia_epub_filename(target)?;
        let current = self
            .active
            .as_ref()
            .map(|book| book.entry.path.as_path())
            .or_else(|| self.fixed.as_ref().map(|book| book.entry.path.as_path()));
        let current_directory = current
            .and_then(Path::parent)
            .map(|folder| self.library.documents_path().join(folder));
        let mut folders = Vec::with_capacity(3);
        if let Some(folder) = current_directory {
            folders.push(folder);
        }
        if let Some(folder) = self
            .lookup_history
            .online_languages
            .wikipedia_save_directory
            .as_deref()
        {
            let relative = if folder == "." {
                Path::new("")
            } else {
                Path::new(folder)
            };
            folders.push(self.library.documents_path().join(relative));
        }
        folders.push(self.library.documents_path().join("Wikipedia"));
        for folder in folders {
            let candidate = folder.join(&filename);
            if crate::library::DocumentFormat::for_path(&candidate)
                != Some(crate::library::DocumentFormat::Epub)
            {
                continue;
            }
            if let Ok(path) = self.library.absolute_path(&candidate) {
                return Some(path);
            }
        }
        None
    }

    pub(super) fn editor_paste_rect(&self) -> Rect {
        if self.inline_library_search() {
            return self.library_search_paste();
        }
        if self.screen == Screen::Find {
            return self.search_layout().find_paste(PASTE);
        }
        let mut rect = PASTE;
        if self.screen.uses_reading_text_editor() {
            rect.x += self.reading_viewport().dimensions().0 as i32 - WIDTH as i32;
        }
        rect
    }

    /// KOReader's note editor Paste inserts the highlighted text
    /// (`readerbookmark.lua`); Reader uses it when the clipboard is empty.
    pub(super) fn note_editor_quote(&self) -> Option<String> {
        match self.screen {
            Screen::Note => self
                .selection
                .as_ref()
                .map(|selection| selection.text.clone())
                .or_else(|| {
                    self.pdf_selection
                        .as_ref()
                        .map(|selection| selection.text().to_owned())
                }),
            Screen::EditNote
                if !self.editing_highlight_text && self.bookmark_note_index.is_none() =>
            {
                let state = self.library.state(self.open_book_id()?)?;
                let index = self.highlight_index;
                if self.fixed.is_some() {
                    let mark = state.pdf_highlights.get(index)?;
                    Some(
                        mark.edited_text
                            .clone()
                            .unwrap_or_else(|| mark.text.clone()),
                    )
                } else {
                    let mark = state.highlights.get(index)?;
                    Some(
                        mark.edited_text
                            .clone()
                            .unwrap_or_else(|| mark.selection.text.clone()),
                    )
                }
            }
            _ => None,
        }
        .filter(|text| !text.trim().is_empty())
    }

    pub(super) fn can_paste_text(&self) -> bool {
        if self.clipboard_text.is_none() {
            return self.note_editor_quote().is_some();
        }
        self.clipboard_text.is_some()
            && matches!(
                self.screen,
                Screen::Note
                    | Screen::EditNote
                    | Screen::Find
                    | Screen::LibraryFind
                    | Screen::BookmarkFind
                    | Screen::DictionaryEntry
                    | Screen::VocabularySearch
                    | Screen::ExportSettings(_, export_settings::Page::Template(_))
            )
    }

    pub(super) fn paste_text(&mut self) -> Change {
        let quote;
        let text = match self.clipboard_text.as_deref() {
            Some(text) => text,
            None => {
                quote = self.note_editor_quote();
                match quote.as_deref() {
                    Some(text) => text,
                    None => return Change::None,
                }
            }
        };
        if text.chars().count() > self.editor.max.saturating_sub(self.editor.text.len()) {
            return self.report("The copied text is too long for this field");
        }
        let caret = self.editor.caret.min(self.editor.text.len());
        self.editor.text.splice(caret..caret, text.chars());
        self.editor.caret = caret + text.chars().count();
        if self.inline_library_search() {
            self.reset_library_preview_page();
            self.notice = None;
        }
        Change::Partial
    }

    pub(super) fn link_address_input(&mut self, input: Input) -> Change {
        let layout = self.navigation_layout();
        let place = |rect| layout.centered(rect);
        let done = self.reading_viewport().done();
        let Some(popup) = &mut self.link_popup else {
            return Change::None;
        };
        if let Input::Tap(x, y) = input {
            if done.contains(x, y) {
                self.link_popup = None;
                return self.exit();
            }
            if popup.qr.is_some() {
                if place(QR_CLOSE).contains(x, y) {
                    popup.qr = None;
                } else if !place(QR_PANEL).contains(x, y) {
                    self.link_popup = None;
                }
            } else if place(CLOSE).contains(x, y) || !place(popup.panel()).contains(x, y) {
                self.link_popup = None;
            } else if popup.saved_wikipedia_epub.is_some() && place(READ_EPUB).contains(x, y) {
                let path = popup.saved_wikipedia_epub.clone().expect("checked above");
                self.link_popup = None;
                return self.read_local_target(super::link_taps::LocalTarget {
                    path,
                    page: None,
                    xpointer: None,
                });
            } else if popup.wikipedia.is_some()
                && place(if popup.saved_wikipedia_epub.is_some() {
                    READ_ONLINE_WITH_EPUB
                } else {
                    READ_ONLINE
                })
                .contains(x, y)
            {
                let target = popup.wikipedia.clone().expect("checked above");
                self.link_popup = None;
                return self.prepare_wikipedia_link(target);
            } else if place(COPY).contains(x, y) {
                if let Some(target) = popup.document.clone() {
                    self.link_popup = None;
                    return self.read_local_target(target);
                }
                self.clipboard_text = Some(popup.address.clone());
                self.link_popup = None;
                self.notice = Some("Link copied".into());
            } else if popup.document.is_none() && place(CODE).contains(x, y) {
                match QrCode::encode_text(&popup.address, QrCodeEcc::Low) {
                    Ok(code) => popup.qr = Some(code),
                    Err(_) => popup.message = Some("This address is too long for a QR code"),
                }
            } else if place(PREV).contains(x, y) {
                popup.turn(-1);
            } else if place(NEXT).contains(x, y) {
                popup.turn(1);
            }
        } else if popup.qr.is_none() {
            match input {
                Input::PageForward => popup.turn(1),
                Input::PageBack => popup.turn(-1),
                Input::Swipe { dx, dy, .. } => {
                    let delta = if dx.abs() > dy.abs() { dx } else { dy };
                    if delta.abs() < 42.0 {
                        return Change::None;
                    }
                    popup.turn(if delta < 0.0 { 1 } else { -1 });
                }
                _ => return Change::None,
            }
        } else {
            return Change::None;
        }
        self.sync_auto_turn(Instant::now());
        Change::Partial
    }
}

fn wikipedia_epub_filename(target: &super::link_taps::WikipediaTarget) -> Option<String> {
    if !crate::online_lookup::language(&target.language)
        || target.title.is_empty()
        || target.title.chars().any(char::is_control)
    {
        return None;
    }
    let mut title = String::new();
    for character in target.title.chars().take(220) {
        if "<>:\"/\\|?*".contains(character) {
            title.push('_');
        } else {
            title.push(character);
        }
    }
    let title = title.trim_matches([' ', '.']);
    if title.is_empty() || title == "." || title == ".." {
        return None;
    }
    Some(format!("{title}.{}.epub", target.language.to_ascii_uppercase()).replace('_', " "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{Fixture, capture_test_screen};
    use crate::fixed::{Pdf, tests::pdf_objects};
    use std::path::PathBuf;

    #[test]
    fn pdf_uri_taps_show_the_exact_address_and_copy_without_leaving_the_page() {
        let fixture = Fixture::new();
        let external = std::env::var_os("READER_TEST_LINK_PDF").map(PathBuf::from);
        let path = external
            .clone()
            .unwrap_or_else(|| fixture.root.join("Harbor links.pdf"));
        if external.is_none() {
            let content = "BT /F1 21 Tf 72 658 Td (Harbor field guide) Tj /F1 14 Tf 0 -55 Td (Read the tide chart online) Tj ET";
            fs::write(&path,pdf_objects(&[
                "<< /Type /Catalog /Pages 2 0 R >>".into(),
                "<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 600 800] >>".into(),
                "<< /Type /Page /Parent 2 0 R /Annots [4 0 R] /Contents 5 0 R /Resources << /Font << /F1 6 0 R >> >> >>".into(),
                "<< /Subtype /Link /Rect [69 596 280 627] /A << /S /URI /URI (https://example.org/harbor/tide-chart) >> >>".into(),
                format!("<< /Length {} >>\nstream\n{content}\nendstream",content.len()),
                "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
            ])).unwrap();
        }
        let pages: Vec<usize> = std::env::var("READER_TEST_LINK_PAGES")
            .unwrap_or_else(|_| "1".into())
            .split(',')
            .map(|s| s.parse::<usize>().unwrap() - 1)
            .collect();
        let links: Vec<_> = {
            let independent = Pdf::open(fs::read(&path).unwrap()).unwrap();
            pages
                .into_iter()
                .flat_map(|page| {
                    independent
                        .page_links(page)
                        .unwrap()
                        .into_iter()
                        .filter_map(move |l| l.uri.map(|address| (page, l.bounds, address)))
                })
                .collect()
        };
        let mut addresses: Vec<_> = links
            .iter()
            .map(|(_, _, address)| address.as_str())
            .collect();
        addresses.sort_unstable();
        if let Ok(expected) = std::env::var("READER_TEST_LINK_DIGEST") {
            assert_eq!(
                format!("{:x}", md5::compute(addresses.join("\0"))),
                expected
            );
        } else {
            assert_eq!(addresses, ["https://example.org/harbor/tide-chart"]);
        }
        assert!(!links.is_empty());
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(path.parent().unwrap(), &fixture.state, fonts.clone()).unwrap();
        app.open_path(&path).unwrap();
        for (page, bounds, address) in links {
            app.follow_fixed(page, None).unwrap();
            let spot = app
                .fixed
                .as_ref()
                .unwrap()
                .reading
                .visible_rectangle(page, bounds)
                .unwrap()
                .center();
            let held = app.current_history_location().unwrap();
            let history = app.back.len();
            let tap = |a: &mut Reader, r: Rect| {
                a.input(Input::Tap((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32))
            };
            assert_eq!(
                app.input(Input::Tap(spot.x as f32, spot.y as f32)),
                Change::Partial
            );
            assert!(
                app.link_popup
                    .as_ref()
                    .is_some_and(|p| p.address == address)
            );
            if external.is_none() {
                capture_test_screen(&app, &fonts, "READER_LINK_PREVIEW_SCREENSHOT", false);
            }
            tap(&mut app, CODE);
            assert!(app.link_popup.as_ref().unwrap().qr.is_some());
            if external.is_none() {
                capture_test_screen(&app, &fonts, "READER_LINK_QR_SCREENSHOT", false);
                capture_test_screen(&app, &fonts, "READER_LINK_QR_NIGHT", true);
                let font_paths = fonts
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>();
                let mut canvas = Canvas::new(WIDTH, HEIGHT, &font_paths).unwrap();
                let pixels = primitive_app::frame(&app, &mut canvas, false);
                let dark = (405..1253)
                    .flat_map(|y| {
                        let offset = y * WIDTH as usize;
                        &pixels[offset + 208..offset + 1056]
                    })
                    .filter(|&&p| p < 40)
                    .count();
                assert!(
                    dark > 70_000,
                    "QR modules must paint over the document bitmap"
                );
            }
            tap(&mut app, QR_CLOSE);
            assert!(app.link_popup.as_ref().unwrap().qr.is_none());
            tap(&mut app, COPY);
            assert!(app.link_popup.is_none());
            assert!(app.clipboard_text.as_deref() == Some(address.as_str()));
            assert_eq!(app.current_history_location(), Some(held));
            assert_eq!(app.back.len(), history);
            if external.is_none() {
                app.show(Screen::Find);
                tap(&mut app, PASTE);
                assert_eq!(app.editor.string(), address);
                app.show(Screen::Fixed);
            }
        }
    }

    #[test]
    fn long_link_pages_and_paste_keep_the_original_address_intact() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        let path = fixture.root.join("Harbor.pdf");
        fs::write(&path, crate::fixed::tests::document()).unwrap();
        app.open_path(&path).unwrap();
        let address = "https://example.org/".to_string() + &"coast".repeat(780);
        app.show_link_address(address.clone());
        // This capture also exercises the long-word wrapping and paging layout.
        let font_paths = fonts
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>();
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &font_paths).unwrap();
        app.draw(&mut canvas);
        assert!(app.link_popup.as_ref().unwrap().pages.get() > 1);
        app.input(Input::PageForward);
        assert_eq!(app.link_popup.as_ref().unwrap().page, 1);
        app.input(Input::PageBack);
        assert_eq!(app.link_popup.as_ref().unwrap().page, 0);
        app.input(Input::Tap((CODE.x + 12) as f32, (CODE.y + 12) as f32));
        assert!(app.link_popup.as_ref().unwrap().message.is_some());
        app.input(Input::Tap((COPY.x + 12) as f32, (COPY.y + 12) as f32));
        app.show(Screen::Find);
        app.editor.text = vec!['x'];
        app.paste_text();
        assert_eq!(app.editor.string(), "x");
        assert_eq!(app.clipboard_text.as_deref(), Some(address.as_str()));
    }

    #[test]
    fn reading_lists_viewport_pdf_links_retain_the_destination_and_keep_qr_controls_visible() {
        use crate::app::selection_viewport_tests::{adopt, press, tap};
        use crate::session::ReadingViewport;

        let fixture = Fixture::new();
        let path = fixture.root.join("Links supplement.pdf");
        let address = "https://example.invalid/harbour";
        let regions = (0..14)
            .map(|i| {
                let y = 542 - i * 20;
                let target = if i == 13 {
                    format!("/A << /S /URI /URI ({address}) >>")
                } else {
                    "/Dest [4 0 R /Fit]".into()
                };
                format!(
                    "<< /Subtype /Link /Rect [44 {y} 174 {}] {target} >>",
                    y + 15
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        fs::write(
            &path,
            pdf_objects(&[
                "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
                "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".to_owned(),
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 440 600] /Annots 5 0 R >>".to_owned(),
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 440 600] >>".to_owned(),
                format!("[{regions}]"),
            ]),
        )
        .unwrap();
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&path).unwrap();
        app.show(Screen::Links);
        assert_eq!(app.list_window().0, 14);
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        let first = match app.list_window().1.remove(0).action {
            Action::OpenFixedLink(link) => link,
            _ => panic!("Expected a PDF annotation destination"),
        };
        let mut canvas = adopt(&mut app, ReadingViewport::LANDSCAPE, 2);
        let layout = app.navigation_layout();
        assert!(
            app.list_window().1.iter().any(|item| {
                matches!(&item.action, Action::OpenFixedLink(link) if *link == first)
            })
        );
        let origin = app.current_history_location();
        // The address row can sit on a later page of a long list; advance until it is visible.
        let index = (0..8)
            .find_map(|_| {
                let found = app
                    .list_window()
                    .1
                    .iter()
                    .position(|item| item.detail.as_deref() == Some(address));
                if found.is_none() {
                    app.list_page += 1;
                }
                found
            })
            .unwrap();
        let row = app.list_geometry().row(index);
        let hit = Input::Tap((row.right() - 24) as f32, (row.y + row.h / 2) as f32);
        assert_eq!(app.input(hit), Change::Partial);
        assert_eq!(app.link_popup.as_ref().unwrap().address, address);
        let qr = layout.centered(CODE);
        press(&app, &mut canvas, qr, false);
        tap(&mut app, qr);
        assert!(app.link_popup.as_ref().unwrap().qr.is_some());
        assert!(layout.centered(QR_PANEL).bottom() < layout.height);
        tap(&mut app, layout.centered(QR_CLOSE));
        assert!(app.link_popup.as_ref().unwrap().qr.is_none());
        tap(&mut app, layout.centered(COPY));
        assert_eq!(app.clipboard_text.as_deref(), Some(address));
        assert!(app.link_popup.is_none());
        assert_eq!(app.screen, Screen::Fixed);
        assert_eq!(app.current_history_location(), origin);

        app.show(Screen::Links);
        let internal = app.list_geometry().row(0);
        assert_eq!(
            app.input(Input::Tap(
                (internal.right() - 24) as f32,
                (internal.y + internal.h / 2) as f32
            )),
            Change::Partial
        );
        assert_eq!(app.current_position().unwrap().page, 1);
        app.activate(Action::ReturnToLocation).unwrap();
        assert_eq!(app.current_history_location(), origin);
        app.show(Screen::Links);
        tap(&mut app, layout.back());
        assert_eq!(app.screen, Screen::FixedTools);
    }
}

#[cfg(test)]
mod local_document_popup_tests {
    use super::*;
    use crate::app::tests::{Fixture, capture_test_screen};

    fn tap_centered(app: &mut Reader, rect: Rect) -> Change {
        let rect = app.navigation_layout().centered(rect);
        app.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32,
        ))
    }

    #[test]
    fn local_document_links_read_the_file_or_close_and_keep_the_book_open() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let other = fixture.root.join("Harbor notes.epub");
        std::fs::copy(crate::test_fixture("field-notes-epub3.epub"), &other).unwrap();
        let other = std::fs::canonicalize(other).unwrap();

        // Close keeps the current book and drops the offer.
        app.open_reflow_link(
            link_taps::ReflowLink::LocalDocument(link_taps::LocalTarget {
                path: other.clone(),
                page: None,
                xpointer: None,
            }),
            0.0,
            0.0,
        );
        assert_eq!(
            app.link_popup
                .as_ref()
                .unwrap()
                .document
                .as_ref()
                .map(|t| t.path.as_path()),
            Some(other.as_path())
        );
        capture_test_screen(&app, &fonts, "READER_LOCAL_DOCUMENT_LINK_SCREENSHOT", false);
        app.controls.night_pages = true;
        capture_test_screen(
            &app,
            &fonts,
            "READER_LOCAL_DOCUMENT_LINK_DARK_SCREENSHOT",
            true,
        );
        app.controls.night_pages = false;
        assert_eq!(tap_centered(&mut app, CLOSE), Change::Partial);
        assert!(app.link_popup.is_none());
        assert_eq!(
            app.active.as_ref().unwrap().reading.config.book,
            std::fs::canonicalize(&fixture.book).unwrap()
        );

        // Read opens the file.
        app.open_reflow_link(
            link_taps::ReflowLink::LocalDocument(link_taps::LocalTarget {
                path: other.clone(),
                page: None,
                xpointer: None,
            }),
            0.0,
            0.0,
        );
        assert_eq!(tap_centered(&mut app, COPY), Change::Partial);
        assert!(app.link_popup.is_none());
        assert_eq!(app.active.as_ref().unwrap().reading.config.book, other);
    }
}

#[cfg(test)]
mod local_reflow_provider_tests {
    use super::*;
    use crate::app::tests::{Fixture, capture_test_screen};
    use std::io::Write as _;

    fn tap_centered(app: &mut Reader, rect: Rect) -> Change {
        let rect = app.navigation_layout().centered(rect);
        app.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32,
        ))
    }

    fn read_link(app: &mut Reader, chapter: &str, folder: &Path, href: &str, expected: &Path) {
        let link = match link_taps::ReflowLink::resolve(chapter, href, folder)
            .expect("the provider link should resolve")
        {
            link_taps::ReflowLink::LocalDocument(link) => link,
            _ => panic!("the supported provider should be offered as a local document"),
        };
        assert_eq!(link.path, std::fs::canonicalize(expected).unwrap());
        assert_eq!(
            app.open_reflow_link(link_taps::ReflowLink::LocalDocument(link), 0.0, 0.0),
            Change::Partial
        );
        assert!(
            app.link_popup
                .as_ref()
                .is_some_and(|popup| popup.document.is_some())
        );
        assert_eq!(tap_centered(app, COPY), Change::Partial);
        assert!(app.link_popup.is_none());
        assert_eq!(
            app.active
                .as_ref()
                .map(|book| book.reading.config.book.as_path()),
            Some(std::fs::canonicalize(expected).unwrap().as_path())
        );
        assert!(
            app.notice.is_none(),
            "the local reader reported an open error"
        );
    }

    #[test]
    fn read_confirmation_opens_the_supported_local_reflow_provider_matrix() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let chapter = "EPUB/text/current.xhtml";

        let text = fixture.root.join("Harbor notes.txt");
        std::fs::write(&text, "Harbor notes\nThe tide returns before dawn.\n").unwrap();
        read_link(
            &mut app,
            chapter,
            &fixture.root,
            "Harbor%20notes.txt",
            &text,
        );

        let pml = fixture.root.join("Harbor notes.pml");
        std::fs::write(&pml, "Harbor notes\nThe tide returns before dawn.\n").unwrap();
        read_link(&mut app, chapter, &fixture.root, "Harbor%20notes.pml", &pml);

        let html = fixture.root.join("Harbor notes.html");
        std::fs::write(
            &html,
            "<!doctype html><html><head><title>Harbor notes</title></head><body><h1>Harbor notes</h1><p>The tide returns before dawn.</p></body></html>",
        )
        .unwrap();
        let html_url = url::Url::from_file_path(&html).unwrap();
        read_link(&mut app, chapter, &fixture.root, html_url.as_str(), &html);

        let htmlz = fixture.root.join("Harbor notes.htmlz");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&htmlz).unwrap());
        archive
            .start_file("index.html", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(
                b"<!doctype html><html><head><title>Harbor notes</title></head><body><h1>Harbor notes</h1><p>The tide returns before dawn.</p></body></html>",
            )
            .unwrap();
        archive.finish().unwrap();
        read_link(
            &mut app,
            chapter,
            &fixture.root,
            "Harbor%20notes.htmlz",
            &htmlz,
        );

        let odt = fixture.root.join("Harbor notes.odt");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&odt).unwrap());
        archive
            .start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        archive
            .write_all(b"application/vnd.oasis.opendocument.text")
            .unwrap();
        archive
            .start_file("content.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
 <office:body><office:text><text:h text:outline-level="1">Harbor notes</text:h>
 <text:p>The tide returns before dawn.</text:p></office:text></office:body>
</office:document-content>"#,
            )
            .unwrap();
        archive.finish().unwrap();
        read_link(&mut app, chapter, &fixture.root, "Harbor%20notes.odt", &odt);
        capture_test_screen(&app, &fonts, "READER_LOCAL_ODT_LINK_SCREENSHOT", false);
    }
}

#[cfg(test)]
mod local_pdf_position_tests {
    use super::*;
    use crate::app::tests::Fixture;

    #[test]
    fn reading_a_local_pdf_link_with_a_page_opens_that_page() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        let pdf = fixture.root.join("Harbor survey.pdf");
        std::fs::copy(crate::test_fixture("scan-reflow/vector.pdf"), &pdf).unwrap();
        let pdf = std::fs::canonicalize(pdf).unwrap();

        let target = link_taps::LocalTarget {
            path: pdf.clone(),
            page: Some(2),
            xpointer: None,
        };
        app.read_local_target(target);
        assert_eq!(app.fixed.as_ref().unwrap().reading.page(), 1);
        assert_eq!(
            app.active.as_ref().map(|_| ()),
            None,
            "the PDF replaces the book"
        );
    }
}

#[cfg(test)]
mod local_epub_xpointer_tests {
    use super::*;
    use crate::app::tests::{Fixture, capture_test_screen};

    #[test]
    fn reading_a_local_epub_link_with_a_koreader_xpointer_opens_its_saved_anchor() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();

        let target_path = fixture.root.join("Harbor notes.epub");
        std::fs::copy(crate::test_fixture("field-notes-epub3.epub"), &target_path).unwrap();
        let pointer = "/body/DocFragment[2]/body/p[1]/text().4";
        let href =
            "Harbor%20notes.epub?pos=%2Fbody%2FDocFragment%5B2%5D%2Fbody%2Fp%5B1%5D%2Ftext%28%29.4";
        let target =
            match link_taps::ReflowLink::resolve("EPUB/chapters/shore.xhtml", href, &fixture.root)
                .unwrap()
            {
                link_taps::ReflowLink::LocalDocument(target) => target,
                _ => panic!("the EPUB link should resolve to a local document"),
            };
        assert_eq!(target.xpointer.as_deref(), Some(pointer));

        let expected = with_storage(|| {
            let mut book = crate::epub::Book::open(&target_path).map_err(std::io::Error::other)?;
            crate::cre_pointer::resolve_link_position(&mut book, pointer)
                .map_err(std::io::Error::other)
        })
        .unwrap();
        app.read_local_target(target);

        let active = app.active.as_ref().expect("linked EPUB stays open");
        assert_eq!(
            active.reading.config.book,
            std::fs::canonicalize(target_path).unwrap()
        );
        let actual = app
            .current_position()
            .expect("the target has a reading position");
        assert_eq!(actual.chapter, expected.chapter);
        assert_eq!(actual.anchor.as_ref(), Some(&expected.anchor));
        assert_eq!(app.back.len(), 1, "the pre-jump location is returnable");
        assert_eq!(app.screen, Screen::Book);
        capture_test_screen(&app, &fonts, "READER_LOCAL_XPOINTER_SCREENSHOT", false);
    }
}

#[cfg(test)]
mod wikipedia_link_popup_tests {
    use super::*;
    use crate::app::tests::{Fixture, capture_test_screen};

    fn tap_centered(app: &mut Reader, rect: Rect) -> Change {
        let rect = app.navigation_layout().centered(rect);
        app.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32,
        ))
    }

    #[test]
    fn wikipedia_link_offers_a_full_article_lookup_in_its_language() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let book = app.active.as_ref().unwrap().reading.config.book.clone();
        let location = app.current_history_location();
        app.show_link_address("https://fr.wikipedia.org/wiki/%C3%89cran_%C3%A0_encre".into());
        assert_eq!(
            app.link_popup.as_ref().unwrap().wikipedia,
            Some(link_taps::WikipediaTarget {
                language: "fr".into(),
                title: "Écran à encre".into(),
            })
        );
        capture_test_screen(
            &app,
            &fonts,
            "READER_WIKIPEDIA_LINK_CONFIRM_SCREENSHOT",
            false,
        );

        assert_eq!(tap_centered(&mut app, READ_ONLINE), Change::Partial);

        let request = &app.online.as_ref().unwrap().request;
        assert_eq!(request.service, crate::online_lookup::Service::Wikipedia);
        assert_eq!(request.text, "Écran à encre");
        assert_eq!(request.to, "fr");
        assert!(request.full_article);
        assert!(app.online.as_ref().unwrap().job.is_none());
        assert_eq!(app.screen, Screen::OnlineLookup);
        assert_eq!(app.active.as_ref().unwrap().reading.config.book, book);
        assert_eq!(app.current_history_location(), location);
        capture_test_screen(
            &app,
            &fonts,
            "READER_WIKIPEDIA_LINK_PREVIEW_SCREENSHOT",
            false,
        );
    }

    #[test]
    fn wikipedia_link_offers_and_opens_a_matching_saved_epub() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();

        let save_dir = fixture.root.join("Wikipedia");
        std::fs::create_dir(&save_dir).unwrap();
        let saved = save_dir.join("Kindle Paperwhite.EN.epub");
        std::fs::copy(&fixture.book, &saved).unwrap();
        let saved = std::fs::canonicalize(saved).unwrap();

        app.show(Screen::Book);
        app.show_link_address("https://en.wikipedia.org/wiki/Kindle_Paperwhite".into());
        assert_eq!(
            app.link_popup
                .as_ref()
                .unwrap()
                .saved_wikipedia_epub
                .as_deref(),
            Some(saved.as_path())
        );
        assert_eq!(tap_centered(&mut app, READ_EPUB), Change::Partial);
        assert!(app.link_popup.is_none());
        assert_eq!(app.active.as_ref().unwrap().reading.config.book, saved);
    }

    #[test]
    fn wikipedia_link_discovers_an_epub_in_the_custom_documents_folder() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        app.save_wikipedia_directory("Articles/Wikipedia").unwrap();
        let reopened = Reader::open(
            &fixture.root,
            &fixture.state,
            vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        )
        .unwrap();
        assert_eq!(
            reopened
                .lookup_history
                .online_languages
                .wikipedia_save_directory
                .as_deref(),
            Some("Articles/Wikipedia")
        );

        let save_dir = fixture.root.join("Articles/Wikipedia");
        std::fs::create_dir_all(&save_dir).unwrap();
        let saved = save_dir.join("Kindle Paperwhite.EN.epub");
        std::fs::copy(&fixture.book, &saved).unwrap();
        let saved = std::fs::canonicalize(saved).unwrap();

        app.show(Screen::Book);
        app.show_link_address("https://en.wikipedia.org/wiki/Kindle_Paperwhite".into());
        assert_eq!(
            app.link_popup
                .as_ref()
                .unwrap()
                .saved_wikipedia_epub
                .as_deref(),
            Some(saved.as_path())
        );
    }

    #[test]
    fn wikipedia_link_prefers_a_saved_epub_beside_the_current_book() {
        let fixture = Fixture::new();
        let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();

        let filename = "Kindle Paperwhite.EN.epub";
        let beside_book = fixture.root.join(filename);
        std::fs::copy(&fixture.book, &beside_book).unwrap();
        let save_dir = fixture.root.join("Wikipedia");
        std::fs::create_dir(&save_dir).unwrap();
        let default_copy = save_dir.join(filename);
        std::fs::copy(&fixture.book, &default_copy).unwrap();

        app.show_link_address("https://en.wikipedia.org/wiki/Kindle_Paperwhite".into());
        assert_eq!(
            app.link_popup
                .as_ref()
                .unwrap()
                .saved_wikipedia_epub
                .as_deref(),
            Some(std::fs::canonicalize(&beside_book).unwrap().as_path())
        );
    }
}
