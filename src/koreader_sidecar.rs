//! Read progress and bounded book summaries from KOReader's generated
//! `metadata.<format>.lua` tables.
//!
//! Field names and sampling behavior were verified against KOReader revision
//! 042d9b39d4835408121970229cc37624e4f794bc.
//! https://github.com/koreader/koreader/blob/042d9b39d4835408121970229cc37624e4f794bc/frontend/docsettings.lua
//! https://github.com/koreader/koreader/blob/042d9b39d4835408121970229cc37624e4f794bc/frontend/util.lua#L1084-L1111
//! https://github.com/koreader/koreader/blob/042d9b39d4835408121970229cc37624e4f794bc/frontend/apps/reader/modules/readerpaging.lua
//! https://github.com/koreader/koreader/blob/042d9b39d4835408121970229cc37624e4f794bc/frontend/apps/reader/modules/readerrolling.lua
//! https://www.lua.org/manual/5.1/manual.html#2.1

mod annotations;
#[cfg(feature = "kindle")]
pub(crate) mod custom_metadata;
#[cfg(feature = "kindle")]
pub(crate) mod exchange;
mod handmade;
mod reader_settings;
pub use annotations::{SidecarAnnotations, SidecarMark, parse_annotations};
pub use handmade::{HandmadeFlowPoint, HandmadeTocEntry};

use std::borrow::Cow;
use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};

pub const MAX_SIDECAR_BYTES: usize = 2 * 1024 * 1024;
const MAX_DEPTH: usize = 48;
const MAX_FIELDS: usize = 65_536;
const MAX_STRING_BYTES: usize = 512 * 1024;
const MAX_POINTER_BYTES: usize = 8192;
const MAX_LONG_LEVEL: usize = 16;
const SAMPLE_BYTES: usize = 1024;
const MAX_DOCUMENT_PROPERTY_BYTES: usize = 16 * 1024;

/// Convert a physical Reader margin to KOReader's short-edge-scaled logical units.
pub(crate) fn pixels_to_koreader_margin_units(pixels: u32, short_edge: u32) -> Option<u8> {
    if short_edge == 0 {
        return None;
    }
    let units = u64::from(pixels)
        .saturating_mul(600)
        .saturating_add(u64::from(short_edge) / 2)
        / u64::from(short_edge);
    (units <= 140).then_some(units as u8)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidecarProgress {
    /// KOReader stores the current fixed page starting at one.
    pub last_page: Option<u32>,
    pub doc_pages: Option<u32>,
    pub partial_md5_checksum: Option<[u8; 16]>,
    /// A normalized CREngine pointer from a reflowable book.
    pub last_xpointer: Option<String>,
    /// Newer KOReader versions also save an EPUB Canonical Fragment Identifier.
    pub last_epubcfi: Option<String>,
    pub cre_dom_version: Option<u32>,
    /// The progress fraction, including the legacy `last_percent` fallback.
    pub percent_finished: Option<f64>,
    /// A recognized retired KOReader stylesheet name from the per-book `css` key.
    pub legacy_base_stylesheet: Option<crate::BaseStylesheet>,
    /// User-maintained per-book rating and review from KOReader's `summary` table.
    pub summary: SidecarSummary,
    /// Cached descriptive properties from KOReader's `doc_props` table.
    /// These are offered for import only after the selected book fingerprint matches.
    pub document_properties: SidecarDocumentProperties,
    /// Literal handmade navigation records; never evaluated as Lua.
    pub handmade_toc: Option<Vec<HandmadeTocEntry>>,
    pub handmade_flow_points: Option<Vec<HandmadeFlowPoint>>,
    pub handmade_toc_enabled: Option<bool>,
    pub handmade_toc_edit_enabled: Option<bool>,
    pub handmade_flows_enabled: Option<bool>,
    pub handmade_flows_edit_enabled: Option<bool>,
    /// KOReader's per-book `disable_fuzzy_search` setting.
    pub disable_fuzzy_search: Option<bool>,
    /// KOReader remembers the last Wikipedia edition used for a book.
    pub wikipedia_language: Option<String>,
    /// Names are resolved against Reader's installed dictionaries before use.
    pub preferred_dictionary_names: Option<Vec<String>>,
    pub disabled_dictionary_names: Option<Vec<String>>,
    /// KOReader's fixed-page zoom target. `None` leaves the saved Reader view alone.
    pub zoom_mode: Option<SidecarZoomMode>,
    /// KOReader's manual/column/row magnification, stored as a bounded factor.
    pub kopt_zoom_factor: Option<f64>,
    pub zoom_overlap_h: Option<u8>,
    pub zoom_overlap_v: Option<u8>,
    /// KOReader's 0–7 fixed-page pan direction preset.
    pub zoom_direction: Option<u8>,
    /// A bounded subset of KOReader's book-specific typography controls.
    pub reading_text: SidecarReadingText,
}

/// Fixed-page zoom choices supported by KOReader's per-book settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidecarZoomMode {
    Page,
    PageWidth,
    PageHeight,
    Content,
    ContentWidth,
    ContentHeight,
    Columns,
    Rows,
    Manual,
}

