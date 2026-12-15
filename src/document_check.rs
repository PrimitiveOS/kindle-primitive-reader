//! Exercise the normal opener, first frame, page button and durable state without modifying a book.
use crate::{
    Result,
    app::Reader,
    library::{BrowseKind, DocumentFormat, Library},
};
use primitive_app::{App, HEIGHT, WIDTH, frame};
use primitive_ui::{Canvas, Input};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn select_in_picker(app: &mut Reader, library: &Library, relative: &Path) -> Result<()> {
    // The fresh validation profile has no "Continue reading" row. Drive the same ten-row
    // library and physical page-key handlers that a user follows from Launcher.
    let mut folder = PathBuf::new();
    for component in relative.components() {
        let listing = library.browse(&folder)?;
        folder.push(component);
        let (index, entry) = listing
            .entries
            .iter()
            .enumerate()
            .find(|(_, e)| e.path == folder)
            .ok_or("Document or directory is missing from Reader's picker")?;
        if matches!(entry.kind, BrowseKind::KindleProtected { .. }) {
            return Err("Protected Kindle book: open in Kindle Library".into());
        }
        if let BrowseKind::Unavailable { too_large, .. } = entry.kind {
            return Err(if too_large {
                "Picker reports this file exceeds its format limit"
            } else if entry
                .path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("kfx"))
            {
                "KFX: open in Kindle Library"
            } else {
                "Picker reports an unsupported format"
            }
            .into());
        }
        for _ in 0..index / 10 {
            app.input(Input::PageForward);
        }
        app.input(Input::Tap(410.0, (364 + 116 * (index % 10)) as f32));
    }
    Ok(())
}

mod css_coverage;
pub(crate) mod spine;
use spine::verify_spine;

