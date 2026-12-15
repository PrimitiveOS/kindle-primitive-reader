//! A saved picture of the page a reflowable book was left on.
//!
//! Laying out a long chapter takes seconds on the Kindle. When a book is
//! reopened in the same layout, Reader shows the saved picture of its page at
//! once and then opens the book as usual; the real page replaces the picture
//! when the layout is ready. The picture is only a preview: it is used when
//! every input that shapes the page (Reader version, book file, saved position,
//! book preferences, reading controls, fonts, theme and orientation) is
//! unchanged, and a mismatch costs only the time the layout takes anyway.
//!
//! The picture is captured after the reading screen has been idle for a moment
//! with nothing drawn over the page, and written when the book is closed or the
//! app saves (exit and sleep).

use super::{ActiveBook, Reader, Screen, position};
use crate::library::{DocumentFormat, LibraryBook, ReadingPosition};
use crate::session::ReadingViewport;
use primitive_app::{App, Change, HEIGHT, WIDTH, with_storage};
use primitive_ui::{Canvas, GrayImage, Rect};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Idle time on a plain reading screen before the page is captured.
const CAPTURE_AFTER: Duration = Duration::from_millis(800);
/// Saved pictures kept on the device (about 100–200 KB each).
const KEEP: usize = 16;
const FOLDER: &str = "resume-pages";

#[derive(Default)]
pub(super) struct ResumePage {
    /// A book whose open waits until its saved page has been drawn.
    pending: Option<(LibraryBook, GrayImage)>,
    /// The deferred open is running; let `open_book` proceed normally.
    bypass: bool,
    capture_at: Option<Instant>,
    captured: Option<Captured>,
    canvas: Option<Canvas>,
}

struct Captured {
    id: u64,
    key: String,
    pixels: Vec<u8>,
}

impl ResumePage {
    pub(super) fn preview(&self) -> Option<&GrayImage> {
        self.pending.as_ref().map(|(_, image)| image)
    }

    pub(super) fn drop_pending(&mut self) {
        self.pending = None;
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        if self.pending.is_some() {
            return Some(Instant::now());
        }
        self.capture_at
    }
}

impl Reader {
    /// Defer opening `entry` when its saved page can be shown first.
    pub(super) fn defer_open_with_saved_page(&mut self, entry: &LibraryBook) -> bool {
        if self.resume_page.bypass || self.resume_page.pending.is_some() {
            return false;
        }
        let Some(image) = self.saved_page_for(entry) else {
            return false;
        };
        eprintln!("reader resume_page shown");
        self.resume_page.pending = Some((entry.clone(), image));
        self.resume_page.capture_at = None;
        true
    }

    /// Finish a deferred open; the saved picture is replaced by the real page.
    pub(super) fn finish_deferred_open(&mut self) -> Option<Change> {
        let (entry, _) = self.resume_page.pending.take()?;
        let start = Instant::now();
        self.resume_page.bypass = true;
        let opened = self.open_book(entry);
        self.resume_page.bypass = false;
        eprintln!(
            "reader resume_page open_us={}",
            start.elapsed().as_micros()
        );
        let change = match opened {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        };
        self.note_reading_activity(Instant::now());
        Some(change)
    }

    /// Restart the idle timer after any input or state change.
    pub(super) fn note_reading_activity(&mut self, now: Instant) {
        self.resume_page.capture_at = self.plain_reading().then(|| now + CAPTURE_AFTER);
    }

    /// Capture the page when the reading screen has stayed plain.
    pub(super) fn poll_resume_capture(&mut self, now: Instant) -> bool {
        let Some(at) = self.resume_page.capture_at else {
            return false;
        };
        if at > now {
            return false;
        }
        self.resume_page.capture_at = None;
        if self.plain_reading() {
            let start = Instant::now();
            self.capture_page();
            eprintln!(
                "reader resume_page capture_us={}",
                start.elapsed().as_micros()
            );
        }
        true
    }

