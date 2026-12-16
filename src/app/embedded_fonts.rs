//! Keep the document font resource switch independent of publisher CSS and family overrides.
use super::{ActiveBook, Reader};
use crate::{book_style::BookStyle, epub::Book};
use primitive_app::with_storage;
use std::io;

mod report;
pub(super) use report::Inspection;

#[derive(Clone, Copy)]
pub(super) enum Availability {
    FoundAt(Option<crate::book_style::MediaContext>),
    MissingAt {
        chapter: usize,
        media_context: Option<crate::book_style::MediaContext>,
    },
}

impl Availability {
    fn found_at(self, media_context: Option<crate::book_style::MediaContext>) -> bool {
        matches!(self, Self::FoundAt(previous) if previous == media_context)
    }

    fn missing_at(
        self,
        chapter: usize,
        media_context: Option<crate::book_style::MediaContext>,
    ) -> bool {
        matches!(
            self,
            Self::MissingAt {
                chapter: previous_chapter,
                media_context: previous_context,
            } if previous_chapter == chapter && previous_context == media_context
        )
    }
}

impl ActiveBook {
    pub(super) fn has_embedded_fonts(
        &self,
        media_context: Option<crate::book_style::MediaContext>,
    ) -> bool {
        !self.reading.probe.embedded_font_usage.is_empty()
            || self
                .embedded_font_inventory
                .is_some_and(|availability| availability.found_at(media_context))
    }
}

impl Reader {
    pub(super) fn prepare_embedded_font_inventory(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        if !active.reading.config.settings.publisher_styles {
            return;
        }
        let media_context = Some(crate::book_style::MediaContext::from_settings(
            active.reading.config.settings,
        ));
        if active.has_embedded_fonts(media_context) {
            active.embedded_font_inventory = Some(Availability::FoundAt(media_context));
            return;
        }
        let chapter = active.reading.chapter;
        if active
            .embedded_font_inventory
            .is_some_and(|availability| availability.missing_at(chapter, media_context))
        {
            return;
        }
        // The chapter-only check follows a "missing" result into new chapters. With no
        // result yet, or fonts found at another page geometry (after a rotation), scan
        // the whole publication again.
        let initial_check = !matches!(
            active.embedded_font_inventory,
            Some(Availability::MissingAt { .. })
        );
        if let Ok(available) = with_storage(|| {
            let mut book = active
                .reading
                .config
                .open_book()
                .map_err(|error| io::Error::other(error.to_string()))?;
            Ok(if initial_check {
                BookStyle::publication_has_embedded_fonts(&mut book, chapter, media_context)
            } else {
                BookStyle::chapter_has_embedded_fonts(&mut book, chapter, media_context)
            })
        }) {
            active.embedded_font_inventory = Some(if available {
                Availability::FoundAt(media_context)
            } else {
                Availability::MissingAt {
                    chapter,
                    media_context,
                }
            });
        }
    }
}

#[cfg(test)]
mod tests;