impl SidecarZoomMode {
    pub(crate) fn from_name(value: &[u8]) -> Option<Self> {
        Some(match value {
            b"page" => Self::Page,
            b"pagewidth" => Self::PageWidth,
            b"pageheight" => Self::PageHeight,
            b"content" => Self::Content,
            b"contentwidth" => Self::ContentWidth,
            b"contentheight" => Self::ContentHeight,
            b"columns" => Self::Columns,
            b"rows" => Self::Rows,
            b"manual" => Self::Manual,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::PageWidth => "pagewidth",
            Self::PageHeight => "pageheight",
            Self::Content => "content",
            Self::ContentWidth => "contentwidth",
            Self::ContentHeight => "contentheight",
            Self::Columns => "columns",
            Self::Rows => "rows",
            Self::Manual => "manual",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidecarSummary {
    /// KOReader stores ratings from one to five; an absent value is not imported.
    pub rating: Option<u8>,
    /// KOReader's free-text `summary.note`, bounded to Reader's note limit.
    pub note: Option<String>,
    /// KOReader's `reading`, `abandoned`, or `complete` book status. `Unread`
    /// is encoded as `nil` so a copied sidecar can clear an older status.
    pub status: Option<crate::library::ReadingStatus>,
}

/// Reader-side values that can be exchanged as KOReader per-book settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SidecarReaderSettings {
    pub partial_md5_checksum: Option<[u8; 16]>,
    pub handmade_toc: Option<Vec<HandmadeTocEntry>>,
    pub handmade_flow_points: Option<Vec<HandmadeFlowPoint>>,
    pub cre_dom_version: Option<u32>,
    pub handmade_toc_enabled: Option<bool>,
    pub handmade_toc_edit_enabled: Option<bool>,
    pub handmade_flows_enabled: Option<bool>,
    pub handmade_flows_edit_enabled: Option<bool>,
    pub disable_fuzzy_search: Option<bool>,
    pub wikipedia_language: Option<String>,
    pub preferred_dictionary_names: Option<Vec<String>>,
    pub disabled_dictionary_names: Option<Vec<String>>,
    pub zoom_mode: Option<SidecarZoomMode>,
    pub kopt_zoom_factor: Option<f64>,
    pub zoom_overlap_h: Option<u8>,
    pub zoom_overlap_v: Option<u8>,
    pub zoom_direction: Option<u8>,
    /// KOReader stores these in the per-book `configurable` table.
    pub font_size: Option<f64>,
    pub line_spacing: Option<u16>,
    pub font_base_weight: Option<f64>,
    pub font_kerning: Option<crate::FontKerningMode>,
    pub font_hinting: Option<crate::FontHinting>,
    pub word_spacing: Option<crate::WordSpacePercent>,
    pub word_expansion: Option<u8>,
    pub cjk_width_scaling: Option<u8>,
    pub font_gamma: Option<u8>,
    pub publisher_styles: Option<bool>,
    pub embedded_fonts: Option<bool>,
    pub smooth_images: Option<bool>,
    pub invert_night_images: Option<bool>,
    /// `true` means KOReader continuous scroll; `false` means paged view.
    pub scroll: Option<bool>,
    pub visible_pages: Option<u8>,
    pub render_dpi: Option<u16>,
    pub publisher_render_mode: Option<crate::PublisherRenderMode>,
    /// KOReader's page margins are logical units scaled by the screen short edge.
    pub horizontal_margins: Option<[u8; 2]>,
    pub top_margin: Option<u8>,
    pub bottom_margin: Option<u8>,
    pub sync_vertical_margins: Option<bool>,
    /// KOReader `status_line` is encoded as 0 = enabled, 1 = disabled.
    pub top_status_header: Option<bool>,
    /// KOReader `txt_preformatted`: 0 enables layout detection, 1 keeps lines.
    pub txt_auto_detect_layout: Option<bool>,
    /// A recognized obsolete KOReader CSS choice retained for compatibility.
    pub legacy_base_stylesheet: Option<crate::BaseStylesheet>,
    /// KOReader's per-book `text_lang`; `Some(None)` explicitly follows the book language.
    pub text_lang: Option<Option<String>>,
    pub text_lang_embedded_langs: Option<bool>,
    pub hyphenation: Option<bool>,
    pub hyph_trust_soft_hyphens: Option<bool>,
    pub hyph_soft_hyphens_only: Option<bool>,
    pub hyph_force_algorithmic: Option<bool>,
    pub floating_punctuation: Option<bool>,
    pub show_overlap_enable: Option<bool>,
    pub page_overlap_style: Option<crate::PageOverlapStyle>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidecarReadingText {
    /// KOReader logical font size, in its documented 12–255 range.
    pub font_size: Option<f64>,
    /// KOReader interline spacing percentage, in the 50–200 range.
    pub line_spacing: Option<u16>,
    /// KOReader font-weight delta from regular, in the -3 to +5.5 range.
    pub font_base_weight: Option<f64>,
    pub font_kerning: Option<crate::FontKerningMode>,
    pub font_hinting: Option<crate::FontHinting>,
    /// KOReader word-space scaling and minimum width as percentages.
    pub word_spacing: Option<crate::WordSpacePercent>,
    /// Justified word expansion percentage (0–20).
    pub word_expansion: Option<u8>,
    /// CJK glyph-width scaling percentage (100–150).
    pub cjk_width_scaling: Option<u8>,
    /// Index into the shared CRE font-gamma table.
    pub font_gamma: Option<u8>,
    pub publisher_styles: Option<bool>,
    pub embedded_fonts: Option<bool>,
    pub smooth_images: Option<bool>,
    pub invert_night_images: Option<bool>,
    pub scroll: Option<bool>,
    pub visible_pages: Option<u8>,
    pub render_dpi: Option<u16>,
    pub publisher_render_mode: Option<crate::PublisherRenderMode>,
    pub horizontal_margins: Option<[u8; 2]>,
    pub top_margin: Option<u8>,
    pub bottom_margin: Option<u8>,
    pub sync_vertical_margins: Option<bool>,
    pub top_status_header: Option<bool>,
    pub txt_auto_detect_layout: Option<bool>,
    pub legacy_base_stylesheet: Option<crate::BaseStylesheet>,
    /// KOReader's per-book typography override. `None` means follow book metadata.
    pub text_lang: Option<Option<String>>,
    pub text_lang_embedded_langs: Option<bool>,
    pub hyphenation: Option<bool>,
    pub hyph_trust_soft_hyphens: Option<bool>,
    pub hyph_soft_hyphens_only: Option<bool>,
    pub hyph_force_algorithmic: Option<bool>,
    pub floating_punctuation: Option<bool>,
    pub show_overlap_enable: Option<bool>,
    pub page_overlap_style: Option<crate::PageOverlapStyle>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SidecarDocumentProperties {
    pub title: Option<String>,
    pub authors: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub language: Option<String>,
    pub keywords: Option<String>,
    pub description: Option<String>,
}

impl SidecarDocumentProperties {
    pub(crate) fn is_empty(&self) -> bool {
        [
            self.title.as_deref(),
            self.authors.as_deref(),
            self.series.as_deref(),
            self.series_index.as_deref(),
            self.language.as_deref(),
            self.keywords.as_deref(),
            self.description.as_deref(),
        ]
        .into_iter()
        .all(|value| value.is_none_or(|value| value.trim().is_empty()))
    }

    pub(crate) fn is_valid(&self) -> bool {
        let valid_text = |value: &Option<String>| {
            value.as_ref().is_none_or(|value| {
                value.len() <= MAX_DOCUMENT_PROPERTY_BYTES
                    && !value.chars().any(|character| {
                        character.is_control() && !matches!(character, '\n' | '\r' | '\t')
                    })
            })
        };
        [
            &self.title,
            &self.authors,
            &self.series,
            &self.language,
            &self.keywords,
            &self.description,
        ]
        .into_iter()
        .all(valid_text)
            && valid_text(&self.series_index)
            && self.series_index.as_ref().is_none_or(|value| {
                value.trim().is_empty()
                    || value
                        .parse::<f64>()
                        .is_ok_and(|number| number.is_finite() && number.abs() <= 1e9)
            })
    }

    pub(crate) fn merge_present(&mut self, incoming: &Self) {
        macro_rules! merge {
            ($field:ident) => {
                if incoming
                    .$field
                    .as_ref()
                    .is_some_and(|value| !value.trim().is_empty())
                {
                    self.$field.clone_from(&incoming.$field);
                }
            };
        }
        merge!(title);
        merge!(authors);
        merge!(series);
        merge!(series_index);
        merge!(language);
        merge!(keywords);
        merge!(description);
    }

    /// Fill fields absent from the current library and count conflicting values.
    pub(crate) fn fill_missing(&mut self, incoming: &Self) -> usize {
        macro_rules! merge {
            ($field:ident) => {{
                if let Some(value) = incoming
                    .$field
                    .as_ref()
                    .filter(|value| !value.trim().is_empty())
                {
                    match self.$field.as_ref() {
                        None => {
                            self.$field = Some(value.clone());
                            false
                        }
                        Some(current) if current.trim().is_empty() => {
                            self.$field = Some(value.clone());
                            false
                        }
                        Some(current) => current != value,
                    }
                } else {
                    false
                }
            }};
        }
        [
            merge!(title),
            merge!(authors),
            merge!(series),
            merge!(series_index),
            merge!(language),
            merge!(keywords),
            merge!(description),
        ]
        .into_iter()
        .filter(|conflict| *conflict)
        .count()
    }
}

/// Encode KOReader's summary fields for a separate `metadata.<format>.lua`
/// export. The caller writes a copy; this function never modifies a source sidecar.
#[cfg(test)]
pub(crate) fn encode_summary(summary: &SidecarSummary) -> Result<Vec<u8>, SidecarError> {
    encode_metadata(summary, &SidecarDocumentProperties::default())
}

/// Encode fields Reader understands into a separate KOReader sidecar copy.
/// Unknown source keys are intentionally never merged or rewritten.
pub(crate) fn encode_metadata(
    summary: &SidecarSummary,
    properties: &SidecarDocumentProperties,
) -> Result<Vec<u8>, SidecarError> {
    encode_metadata_with_settings(summary, properties, &SidecarReaderSettings::default())
}

pub(crate) fn encode_metadata_with_settings(
    summary: &SidecarSummary,
    properties: &SidecarDocumentProperties,
    settings: &SidecarReaderSettings,
) -> Result<Vec<u8>, SidecarError> {
    if summary
        .rating
        .is_some_and(|rating| !(1..=5).contains(&rating))
    {
        return Err(SidecarError::InvalidField("rating"));
    }
    let note = summary
        .note
        .as_deref()
        .filter(|note| !note.trim().is_empty());
    if note.is_some_and(|note| {
        note.len() > crate::library::MAX_NOTE_BYTES
            || note
                .chars()
                .any(|character| character.is_control() && !matches!(character, '\t' | '\r' | '\n'))
    }) {
        return Err(SidecarError::InvalidField("note"));
    }
    if !properties.is_valid() {
        return Err(SidecarError::InvalidField("doc_props"));
    }

    let mut sections = Vec::new();
    if let Some(checksum) = settings.partial_md5_checksum {
        let digest = checksum
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        sections.push(format!("partial_md5_checksum={}", lua_string(&digest)));
    }
    if let Some(mode) = settings.zoom_mode {
        sections.push(format!("zoom_mode={}", lua_string(mode.name())));
    }
    if let Some(factor) = settings.kopt_zoom_factor {
        if !factor.is_finite() || !(0.1..=20.0).contains(&factor) {
            return Err(SidecarError::InvalidField("kopt_zoom_factor"));
        }
        sections.push(format!("kopt_zoom_factor={factor:.2}"));
    }
    for (key, overlap) in [
        ("kopt_zoom_overlap_h", settings.zoom_overlap_h),
        ("kopt_zoom_overlap_v", settings.zoom_overlap_v),
    ] {
        if let Some(overlap) = overlap {
            if overlap > 90 {
                return Err(SidecarError::InvalidField(key));
            }
            sections.push(format!("{key}={overlap}"));
        }
    }
    if let Some(direction) = settings.zoom_direction {
        if direction > 7 {
            return Err(SidecarError::InvalidField("kopt_zoom_direction"));
        }
        sections.push(format!("kopt_zoom_direction={direction}"));
    }
    if let Some(font_size) = settings.font_size {
        if !font_size.is_finite() || !(12.0..=255.0).contains(&font_size) {
            return Err(SidecarError::InvalidField("font_size"));
        }
        sections.push(format!("font_size={font_size}"));
    }
    if let Some(line_spacing) = settings.line_spacing {
        if !(50..=200).contains(&line_spacing) {
            return Err(SidecarError::InvalidField("line_spacing"));
        }
        sections.push(format!("line_spacing={line_spacing}"));
    }
    if let Some(weight) = settings.font_base_weight {
        if !weight.is_finite() || !(-3.0..=5.5).contains(&weight) {
            return Err(SidecarError::InvalidField("font_base_weight"));
        }
        sections.push(format!("font_base_weight={weight}"));
    }
    if let Some(kerning) = settings.font_kerning {
        let index = match kerning {
            crate::FontKerningMode::Off => 0,
            crate::FontKerningMode::Fast => 1,
            crate::FontKerningMode::Good => 2,
            crate::FontKerningMode::Best => 3,
        };
        sections.push(format!("font_kerning={index}"));
    }
    if let Some(hinting) = settings.font_hinting {
        let index = match hinting {
            crate::FontHinting::Off => 0,
            crate::FontHinting::Native => 1,
            crate::FontHinting::Auto => 2,
        };
        sections.push(format!("font_hinting={index}"));
    }
    if let Some(spacing) = settings.word_spacing {
        if !spacing.valid() {
            return Err(SidecarError::InvalidField("word_spacing"));
        }
        sections.push(format!(
            "word_spacing={{{},{}}}",
            spacing.scaling, spacing.minimum
        ));
    }
    if let Some(expansion) = settings.word_expansion {
        if expansion > 20 {
            return Err(SidecarError::InvalidField("word_expansion"));
        }
        sections.push(format!("word_expansion={expansion}"));
    }
    if let Some(scaling) = settings.cjk_width_scaling {
        if !(100..=150).contains(&scaling) {
            return Err(SidecarError::InvalidField("cjk_width_scaling"));
        }
        sections.push(format!("cjk_width_scaling={scaling}"));
    }
    if let Some(gamma) = settings.font_gamma {
        if usize::from(gamma) >= crate::font_render::GAMMA_LEVELS.len() {
            return Err(SidecarError::InvalidField("font_gamma"));
        }
        sections.push(format!("font_gamma={gamma}"));
    }
    for (key, value) in [
        ("embedded_css", settings.publisher_styles),
        ("embedded_fonts", settings.embedded_fonts),
        ("smooth_scaling", settings.smooth_images),
        ("nightmode_images", settings.invert_night_images),
    ] {
        if let Some(value) = value {
            sections.push(format!("{key}={}", if value { "true" } else { "false" }));
        }
    }
    if let Some(scroll) = settings.scroll {
        sections.push(format!(
            "view_mode={}",
            lua_string(if scroll { "scroll" } else { "page" })
        ));
    }
    if let Some(visible_pages) = settings.visible_pages {
        if !(1..=2).contains(&visible_pages) {
            return Err(SidecarError::InvalidField("visible_pages"));
        }
        sections.push(format!("visible_pages={visible_pages}"));
    }
    if let Some(render_dpi) = settings.render_dpi {
        if !crate::valid_render_dpi(render_dpi) {
            return Err(SidecarError::InvalidField("render_dpi"));
        }
        sections.push(format!("render_dpi={render_dpi}"));
    }
    if let Some(mode) = settings.publisher_render_mode {
        let value = match mode {
            crate::PublisherRenderMode::Reader => {
                return Err(SidecarError::InvalidField("block_rendering_mode"));
            }
            crate::PublisherRenderMode::Legacy => 0,
            crate::PublisherRenderMode::Flat => 1,
            crate::PublisherRenderMode::Book => 2,
            crate::PublisherRenderMode::Web => 3,
        };
        sections.push(format!("block_rendering_mode={value}"));
    }
    if let Some([left, right]) = settings.horizontal_margins {
        if left > 140 || right > 140 {
            return Err(SidecarError::InvalidField("h_page_margins"));
        }
        sections.push(format!("h_page_margins={{{left},{right}}}"));
    }
    for (key, value) in [
        ("t_page_margin", settings.top_margin),
        ("b_page_margin", settings.bottom_margin),
    ] {
        if let Some(value) = value {
            if value > 140 {
                return Err(SidecarError::InvalidField(key));
            }
            sections.push(format!("{key}={value}"));
        }
    }
    if let Some(synchronized) = settings.sync_vertical_margins {
        sections.push(format!("sync_t_b_page_margins={}", u8::from(synchronized)));
    }
    if let Some(enabled) = settings.top_status_header {
        sections.push(format!("status_line={}", if enabled { 0 } else { 1 }));
    }
    if let Some(enabled) = settings.txt_auto_detect_layout {
        sections.push(format!("txt_preformatted={}", if enabled { 0 } else { 1 }));
    }
    if let Some(style) = settings.legacy_base_stylesheet {
        let name = match style {
            crate::BaseStylesheet::LegacyChm => "chm.css",
            crate::BaseStylesheet::LegacyCr3 => "cr3.css",
            crate::BaseStylesheet::LegacyDoc => "doc.css",
            crate::BaseStylesheet::LegacyDictionary => "dict.css",
            crate::BaseStylesheet::LegacyHtml => "htm.css",
            crate::BaseStylesheet::LegacyRtf => "rtf.css",
            crate::BaseStylesheet::LegacyTxt => "txt.css",
            _ => return Err(SidecarError::InvalidField("css")),
        };
        sections.push(format!("css={}", lua_string(name)));
    }
    if let Some(language) = &settings.text_lang {
        match language {
            Some(language) => {
                let Some(language) = crate::TypographyLocale::parse(language) else {
                    return Err(SidecarError::InvalidField("text_lang"));
                };
                sections.push(format!("text_lang={}", lua_string(language.as_str())));
            }
            None => sections.push("text_lang=nil".into()),
        }
    }
    for (key, value) in [
        (
            "text_lang_embedded_langs",
            settings.text_lang_embedded_langs,
        ),
        ("hyphenation", settings.hyphenation),
        ("hyph_trust_soft_hyphens", settings.hyph_trust_soft_hyphens),
        ("hyph_soft_hyphens_only", settings.hyph_soft_hyphens_only),
        ("hyph_force_algorithmic", settings.hyph_force_algorithmic),
    ] {
        if let Some(value) = value {
            sections.push(format!("{key}={}", if value { "true" } else { "false" }));
        }
    }
    if let Some(enabled) = settings.floating_punctuation {
        sections.push(format!("floating_punctuation={}", u8::from(enabled)));
    }
    if let Some(enabled) = settings.show_overlap_enable {
        sections.push(format!(
            "show_overlap_enable={}",
            if enabled { "true" } else { "false" }
        ));
    }
    if let Some(style) = settings.page_overlap_style {
        let value = match style {
            crate::PageOverlapStyle::None => "none",
            crate::PageOverlapStyle::Dim => "dim",
            crate::PageOverlapStyle::Arrow => "arrow",
            crate::PageOverlapStyle::Line => "line",
            crate::PageOverlapStyle::DashedLine => "dashed_line",
        };
        sections.push(format!("page_overlap_style={}", lua_string(value)));
    }
    if summary.rating.is_some() || note.is_some() || summary.status.is_some() {
        let mut fields = Vec::new();
        if let Some(rating) = summary.rating {
            fields.push(format!("rating={rating}"));
        }
        if let Some(note) = note {
            fields.push(format!("note={}", lua_string(note)));
        }
        if let Some(status) = summary.status {
            let value = match status {
                crate::library::ReadingStatus::Unread => "nil",
                crate::library::ReadingStatus::Reading => "\"reading\"",
                crate::library::ReadingStatus::OnHold => "\"abandoned\"",
                crate::library::ReadingStatus::Finished => "\"complete\"",
            };
            fields.push(format!("status={value}"));
        }
        sections.push(format!("summary={{{}}}", fields.join(",")));
    }
    if !properties.is_empty() {
        let fields = [
            ("title", properties.title.as_deref()),
            ("authors", properties.authors.as_deref()),
            ("series", properties.series.as_deref()),
            ("series_index", properties.series_index.as_deref()),
            ("language", properties.language.as_deref()),
            ("keywords", properties.keywords.as_deref()),
            ("description", properties.description.as_deref()),
        ]
        .into_iter()
        .filter_map(|(key, value)| {
            value
                .filter(|value| !value.trim().is_empty())
                .map(|value| format!("{key}={}", lua_string(value)))
        })
        .collect::<Vec<_>>();
        sections.push(format!("doc_props={{{}}}", fields.join(",")));
    }
    if let Some(entries) = &settings.handmade_toc {
        if entries.len() > 256 {
            return Err(SidecarError::TooLarge);
        }
        let records = entries
            .iter()
            .map(|entry| {
                let mut fields = Vec::new();
                if entry.title.len() > 16 * 1024 || entry.title.chars().any(char::is_control) {
                    return Err(SidecarError::InvalidField("handmade_toc.title"));
                }
                fields.push(format!("title={}", lua_string(&entry.title)));
                if let Some(page) = entry.page {
                    if page == 0 {
                        return Err(SidecarError::InvalidField("handmade_toc.page"));
                    }
                    fields.push(format!("page={page}"));
                }
                if let Some(pointer) = &entry.xpointer {
                    validate_export_pointer(pointer, "handmade_toc.xpointer")?;
                    fields.push(format!("xpointer={}", lua_string(pointer)));
                }
                if entry.page.is_none() && entry.xpointer.is_none() {
                    return Err(SidecarError::InvalidField("handmade_toc location"));
                }
                Ok(format!("{{{}}}", fields.join(",")))
            })
            .collect::<Result<Vec<_>, SidecarError>>()?;
        sections.push(format!("handmade_toc={{{}}}", records.join(",")));
    }
    if let Some(points) = &settings.handmade_flow_points {
        if points.len() > 512 {
            return Err(SidecarError::TooLarge);
        }
        let records = points
            .iter()
            .map(|point| {
                let mut fields = vec![format!(
                    "hidden={}",
                    if point.hidden { "true" } else { "false" }
                )];
                if let Some(page) = point.page {
                    if page == 0 {
                        return Err(SidecarError::InvalidField("handmade_flow_points.page"));
                    }
                    fields.push(format!("page={page}"));
                }
                if let Some(pointer) = &point.xpointer {
                    validate_export_pointer(pointer, "handmade_flow_points.xpointer")?;
                    fields.push(format!("xpointer={}", lua_string(pointer)));
                }
                if point.page.is_none() && point.xpointer.is_none() {
                    return Err(SidecarError::InvalidField("handmade_flow_points location"));
                }
                Ok(format!("{{{}}}", fields.join(",")))
            })
            .collect::<Result<Vec<_>, SidecarError>>()?;
        sections.push(format!("handmade_flow_points={{{}}}", records.join(",")));
    }
    if let Some(version) = settings.cre_dom_version {
        if version != crate::cre_pointer::DOM_VERSION {
            return Err(SidecarError::InvalidField("cre_dom_version"));
        }
        sections.push(format!("cre_dom_version={version}"));
    }
    for (key, value) in [
        ("handmade_toc_enabled", settings.handmade_toc_enabled),
        (
            "handmade_toc_edit_enabled",
            settings.handmade_toc_edit_enabled,
        ),
        ("handmade_flows_enabled", settings.handmade_flows_enabled),
        (
            "handmade_flows_edit_enabled",
            settings.handmade_flows_edit_enabled,
        ),
        ("disable_fuzzy_search", settings.disable_fuzzy_search),
    ] {
        if let Some(value) = value {
            sections.push(format!("{key}={}", if value { "true" } else { "false" }));
        }
    }
    if let Some(language) = &settings.wikipedia_language {
        if language != "auto" && !crate::online_lookup::language(language) {
            return Err(SidecarError::InvalidField("wikipedia_language"));
        }
        sections.push(format!("wikipedia_language={}", lua_string(language)));
    }
    for (key, names) in [
        (
            "preferred_dictionaries",
            &settings.preferred_dictionary_names,
        ),
        ("disabled_dicts", &settings.disabled_dictionary_names),
    ] {
        let Some(names) = names else {
            continue;
        };
        let mut seen = std::collections::HashSet::new();
        if names.len() > 128
            || names.iter().any(|name| {
                name.trim().is_empty()
                    || name.len() > 4096
                    || name.chars().any(char::is_control)
                    || !seen.insert(name.to_ascii_lowercase())
            })
        {
            return Err(SidecarError::InvalidField(key));
        }
        let values = names
            .iter()
            .map(|name| {
                if key == "disabled_dicts" {
                    format!("[{}]=true", lua_string(name))
                } else {
                    lua_string(name)
                }
            })
            .collect::<Vec<_>>();
        sections.push(format!("{key}={{{}}}", values.join(",")));
    }
    if sections.is_empty() {
        sections.push("summary={}".into());
    }
    let encoded = format!("return {{{}}}\n", sections.join(","));
    if encoded.len() > MAX_SIDECAR_BYTES {
        return Err(SidecarError::TooLarge);
    }
    Ok(encoded.into_bytes())
}

/// Merge freshly encoded Reader values into a separate copy of an existing,
/// literal-only KOReader sidecar. Reader-written keys replace matching source
/// keys; other fields are retained byte-for-byte. Nested named tables such as
/// `summary` and `doc_props` merge recursively so unknown subfields survive.
/// The original sidecar is never modified.
pub(crate) fn merge_metadata_copy(
    existing: &[u8],
    generated: &[u8],
) -> Result<Vec<u8>, SidecarError> {
    let existing_fields = source_fields(existing)?;
    let generated_fields = source_fields(generated)?;
    let mut output = Vec::new();
    output.extend_from_slice(b"return {");
    let mut first = true;
    let mut replaced = std::collections::HashSet::new();
    for old in &existing_fields {
        let Some(key) = &old.key else {
            append_source_field(&mut output, &mut first, &old.raw);
            continue;
        };
        let Some(new) = generated_fields
            .iter()
            .find(|field| field.key.as_ref() == Some(key))
        else {
            append_source_field(&mut output, &mut first, &old.raw);
            continue;
        };
        if !replaced.insert(key.clone()) {
            continue;
        }
        let merge_nested = key.as_slice() == b"summary" || key.as_slice() == b"doc_props";
        if merge_nested && let (Some(old_table), Some(new_table)) = (&old.table, &new.table) {
            let merged = merge_literal_tables(old_table, new_table, 0)?;
            let mut field = new.prefix.clone();
            field.extend_from_slice(&merged);
            append_source_field(&mut output, &mut first, &field);
        }
    }
    for new in &generated_fields {
        let previous = existing_fields.iter().find(|old| {
            old.key
                .as_ref()
                .is_some_and(|key| Some(key) == new.key.as_ref())
        });
        let already_merged = previous.is_some_and(|old| {
            new.key
                .as_deref()
                .is_some_and(|key| key == b"summary" || key == b"doc_props")
                && old.table.is_some()
                && new.table.is_some()
        });
        if !already_merged {
            append_source_field(&mut output, &mut first, &new.raw);
        }
    }
    output.extend_from_slice(b"}\n");
    if output.len() > MAX_SIDECAR_BYTES {
        return Err(SidecarError::TooLarge);
    }
    source_fields(&output)?;
    Ok(output)
}

#[derive(Clone)]
struct SourceField {
    key: Option<Vec<u8>>,
    prefix: Vec<u8>,
    raw: Vec<u8>,
    table: Option<Vec<u8>>,
}

fn source_fields(bytes: &[u8]) -> Result<Vec<SourceField>, SidecarError> {
    let mut fields = Vec::new();
    read_fields(bytes, &mut |key, value, raw| {
        fields.push(SourceField {
            key: key.map(|key| key.into_owned()),
            prefix: raw.prefix.to_vec(),
            raw: [raw.prefix, raw.value].concat(),
            table: match value {
                Value::Table(table) => Some(table.to_vec()),
                _ => None,
            },
        });
        Ok(())
    })?;
    Ok(fields)
}

fn merge_literal_tables(
    existing: &[u8],
    generated: &[u8],
    depth: usize,
) -> Result<Vec<u8>, SidecarError> {
    if depth > MAX_DEPTH {
        return Err(SidecarError::TooLarge);
    }
    let existing_fields = literal_table_fields(existing)?;
    let generated_fields = literal_table_fields(generated)?;
    let mut output = vec![b'{'];
    let mut first = true;
    let mut replaced = std::collections::HashSet::new();
    for old in &existing_fields {
        let Some(key) = &old.key else {
            append_source_field(&mut output, &mut first, &old.raw);
            continue;
        };
        let Some(new) = generated_fields
            .iter()
            .find(|field| field.key.as_ref() == Some(key))
        else {
            append_source_field(&mut output, &mut first, &old.raw);
            continue;
        };
        if !replaced.insert(key.clone()) {
            continue;
        }
        if let (Some(old_table), Some(new_table)) = (&old.table, &new.table) {
            let merged = merge_literal_tables(old_table, new_table, depth + 1)?;
            let mut field = new.prefix.clone();
            field.extend_from_slice(&merged);
            append_source_field(&mut output, &mut first, &field);
        }
    }
    for new in &generated_fields {
        let previous = existing_fields.iter().find(|old| {
            old.key
                .as_ref()
                .is_some_and(|key| Some(key) == new.key.as_ref())
        });
        let already_merged = previous.is_some_and(|old| old.table.is_some() && new.table.is_some());
        if !already_merged {
            append_source_field(&mut output, &mut first, &new.raw);
        }
    }
    output.push(b'}');
    if output.len() > MAX_SIDECAR_BYTES {
        return Err(SidecarError::TooLarge);
    }
    Ok(output)
}

fn literal_table_fields(bytes: &[u8]) -> Result<Vec<SourceField>, SidecarError> {
    if bytes.len() > MAX_SIDECAR_BYTES {
        return Err(SidecarError::TooLarge);
    }
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    parser.space()?;
    let mut fields = Vec::new();
    parser.table(
        1,
        Some(&mut |key, value, raw| {
            fields.push(SourceField {
                key: key.map(|key| key.into_owned()),
                prefix: raw.prefix.to_vec(),
                raw: [raw.prefix, raw.value].concat(),
                table: match value {
                    Value::Table(table) => Some(table.to_vec()),
                    _ => None,
                },
            });
            Ok(())
        }),
    )?;
    parser.space()?;
    if parser.offset != bytes.len() {
        return Err(SidecarError::InvalidData);
    }
    Ok(fields)
}

fn append_source_field(output: &mut Vec<u8>, first: &mut bool, field: &[u8]) {
    if !*first {
        output.push(b',');
    }
    output.extend_from_slice(field);
    *first = false;
}

fn validate_export_pointer(pointer: &str, field: &'static str) -> Result<(), SidecarError> {
    if !(1..=MAX_POINTER_BYTES).contains(&pointer.len())
        || !pointer.starts_with('/')
        || pointer.chars().any(char::is_control)
    {
        return Err(SidecarError::InvalidField(field));
    }
    Ok(())
}

fn lua_string(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len() + 2);
    encoded.push('"');
    for character in value.chars() {
        match character {
            '\\' => encoded.push_str("\\\\"),
            '"' => encoded.push_str("\\\""),
            '\n' => encoded.push_str("\\n"),
            '\r' => encoded.push_str("\\r"),
            '\t' => encoded.push_str("\\t"),
            character => encoded.push(character),
        }
    }
    encoded.push('"');
    encoded
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidecarError {
    TooLarge,
    InvalidData,
    InvalidField(&'static str),
    DuplicateField(&'static str),
    MissingPosition,
    ReflowablePointer,
    MissingChecksum,
    ChecksumMismatch,
    MissingPageCount,
    PageCountMismatch,
    PageOutOfBounds,
}

impl fmt::Display for SidecarError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => {
                formatter.write_str("The KOReader sidecar exceeds Reader's import limits.")
            }
            Self::InvalidData => {
                formatter.write_str("This file is not a supported KOReader data table.")
            }
            Self::InvalidField(name) => write!(
                formatter,
                "The KOReader sidecar has an invalid {name} field."
            ),
            Self::DuplicateField(name) => {
                write!(formatter, "The KOReader sidecar has two {name} fields.")
            }
            Self::MissingPosition => {
                formatter.write_str("The KOReader sidecar has no fixed-page position.")
            }
            Self::ReflowablePointer => {
                formatter.write_str("This position uses a KOReader reflowable book pointer.")
            }
            Self::MissingChecksum => {
                formatter.write_str("The sidecar has no KOReader document checksum.")
            }
            Self::ChecksumMismatch => formatter
                .write_str("The selected book differs from the sidecar's KOReader checksum."),
            Self::MissingPageCount => formatter.write_str("The sidecar has no saved page count."),
            Self::PageCountMismatch => formatter
                .write_str("The selected book has a different page count from the sidecar."),
            Self::PageOutOfBounds => {
                formatter.write_str("The saved position is outside the selected book.")
            }
        }
    }
}

impl std::error::Error for SidecarError {}

impl SidecarProgress {
    /// Return a zero-based page for the explicitly selected fixed-layout book.
    /// The checksum is KOReader's sampled fingerprint. Compare it alongside
    /// the saved page count. The fingerprint does not cover unsampled bytes.
    pub fn resolve_fixed(
        &self,
        checksum: [u8; 16],
        page_count: usize,
    ) -> Result<usize, SidecarError> {
        if self.last_xpointer.is_some() || self.last_epubcfi.is_some() {
            return Err(SidecarError::ReflowablePointer);
        }
        let page = self.last_page.ok_or(SidecarError::MissingPosition)? as usize;
        self.check_fingerprint(checksum)?;
        if self.doc_pages.ok_or(SidecarError::MissingPageCount)? as usize != page_count {
            return Err(SidecarError::PageCountMismatch);
        }
        if page == 0 || page > page_count {
            return Err(SidecarError::PageOutOfBounds);
        }
        Ok(page - 1)
    }

    #[cfg(feature = "kindle")]
    pub(crate) fn reflow_position(
        &self,
        book: &mut crate::epub::Book,
    ) -> crate::Result<crate::epub::EpubPosition> {
        let cfi = self
            .last_epubcfi
            .as_deref()
            .map(|cfi| crate::epub_cfi::resolve(book, cfi));
        let pointer = self
            .last_xpointer
            .as_deref()
            .map(|value| crate::cre_pointer::resolve(book, value, self.cre_dom_version));
        match (cfi, pointer) {
            (Some(Ok(a)), Some(Ok(b))) if !same_reflow_target(&a, &b) => Err(
                "The saved CFI and CREngine pointer identify different reading positions".into(),
            ),
            (Some(Ok(a)), _) | (_, Some(Ok(a))) => Ok(a),
            (Some(Err(error)), _) | (_, Some(Err(error))) => Err(error),
            (None, None) => Err("This sidecar has no EPUB reading position".into()),
        }
    }

    pub(crate) fn check_fingerprint(&self, checksum: [u8; 16]) -> Result<(), SidecarError> {
        let stored = self
            .partial_md5_checksum
            .ok_or(SidecarError::MissingChecksum)?;
        if stored != checksum {
            return Err(SidecarError::ChecksumMismatch);
        }
        Ok(())
    }
}

fn same_reflow_target(
    first: &crate::epub::EpubPosition,
    second: &crate::epub::EpubPosition,
) -> bool {
    let mut first_anchor = first.anchor.clone();
    let mut second_anchor = second.anchor.clone();
    first_anchor.side_bias = None;
    second_anchor.side_bias = None;
    first.chapter == second.chapter && first_anchor == second_anchor
}

/// Calculate the KOReader fingerprint using at most 12 KiB of file samples.
/// The reader's original seek position is restored before returning.
pub fn partial_md5(reader: &mut (impl Read + Seek)) -> io::Result<[u8; 16]> {
    let original = reader.stream_position()?;
    let result = sample_digest(reader);
    reader.seek(SeekFrom::Start(original))?;
    result
}

fn sample_digest(reader: &mut (impl Read + Seek)) -> io::Result<[u8; 16]> {
    let mut digest = md5::Context::new();
    let mut sample = [0u8; SAMPLE_BYTES];
    // LuaJIT's 32-bit shift produces zero for the first loop iteration.
    for offset in std::iter::once(0).chain((0..=10).map(|index| 1024u64 << (2 * index))) {
        reader.seek(SeekFrom::Start(offset))?;
        let mut filled = 0;
        while filled < sample.len() {
            match reader.read(&mut sample[filled..]) {
                Ok(0) => break,
                Ok(size) => filled += size,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        if filled == 0 {
            break;
        }
        digest.consume(&sample[..filled]);
        if filled < sample.len() {
            break;
        }
    }
    Ok(digest.finalize().0)
}

/// Read a bounded `return { ... }` table as literals and reject executable
/// syntax anywhere in the input, including fields that Reader does not use.
pub fn parse(bytes: &[u8]) -> Result<SidecarProgress, SidecarError> {
    let mut state = ProgressFields::default();
    read_fields(bytes, &mut |key, value, _raw| {
        if let Some(key) = key {
            state.insert(&key, value)?;
        }
        Ok(())
    })?;
    if state.seen == 0 {
        return Err(SidecarError::InvalidData);
    }
    state.value.percent_finished = state.value.percent_finished.or(state.legacy_percent);
    if let Some(summary) = state.summary_table {
        state.value.summary = parse_summary(summary)?;
    }
    if let Some(properties) = state.document_properties_table {
        state.value.document_properties = parse_document_properties(properties)?;
    }
    if let Some(toc) = state.handmade_toc_table {
        state.value.handmade_toc = Some(handmade::parse_toc(toc)?);
    }
    if let Some(points) = state.handmade_flow_points_table {
        state.value.handmade_flow_points = Some(handmade::parse_flow_points(points)?);
    }
    if let Some(names) = state.preferred_dictionary_table {
        state.value.preferred_dictionary_names =
            Some(reader_settings::parse_preferred_dictionaries(names)?);
    } else if state.value.preferred_dictionary_names.is_none()
        && let Some(name) = state.legacy_dictionary
    {
        state.value.preferred_dictionary_names = Some(vec![name]);
    }
    if let Some(names) = state.disabled_dictionary_table {
        state.value.disabled_dictionary_names =
            Some(reader_settings::parse_disabled_dictionaries(names)?);
    }
    Ok(state.value)
}

struct RawField<'a> {
    prefix: &'a [u8],
    value: &'a [u8],
}

type Visitor<'v, 'a> =
    dyn FnMut(Option<Cow<'a, [u8]>>, Value<'a>, RawField<'a>) -> Result<(), SidecarError> + 'v;

fn read_fields<'a>(bytes: &'a [u8], visitor: &mut Visitor<'_, 'a>) -> Result<(), SidecarError> {
    if bytes.len() > MAX_SIDECAR_BYTES {
        return Err(SidecarError::TooLarge);
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    parser.space()?;
    if parser.identifier() != Some(b"return") {
        return Err(SidecarError::InvalidData);
    }
    parser.table(1, Some(visitor))?;
    parser.space()?;
    if parser.take(b';') {
        parser.space()?;
    }
    if parser.offset != bytes.len() {
        return Err(SidecarError::InvalidData);
    }
    Ok(())
}

#[derive(Default)]
struct ProgressFields<'a> {
    seen: u64,
    value: SidecarProgress,
    legacy_percent: Option<f64>,
    summary_table: Option<&'a [u8]>,
    document_properties_table: Option<&'a [u8]>,
    handmade_toc_table: Option<&'a [u8]>,
    handmade_flow_points_table: Option<&'a [u8]>,
    preferred_dictionary_table: Option<&'a [u8]>,
    disabled_dictionary_table: Option<&'a [u8]>,
    legacy_dictionary: Option<String>,
}

impl<'a> ProgressFields<'a> {
    fn insert(&mut self, key: &[u8], value: Value<'a>) -> Result<(), SidecarError> {
        const FIELDS: [&str; 59] = [
            "last_page",
            "doc_pages",
            "partial_md5_checksum",
            "last_xpointer",
            "cre_dom_version",
            "percent_finished",
            "last_percent",
            "last_epubcfi",
            "css",
            "summary",
            "doc_props",
            "handmade_toc",
            "handmade_toc_enabled",
            "handmade_toc_edit_enabled",
            "handmade_flow_points",
            "handmade_flows_enabled",
            "handmade_flows_edit_enabled",
            "disable_fuzzy_search",
            "wikipedia_language",
            "preferred_dictionaries",
            "disabled_dicts",
            "zoom_mode",
            "kopt_zoom_factor",
            "kopt_zoom_overlap_h",
            "kopt_zoom_overlap_v",
            "kopt_zoom_direction",
            "default_dictionary",
            "font_size",
            "line_spacing",
            "font_base_weight",
            "font_kerning",
            "font_hinting",
            "text_lang",
            "text_lang_embedded_langs",
            "hyphenation",
            "hyph_trust_soft_hyphens",
            "hyph_soft_hyphens_only",
            "hyph_force_algorithmic",
            "floating_punctuation",
            "show_overlap_enable",
            "page_overlap_style",
            "word_spacing",
            "word_expansion",
            "cjk_width_scaling",
            "font_gamma",
            "embedded_css",
            "embedded_fonts",
            "smooth_scaling",
            "nightmode_images",
            "view_mode",
            "visible_pages",
            "render_dpi",
            "block_rendering_mode",
            "h_page_margins",
            "t_page_margin",
            "b_page_margin",
            "sync_t_b_page_margins",
            "status_line",
            "txt_preformatted",
        ];
        let Some((index, key)) = FIELDS
            .iter()
            .enumerate()
            .find(|(_, field)| field.as_bytes() == key)
        else {
            return Ok(());
        };
        if self.seen & (1u64 << index) != 0 {
            return Err(SidecarError::DuplicateField(key));
        }
        self.seen |= 1u64 << index;
        if matches!(value, Value::Nil) {
            match *key {
                "text_lang" => self.value.reading_text.text_lang = Some(None),
                "preferred_dictionaries" => {
                    self.value.preferred_dictionary_names = Some(Vec::new());
                }
                "disabled_dicts" => {
                    self.value.disabled_dictionary_names = Some(Vec::new());
                }
                _ => {}
            }
            return Ok(());
        }
        if *key == "summary" {
            let Value::Table(table) = value else {
                return Err(SidecarError::InvalidField("summary"));
            };
            self.summary_table = Some(table);
            return Ok(());
        }
        if *key == "doc_props" {
            let Value::Table(table) = value else {
                return Err(SidecarError::InvalidField("doc_props"));
            };
            self.document_properties_table = Some(table);
            return Ok(());
        }
        let invalid = SidecarError::InvalidField(key);
        match *key {
            "zoom_mode" => {
                self.value.zoom_mode = Some(
                    SidecarZoomMode::from_name(value.string().ok_or(invalid)?).ok_or(invalid)?,
                );
                return Ok(());
            }
            "kopt_zoom_factor" => {
                let factor = match value {
                    Value::Number(factor) if (0.1..=20.0).contains(&factor) => factor,
                    _ => return Err(invalid),
                };
                self.value.kopt_zoom_factor = Some(factor);
                return Ok(());
            }
            "kopt_zoom_overlap_h" | "kopt_zoom_overlap_v" => {
                let overlap = value
                    .integer()
                    .filter(|overlap| *overlap <= 90)
                    .and_then(|overlap| u8::try_from(overlap).ok())
                    .ok_or(invalid)?;
                if *key == "kopt_zoom_overlap_h" {
                    self.value.zoom_overlap_h = Some(overlap);
                } else {
                    self.value.zoom_overlap_v = Some(overlap);
                }
                return Ok(());
            }
            "kopt_zoom_direction" => {
                self.value.zoom_direction = Some(
                    value
                        .integer()
                        .filter(|direction| *direction <= 7)
                        .and_then(|direction| u8::try_from(direction).ok())
                        .ok_or(invalid)?,
                );
                return Ok(());
            }
            "font_size" => {
                let size = match value {
                    Value::Number(size) if (12.0..=255.0).contains(&size) => size,
                    _ => return Err(SidecarError::InvalidField("font_size")),
                };
                self.value.reading_text.font_size = Some(size);
                return Ok(());
            }
            "line_spacing" => {
                let spacing = value
                    .integer()
                    .filter(|spacing| (50..=200).contains(spacing))
                    .and_then(|spacing| u16::try_from(spacing).ok())
                    .ok_or(SidecarError::InvalidField("line_spacing"))?;
                self.value.reading_text.line_spacing = Some(spacing);
                return Ok(());
            }
            "font_base_weight" => {
                let weight = match value {
                    Value::Number(weight) if (-3.0..=5.5).contains(&weight) => weight,
                    _ => return Err(SidecarError::InvalidField("font_base_weight")),
                };
                self.value.reading_text.font_base_weight = Some(weight);
                return Ok(());
            }
            "font_kerning" => {
                let mode = match value.integer() {
                    Some(0) => crate::FontKerningMode::Off,
                    Some(1) => crate::FontKerningMode::Fast,
                    Some(2) => crate::FontKerningMode::Good,
                    Some(3) => crate::FontKerningMode::Best,
                    _ => return Err(SidecarError::InvalidField("font_kerning")),
                };
                self.value.reading_text.font_kerning = Some(mode);
                return Ok(());
            }
            "font_hinting" => {
                let mode = match value.integer() {
                    Some(0) => crate::FontHinting::Off,
                    Some(1) => crate::FontHinting::Native,
                    Some(2) => crate::FontHinting::Auto,
                    _ => return Err(SidecarError::InvalidField("font_hinting")),
                };
                self.value.reading_text.font_hinting = Some(mode);
                return Ok(());
            }
            "text_lang" => {
                let bytes = value
                    .string()
                    .filter(|bytes| (1..=255).contains(&bytes.len()))
                    .ok_or(invalid)?;
                let language = std::str::from_utf8(bytes).map_err(|_| invalid)?.trim();
                let language = crate::TypographyLocale::parse(language).ok_or(invalid)?;
                self.value.reading_text.text_lang = Some(Some(language.as_str().to_owned()));
                return Ok(());
            }
            "text_lang_embedded_langs" => {
                self.value.reading_text.text_lang_embedded_langs =
                    Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "hyphenation" => {
                self.value.reading_text.hyphenation = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "hyph_trust_soft_hyphens" => {
                self.value.reading_text.hyph_trust_soft_hyphens =
                    Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "hyph_soft_hyphens_only" => {
                self.value.reading_text.hyph_soft_hyphens_only =
                    Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "hyph_force_algorithmic" => {
                self.value.reading_text.hyph_force_algorithmic =
                    Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "floating_punctuation" => {
                let enabled = match value.integer() {
                    Some(0) => false,
                    Some(1) => true,
                    _ => return Err(invalid),
                };
                self.value.reading_text.floating_punctuation = Some(enabled);
                return Ok(());
            }
            "show_overlap_enable" => {
                self.value.reading_text.show_overlap_enable = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "page_overlap_style" => {
                let bytes = value
                    .string()
                    .filter(|bytes| bytes.len() <= 32)
                    .ok_or(invalid)?;
                self.value.reading_text.page_overlap_style = Some(match bytes {
                    b"none" => crate::PageOverlapStyle::None,
                    b"dim" => crate::PageOverlapStyle::Dim,
                    b"arrow" => crate::PageOverlapStyle::Arrow,
                    b"line" => crate::PageOverlapStyle::Line,
                    b"dashed_line" => crate::PageOverlapStyle::DashedLine,
                    _ => return Err(invalid),
                });
                return Ok(());
            }
            "word_spacing" => {
                let Value::Table(table) = value else {
                    return Err(invalid);
                };
                self.value.reading_text.word_spacing =
                    Some(reader_settings::parse_word_spacing(table)?);
                return Ok(());
            }
            "word_expansion" => {
                let expansion = value
                    .integer()
                    .filter(|value| *value <= 20)
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or(invalid)?;
                self.value.reading_text.word_expansion = Some(expansion);
                return Ok(());
            }
            "cjk_width_scaling" => {
                let scaling = value
                    .integer()
                    .filter(|value| (100..=150).contains(value))
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or(invalid)?;
                self.value.reading_text.cjk_width_scaling = Some(scaling);
                return Ok(());
            }
            "font_gamma" => {
                let gamma = value
                    .integer()
                    .filter(|value| {
                        usize::try_from(*value)
                            .is_ok_and(|index| index < crate::font_render::GAMMA_LEVELS.len())
                    })
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or(invalid)?;
                self.value.reading_text.font_gamma = Some(gamma);
                return Ok(());
            }
            "embedded_css" => {
                self.value.reading_text.publisher_styles = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "embedded_fonts" => {
                self.value.reading_text.embedded_fonts = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "smooth_scaling" => {
                self.value.reading_text.smooth_images = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "nightmode_images" => {
                self.value.reading_text.invert_night_images = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "view_mode" => {
                self.value.reading_text.scroll = Some(match value.string().ok_or(invalid)? {
                    b"page" => false,
                    b"scroll" => true,
                    _ => return Err(invalid),
                });
                return Ok(());
            }
            "visible_pages" => {
                let visible_pages = value
                    .integer()
                    .filter(|pages| (1..=2).contains(pages))
                    .and_then(|pages| u8::try_from(pages).ok())
                    .ok_or(invalid)?;
                self.value.reading_text.visible_pages = Some(visible_pages);
                return Ok(());
            }
            "render_dpi" => {
                let dpi = value
                    .integer()
                    .and_then(|dpi| u16::try_from(dpi).ok())
                    .filter(|dpi| crate::valid_render_dpi(*dpi))
                    .ok_or(invalid)?;
                self.value.reading_text.render_dpi = Some(dpi);
                return Ok(());
            }
            "block_rendering_mode" => {
                self.value.reading_text.publisher_render_mode = Some(match value.integer() {
                    Some(0) => crate::PublisherRenderMode::Legacy,
                    Some(1) => crate::PublisherRenderMode::Flat,
                    Some(2) => crate::PublisherRenderMode::Book,
                    Some(3) => crate::PublisherRenderMode::Web,
                    _ => return Err(invalid),
                });
                return Ok(());
            }
            "h_page_margins" => {
                let Value::Table(table) = value else {
                    return Err(invalid);
                };
                self.value.reading_text.horizontal_margins =
                    Some(reader_settings::parse_margin_pair(table)?);
                return Ok(());
            }
            "t_page_margin" | "b_page_margin" => {
                let margin = value
                    .integer()
                    .filter(|margin| (0..=140).contains(margin))
                    .and_then(|margin| u8::try_from(margin).ok())
                    .ok_or(invalid)?;
                if *key == "t_page_margin" {
                    self.value.reading_text.top_margin = Some(margin);
                } else {
                    self.value.reading_text.bottom_margin = Some(margin);
                }
                return Ok(());
            }
            "sync_t_b_page_margins" => {
                self.value.reading_text.sync_vertical_margins = Some(match value.integer() {
                    Some(0) => false,
                    Some(1) => true,
                    _ => return Err(invalid),
                });
                return Ok(());
            }
            "status_line" => {
                self.value.reading_text.top_status_header = Some(match value.integer() {
                    Some(0) => true,
                    Some(1) => false,
                    _ => return Err(invalid),
                });
                return Ok(());
            }
            "txt_preformatted" => {
                self.value.reading_text.txt_auto_detect_layout = Some(match value.integer() {
                    Some(0) => true,
                    Some(1) => false,
                    _ => return Err(invalid),
                });
                return Ok(());
            }
            "handmade_toc" => {
                let Value::Table(table) = value else {
                    return Err(SidecarError::InvalidField(key));
                };
                self.handmade_toc_table = Some(table);
                return Ok(());
            }
            "handmade_flow_points" => {
                let Value::Table(table) = value else {
                    return Err(SidecarError::InvalidField(key));
                };
                self.handmade_flow_points_table = Some(table);
                return Ok(());
            }
            "handmade_toc_enabled" => {
                self.value.handmade_toc_enabled = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "handmade_toc_edit_enabled" => {
                self.value.handmade_toc_edit_enabled = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "handmade_flows_enabled" => {
                self.value.handmade_flows_enabled = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "handmade_flows_edit_enabled" => {
                self.value.handmade_flows_edit_enabled = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "disable_fuzzy_search" => {
                self.value.disable_fuzzy_search = Some(value.boolean().ok_or(invalid)?);
                return Ok(());
            }
            "wikipedia_language" => {
                let language = value.string().ok_or(invalid)?;
                let language = std::str::from_utf8(language)
                    .map_err(|_| invalid)?
                    .trim()
                    .to_ascii_lowercase();
                if language != "auto" && !crate::online_lookup::language(&language) {
                    return Err(invalid);
                }
                self.value.wikipedia_language = Some(language);
                return Ok(());
            }
            "preferred_dictionaries" => {
                let Value::Table(table) = value else {
                    return Err(invalid);
                };
                self.preferred_dictionary_table = Some(table);
                return Ok(());
            }
            "disabled_dicts" => {
                let Value::Table(table) = value else {
                    return Err(invalid);
                };
                self.disabled_dictionary_table = Some(table);
                return Ok(());
            }
            "default_dictionary" => {
                self.legacy_dictionary = Some(reader_settings::parse_dictionary_name(
                    value.string().ok_or(invalid)?,
                    "default_dictionary",
                )?);
                return Ok(());
            }
            _ => {}
        }
        match *key {
            "last_page" => {
                self.value.last_page =
                    Some(value.integer().filter(|&page| page > 0).ok_or(invalid)?)
            }
            "doc_pages" => {
                self.value.doc_pages =
                    Some(value.integer().filter(|&pages| pages > 0).ok_or(invalid)?)
            }
            "cre_dom_version" => self.value.cre_dom_version = Some(value.integer().ok_or(invalid)?),
            "partial_md5_checksum" => {
                self.value.partial_md5_checksum =
                    Some(parse_digest(value.string().ok_or(invalid)?).ok_or(invalid)?);
            }
            "last_xpointer" => {
                let bytes = value
                    .string()
                    .filter(|bytes| (1..=MAX_POINTER_BYTES).contains(&bytes.len()))
                    .ok_or(invalid)?;
                let pointer = std::str::from_utf8(bytes).map_err(|_| invalid)?;
                if !pointer.starts_with('/') || pointer.chars().any(char::is_control) {
                    return Err(invalid);
                }
                self.value.last_xpointer = Some(pointer.to_owned());
            }
            "last_epubcfi" => {
                let bytes = value
                    .string()
                    .filter(|bytes| (1..=MAX_POINTER_BYTES).contains(&bytes.len()))
                    .ok_or(invalid)?;
                let cfi = std::str::from_utf8(bytes).map_err(|_| invalid)?;
                if !cfi.starts_with("epubcfi(")
                    || !cfi.ends_with(')')
                    || cfi.chars().any(char::is_control)
                {
                    return Err(invalid);
                }
                self.value.last_epubcfi = Some(cfi.to_owned());
            }
            "percent_finished" => {
                self.value.percent_finished = Some(value.percent().ok_or(invalid)?)
            }
            "last_percent" => self.legacy_percent = Some(value.percent().ok_or(invalid)?),
            "css" => {
                let bytes = value
                    .string()
                    .filter(|bytes| (1..=128).contains(&bytes.len()))
                    .ok_or(invalid)?;
                let name = std::str::from_utf8(bytes).map_err(|_| invalid)?;
                if name.chars().any(char::is_control) {
                    return Err(invalid);
                }
                self.value.legacy_base_stylesheet = legacy_stylesheet(name);
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}

#[derive(Default)]
struct SummaryFields {
    seen: u8,
    value: SidecarSummary,
}

impl SummaryFields {
    fn insert(&mut self, key: &[u8], value: Value<'_>) -> Result<(), SidecarError> {
        const FIELDS: [&str; 3] = ["rating", "note", "status"];
        let Some((index, key)) = FIELDS
            .iter()
            .enumerate()
            .find(|(_, field)| field.as_bytes() == key)
        else {
            return Ok(());
        };
        if self.seen & (1 << index) != 0 {
            return Err(SidecarError::DuplicateField(key));
        }
        self.seen |= 1 << index;
        if matches!(value, Value::Nil) {
            return Ok(());
        }
        match *key {
            "rating" => {
                let rating = value.integer().filter(|rating| (1..=5).contains(rating));
                self.value.rating = Some(rating.ok_or(SidecarError::InvalidField("rating"))? as u8);
            }
            "note" => {
                let bytes = value
                    .string()
                    .filter(|bytes| bytes.len() <= crate::library::MAX_NOTE_BYTES)
                    .ok_or(SidecarError::InvalidField("note"))?;
                let note =
                    std::str::from_utf8(bytes).map_err(|_| SidecarError::InvalidField("note"))?;
                if note.chars().any(|character| {
                    character.is_control() && !matches!(character, '\t' | '\r' | '\n')
                }) {
                    return Err(SidecarError::InvalidField("note"));
                }
                self.value.note = (!note.trim().is_empty()).then(|| note.to_owned());
            }
            "status" => {
                if matches!(value, Value::Nil) {
                    self.value.status = None;
                    return Ok(());
                }
                let bytes = value.string().ok_or(SidecarError::InvalidField("status"))?;
                let status =
                    std::str::from_utf8(bytes).map_err(|_| SidecarError::InvalidField("status"))?;
                self.value.status = Some(match status {
                    "reading" => crate::library::ReadingStatus::Reading,
                    "abandoned" => crate::library::ReadingStatus::OnHold,
                    "complete" => crate::library::ReadingStatus::Finished,
                    _ => return Err(SidecarError::InvalidField("status")),
                });
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}

fn parse_summary(bytes: &[u8]) -> Result<SidecarSummary, SidecarError> {
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    let mut summary = SummaryFields::default();
    parser.table(
        1,
        Some(&mut |key, value, _raw| {
            if let Some(key) = key {
                summary.insert(&key, value)?;
            }
            Ok(())
        }),
    )?;
    parser.space()?;
    if parser.offset != bytes.len() {
        return Err(SidecarError::InvalidData);
    }
    Ok(summary.value)
}

fn parse_document_properties(bytes: &[u8]) -> Result<SidecarDocumentProperties, SidecarError> {
    let mut parser = Parser {
        bytes,
        offset: 0,
        fields: 0,
    };
    let mut result = SidecarDocumentProperties::default();
    let mut seen = 0u8;
    parser.table(
        1,
        Some(&mut |key, value, _raw| {
            const FIELDS: [&str; 7] = [
                "title",
                "authors",
                "series",
                "series_index",
                "language",
                "keywords",
                "description",
            ];
            let Some(index) = FIELDS
                .iter()
                .position(|field| key.as_deref() == Some(field.as_bytes()))
            else {
                return Ok(());
            };
            let name = FIELDS[index];
            let bit = 1 << index;
            if seen & bit != 0 {
                return Err(SidecarError::DuplicateField(name));
            }
            seen |= bit;
            let parsed = match value {
                Value::Nil => None,
                Value::Number(number)
                    if index == 3 && number.is_finite() && number.abs() <= 1e9 =>
                {
                    Some(number.to_string())
                }
                Value::String(bytes) => {
                    if bytes.len() > MAX_DOCUMENT_PROPERTY_BYTES {
                        return Err(SidecarError::InvalidField(name));
                    }
                    let text = std::str::from_utf8(&bytes)
                        .map_err(|_| SidecarError::InvalidField(name))?;
                    if text.chars().any(|character| {
                        character.is_control() && !matches!(character, '\n' | '\r' | '\t')
                    }) {
                        return Err(SidecarError::InvalidField(name));
                    }
                    (!text.trim().is_empty()).then(|| text.to_owned())
                }
                _ => return Err(SidecarError::InvalidField(name)),
            };
            match index {
                0 => result.title = parsed,
                1 => result.authors = parsed,
                2 => result.series = parsed,
                3 => result.series_index = parsed,
                4 => result.language = parsed,
                5 => result.keywords = parsed,
                6 => result.description = parsed,
                _ => unreachable!(),
            }
            Ok(())
        }),
    )?;
    parser.space()?;
    if parser.offset != bytes.len() {
        return Err(SidecarError::InvalidData);
    }
    Ok(result)
}

fn legacy_stylesheet(name: &str) -> Option<crate::BaseStylesheet> {
    use crate::BaseStylesheet as Style;
    [
        ("chm.css", Style::LegacyChm),
        ("cr3.css", Style::LegacyCr3),
        ("doc.css", Style::LegacyDoc),
        ("dict.css", Style::LegacyDictionary),
        ("htm.css", Style::LegacyHtml),
        ("html.css", Style::LegacyHtml),
        ("rtf.css", Style::LegacyRtf),
        ("txt.css", Style::LegacyTxt),
    ]
    .into_iter()
    .find_map(|(candidate, style)| name.eq_ignore_ascii_case(candidate).then_some(style))
}

fn parse_digest(bytes: &[u8]) -> Option<[u8; 16]> {
    if bytes.len() != 32 {
        return None;
    }
    let mut digest = [0; 16];
    for (value, pair) in digest.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *value = (hex(pair[0])? << 4) | hex(pair[1])?;
    }
    Some(digest)
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

enum Value<'a> {
    String(Cow<'a, [u8]>),
    Number(f64),
    Nil,
    Boolean(bool),
    Table(&'a [u8]),
}

impl Value<'_> {
    fn boolean(&self) -> Option<bool> {
        match self {
            Self::Boolean(value) => Some(*value),
            _ => None,
        }
    }

    fn integer(&self) -> Option<u32> {
        match self {
            Self::Number(value)
                if (0.0..=f64::from(u32::MAX)).contains(value) && value.fract() == 0.0 =>
            {
                Some(*value as u32)
            }
            _ => None,
        }
    }

    fn string(&self) -> Option<&[u8]> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    fn percent(&self) -> Option<f64> {
        match self {
            Self::Number(value) if (0.0..=1.0).contains(value) => Some(*value),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    offset: usize,
    fields: usize,
}

impl<'a> Parser<'a> {
    fn table(
        &mut self,
        depth: usize,
        mut visitor: Option<&mut Visitor<'_, 'a>>,
    ) -> Result<(), SidecarError> {
        if depth > MAX_DEPTH {
            return Err(SidecarError::TooLarge);
        }
        self.expect(b'{')?;
        self.space()?;
        while !self.take(b'}') {
            self.fields += 1;
            if self.fields > MAX_FIELDS {
                return Err(SidecarError::TooLarge);
            }
            let field_start = self.offset;
            let key = self.key()?;
            let value_start = self.offset;
            let value = self.value(depth)?;
            let value_end = self.offset;
            if let Some(visit) = visitor.as_deref_mut() {
                visit(
                    key,
                    value,
                    RawField {
                        prefix: &self.bytes[field_start..value_start],
                        value: &self.bytes[value_start..value_end],
                    },
                )?;
            }
            self.space()?;
            if self.take(b',') || self.take(b';') {
                self.space()?;
            } else {
                return self.expect(b'}');
            }
        }
        Ok(())
    }

    fn key(&mut self) -> Result<Option<Cow<'a, [u8]>>, SidecarError> {
        if self.peek() == Some(b'[') && self.long_level().is_none() {
            self.offset += 1;
            let token = self.scalar()?;
            self.expect(b']')?;
            self.expect(b'=')?;
            return match token {
                Value::String(text) => Ok(Some(text)),
                Value::Number(_) | Value::Boolean(_) => Ok(None),
                _ => Err(SidecarError::InvalidData),
            };
        }
        let before = self.offset;
        if let Some(name) = self.identifier() {
            self.space()?;
            if self.take(b'=') {
                if matches!(
                    name,
                    b"and"
                        | b"break"
                        | b"do"
                        | b"else"
                        | b"elseif"
                        | b"end"
                        | b"false"
                        | b"for"
                        | b"function"
                        | b"if"
                        | b"in"
                        | b"local"
                        | b"nil"
                        | b"not"
                        | b"or"
                        | b"repeat"
                        | b"return"
                        | b"then"
                        | b"true"
                        | b"until"
                        | b"while"
                ) {
                    return Err(SidecarError::InvalidData);
                }
                return Ok(Some(Cow::Borrowed(name)));
            }
            self.offset = before;
        }
        Ok(None)
    }

    fn value(&mut self, depth: usize) -> Result<Value<'a>, SidecarError> {
        self.space()?;
        if self.peek() == Some(b'{') {
            let start = self.offset;
            self.table(depth + 1, None)?;
            return Ok(Value::Table(&self.bytes[start..self.offset]));
        }
        self.scalar()
    }

    fn scalar(&mut self) -> Result<Value<'a>, SidecarError> {
        self.space()?;
        let value = match self.peek() {
            Some(quote @ (b'\'' | b'"')) => Value::String(self.quoted(quote)?),
            Some(b'[') => {
                let level = self.long_level().ok_or(SidecarError::InvalidData)?;
                let text = self.long_string(level)?;
                if text.len() > MAX_STRING_BYTES {
                    return Err(SidecarError::TooLarge);
                }
                Value::String(Cow::Borrowed(text))
            }
            Some(b'0'..=b'9' | b'-' | b'.') => Value::Number(self.number()?),
            _ => match self.identifier() {
                Some(b"nil") => Value::Nil,
                Some(b"true") => Value::Boolean(true),
                Some(b"false") => Value::Boolean(false),
                _ => return Err(SidecarError::InvalidData),
            },
        };
        Ok(value)
    }

    fn number(&mut self) -> Result<f64, SidecarError> {
        let start = self.offset;
        while self.peek().is_some_and(|byte| {
            byte.is_ascii_hexdigit() || matches!(byte, b'x' | b'X' | b'+' | b'-' | b'.')
        }) && !self.bytes[self.offset..].starts_with(b"--")
        {
            self.offset += 1;
        }
        let token = &self.bytes[start..self.offset];
        if token.len() > 64 {
            return Err(SidecarError::TooLarge);
        }
        let text = std::str::from_utf8(token).map_err(|_| SidecarError::InvalidData)?;
        let (negative, magnitude) = text
            .strip_prefix('-')
            .map_or((false, text), |rest| (true, rest));
        let hex = magnitude
            .strip_prefix("0x")
            .or_else(|| magnitude.strip_prefix("0X"));
        let value = if let Some(hex) = hex {
            let value = u64::from_str_radix(hex, 16).map_err(|_| SidecarError::InvalidData)? as f64;
            if negative { -value } else { value }
        } else {
            text.parse::<f64>().map_err(|_| SidecarError::InvalidData)?
        };
        value
            .is_finite()
            .then_some(value)
            .ok_or(SidecarError::InvalidData)
    }

    fn identifier(&mut self) -> Option<&'a [u8]> {
        let start = self.offset;
        if !self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        {
            return None;
        }
        self.offset += 1;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.offset += 1;
        }
        Some(&self.bytes[start..self.offset])
    }

    fn quoted(&mut self, quote: u8) -> Result<Cow<'a, [u8]>, SidecarError> {
        self.offset += 1;
        let start = self.offset;
        let mut segment = start;
        let mut decoded: Option<Vec<u8>> = None;
        loop {
            if self.offset - start > MAX_STRING_BYTES {
                return Err(SidecarError::TooLarge);
            }
            let byte = self.peek().ok_or(SidecarError::InvalidData)?;
            let end = self.offset;
            self.offset += 1;
            if byte == quote {
                return Ok(match decoded {
                    Some(mut decoded) => {
                        decoded.extend_from_slice(&self.bytes[segment..end]);
                        Cow::Owned(decoded)
                    }
                    None => Cow::Borrowed(&self.bytes[start..end]),
                });
            }
            if matches!(byte, b'\n' | b'\r') {
                return Err(SidecarError::InvalidData);
            }
            if byte == b'\\' {
                let decoded = decoded.get_or_insert_with(Vec::new);
                decoded.extend_from_slice(&self.bytes[segment..end]);
                if let Some(escaped) = self.escape()? {
                    decoded.push(escaped);
                }
                segment = self.offset;
            }
        }
    }

    fn escape(&mut self) -> Result<Option<u8>, SidecarError> {
        let byte = self.peek().ok_or(SidecarError::InvalidData)?;
        self.offset += 1;
        let decoded = match byte {
            b'\\' | b'\'' | b'"' => byte,
            b'a' => 7,
            b'b' => 8,
            b'f' => 12,
            b'n' | b'\n' => b'\n',
            b'r' => b'\r',
            b'\r' => {
                self.take(b'\n');
                b'\n'
            }
            b't' => b'\t',
            b'v' => 11,
            b'z' => {
                while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                    self.offset += 1;
                }
                return Ok(None);
            }
            b'x' => {
                let digits = self
                    .bytes
                    .get(self.offset..self.offset + 2)
                    .ok_or(SidecarError::InvalidData)?;
                self.offset += 2;
                (hex(digits[0]).ok_or(SidecarError::InvalidData)? << 4)
                    | hex(digits[1]).ok_or(SidecarError::InvalidData)?
            }
            b'0'..=b'9' => {
                let mut number = u16::from(byte - b'0');
                for _ in 0..2 {
                    let Some(digit @ b'0'..=b'9') = self.peek() else {
                        break;
                    };
                    self.offset += 1;
                    number = number * 10 + u16::from(digit - b'0');
                }
                u8::try_from(number).map_err(|_| SidecarError::InvalidData)?
            }
            _ => return Err(SidecarError::InvalidData),
        };
        Ok(Some(decoded))
    }

    fn long_level(&self) -> Option<usize> {
        let tail = self.bytes[self.offset..].strip_prefix(b"[")?;
        let level = tail.iter().take_while(|&&byte| byte == b'=').count();
        (tail.get(level) == Some(&b'[')).then_some(level)
    }

    fn long_string(&mut self, level: usize) -> Result<&'a [u8], SidecarError> {
        if level > MAX_LONG_LEVEL {
            return Err(SidecarError::TooLarge);
        }
        self.offset += level + 2;
        self.take(b'\r');
        self.take(b'\n');
        let start = self.offset;
        while let Some(index) = self.bytes[self.offset..]
            .iter()
            .position(|&byte| byte == b']')
        {
            let end = self.offset + index;
            let after = end + level + 2;
            if self
                .bytes
                .get(end + 1..after - 1)
                .is_some_and(|eqs| eqs.iter().all(|&byte| byte == b'='))
                && self.bytes.get(after - 1) == Some(&b']')
            {
                self.offset = after;
                return Ok(&self.bytes[start..end]);
            }
            self.offset = end + 1;
        }
        Err(SidecarError::InvalidData)
    }

    fn space(&mut self) -> Result<(), SidecarError> {
        loop {
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.offset += 1;
            }
            if !self.bytes[self.offset..].starts_with(b"--") {
                return Ok(());
            }
            self.offset += 2;
            if let Some(level) = self.long_level() {
                self.long_string(level)?;
            } else {
                while self
                    .peek()
                    .is_some_and(|byte| !matches!(byte, b'\r' | b'\n'))
                {
                    self.offset += 1;
                }
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.offset).copied()
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.offset += 1;
            return true;
        }
        false
    }

    fn expect(&mut self, byte: u8) -> Result<(), SidecarError> {
        self.space()?;
        self.take(byte)
            .then_some(())
            .ok_or(SidecarError::InvalidData)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const FIXED: &[u8] = br#"
-- metadata.pdf.lua
return {
    ["annotations"] = {
        [1] = {
            ["text"] = "quoted value with \"braces\" { }",
            ["pos0"] = { ["x"] = -2.012e+2; ["y"] = 0x10, },
            ["flags"] = { false, nil, true, [false] = 7, },
        },
    },
    ["doc_pages"] = 25,
    ["last_page"] = 14.0,
    ["partial_md5_checksum"] = "AE3095F24817B7C4BD6335349B26045F",
    ["percent_finished"] = 0.56,
    ["doc_path"] = "/example/external/old-reading-copy.pdf",
    ["note"] = [=[Long text with [[nested delimiter]] and } text.]=],
};
"#;

    fn article(bytes: usize) -> Vec<u8> {
        (0..bytes)
            .map(|index| ((index * 17 + (index >> 8) * 11 + 13) % 256) as u8)
            .collect()
    }

    #[test]
    fn sidecar_copy_merge_overrides_reader_fields_and_preserves_unknown_literals() {
        let existing = br#"return {
            last_page=7,
            future_option={enabled=true, label="keep this"},
            summary={rating=2, note="old", status="complete", vendor={revision=4}},
            doc_props={title="Old title", vendor_tag="retain"}
        }"#;
        let generated = encode_metadata(
            &SidecarSummary {
                rating: Some(5),
                note: Some("Current review".into()),
                status: Some(crate::library::ReadingStatus::OnHold),
            },
            &SidecarDocumentProperties {
                title: Some("New title".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let merged = merge_metadata_copy(existing, &generated).unwrap();
        let parsed = parse(&merged).unwrap();
        assert_eq!(parsed.last_page, Some(7));
        assert_eq!(parsed.summary.rating, Some(5));
        assert_eq!(parsed.summary.note.as_deref(), Some("Current review"));
        assert_eq!(
            parsed.summary.status,
            Some(crate::library::ReadingStatus::OnHold)
        );
        assert_eq!(
            parsed.document_properties.title.as_deref(),
            Some("New title")
        );
        let merged_text = std::str::from_utf8(&merged).unwrap();
        assert!(merged_text.contains("future_option={enabled=true, label=\"keep this\"}"));
        assert!(merged_text.contains("vendor={revision=4}"));
        assert!(merged_text.contains("vendor_tag=\"retain\""));
        assert_eq!(merged_text.matches("summary=").count(), 1);
        assert_eq!(merged_text.matches("doc_props=").count(), 1);

        assert_eq!(
            merge_metadata_copy(b"return {unsafe=function() end}", &generated),
            Err(SidecarError::InvalidData)
        );
    }

    #[test]
    fn parses_fixed_progress_and_checks_edition_before_converting_page() {
        let sidecar = parse(FIXED).unwrap();
        let digest = partial_md5(&mut Cursor::new(article(4321))).unwrap();
        assert_eq!(sidecar.last_page, Some(14));
        assert_eq!(sidecar.doc_pages, Some(25));
        assert_eq!(sidecar.percent_finished, Some(0.56));
        assert_eq!(sidecar.resolve_fixed(digest, 25), Ok(13));
        assert_eq!(
            sidecar.resolve_fixed(digest, 24),
            Err(SidecarError::PageCountMismatch)
        );
        let mut new_edition = article(4321);
        new_edition[7] ^= 0x80;
        let other_digest = partial_md5(&mut Cursor::new(new_edition)).unwrap();
        assert_eq!(
            sidecar.resolve_fixed(other_digest, 25),
            Err(SidecarError::ChecksumMismatch)
        );
        assert!(!format!("{sidecar:?}").contains("external"));
        let out_of_bounds = SidecarProgress {
            last_page: Some(26),
            ..sidecar
        };
        assert_eq!(
            out_of_bounds.resolve_fixed(digest, 25),
            Err(SidecarError::PageOutOfBounds)
        );
    }

    #[test]
    fn sampled_md5_matches_independent_boundary_vectors_and_restores_position() {
        // Independently computed with hashlib from the listed KOReader offsets.
        for (size, expected) in [
            (0, "d41d8cd98f00b204e9800998ecf8427e"),
            (1024, "4eedbe8241eaec586b0b23ce0bed782e"),
            (1025, "685cf19e31bb3a83e747c7e88e4b7e96"),
            (4096, "eb7269304cbdc5f2a423327e8a7a5df0"),
            (4097, "2ab8fd0af4636d7998dc50e4347f7f05"),
            (66000, "f79353685b59c2c22bde3776299e11ef"),
        ] {
            let mut file = Cursor::new(article(size));
            file.set_position(2);
            assert_eq!(
                partial_md5(&mut file).unwrap(),
                parse_digest(expected.as_bytes()).unwrap()
            );
            assert_eq!(file.position(), 2);
        }
    }

    #[test]
    fn retains_reflowable_pointer_and_fraction_for_preview() {
        let metadata = br#"
            --[=[comments can contain } and quotations]=]
            return {
                last_xpointer = '\x2fbody/DocFragment[1]/body/p[2]/text().3',
                cre_dom_version = 20240114,
                last_percent = 2.5e-1,
                last_page = 7 -- stale fixed-page field
            }
        "#;
        let sidecar = parse(metadata).unwrap();
        assert_eq!(
            sidecar.last_xpointer.as_deref(),
            Some("/body/DocFragment[1]/body/p[2]/text().3")
        );
        assert_eq!(sidecar.cre_dom_version, Some(20240114));
        assert_eq!(sidecar.percent_finished, Some(0.25));
        assert_eq!(
            sidecar.resolve_fixed([0; 16], 7),
            Err(SidecarError::ReflowablePointer)
        );
        assert_eq!(
            parse(b"return {last_page=2}")
                .unwrap()
                .resolve_fixed([0; 16], 25),
            Err(SidecarError::MissingChecksum)
        );
        let sidecar = SidecarProgress {
            partial_md5_checksum: Some([0; 16]),
            ..parse(b"return {last_page=2}").unwrap()
        };
        assert_eq!(
            sidecar.resolve_fixed([0; 16], 25),
            Err(SidecarError::MissingPageCount)
        );
    }

    #[test]
    fn maps_only_known_obsolete_css_values_to_reader_compatibility_styles() {
        use crate::BaseStylesheet as Style;

        for (name, expected) in [
            ("chm.css", Style::LegacyChm),
            ("cr3.css", Style::LegacyCr3),
            ("doc.css", Style::LegacyDoc),
            ("dict.css", Style::LegacyDictionary),
            ("htm.css", Style::LegacyHtml),
            ("html.css", Style::LegacyHtml),
            ("rtf.css", Style::LegacyRtf),
            ("txt.css", Style::LegacyTxt),
        ] {
            let sidecar = parse(format!("return {{css='{name}'}}").as_bytes()).unwrap();
            assert_eq!(sidecar.legacy_base_stylesheet, Some(expected), "{name}");
        }
        assert_eq!(
            parse(b"return {css='custom.css'}")
                .unwrap()
                .legacy_base_stylesheet,
            None
        );
        assert_eq!(
            parse(b"return {css='TXT.CSS'}")
                .unwrap()
                .legacy_base_stylesheet,
            Some(Style::LegacyTxt)
        );
        assert_eq!(
            parse(b"return {css='txt.css', css='doc.css'}"),
            Err(SidecarError::DuplicateField("css"))
        );
    }

    #[test]
    fn parses_koreader_summary_status_rating_and_review_with_bounds() {
        let sidecar = parse(
            br#"return {
                last_page=2,
                summary={rating=4, note=[=[A useful review.
Kept on the second line.]=], status="reading"},
            }"#,
        )
        .unwrap();
        assert_eq!(sidecar.summary.rating, Some(4));
        assert_eq!(
            sidecar.summary.status,
            Some(crate::library::ReadingStatus::Reading)
        );
        assert_eq!(
            sidecar.summary.note.as_deref(),
            Some("A useful review.\nKept on the second line.")
        );

        for invalid in [
            b"return {summary={rating=0}}".as_slice(),
            b"return {summary={rating=6}}",
            b"return {summary={rating=4.5}}",
            b"return {summary={rating=4,rating=5}}",
            b"return {summary={note=4}}",
            b"return {summary={status='finished'}}",
            b"return {summary={status='reading',status='complete'}}",
        ] {
            assert!(parse(invalid).is_err(), "accepted {invalid:?}");
        }

        let oversized = "x".repeat(crate::library::MAX_NOTE_BYTES + 1);
        let input = format!("return {{summary={{note='{oversized}'}}}}");
        assert_eq!(
            parse(input.as_bytes()),
            Err(SidecarError::InvalidField("note"))
        );
    }

    #[test]
    fn parses_bounded_koreader_document_properties_as_literal_metadata() {
        let sidecar = parse(
            br#"return {
                partial_md5_checksum='00000000000000000000000000000000',
                doc_props={
                    title='Coastal Ledger', authors='Ada Scout\nJun Tide',
                    series='North Shelf', series_index=2.5, language='vi',
                    keywords='Tide gauge\nWaves', description=[=[A field notebook.]=],
                    pages=28, display_title='cached display title'
                }
            }"#,
        )
        .unwrap();
        assert_eq!(
            sidecar.document_properties,
            SidecarDocumentProperties {
                title: Some("Coastal Ledger".into()),
                authors: Some("Ada Scout\nJun Tide".into()),
                series: Some("North Shelf".into()),
                series_index: Some("2.5".into()),
                language: Some("vi".into()),
                keywords: Some("Tide gauge\nWaves".into()),
                description: Some("A field notebook.".into()),
            }
        );
        for invalid in [
            b"return {doc_props={title='one', title='two'}}".as_slice(),
            b"return {doc_props={series_index=1e999}}",
            b"return {doc_props={language=false}}",
            b"return {doc_props={description='bad\\000value'}}",
            b"return {doc_props={title='valid'}, doc_props={title='duplicate'}}",
            b"return {doc_props={title='valid', extra=execute()}}",
        ] {
            assert!(parse(invalid).is_err(), "accepted {invalid:?}");
        }
        let oversized = "x".repeat(MAX_DOCUMENT_PROPERTY_BYTES + 1);
        let source = format!("return {{doc_props={{description='{oversized}'}}}}");
        assert_eq!(
            parse(source.as_bytes()),
            Err(SidecarError::InvalidField("description"))
        );
    }

    #[test]
    fn encoded_summary_round_trips_without_touching_its_source_values() {
        let summary = SidecarSummary {
            rating: Some(5),
            note: Some("A quote: \"evening tide\"\\s\nĐẹp và hữu ích.".into()),
            status: Some(crate::library::ReadingStatus::Finished),
        };
        let encoded = encode_summary(&summary).unwrap();
        assert_eq!(parse(&encoded).unwrap().summary, summary);
        assert_eq!(
            summary.note.as_deref(),
            Some("A quote: \"evening tide\"\\s\nĐẹp và hữu ích.")
        );

        let empty = encode_summary(&SidecarSummary::default()).unwrap();
        assert_eq!(parse(&empty).unwrap().summary, SidecarSummary::default());
        assert!(
            encode_summary(&SidecarSummary {
                rating: Some(6),
                note: None,
                status: None,
            })
            .is_err()
        );
        assert!(
            encode_summary(&SidecarSummary {
                rating: None,
                note: Some("invalid\u{0001}note".into()),
                status: None,
            })
            .is_err()
        );
    }

    #[test]
    fn unread_status_clears_an_older_koreader_status_in_the_copy() {
        let existing = br#"return {summary={status="complete", vendor="keep"}}"#;
        let generated = encode_summary(&SidecarSummary {
            status: Some(crate::library::ReadingStatus::Unread),
            ..Default::default()
        })
        .unwrap();
        let merged = merge_metadata_copy(existing, &generated).unwrap();
        let parsed = parse(&merged).unwrap();
        assert_eq!(parsed.summary.status, None);
        assert!(
            std::str::from_utf8(&merged)
                .unwrap()
                .contains("vendor=\"keep\"")
        );
    }

    #[test]
    fn encoded_reader_settings_round_trip_as_bounded_literals() {
        let settings = SidecarReaderSettings {
            partial_md5_checksum: Some([0xAB; 16]),
            handmade_toc: Some(vec![HandmadeTocEntry {
                title: "Chapter \"Two\"".into(),
                page: None,
                xpointer: Some("/body/DocFragment[1]/body/p[2]/text().3".into()),
            }]),
            handmade_flow_points: Some(vec![HandmadeFlowPoint {
                hidden: true,
                page: Some(8),
                xpointer: None,
            }]),
            cre_dom_version: Some(crate::cre_pointer::DOM_VERSION),
            handmade_toc_enabled: Some(true),
            handmade_toc_edit_enabled: Some(false),
            handmade_flows_enabled: Some(true),
            handmade_flows_edit_enabled: Some(false),
            disable_fuzzy_search: Some(true),
            wikipedia_language: Some("auto".into()),
            preferred_dictionary_names: Some(vec!["English Core".into()]),
            disabled_dictionary_names: Some(vec!["Vietnamese".into()]),
            zoom_mode: Some(SidecarZoomMode::Columns),
            kopt_zoom_factor: Some(1.75),
            zoom_overlap_h: Some(63),
            zoom_overlap_v: Some(21),
            zoom_direction: Some(3),
            font_size: Some(22.5),
            line_spacing: Some(117),
            font_base_weight: Some(-0.5),
            font_kerning: Some(crate::FontKerningMode::Good),
            font_hinting: Some(crate::FontHinting::Native),
            word_spacing: Some(crate::WordSpacePercent {
                scaling: 95,
                minimum: 75,
            }),
            word_expansion: Some(12),
            cjk_width_scaling: Some(125),
            font_gamma: Some(15),
            publisher_styles: Some(false),
            embedded_fonts: Some(true),
            smooth_images: Some(true),
            invert_night_images: Some(false),
            scroll: Some(true),
            visible_pages: Some(2),
            render_dpi: Some(167),
            publisher_render_mode: Some(crate::PublisherRenderMode::Web),
            horizontal_margins: Some([12, 24]),
            top_margin: Some(30),
            bottom_margin: Some(36),
            sync_vertical_margins: Some(true),
            top_status_header: Some(true),
            txt_auto_detect_layout: Some(true),
            legacy_base_stylesheet: Some(crate::BaseStylesheet::LegacyTxt),
            text_lang: Some(Some("vi".into())),
            text_lang_embedded_langs: Some(false),
            hyphenation: Some(true),
            hyph_trust_soft_hyphens: Some(true),
            hyph_soft_hyphens_only: Some(false),
            hyph_force_algorithmic: Some(true),
            floating_punctuation: Some(true),
            show_overlap_enable: Some(true),
            page_overlap_style: Some(crate::PageOverlapStyle::DashedLine),
        };
        let encoded = encode_metadata_with_settings(
            &SidecarSummary::default(),
            &SidecarDocumentProperties::default(),
            &settings,
        )
        .unwrap();
        let parsed = parse(&encoded).unwrap();
        assert_eq!(parsed.partial_md5_checksum, Some([0xAB; 16]));
        assert_eq!(parsed.handmade_toc, settings.handmade_toc);
        assert_eq!(parsed.handmade_flow_points, settings.handmade_flow_points);
        assert_eq!(parsed.cre_dom_version, settings.cre_dom_version);
        assert_eq!(parsed.handmade_toc_enabled, settings.handmade_toc_enabled);
        assert_eq!(
            parsed.handmade_toc_edit_enabled,
            settings.handmade_toc_edit_enabled
        );
        assert_eq!(
            parsed.handmade_flows_enabled,
            settings.handmade_flows_enabled
        );
        assert_eq!(
            parsed.handmade_flows_edit_enabled,
            settings.handmade_flows_edit_enabled
        );
        assert_eq!(parsed.disable_fuzzy_search, settings.disable_fuzzy_search);
        assert_eq!(parsed.wikipedia_language.as_deref(), Some("auto"));
        assert_eq!(
            parsed.preferred_dictionary_names,
            settings.preferred_dictionary_names
        );
        assert_eq!(
            parsed.disabled_dictionary_names,
            settings.disabled_dictionary_names
        );
        assert_eq!(parsed.zoom_mode, settings.zoom_mode);
        assert_eq!(parsed.kopt_zoom_factor, settings.kopt_zoom_factor);
        assert_eq!(parsed.zoom_overlap_h, settings.zoom_overlap_h);
        assert_eq!(parsed.zoom_overlap_v, settings.zoom_overlap_v);
        assert_eq!(parsed.zoom_direction, settings.zoom_direction);
        assert_eq!(parsed.reading_text.font_size, Some(22.5));
        assert_eq!(parsed.reading_text.line_spacing, Some(117));
        assert_eq!(parsed.reading_text.font_base_weight, Some(-0.5));
        assert_eq!(
            parsed.reading_text.font_kerning,
            Some(crate::FontKerningMode::Good)
        );
        assert_eq!(
            parsed.reading_text.font_hinting,
            Some(crate::FontHinting::Native)
        );
        assert_eq!(parsed.reading_text.word_spacing, settings.word_spacing);
        assert_eq!(parsed.reading_text.word_expansion, settings.word_expansion);
        assert_eq!(
            parsed.reading_text.cjk_width_scaling,
            settings.cjk_width_scaling
        );
        assert_eq!(parsed.reading_text.font_gamma, settings.font_gamma);
        assert_eq!(
            parsed.reading_text.publisher_styles,
            settings.publisher_styles
        );
        assert_eq!(parsed.reading_text.embedded_fonts, settings.embedded_fonts);
        assert_eq!(parsed.reading_text.smooth_images, settings.smooth_images);
        assert_eq!(
            parsed.reading_text.invert_night_images,
            settings.invert_night_images
        );
        assert_eq!(parsed.reading_text.scroll, settings.scroll);
        assert_eq!(parsed.reading_text.visible_pages, settings.visible_pages);
        assert_eq!(parsed.reading_text.render_dpi, settings.render_dpi);
        assert_eq!(
            parsed.reading_text.horizontal_margins,
            settings.horizontal_margins
        );
        assert_eq!(parsed.reading_text.top_margin, settings.top_margin);
        assert_eq!(parsed.reading_text.bottom_margin, settings.bottom_margin);
        assert_eq!(
            parsed.reading_text.sync_vertical_margins,
            settings.sync_vertical_margins
        );
        assert_eq!(
            parsed.reading_text.top_status_header,
            settings.top_status_header
        );
        assert_eq!(
            parsed.reading_text.txt_auto_detect_layout,
            settings.txt_auto_detect_layout
        );
        assert_eq!(
            parsed.legacy_base_stylesheet,
            settings.legacy_base_stylesheet
        );
        assert_eq!(
            parsed.reading_text.publisher_render_mode,
            settings.publisher_render_mode
        );
        assert_eq!(parsed.reading_text.text_lang, settings.text_lang);
        assert_eq!(
            parsed.reading_text.text_lang_embedded_langs,
            settings.text_lang_embedded_langs
        );
        assert_eq!(parsed.reading_text.hyphenation, settings.hyphenation);
        assert_eq!(
            parsed.reading_text.hyph_trust_soft_hyphens,
            settings.hyph_trust_soft_hyphens
        );
        assert_eq!(
            parsed.reading_text.hyph_soft_hyphens_only,
            settings.hyph_soft_hyphens_only
        );
        assert_eq!(
            parsed.reading_text.hyph_force_algorithmic,
            settings.hyph_force_algorithmic
        );
        assert_eq!(
            parsed.reading_text.floating_punctuation,
            settings.floating_punctuation
        );
        assert_eq!(
            parsed.reading_text.show_overlap_enable,
            settings.show_overlap_enable
        );
        assert_eq!(
            parsed.reading_text.page_overlap_style,
            settings.page_overlap_style
        );
        assert_eq!(
            parse(b"return {text_lang=nil}")
                .unwrap()
                .reading_text
                .text_lang,
            Some(None)
        );

        for invalid in [
            b"return {font_size=11}".as_slice(),
            b"return {font_size=256}",
            b"return {line_spacing=49}",
            b"return {line_spacing=201}",
            b"return {line_spacing=110.5}",
            b"return {zoom_mode='free'}",
            b"return {kopt_zoom_factor=0.09}",
            b"return {kopt_zoom_factor=20.01}",
            b"return {kopt_zoom_overlap_h=-1}",
            b"return {kopt_zoom_overlap_h=91}",
            b"return {kopt_zoom_overlap_v=91}",
            b"return {kopt_zoom_direction=-1}",
            b"return {kopt_zoom_direction=8}",
            b"return {font_size=20, font_size=21}",
            b"return {font_base_weight=-3.25}",
            b"return {font_base_weight=5.75}",
            b"return {font_kerning=4}",
            b"return {font_hinting=3}",
            b"return {text_lang='not a language tag!'}",
            b"return {text_lang_embedded_langs=1}",
            b"return {hyphenation='on'}",
            b"return {floating_punctuation=2}",
            b"return {show_overlap_enable=1}",
            b"return {page_overlap_style='invented'}",
            b"return {hyphenation=true, hyphenation=false}",
            b"return {word_expansion=21}",
            b"return {cjk_width_scaling=99}",
            b"return {font_gamma=57}",
            b"return {word_spacing={9,75}}",
            b"return {embedded_css=1}",
            b"return {view_mode='continuous'}",
            b"return {visible_pages=3}",
            b"return {render_dpi=301}",
            b"return {block_rendering_mode=4}",
            b"return {t_page_margin=141}",
            b"return {b_page_margin=-1}",
            b"return {sync_t_b_page_margins=true}",
            b"return {status_line=2}",
            b"return {txt_preformatted=2}",
        ] {
            assert!(parse(invalid).is_err(), "accepted {invalid:?}");
        }

        let duplicate_names = SidecarReaderSettings {
            preferred_dictionary_names: Some(vec!["Core".into(), "core".into()]),
            ..Default::default()
        };
        assert_eq!(
            encode_metadata_with_settings(
                &SidecarSummary::default(),
                &SidecarDocumentProperties::default(),
                &duplicate_names,
            ),
            Err(SidecarError::InvalidField("preferred_dictionaries"))
        );

        for invalid in [
            SidecarReaderSettings {
                font_size: Some(11.0),
                ..Default::default()
            },
            SidecarReaderSettings {
                font_size: Some(f64::NAN),
                ..Default::default()
            },
            SidecarReaderSettings {
                line_spacing: Some(201),
                ..Default::default()
            },
            SidecarReaderSettings {
                font_base_weight: Some(5.75),
                ..Default::default()
            },
            SidecarReaderSettings {
                legacy_base_stylesheet: Some(crate::BaseStylesheet::Traditional),
                ..Default::default()
            },
            SidecarReaderSettings {
                text_lang: Some(Some("not a language tag!".into())),
                ..Default::default()
            },
            SidecarReaderSettings {
                kopt_zoom_factor: Some(f64::NAN),
                ..Default::default()
            },
            SidecarReaderSettings {
                kopt_zoom_factor: Some(20.01),
                ..Default::default()
            },
            SidecarReaderSettings {
                zoom_overlap_h: Some(91),
                ..Default::default()
            },
            SidecarReaderSettings {
                zoom_overlap_v: Some(91),
                ..Default::default()
            },
            SidecarReaderSettings {
                zoom_direction: Some(8),
                ..Default::default()
            },
        ] {
            assert!(
                encode_metadata_with_settings(
                    &SidecarSummary::default(),
                    &SidecarDocumentProperties::default(),
                    &invalid,
                )
                .is_err()
            );
        }
    }

    #[test]
    fn encoded_fixed_zoom_modes_and_pan_presets_round_trip() {
        for mode in [
            SidecarZoomMode::Page,
            SidecarZoomMode::PageWidth,
            SidecarZoomMode::PageHeight,
            SidecarZoomMode::Content,
            SidecarZoomMode::ContentWidth,
            SidecarZoomMode::ContentHeight,
            SidecarZoomMode::Columns,
            SidecarZoomMode::Rows,
            SidecarZoomMode::Manual,
        ] {
            for direction in 0..=7 {
                let settings = SidecarReaderSettings {
                    zoom_mode: Some(mode),
                    kopt_zoom_factor: Some(1.75),
                    zoom_overlap_h: Some(63),
                    zoom_overlap_v: Some(21),
                    zoom_direction: Some(direction),
                    ..SidecarReaderSettings::default()
                };
                let encoded = encode_metadata_with_settings(
                    &SidecarSummary::default(),
                    &SidecarDocumentProperties::default(),
                    &settings,
                )
                .unwrap();
                let parsed = parse(&encoded).unwrap();
                assert_eq!(parsed.zoom_mode, Some(mode), "{mode:?}, {direction}");
                assert_eq!(parsed.kopt_zoom_factor, Some(1.75), "{mode:?}, {direction}");
                assert_eq!(parsed.zoom_overlap_h, Some(63), "{mode:?}, {direction}");
                assert_eq!(parsed.zoom_overlap_v, Some(21), "{mode:?}, {direction}");
                assert_eq!(
                    parsed.zoom_direction,
                    Some(direction),
                    "{mode:?}, {direction}"
                );
            }
        }
    }

    #[test]
    fn converts_physical_margins_to_koreader_screen_units() {
        assert_eq!(pixels_to_koreader_margin_units(26, 1264), Some(12));
        assert_eq!(pixels_to_koreader_margin_units(295, 1264), Some(140));
        assert_eq!(pixels_to_koreader_margin_units(296, 1264), None);
        assert_eq!(pixels_to_koreader_margin_units(99, 0), None);
    }

    #[test]
    fn cfi_side_bias_does_not_make_the_same_source_position_disagree() {
        let mut book =
            crate::epub::Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
        let cfi =
            crate::epub_cfi::resolve(&mut book, "epubcfi(/6/2!/4/20[tide-b]/1:4[;s=b])").unwrap();
        let mut pointer = cfi.clone();
        pointer.anchor.side_bias = Some(crate::SideBias::After);
        assert!(same_reflow_target(&cfi, &pointer));

        pointer.anchor.offset += 1;
        assert!(!same_reflow_target(&cfi, &pointer));
    }

    #[test]
    fn rejects_executable_syntax_duplicates_and_invalid_pointers() {
        for bytes in [
            b"local k=1; return {last_page=k}".as_slice(),
            b"return (function() return {last_page=1} end)()",
            b"return { last_page=1, other=helper() }",
            b"return { last_page=1, other=1+2 }",
            b"return { last_page=1, function=3 }",
            b"return { last_page=1 }; print('fixture')",
            b"return { other = true }",
        ] {
            assert_eq!(parse(bytes), Err(SidecarError::InvalidData));
        }
        assert_eq!(
            parse(b"return {last_page=1,[\"last\\095page\"]=2}"),
            Err(SidecarError::DuplicateField("last_page"))
        );
        assert_eq!(
            parse(b"return {last_page=1.2}"),
            Err(SidecarError::InvalidField("last_page"))
        );
        assert_eq!(
            parse(b"return {last_xpointer='/body/\xff'}"),
            Err(SidecarError::InvalidField("last_xpointer"))
        );
        assert_eq!(
            parse(b"return {partial_md5_checksum='short'}"),
            Err(SidecarError::InvalidField("partial_md5_checksum"))
        );
    }

    #[cfg(feature = "kindle")]
    #[test]
    fn retained_cfi_requires_the_same_sampled_fingerprint() {
        let parsed = parse(
            br#"return {
            last_xpointer = "/body/DocFragment[1]/body/p/text().0",
            last_epubcfi = "epubcfi(/6/2!/4/2/1:0)",
            partial_md5_checksum = "01010101010101010101010101010101",
        }"#,
        )
        .unwrap();
        assert_eq!(parsed.check_fingerprint([1; 16]), Ok(()));
        assert_eq!(
            parsed.last_epubcfi.as_deref().unwrap(),
            "epubcfi(/6/2!/4/2/1:0)"
        );
        assert_eq!(
            parsed.check_fingerprint([2; 16]),
            Err(SidecarError::ChecksumMismatch)
        );
        assert_eq!(
            parsed.resolve_fixed([1; 16], 10),
            Err(SidecarError::ReflowablePointer)
        );
    }

    #[test]
    fn rejects_oversized_or_deeply_nested_tables() {
        assert_eq!(
            parse(&vec![b'x'; MAX_SIDECAR_BYTES + 1]),
            Err(SidecarError::TooLarge)
        );
        let deep = format!(
            "return {{last_page=1, deep={}{}{}}}",
            "{".repeat(MAX_DEPTH),
            "true",
            "}".repeat(MAX_DEPTH)
        );
        assert_eq!(parse(deep.as_bytes()), Err(SidecarError::TooLarge));
        let wide = format!(
            "return {{last_page=1, many={{{}}}}}",
            "nil,".repeat(MAX_FIELDS)
        );
        assert_eq!(parse(wide.as_bytes()), Err(SidecarError::TooLarge));
    }
}
