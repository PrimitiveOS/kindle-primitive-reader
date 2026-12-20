//! Compose the horizontal Parley policies measured against KOReader's four modes.
use serde::{Deserialize, Serialize};

use crate::{
    BlockMarginMode, BlockWidthMode, EmptyBreakMode, FitContentMode, FloatMode, InlineBlockMode,
    Settings,
};

/// Selects the supported publisher geometry for a horizontal Parley layout.
///
/// Each choice combines policies from the pinned KOReader rendering masks.
/// The available policies handle bounded cases of each mechanism. A choice
/// leaves independent settings, such as publisher styles and page footnotes,
/// under the caller's control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PublisherRenderMode {
    /// Reader’s established layout when no publisher mode is selected.
    #[default]
    Reader,
    Legacy,
    Flat,
    Book,
    Web,
}

impl PublisherRenderMode {
    #[cfg(feature = "kindle")]
    pub(crate) const CHOICES: [Self; 5] = [
        Self::Reader,
        Self::Legacy,
        Self::Flat,
        Self::Book,
        Self::Web,
    ];

    #[cfg(feature = "kindle")]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Reader => "Reader",
            Self::Legacy => "Legacy",
            Self::Flat => "Flat",
            Self::Book => "Book",
            Self::Web => "Web",
        }
    }

    #[cfg(feature = "kindle")]
    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Reader => "Reader’s established layout",
            Self::Legacy => "Separate margins and empty breaks",
            Self::Flat => "Joined margins and inline boxes",
            Self::Book => "Float wrapping and text-sized boxes",
            Self::Web => "Publisher sizes and signed margins",
        }
    }

    /// Applies the selected layout policy to preview or reflow settings.
    pub fn apply(self, settings: Settings) -> Settings {
        let active = self != Self::Reader;
        let enhanced = active && self != Self::Legacy;
        let web = self == Self::Web;
        Settings {
            publisher_render_mode: active.then_some(self),
            block_margins: match self {
                Self::Reader => BlockMarginMode::Ignore,
                Self::Legacy => BlockMarginMode::Separate,
                Self::Flat | Self::Book => BlockMarginMode::Collapse,
                Self::Web => BlockMarginMode::CollapseNegative,
            },
            preserve_forced_page_margins: enhanced,
            // The observed regular body widths need Web. Book's measurable
            // intrinsic widths are handled separately by FitContentMode.
            // Reader's own layout keeps a box's declared width with auto
            // margins (right-set epigraphs, centred poems and letters), as
            // KOReader does; it follows the owner's 2026-12-19 indent decision.
            block_width: if web || self == Self::Reader {
                BlockWidthMode::PublisherWithConstraints
            } else {
                BlockWidthMode::Ignore
            },
            // CSS table roles are document structure, so retain the bounded
            // grid repair in every mode, including Reader and Legacy.
            repair_css_tables: true,
            // Reader's own layout draws inline-blocks (badges, boxed labels)
            // as KOReader's default (Web) layout does; flattened, their text
            // ran together without the borders and margins between them.
            inline_block_mode: match self {
                Self::Legacy => InlineBlockMode::Ignore,
                Self::Flat => InlineBlockMode::Flat,
                Self::Reader | Self::Book | Self::Web => InlineBlockMode::BoxSizing,
            },
            // Reader's own layout sizes `width: fit-content` boxes (centred
            // notes and labels) as KOReader does, without the web heights.
            fit_content: match self {
                Self::Legacy | Self::Flat => FitContentMode::Ignore,
                Self::Reader | Self::Book => FitContentMode::Book,
                Self::Web => FitContentMode::Web,
            },
            // Owner decision 2026-12-19: Reader's own layout keeps the book's
            // left/right indents (stanzas, quotes, asides) as KOReader does,
            // while keeping Reader's own vertical spacing.
            publisher_horizontal_margins: true,
            publisher_signed_horizontal_margins: web,
            publisher_block_height: web,
            // Owner decision 2026-12-18: Reader's own layout floats publisher
            // floats as KOReader's default (Web) layout does, keeping a
            // float's declared height.
            float_mode: match self {
                Self::Legacy | Self::Flat => FloatMode::Ignore,
                Self::Book => FloatMode::ContentHeight,
                Self::Reader | Self::Web => FloatMode::PublisherHeight,
            },
            empty_break_mode: match self {
                Self::Reader => EmptyBreakMode::Current,
                Self::Legacy => EmptyBreakMode::PreserveStructure,
                Self::Flat | Self::Book => EmptyBreakMode::Coalesce,
                Self::Web => EmptyBreakMode::PreserveSized,
            },
            empty_break_geometry: active,
            relax_oversized_publisher_keeps: active,
            prefer_publisher_opening_breaks: enhanced,
            ..settings
        }
    }
}

#[cfg(test)]
mod tests;