    /// Write the captured page when it still shows the current position.
    pub(super) fn persist_resume_page(&mut self) {
        let Some(captured) = self.resume_page.captured.take() else {
            return;
        };
        let Some(active) = &self.active else {
            return;
        };
        let Some(folder) = self.resume_folder() else {
            return;
        };
        let current = self.active_key(active);
        let start = Instant::now();
        let result = with_storage(|| {
            if active.id != captured.id || current.as_deref() != Some(captured.key.as_str()) {
                return remove(&folder, active.id);
            }
            write(&folder, &captured)
        });
        match result {
            Ok(()) => eprintln!(
                "reader resume_page write_us={}",
                start.elapsed().as_micros()
            ),
            Err(error) => eprintln!("reader resume_page write_failed={error}"),
        }
    }

    /// Nothing is drawn over the page: no menu, popup, selection or note.
    fn plain_reading(&self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        self.screen == Screen::Book
            && self.fixed.is_none()
            && active.reading.config.viewport == ReadingViewport::PORTRAIT
            && !active.reading.config.scroll
            && !active.reading.config.facing_pages
            && self.notice.is_none()
            && self.selection.is_none()
            && self.pdf_selection.is_none()
            && self.footnote.is_none()
            && self.link_popup.is_none()
            && self.range_edit.is_none()
            && self.touch_hold.is_none()
            && self.help_popup.is_none()
            && self.selected_page_link.is_none()
            && self.result_selection.is_none()
            && self.bookmark_flipping_origin.is_none()
            && !self.touch_locked
            && !self.page_flipping_active()
            && !self.quick_display_visible()
            && !self.definition_over_book()
            && !self.saved_popup_over_book()
    }

    fn capture_page(&mut self) {
        let Some(active) = &self.active else {
            return;
        };
        let Some(key) = self.active_key(active) else {
            return;
        };
        let id = active.id;
        if self
            .resume_page
            .captured
            .as_ref()
            .is_some_and(|captured| captured.id == id && captured.key == key)
        {
            return;
        }
        let Some(mut canvas) = self.resume_page.canvas.take().or_else(|| {
            let fonts = self.interface_fonts()?;
            Canvas::new(WIDTH, HEIGHT, &fonts).ok()
        }) else {
            return;
        };
        canvas.begin();
        self.draw(&mut canvas);
        let pixels = canvas.finish(self.screen_dark());
        self.resume_page.canvas = Some(canvas);
        if pixels.len() == (WIDTH * HEIGHT) as usize {
            self.resume_page.captured = Some(Captured { id, key, pixels });
        }
    }

    fn saved_page_for(&self, entry: &LibraryBook) -> Option<GrayImage> {
        if self.active.is_some()
            || self.fixed.is_some()
            || self.closing_profile.is_some()
            || self.folder_open.is_some()
            || entry.format != DocumentFormat::Epub
            || crate::epub_members::is_folder_book(&entry.path)
            || self.library_viewport != ReadingViewport::PORTRAIT
        {
            return None;
        }
        let folder = self.resume_folder()?;
        with_storage(|| {
            let id = self.library.identify(entry)?;
            let state = self.library.state(id).ok_or_else(missing)?;
            let position = state.position.as_ref().ok_or_else(missing)?;
            let key = self
                .page_key(id, entry, position, state)
                .ok_or_else(missing)?;
            if fs::read_to_string(key_path(&folder, id))?.trim() != key {
                return Err(missing());
            }
            read_png(&fs::read(png_path(&folder, id))?)
        })
        .ok()
    }

    fn active_key(&self, active: &ActiveBook) -> Option<String> {
        let state = self.library.state(active.id)?;
        self.page_key(active.id, &active.entry, &position(&active.reading), state)
    }