/// Exercise the regular UI in a new scratch profile. The Kindle's framebuffer,
/// original document and saved reading data are never used for test output.
pub fn verify(
    root: &Path,
    path: &Path,
    scratch: &Path,
    fonts: Vec<PathBuf>,
    picker: bool,
) -> Result<()> {
    fs::create_dir(scratch)?;
    let state = scratch.join("library.json");
    let paths: Vec<_> = fonts.iter().map(|p| p.display().to_string()).collect();
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &paths)?;
    let start = Instant::now();
    let mut app = Reader::open(root, &state, fonts.clone())?;
    if picker {
        let library = Library::open(root, &state)?;
        select_in_picker(&mut app, &library, path.strip_prefix(root).unwrap_or(path))?;
    } else {
        app.open_path(path)?;
    }
    let pixels = frame(&app, &mut canvas, false);
    if let Some(destination) = env::var_os("READER_VERIFY_FRAME") {
        primitive_app::write_png(Path::new(&destination), WIDTH, HEIGHT, &pixels)?;
    }
    let first_ms = start.elapsed().as_millis();
    let ink = pixels.iter().filter(|&&gray| gray < 128).count();
    app.input(Input::PageForward);
    app.tick(Instant::now() + Duration::from_secs(2));
    // A last-page turn may display the optional end-of-document prompt. It is
    // transient UI, so dismiss it through Back before comparing durable content.
    let end_prompt_dismissed = app.dismiss_end_prompt();
    let second = frame(&app, &mut canvas, false);
    let changed = pixels.iter().zip(&second).any(|(a, b)| a != b);
    app.save()?;
    let index = Library::open(root, &state)?;
    let selected = index.resolve(path)?;
    let entry = index
        .publication_for_chapter(&selected)
        .map(|(publication, _, _)| publication)
        .unwrap_or(selected);
    let located = index
        .state(index.identify(&entry)?)
        .and_then(|book| book.position.as_ref());
    if located.is_none() {
        // Report the underlying opener's diagnostic if the picker showed an inline error.
        if picker {
            app.open_path(path)?;
        }
        return Err("Reader did not enter a document (a password prompt may be open)".into());
    }
    let position = located.cloned();
    drop(app);
    // Restart from the persisted user-facing Continue reading action. An ephemeral
    // first-frame success would otherwise mask resume failures in large documents.
    let mut resumed = Reader::open(root, &state, fonts.clone())?;
    resumed.input(Input::Tap(410.0, 364.0));
    let resumed_frame = frame(&resumed, &mut canvas, false);
    let same_page_pixels = second
        .chunks_exact(WIDTH as usize)
        .zip(resumed_frame.chunks_exact(WIDTH as usize))
        .skip(180)
        .take(HEIGHT as usize - 400)
        .all(|(left, right)| left == right);
    if !same_page_pixels {
        return Err("Continue reading did not restore the same page image".into());
    }
    resumed.save()?;
    let saved = Library::open(root, &state)?;
    if saved
        .state(saved.identify(&entry)?)
        .and_then(|s| s.position.as_ref())
        != position.as_ref()
    {
        return Err("Continue reading changed the saved position".into());
    }
    // A fresh book can have application defaults that differ from Settings::default.
    // Keep the resumed session's immutable fonts/styles/rules and geometry inputs.
    let spine_config = resumed.verification_book_config();
    // Slice (b): contents entries and internal links land on their targets and Back returns.
    let navigation = if env::var_os("READER_VERIFY_NAVIGATION").is_some()
        && matches!(entry.format, DocumentFormat::Epub)
    {
        resumed.open_path(path)?;
        Some(resumed.verify_navigation(400)?)
    } else {
        None
    };
    // Slice (d): book search finds words where they are printed and opens them.
    let search = if env::var_os("READER_VERIFY_SEARCH").is_some()
        && matches!(entry.format, DocumentFormat::Epub)
    {
        resumed.open_path(path)?;
        Some(resumed.verify_search()?)
    } else {
        None
    };
    // Slice (c): highlights keep their text across font, margin and reopen.
    let highlights = if env::var_os("READER_VERIFY_HIGHLIGHTS").is_some()
        && matches!(entry.format, DocumentFormat::Epub)
    {
        resumed.open_path(path)?;
        let original = resumed.reading_settings().ok_or("No open book")?;
        let saved = resumed.create_check_highlights()?;
        let mut failures = Vec::new();
        resumed.check_saved_highlights(&saved, "after saving", &mut failures);
        for change in [
            crate::app::highlight_check::LayoutChange::LargerFont,
            crate::app::highlight_check::LayoutChange::WiderMargins,
            crate::app::highlight_check::LayoutChange::Original,
        ] {
            resumed.relayout_for_check(change, original)?;
            resumed.check_saved_highlights(&saved, &format!("{change:?}"), &mut failures);
        }
        resumed.save()?;
        let mut reopened = Reader::open(root, &state, fonts.clone())?;
        reopened.open_path(path)?;
        reopened.check_saved_highlights(&saved, "after reopening", &mut failures);
        drop(reopened);
        Some(serde_json::json!({
            "saved": saved.len(),
            "cross_chapter": saved.iter().any(|s| s.start.chapter != s.end.chapter),
            "failure_count": failures.len(),
            "failures": failures.iter().take(12).collect::<Vec<_>>(),
        }))
    } else {
        None
    };
    drop(resumed);
    drop(canvas);
    drop(resumed_frame);
    drop(second);
    drop(pixels);
    let spine = match env::var("READER_VERIFY_SPINE") {
        Ok(mode) if matches!(entry.format, DocumentFormat::Epub | DocumentFormat::Mobi) => {
            Some(verify_spine(
                &saved.absolute_path(&entry.path)?,
                &fonts,
                &mode,
                spine_config.as_ref(),
            )?)
        }
        _ => None,
    };
    let peak_kib = fs::read_to_string("/proc/self/status").ok().and_then(|s| {
        s.lines().find_map(|line| {
            line.strip_prefix("VmHWM:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    });
    println!(
        "{}",
        serde_json::json!({"opened":true,"picker":picker,"first_frame_ms": first_ms, "first_frame_ink_pixels":ink, "next_frame_changed":changed, "end_prompt_dismissed":end_prompt_dismissed, "resumed":true, "peak_kib":peak_kib, "spine":spine, "navigation":navigation, "highlights":highlights, "search":search})
    );
    Ok(())
}
