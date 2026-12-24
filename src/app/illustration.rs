//! Inspect a source image independently of the book's page and reading controls.
use super::{CAPTION, Canvas, Change, Input, Reader, Result, Screen, bookmark_browser};
use crate::{epub::Book, fixed_session::FixedReading};
use primitive_app::with_storage;
use primitive_ui::Rect;
use std::io;

impl Reader {
    pub(super) fn open_illustration_view(&mut self, mut view: FixedReading) -> Result<()> {
        let target = self.reading_viewport();
        if view.viewport() != target {
            let prepared = view.prepare_viewport(target)?;
            view.commit_viewport(prepared)?;
        }
        // KOReader's "Auto-rotate for best fit": turn a picture whose shape
        // does not match the screen's.
        if self.controls.image_auto_rotate
            && let Ok((width, height)) = view.annotation_page_size(0)
        {
            let (screen_width, screen_height) = target.dimensions();
            if (width > height) != (screen_width > screen_height) && width != height {
                view.rotate()?;
            }
        }
        self.show(Screen::Illustration);
        self.illustration = Some(view);
        Ok(())
    }

    pub(super) fn view_cover(&mut self) -> Result<()> {
        let details = self.book_details.as_ref().ok_or("Choose a book first")?;
        let id = details.id;
        let entry = details.entry.clone();
        let custom_cover = self
            .library
            .custom_cover_path(id)
            .map(|path| path.to_path_buf());
        if let Some(path) = custom_cover {
            let image = with_storage(|| {
                let path = self.library.absolute_path(&path)?;
                crate::comic::ImagePage::open(&path).map_err(io::Error::other)
            })?;
            return self.open_illustration_view(FixedReading::inspect_image(image)?);
        }
        let image = with_storage(|| {
            if self.library.identify(&entry)? != id {
                return Err(io::Error::other(
                    "The publication changed. Reopen its book details.",
                ));
            }
            let path = self.library.absolute_path(&entry.path)?;
            let mut book = Book::open(&path).map_err(io::Error::other)?;
            let cover = book
                .cover()
                .cloned()
                .ok_or_else(|| io::Error::other("The book has no supported cover"))?;
            let (_, bytes) = book
                .read_cover()
                .map_err(io::Error::other)?
                .ok_or_else(|| io::Error::other("The book has no supported cover"))?;
            if cover.kind == crate::epub::CoverKind::Svg {
                return crate::svg_image::original_package_image(&mut book, &cover.path, &bytes)
                    .map_err(io::Error::other);
            }
            crate::parley_layout::original_illustration_named(&bytes, &cover.path)
                .map_err(io::Error::other)
        })?;
        self.open_illustration_view(FixedReading::inspect_image(image)?)
    }

    pub(super) fn inspect_illustration(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(book) = &self.active else {
            return Ok(false);
        };
        let Some(path) = book.reading.illustration_at(x, y) else {
            return Ok(false);
        };
        let image = book.reading.open_illustration(path)?;
        self.open_illustration_view(FixedReading::inspect_image(image)?)?;
        Ok(true)
    }

    pub(super) fn draw_illustration(&self, canvas: &mut Canvas) -> bool {
        let Some(illustration) = &self.illustration else {
            return false;
        };
        let title = if self.book_details.is_some() {
            "Book cover"
        } else if self.fixed.is_some() {
            "Comic panel"
        } else {
            "Illustration"
        };
        let notice = self.notice.as_deref().unwrap_or(title);
        let mut paint = self.page_paint();
        if self.book_details.is_none()
            && self
                .active
                .as_ref()
                .is_some_and(|active| !active.reading.config.settings.invert_night_images)
        {
            paint.inverted = false;
        }
        let rotate = rotate_button(illustration);
        let status = illustration
            .viewport()
            .caption(rotate.x.saturating_sub(60), 28);
        illustration.draw_with_footer(
            canvas,
            Some(notice),
            &[],
            &[],
            paint,
            false,
            status,
            CAPTION,
            false,
        );
        // KOReader's image viewer turns a picture a quarter at a time.
        let pressed = canvas.control_pressed(rotate, false);
        canvas.button(rotate, "Rotate", pressed, false);
        true
    }

    pub(super) fn illustration_input(&mut self, input: Input) -> Change {
        let Some(view) = &mut self.illustration else {
            return Change::None;
        };
        if matches!(input, Input::Tap(x, y) if view.viewport().done().contains(x, y)) {
            let destination = match &self.book_details {
                Some(details)
                    if details.back == Screen::BookmarkBrowser(bookmark_browser::Page::Book) =>
                {
                    details.back
                }
                Some(_) => Screen::BookDetails,
                None => self.surface_screen(),
            };
            self.show(destination);
            return Change::Partial;
        }
        let (smaller, larger) = view.zoom_buttons();
        let rotate = rotate_button(view);
        if let Input::LongTap(x, y) = input
            && rotate.contains(x, y)
        {
            // A hold on Rotate switches auto-rotate for best fit.
            let controls = crate::reading_controls::ReadingControls {
                image_auto_rotate: !self.controls.image_auto_rotate,
                ..self.controls
            };
            return match self.activate(super::Action::SetReadingControls(controls)) {
                Ok(()) => {
                    self.notice = Some(
                        if controls.image_auto_rotate {
                            "Auto-rotate for best fit: on"
                        } else {
                            "Auto-rotate for best fit: off"
                        }
                        .into(),
                    );
                    Change::Partial
                }
                Err(error) => self.report(error),
            };
        }
        let Some(view) = &mut self.illustration else {
            return Change::None;
        };
        let result = match input {
            Input::Tap(x, y) if rotate.contains(x, y) => view.rotate().map(|()| true),
            Input::Tap(x, y) if smaller.contains(x, y) => view.zoom_inspection(-1),
            Input::Tap(x, y) if larger.contains(x, y) => view.zoom_inspection(1),
            _ => view.input(input),
        };
        match result {
            Ok(true) => Change::Partial,
            Ok(false) => Change::None,
            Err(error) => self.report(error),
        }
    }
}

/// The Rotate button, left of the zoom buttons.
pub(super) fn rotate_button(view: &FixedReading) -> Rect {
    let (smaller, _) = view.zoom_buttons();
    let width = smaller.w + 60;
    Rect::new(smaller.x - 16 - width, smaller.y, width, smaller.h)
}

#[cfg(test)]
mod tests;