    /// Every input that shapes the saved page, hashed. Both the capture and
    /// the next open compute it the same way.
    fn page_key(
        &self,
        id: u64,
        entry: &LibraryBook,
        position: &ReadingPosition,
        state: &crate::library::BookState,
    ) -> Option<String> {
        let preferences = &state.preferences;
        let path = self.library.absolute_path(&entry.path).ok()?;
        let metadata = fs::metadata(&path).ok()?;
        let modified = metadata
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let rotation = self.system_theme.as_ref().map(|theme| theme.rotation());
        // Opening a book adjusts when metadata is written; that is not drawn.
        let mut controls = serde_json::to_value(self.controls).ok()?;
        controls.as_object_mut()?.remove("metadata_save");
        let description = format!(
            "{}\n{id}\n{}\n{} {modified}\n{}\n{}\n{}\n{controls}\n{:?}\n{}\n{}\n{:?}\n{:?}",
            env!("CARGO_PKG_VERSION"),
            path.display(),
            metadata.len(),
            serde_json::to_string(position).ok()?,
            serde_json::to_string(preferences).ok()?,
            // Marks are drawn on the page: a highlight or bookmark made after the
            // capture must not be hidden by an older picture.
            serde_json::to_string(&(&state.highlights, &state.bookmarks)).ok()?,
            self.device_reading_settings(),
            self.top_header_for_book(id),
            self.screen_dark(),
            rotation,
            self.fonts,
        );
        let digest = ring::digest::digest(&ring::digest::SHA256, description.as_bytes());
        Some(
            digest
                .as_ref()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }

    /// The theme the app kit draws in (it inverts everything but pictures).
    fn screen_dark(&self) -> bool {
        match self.preferred_dark_mode() {
            Some(dark) => dark,
            None => self.system_theme.as_ref().is_some_and(|theme| theme.dark()),
        }
    }

    /// The kit draws its interface with the launcher's Noto Sans pair, which
    /// Reader also loads first.
    fn interface_fonts(&self) -> Option<Vec<String>> {
        let find = |name: &str| {
            self.fonts
                .iter()
                .find(|path| path.file_name().is_some_and(|file| file == name))
                .map(|path| path.display().to_string())
        };
        Some(vec![find("NotoSans-Regular.ttf")?, find("NotoSans-Bold.ttf")?])
    }

    fn resume_folder(&self) -> Option<PathBuf> {
        Some(self.controls_path.parent()?.join(FOLDER))
    }
}

/// Draw the saved page over the whole screen.
pub(super) fn draw_preview(canvas: &mut Canvas, image: &GrayImage) {
    canvas.picture(
        Rect::new(0, 0, image.width as i32, image.height as i32),
        image.clone(),
    );
}

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "no saved page")
}

fn key_path(folder: &Path, id: u64) -> PathBuf {
    folder.join(format!("{id:016x}.key"))
}

fn png_path(folder: &Path, id: u64) -> PathBuf {
    folder.join(format!("{id:016x}.png"))
}

fn remove(folder: &Path, id: u64) -> io::Result<()> {
    for path in [key_path(folder, id), png_path(folder, id)] {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn write(folder: &Path, captured: &Captured) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    // The key goes first and comes back last, so a torn write is never shown.
    remove(folder, captured.id)?;
    let png = encode_png(&captured.pixels)?;
    replace(&png_path(folder, captured.id), &png)?;
    replace(&key_path(folder, captured.id), captured.key.as_bytes())?;
    prune(folder)
}

fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let partial = path.with_extension("partial");
    fs::write(&partial, bytes)?;
    fs::rename(&partial, path)
}

/// Keep the most recently written pictures only.
fn prune(folder: &Path) -> io::Result<()> {
    let mut keys: Vec<_> = fs::read_dir(folder)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            (path.extension()? == "key").then_some(())?;
            Some((entry.metadata().ok()?.modified().ok()?, path))
        })
        .collect();
    if keys.len() <= KEEP {
        return Ok(());
    }
    keys.sort();
    for (_, key) in &keys[..keys.len() - KEEP] {
        fs::remove_file(key)?;
        match fs::remove_file(key.with_extension("png")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn encode_png(pixels: &[u8]) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer.write_image_data(pixels).map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)?;
    Ok(bytes)
}

