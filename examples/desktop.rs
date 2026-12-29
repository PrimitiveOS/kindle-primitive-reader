use std::fs;
use std::path::{Path, PathBuf};

use primitive_app::{App, HEIGHT, WIDTH, frame, write_png};
#[cfg(feature = "multi-touch")]
use primitive_ui::MultiTouch;
use primitive_ui::{Canvas, Input};
use reader::Result;
use reader::app::Reader;

fn main() -> Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--lookup-worker")) {
        return reader::online_lookup::worker();
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--wiki-images-worker")) {
        return reader::online_lookup::image_worker();
    }
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let usage = "Usage: desktop <books directory> <book filename> <output directory> <Noto Sans font> [fallback fonts...]";
    let documents = args.next().ok_or(usage)?;
    let book = args.next().ok_or(usage)?;
    let output = args.next().ok_or(usage)?;
    let fonts: Vec<_> = args.collect();
    let canvas_fonts = fonts
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    fs::create_dir_all(&output)?;
    let mut app = Reader::open(&documents, &output.join("preview-state.json"), fonts)?;
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &canvas_fonts)?;
    write_png(
        &output.join("library.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, false),
    )?;
    app.open_path(&book)?;
    write_png(
        &output.join("book.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, false),
    )?;
    write_png(
        &output.join("book-dark.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, true),
    )?;
    // READER_DESKTOP_PAGES=n also saves the next n pages (book-02.png ...) for
    // comparison with captures of the pinned KOReader runtime.
    let pages: usize = std::env::var("READER_DESKTOP_PAGES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if pages > 0 {
        for page in 2..=pages + 1 {
            app.input(Input::PageForward);
            // A turn into the next chapter finishes on later ticks, when the
            // worker's layout arrives.
            let until = std::time::Instant::now() + std::time::Duration::from_millis(1500);
            while std::time::Instant::now() < until {
                app.tick(std::time::Instant::now());
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            write_png(
                &output.join(format!("book-{page:02}.png")),
                WIDTH,
                HEIGHT,
                &frame(&app, &mut canvas, false),
            )?;
        }
        app.open_path(&book)?;
    }
    app.input(Input::Tap(WIDTH as f32 / 2.0, 28.0));
    write_png(
        &output.join("reading-controls.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, false),
    )?;
    app.input(Input::Tap(112.0, HEIGHT as f32 - 45.0));
    write_png(
        &output.join("contents.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, false),
    )?;
    app.open_path(&book)?;
    app.swipe(
        Input::Swipe {
            dx: 0.0,
            dy: 280.0,
            start_y: 28.0,
        },
        45.0,
    );
    write_png(
        &output.join("navigation.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, false),
    )?;
    write_png(
        &output.join("navigation-dark.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, true),
    )?;
    app.swipe(
        Input::Swipe {
            dx: 0.0,
            dy: -280.0,
            start_y: HEIGHT as f32 - 28.0,
        },
        WIDTH as f32 / 2.0,
    );
    write_png(
        &output.join("page-settings.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, false),
    )?;
    app.open_path(&book)?;
    app.input(Input::Tap(WIDTH as f32 / 2.0, 30.0));
    // The standalone simulator has light and warmth on its first row.
    app.input(Input::Tap(530.0, 148.0)); // Settings.
    app.input(Input::Tap(1060.0, 460.0)); // Gestures & buttons.
    app.input(Input::Tap(180.0, 380.0)); // Reading gestures.
    write_png(
        &output.join("reading-gestures.png"),
        WIDTH,
        HEIGHT,
        &frame(&app, &mut canvas, false),
    )?;
    app.open_path(&book)?;
    #[cfg(feature = "multi-touch")]
    {
        app.multi_touch(MultiTouch::TwoFingerSwipe {
            dx: 180.0,
            dy: 0.0,
            start_x: 300.0,
            start_y: 400.0,
        });
        write_png(
            &output.join("multi-touch-contents.png"),
            WIDTH,
            HEIGHT,
            &frame(&app, &mut canvas, false),
        )?;
    }
    capture_footer(&mut app, &mut canvas, &book, &output)?;
    Ok(())
}

fn capture_footer(app: &mut Reader, canvas: &mut Canvas, book: &Path, output: &Path) -> Result<()> {
    app.open_path(book)?;
    let tap = Input::Tap(200.0, HEIGHT as f32 - 36.0);
    for name in ["footer-progress", "footer-chapter"] {
        app.input(tap);
        write_png(
            &output.join(format!("{name}.png")),
            WIDTH,
            HEIGHT,
            &frame(app, canvas, false),
        )?;
    }
    // Complete the cycle so a repeated capture retains the same starting indicator.
    for _ in 0..3 {
        app.input(tap);
    }
    Ok(())
}