fn read_png(bytes: &[u8]) -> io::Result<GrayImage> {
    let decoder = png::Decoder::new(io::Cursor::new(bytes));
    let mut reader = decoder.read_info().map_err(io::Error::other)?;
    let info = reader.info();
    if info.width != WIDTH
        || info.height != HEIGHT
        || info.color_type != png::ColorType::Grayscale
        || info.bit_depth != png::BitDepth::Eight
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the saved page has another format",
        ));
    }
    let mut pixels = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut pixels).map_err(io::Error::other)?;
    pixels.truncate((WIDTH * HEIGHT) as usize);
    Ok(GrayImage {
        width: WIDTH,
        height: HEIGHT,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ReaderRuntime;
    use crate::app::tests::Fixture;
    use primitive_ui::Input;

    fn fonts() -> Vec<PathBuf> {
        vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ]
    }

    fn screen(runtime: &ReaderRuntime) -> Vec<u8> {
        let paths: Vec<_> = fonts().iter().map(|p| p.display().to_string()).collect();
        let mut canvas = Canvas::new(WIDTH, HEIGHT, &paths).unwrap();
        canvas.begin();
        runtime.draw(&mut canvas);
        canvas.finish(false)
    }

    fn relaunch(fixture: &Fixture) -> ReaderRuntime {
        ReaderRuntime(Reader::open(&fixture.root, &fixture.state, fonts()).unwrap())
    }

    /// A page turn finishes on the reading's own deadline. On a loaded machine
    /// the input can already draw the turn, and the deadline left is then only
    /// the prefetch of the next page, whose tick draws nothing.
    fn turn(runtime: &mut ReaderRuntime) {
        let input = runtime.input(Input::PageForward);
        if let Some(due) = runtime.0.active.as_ref().and_then(|a| a.reading.deadline()) {
            // Call the reader directly: on a loaded machine the runtime may
            // spend this tick on a due capture and finish the turn next time.
            let ticked = runtime.0.tick(due + Duration::from_millis(1));
            assert!(
                input != Change::None || ticked != Change::None,
                "the turn drew nothing"
            );
            runtime.0.note_reading_activity(Instant::now());
        }
    }

    fn open_long_book(fixture: &Fixture, runtime: &mut ReaderRuntime) {
        let book = fixture.root.join("Long chapter.epub");
        fs::copy(crate::test_fixture("long-chapter.epub"), &book).unwrap();
        runtime.0.open_path(&book).unwrap();
        turn(runtime);
        assert_eq!(runtime.0.screen, Screen::Book);
        assert!(runtime.0.active.as_ref().unwrap().reading.page > 0);
    }

    fn continue_reading(runtime: &mut ReaderRuntime) {
        let state = runtime.0.library.recently_read().next().unwrap();
        let entry = runtime.0.library.locate(state).unwrap();
        runtime.0.open_book(entry).unwrap();
    }

    #[test]
    fn a_reopened_book_shows_its_saved_page_until_the_layout_is_ready() {
        let fixture = Fixture::new();
        let mut runtime = relaunch(&fixture);
        open_long_book(&fixture, &mut runtime);
        let page = runtime.0.active.as_ref().unwrap().reading.page;
        assert!(runtime.0.resume_page.captured.is_none());
        assert!(runtime.0.poll_resume_capture(Instant::now() + CAPTURE_AFTER));
        assert!(runtime.0.resume_page.captured.is_some());
        let left = screen(&runtime);
        runtime.save().unwrap();
        drop(runtime);

        let mut runtime = relaunch(&fixture);
        continue_reading(&mut runtime);
        // The book is not laid out yet; the saved page covers the library.
        assert!(runtime.0.active.is_none());
        assert!(runtime.0.resume_page.preview().is_some());
        assert_eq!(screen(&runtime), left);
        assert_eq!(runtime.tick(Instant::now()), Change::Partial);
        assert!(runtime.0.resume_page.preview().is_none());
        assert_eq!(runtime.0.screen, Screen::Book);
        assert_eq!(runtime.0.active.as_ref().unwrap().reading.page, page);
        assert_eq!(screen(&runtime), left);
    }

    #[test]
    fn a_changed_layout_or_another_page_is_not_shown_from_the_saved_page() {
        let fixture = Fixture::new();
        let mut runtime = relaunch(&fixture);
        open_long_book(&fixture, &mut runtime);
        assert!(runtime.0.poll_resume_capture(Instant::now() + CAPTURE_AFTER));
        // A later turn without a new capture: the saved picture is stale and removed.
        turn(&mut runtime);
        runtime.save().unwrap();
        let folder = runtime.0.resume_folder().unwrap();
        let id = runtime.0.active.as_ref().unwrap().id;
        assert!(!key_path(&folder, id).exists());
        assert!(runtime.0.poll_resume_capture(Instant::now() + CAPTURE_AFTER));
        runtime.save().unwrap();
        assert!(key_path(&folder, id).exists());
        drop(runtime);

        let mut runtime = relaunch(&fixture);
        runtime.0.controls.footer_item_bold = !runtime.0.controls.footer_item_bold;
        continue_reading(&mut runtime);
        assert!(runtime.0.resume_page.preview().is_none());
        assert_eq!(runtime.0.screen, Screen::Book);
    }

    #[test]
    fn a_highlight_made_after_the_capture_is_not_hidden_by_the_old_picture() {
        let fixture = Fixture::new();
        let mut runtime = relaunch(&fixture);
        open_long_book(&fixture, &mut runtime);
        assert!(runtime.0.poll_resume_capture(Instant::now() + CAPTURE_AFTER));
        // The reader highlights a passage on this page and closes without waiting.
        let selection = {
            let reading = &runtime.0.active.as_ref().unwrap().reading;
            let start = reading.probe.anchor_in(reading.probe.page_range(reading.page)).unwrap();
            let mut end = start.clone();
            end.offset += 6;
            reading.probe.select_range(&start, &end).unwrap()
        };
        runtime.0.selection = Some(selection);
        runtime.0.save_highlight(None).unwrap();
        runtime.save().unwrap();
        drop(runtime);

        let mut runtime = relaunch(&fixture);
        continue_reading(&mut runtime);
        assert!(runtime.0.resume_page.preview().is_none());
        assert_eq!(runtime.0.screen, Screen::Book);
    }

    #[test]
    fn input_during_the_saved_page_acts_on_the_real_page() {
        let fixture = Fixture::new();
        let mut runtime = relaunch(&fixture);
        open_long_book(&fixture, &mut runtime);
        assert!(runtime.0.poll_resume_capture(Instant::now() + CAPTURE_AFTER));
        let page = runtime.0.active.as_ref().unwrap().reading.page;
        runtime.save().unwrap();
        drop(runtime);

        let mut runtime = relaunch(&fixture);
        continue_reading(&mut runtime);
        assert!(runtime.0.resume_page.preview().is_some());
        turn(&mut runtime);
        assert!(runtime.0.resume_page.preview().is_none());
        assert_eq!(runtime.0.active.as_ref().unwrap().reading.page, page + 1);
    }

    #[test]
    fn saved_page_round_trips_through_png() {
        let pixels: Vec<u8> = (0..WIDTH * HEIGHT).map(|index| (index % 251) as u8).collect();
        let image = read_png(&encode_png(&pixels).unwrap()).unwrap();
        assert_eq!((image.width, image.height), (WIDTH, HEIGHT));
        assert_eq!(image.pixels, pixels);
    }

    #[test]
    fn a_torn_write_leaves_no_key_and_pruning_keeps_the_newest() {
        let nonce = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("reader-resume-page-{}-{nonce}", std::process::id()));
        let pixels = vec![255; (WIDTH * HEIGHT) as usize];
        for id in 0..(KEEP as u64 + 2) {
            write(
                &folder,
                &Captured {
                    id,
                    key: format!("key-{id}"),
                    pixels: pixels.clone(),
                },
            )
            .unwrap();
            // Distinct modification times order the pruning.
            std::thread::sleep(Duration::from_millis(5));
        }
        let keys = fs::read_dir(&folder)
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "key")
            })
            .count();
        assert_eq!(keys, KEEP);
        assert!(!key_path(&folder, 0).exists() && !png_path(&folder, 0).exists());
        assert_eq!(
            fs::read_to_string(key_path(&folder, KEEP as u64 + 1)).unwrap(),
            format!("key-{}", KEEP as u64 + 1)
        );
        remove(&folder, 3).unwrap();
        assert!(!key_path(&folder, 3).exists() && !png_path(&folder, 3).exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
