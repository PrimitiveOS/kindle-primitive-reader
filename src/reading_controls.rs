use std::cell::Cell;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use primitive_app::{Change, with_storage};
use primitive_ui::Input;
use serde::{Deserialize, Serialize};

const MAX_FILE_BYTES: u64 = 4096;
pub(crate) const MAX_AUTO_TURN_SECONDS: u32 = 86_400;
pub(crate) const MAX_AUTO_TURN_DISTANCE_TENTHS: i16 = 200;
pub(crate) const DEFAULT_BOOKMARK_LINES: u8 = 4;
pub(crate) const MAX_BOOKMARK_LINES: u8 = 10;
pub(crate) const DEFAULT_VERY_LONG_PRESS_TENTHS: u16 = 30;
pub(crate) const MIN_VERY_LONG_PRESS_TENTHS: u16 = 9;
pub(crate) const MAX_VERY_LONG_PRESS_TENTHS: u16 = 200;
pub(crate) const DEFAULT_TAP_INTERVAL_MS: u16 = 0;
pub(crate) const MAX_TAP_INTERVAL_MS: u16 = 2_000;
pub(crate) const DEFAULT_KEYBOARD_TAP_INTERVAL_MS: u16 = 0;
pub(crate) const DEFAULT_SELECTION_REFRESH_RATE_HZ: u8 =
    if cfg!(all(target_os = "linux", target_arch = "arm")) {
        5
    } else {
        30
    };
pub(crate) const MIN_SELECTION_REFRESH_RATE_HZ: u8 = 1;
pub(crate) const MAX_SELECTION_REFRESH_RATE_HZ: u8 = 60;
pub(crate) const DEFAULT_DOUBLE_TAP_INTERVAL_MS: u16 = 300;
pub(crate) const MIN_DOUBLE_TAP_INTERVAL_MS: u16 = 100;
pub(crate) const MAX_DOUBLE_TAP_INTERVAL_MS: u16 = 2_000;
pub(crate) const DEFAULT_TWO_FINGER_TAP_DURATION_MS: u16 = 300;
pub(crate) const MIN_TWO_FINGER_TAP_DURATION_MS: u16 = 100;
pub(crate) const MAX_TWO_FINGER_TAP_DURATION_MS: u16 = 2_000;
pub(crate) const DEFAULT_LONG_PRESS_INTERVAL_MS: u16 = 500;
pub(crate) const MIN_LONG_PRESS_INTERVAL_MS: u16 = 100;
pub(crate) const MAX_LONG_PRESS_INTERVAL_MS: u16 = 19_900;
pub(crate) const DEFAULT_SWIPE_INTERVAL_MS: u16 = 900;
pub(crate) const MIN_SWIPE_INTERVAL_MS: u16 = 100;
pub(crate) const MAX_SWIPE_INTERVAL_MS: u16 = 2_000;
pub(crate) const DEFAULT_MEMORY_ALERT_INTERVAL_MINUTES: u8 = 5;
pub(crate) const MAX_MEMORY_ALERT_INTERVAL_MINUTES: u8 = 60;
pub(crate) const DEFAULT_MEMORY_ALERT_THRESHOLD_MIB: u16 = 100;
pub(crate) const MIN_MEMORY_ALERT_THRESHOLD_MIB: u16 = 20;
pub(crate) const MAX_MEMORY_ALERT_THRESHOLD_MIB: u16 = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DurationFormat {
    #[default]
    Classic,
    Modern,
    Letters,
}

impl DurationFormat {
    pub(crate) const ALL: [Self; 3] = [Self::Classic, Self::Modern, Self::Letters];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Modern => "Modern",
            Self::Letters => "Letters",
        }
    }

    pub(crate) fn format(self, seconds: u64, without_seconds: bool) -> String {
        if without_seconds {
            let rounded = seconds.saturating_add(30) / 60;
            let hours = rounded / 60;
            let minutes = rounded % 60;
            return match self {
                Self::Classic => format!("{hours:02}:{minutes:02}"),
                Self::Modern if rounded == 0 => "0'".into(),
                Self::Modern if rounded < 60 => format!("{minutes}'"),
                Self::Modern => format!("{hours}h{minutes:02}'"),
                Self::Letters if rounded == 0 => "0m".into(),
                Self::Letters if rounded < 60 => format!("{minutes}m"),
                Self::Letters => format!("{hours}h\u{2009}{minutes}m"),
            };
        }

        if seconds == 0 {
            return match self {
                Self::Classic => "00:00:00".into(),
                Self::Modern => "0\"".into(),
                Self::Letters => "0s".into(),
            };
        }

        let hours = seconds / 3600;
        let minutes = seconds / 60 % 60;
        let seconds = seconds % 60;
        match self {
            Self::Classic => format!("{hours:02}:{minutes:02}:{seconds:02}"),
            Self::Modern if hours == 0 && minutes == 0 => format!("0'{seconds:02}\""),
            Self::Modern if hours == 0 => format!("{minutes}'{seconds:02}\""),
            Self::Modern => format!("{hours}h{minutes:02}'{seconds:02}\""),
            Self::Letters if hours == 0 && minutes == 0 => format!("0m\u{2009}{seconds}s"),
            Self::Letters if hours == 0 => format!("{minutes}m\u{2009}{seconds}s"),
            Self::Letters => format!("{hours}h\u{2009}{minutes}m\u{2009}{seconds}s"),
        }
    }

    pub(crate) fn sample(self) -> &'static str {
        match self {
            Self::Classic => "01:23:45",
            Self::Modern => "1h23'45\"",
            Self::Letters => "1h\u{2009}23m\u{2009}45s",
        }
    }
}

#[cfg(test)]
mod duration_format_tests {
    use super::DurationFormat;

    #[test]
    fn duration_formats_match_koreader_examples_and_rounding_edges() {
        assert_eq!(DurationFormat::Classic.format(5025, false), "01:23:45");
        assert_eq!(DurationFormat::Modern.format(5025, false), "1h23'45\"");
        assert_eq!(
            DurationFormat::Letters.format(5025, false),
            "1h\u{2009}23m\u{2009}45s"
        );
        assert_eq!(DurationFormat::Classic.format(30, true), "00:01");
        assert_eq!(DurationFormat::Modern.format(29, true), "0'");
        assert_eq!(DurationFormat::Modern.format(30, true), "1'");
        assert_eq!(DurationFormat::Letters.format(0, false), "0s");
        assert_eq!(DurationFormat::Letters.format(5, false), "0m\u{2009}5s");
        assert_eq!(DurationFormat::Classic.format(0, false), "00:00:00");
        assert_eq!(DurationFormat::Modern.format(0, false), "0\"");
    }

    #[test]
    fn duration_format_defaults_for_legacy_controls_and_persists_choices() {
        let legacy: super::ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.duration_format, DurationFormat::Classic);

        let chosen = super::ReadingControls {
            duration_format: DurationFormat::Letters,
            ..Default::default()
        };
        let saved = serde_json::to_value(chosen).unwrap();
        assert_eq!(saved["duration_format"], "letters");
        let restored: super::ReadingControls = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.duration_format, DurationFormat::Letters);

        let defaults = serde_json::to_value(super::ReadingControls::default()).unwrap();
        assert!(defaults.get("duration_format").is_none());
    }

    #[test]
    fn page_flipping_defaults_off_and_is_not_saved_in_global_controls() {
        let legacy: super::ReadingControls = serde_json::from_str("{}").unwrap();
        assert!(!legacy.page_flipping);

        let enabled = super::ReadingControls {
            page_flipping: true,
            ..Default::default()
        };
        let saved = serde_json::to_value(enabled).unwrap();
        assert!(saved.get("page_flipping").is_none());
        assert!(
            !serde_json::from_value::<super::ReadingControls>(saved)
                .unwrap()
                .page_flipping
        );
        // Files written by older Reader builds may contain this global flag;
        // page flipping is transient in KOReader, so reopening starts disabled.
        assert!(
            !serde_json::from_str::<super::ReadingControls>(r#"{"page_flipping":true}"#)
                .unwrap()
                .page_flipping
        );
        assert!(
            serde_json::to_value(super::ReadingControls::default())
                .unwrap()
                .get("page_flipping")
                .is_none()
        );
    }

    #[test]
    fn pdf_writeback_opening_reminder_defaults_off_and_persists_when_enabled() {
        let legacy: super::ReadingControls = serde_json::from_str("{}").unwrap();
        assert!(!legacy.pdf_writeback_reminder);

        let enabled = super::ReadingControls {
            pdf_writeback_reminder: true,
            ..Default::default()
        };
        let saved = serde_json::to_value(enabled).unwrap();
        assert_eq!(saved["pdf_writeback_reminder"], true);
        assert!(
            serde_json::from_value::<super::ReadingControls>(saved)
                .unwrap()
                .pdf_writeback_reminder
        );
        assert!(
            serde_json::to_value(super::ReadingControls::default())
                .unwrap()
                .get("pdf_writeback_reminder")
                .is_none()
        );
    }

    #[test]
    fn library_layout_defaults_to_details_and_persists_cover_mosaic() {
        let legacy: super::ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(
            legacy.library_layout,
            crate::library::LibraryLayout::Details
        );

        let chosen = super::ReadingControls {
            library_layout: crate::library::LibraryLayout::CoverMosaic,
            ..Default::default()
        };
        let saved = serde_json::to_value(chosen).unwrap();
        assert_eq!(saved["library_layout"], "cover_mosaic");
        assert_eq!(
            serde_json::from_value::<super::ReadingControls>(saved)
                .unwrap()
                .library_layout,
            crate::library::LibraryLayout::CoverMosaic
        );
        assert!(
            serde_json::to_value(super::ReadingControls::default())
                .unwrap()
                .get("library_layout")
                .is_none()
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ReadingControls {
    #[serde(skip_serializing_if = "is_default_duration_format")]
    pub duration_format: DurationFormat,
    /// Periodically warn when Reader's resident memory reaches the configured limit.
    #[serde(skip_serializing_if = "is_false")]
    pub high_memory_alert: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub high_memory_alert_interval_minutes: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub high_memory_alert_threshold_mib: Option<u16>,
    /// Reader chrome language; independent from publication and dictionary languages.
    #[serde(skip_serializing_if = "crate::app::interface_language::InterfaceLanguage::is_english")]
    pub interface_language: crate::app::interface_language::InterfaceLanguage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_sources: Option<u8>,
    #[serde(skip_serializing_if = "crate::app::eager_typography::Mode::is_default")]
    pub font_size_rendering: crate::app::eager_typography::Mode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typography_language_default: Option<crate::app::typography_settings::DefaultLanguage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub respect_embedded_languages_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hanging_punctuation_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hyphenation_default: Option<crate::HyphenationMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trust_soft_hyphens_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hyphenation_limits: Option<crate::HyphenationLimits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher_render_mode_default: Option<crate::PublisherRenderMode>,
    /// Default base styles for new books, kept separately for FictionBook formats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_stylesheet_default: Option<crate::BaseStylesheet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fictionbook_stylesheet_default: Option<crate::BaseStylesheet>,
    #[serde(skip_serializing_if = "is_false")]
    pub remember_opening_location: bool,
    #[serde(skip_serializing_if = "crate::app::back_navigation::BackPreferences::is_default")]
    pub back_navigation: crate::app::back_navigation::BackPreferences,
    #[serde(skip_serializing_if = "SkimPosition::is_default")]
    pub skim_position: SkimPosition,
    /// Session-only page-flipping mode, toggled by the upper-left corner or a binding.
    #[serde(skip)]
    pub page_flipping: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_map_tap_to_page_browser: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_map_alternative_theme: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_map_open_at_current: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_map_flat_pages: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_map_ten_page_markers: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_browser_preload_thumbnails: Option<bool>,
    #[serde(skip_serializing_if = "crate::app::reading_guides::Settings::is_default")]
    pub reading_guides: crate::app::reading_guides::Settings,
    #[serde(skip_serializing_if = "crate::library::FolderOrder::is_default")]
    pub folder_order: crate::library::FolderOrder,
    #[serde(skip_serializing_if = "crate::library::LibraryLayout::is_default")]
    pub library_layout: crate::library::LibraryLayout,
    /// KOReader's cover browser detailed list: book title, author, series
    /// and pages left instead of the file name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub library_metadata: bool,
    /// KOReader's cover browser grid columns, portrait and landscape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mosaic_columns: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mosaic_columns_landscape: Option<u8>,
    /// KOReader's "Freeze last read date of finished books".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub freeze_finished_history: bool,
    /// KOReader's "Auto-remove deleted or purged items from history".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub history_autoremove_deleted: bool,
    /// KOReader's "Shorten date/time": History rows show `yy-mm-dd` without the time.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub history_short_dates: bool,
    /// KOReader's "Show filename in Open last/previous menu items": "Last: book.epub".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub last_file_names: bool,
    /// KOReader's "Show collection mark" off: no ☆ on books in a collection.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_collection_mark: bool,
    /// KOReader's "Show hint for books with description" off.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_description_hint: bool,
    /// KOReader's "Show progress in mosaic mode" (off by default).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mosaic_progress: bool,
    /// KOReader's "Flash when displaying covers": a full refresh clears e-ink ghosting.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flash_covers: bool,
    /// KOReader's Documents "Book status" filter: one bit per hidden status,
    /// in `ReadingStatus::ALL` order.
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub hidden_statuses: u8,
    /// KOReader's "Start with": what Reader shows when it opens without a book.
    #[serde(skip_serializing_if = "StartWith::is_default")]
    pub start_with: StartWith,
    /// KOReader's "Ask to open files".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ask_to_open: bool,
    /// KOReader's "Show all files from subfolders".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flat_view: bool,
    /// KOReader's image viewer "Auto-rotate for best fit".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub image_auto_rotate: bool,
    /// KOReader's detailed list series place: 0 after the author, 1 after the
    /// title, 2 hidden.
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub library_series_place: u8,
    /// KOReader's detailed list progress: 0 pages left, 1 pages read, 2
    /// percent, 3 hidden.
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub library_progress_style: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_rows: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_max_lines: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_context_words: Option<u8>,
    pub hide_nonlinear_default: bool,
    #[serde(skip_serializing_if = "crate::highlight_style::HighlightStyle::is_default")]
    pub highlight_style: crate::highlight_style::HighlightStyle,
    #[serde(skip_serializing_if = "crate::highlight_style::HighlightColor::is_default")]
    pub highlight_color: crate::highlight_style::HighlightColor,
    /// Stock's reader-wide opt-in; the current book supplies its saved color.
    pub selection_uses_highlight_color: bool,
    #[serde(skip_serializing_if = "crate::highlight_style::NoteMarker::is_default")]
    pub note_marker: crate::highlight_style::NoteMarker,
    #[serde(skip_serializing_if = "crate::highlight_style::Appearance::is_default")]
    pub highlight_appearance: crate::highlight_style::Appearance,
    /// Show KOReader's PDF write-back state when a PDF is opened.
    #[serde(skip_serializing_if = "is_false")]
    pub pdf_writeback_reminder: bool,
    /// KOReader's global `highlight_write_into_pdf`: a PDF opened for the first
    /// time starts with highlight write-back on.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pdf_writeback_default: bool,
    #[serde(skip_serializing_if = "SelectionPopupPosition::is_default")]
    pub selection_popup_position: SelectionPopupPosition,
    #[serde(skip_serializing_if = "SelectionLongPressAction::is_default")]
    pub selection_long_press_action: SelectionLongPressAction,
    #[serde(skip_serializing_if = "HighlightPrompt::is_default")]
    pub highlight_prompt: HighlightPrompt,
    /// `None` follows KOReader's default: open a dictionary for a held single word.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictionary_on_single_word: Option<bool>,
    /// `None` follows KOReader's default: auto-scroll selections at reading corners.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection_corner_scroll: Option<bool>,
    #[serde(skip_serializing_if = "is_false")]
    pub ignore_corner_holds: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_hold_pause_seconds: Option<u8>,
    #[serde(skip_serializing_if = "is_false")]
    pub double_tap_page_jump: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap_interval_ms: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard_tap_interval_ms: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection_refresh_rate_hz: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub double_tap_interval_ms: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub two_finger_tap_duration_ms: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_press_interval_ms: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swipe_interval_ms: Option<u16>,
    #[serde(skip_serializing_if = "crate::app::scrolling::Method::is_default")]
    pub scroll_method: crate::app::scrolling::Method,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll_delay_ms: Option<u16>,
    /// Seconds in tenths. `None` retains KOReader's three-second default in legacy settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub very_long_press_tenths: Option<u16>,
    pub night_pages: bool,
    /// None keeps ordinary link taps enabled in older saved controls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap_links: Option<bool>,
    #[serde(skip_serializing_if = "is_false")]
    pub ignore_external_link_taps: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub larger_tap_area_for_links: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub swipe_to_go_back: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub swipe_to_follow_nearest_link: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swipe_ignore_external_links: Option<bool>,
    #[serde(skip_serializing_if = "is_false")]
    pub swipe_to_latest_bookmark: bool,
    pub footnote_popups: bool,
    pub prefer_footnotes: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub footnote_book_font: bool,
    /// None follows the stock default of justified footnote text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footnote_justify: Option<bool>,
    #[serde(skip_serializing_if = "crate::footnotes::font_size::FontSize::is_default")]
    pub footnote_font_size: crate::footnotes::font_size::FontSize,
    /// Show the all-results list when Find is used on selected text.
    #[serde(skip_serializing_if = "is_false")]
    pub selection_search_all: bool,
    /// Temporarily fit fixed pages during directional text search.
    #[serde(skip_serializing_if = "is_false")]
    pub fixed_search_full_page: bool,
    /// Legacy global tap-only mirroring for publications without an explicit direction.
    pub left_touch: bool,
    pub large_toolbar: bool,
    pub disable_page_taps: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub disable_page_swipes: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub page_swipes_while_locked: bool,
    #[serde(skip_serializing_if = "crate::app::page_turn_settings::Zones::is_default")]
    pub page_turn_zones: crate::app::page_turn_settings::Zones,
    #[serde(skip_serializing_if = "crate::app::page_turn_settings::Sizes::is_default")]
    pub page_turn_sizes: crate::app::page_turn_settings::Sizes,
    #[serde(skip_serializing_if = "crate::app::page_turn_settings::Order::is_default")]
    pub touch_turn_order: crate::app::page_turn_settings::Order,
    #[serde(skip_serializing_if = "is_false")]
    pub mirror_document_dialogs: bool,
    /// Swap the physical previous/next page inputs, matching KOReader's device option.
    #[serde(skip_serializing_if = "is_false")]
    pub invert_page_turn_buttons: bool,
    pub page_refresh: PageRefresh,
    #[serde(skip_serializing_if = "CustomRefreshRates::is_default")]
    pub custom_refresh_rates: CustomRefreshRates,
    /// `None` keeps night pages on the regular refresh rate, as older profiles do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub night_page_refresh: Option<PageRefresh>,
    /// Full refresh when a page turn crosses a chapter boundary (KOReader's
    /// refresh_on_chapter_boundaries).
    #[serde(skip_serializing_if = "is_false")]
    pub refresh_on_chapter_boundaries: bool,
    /// Skip KOReader's forward refresh on the second page after a chapter heading.
    #[serde(skip_serializing_if = "is_false")]
    pub no_refresh_on_second_chapter_page: bool,
    /// Pages with pictures get a full refresh unless this is set (KOReader's
    /// refresh_on_pages_with_images, on by default).
    #[serde(skip_serializing_if = "is_false")]
    pub no_refresh_on_pictures: bool,
    /// Persistent KOReader-style page-turn timeout, retained when turns are disabled.
    pub auto_turn_seconds: u32,
    /// Enabled separately so turning automatic movement off keeps the last timeout.
    pub auto_turn_enabled: bool,
    /// Signed movement distance in tenths of a page. Zero is the legacy 100% default.
    pub auto_turn_distance_tenths: i16,
    /// Older profiles only applied this choice to edge activation.
    #[serde(rename = "both_toolbars", skip_serializing_if = "Option::is_none")]
    pub legacy_both_toolbars: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_show_bottom_menu: Option<bool>,
    pub orientation: ReadingOrientation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflow_orientation_default: Option<ReadingOrientation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_orientation_default: Option<ReadingOrientation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticky_orientation: Option<ReadingOrientation>,
    pub palette: ScreenPalette,
    pub status_bar: StatusBar,
    /// Sort in-book bookmark rows by creation time instead of document location.
    pub bookmark_sort_by_date: bool,
    /// Reverse the selected in-book bookmark ordering.
    pub bookmark_reverse: bool,
    /// Text shown for each saved highlight in the in-book annotations list.
    pub annotation_list_text: AnnotationListText,
    /// Default thumbnail number density for books without their own choice.
    #[serde(skip_serializing_if = "crate::library::PageBrowserNumbers::is_default")]
    pub page_browser_numbers_default: crate::library::PageBrowserNumbers,
    /// Reader-wide appearance of the in-book saved marks list.
    #[serde(skip_serializing_if = "ListDensity::is_default")]
    pub bookmark_density: ListDensity,
    /// Fit more bookmark or note text inside the same fixed-height row.
    #[serde(skip_serializing_if = "is_false")]
    pub bookmark_shrink_to_fit: bool,
    /// Flexible in-book mark rows are disabled when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bookmark_max_lines: Option<u8>,
    /// A saved profile from before this switch keeps its existing separators.
    #[serde(default = "legacy_bookmark_separators")]
    pub bookmark_list_separators: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub bookmark_show_highlight_colors: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub bookmark_show_default_color: bool,
    /// Reader-wide appearance of the Contents list.
    #[serde(skip_serializing_if = "ListDensity::is_default")]
    pub contents_density: ListDensity,
    /// Show the known length of each Contents section beside its heading.
    #[serde(skip_serializing_if = "is_false")]
    pub contents_chapter_lengths: bool,
    /// `None` follows KOReader's default of using dot leaders in Contents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contents_dot_leaders: Option<bool>,
    /// Bitset of reading metrics shown when `status_bar` is `Custom`.
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub footer_items: u32,
    #[serde(skip_serializing_if = "FooterOrder::is_default")]
    pub footer_order: FooterOrder,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer_item_cycle: Option<FooterItemCycle>,
    #[serde(skip_serializing_if = "FooterSeparator::is_default")]
    pub footer_separator: FooterSeparator,
    /// Show KOReader's optional hairline above the status footer.
    #[serde(skip_serializing_if = "is_false")]
    pub footer_horizontal_separator: bool,
    #[serde(skip_serializing_if = "FooterSymbolStyle::is_default")]
    pub footer_symbol_style: FooterSymbolStyle,
    #[serde(skip_serializing_if = "FooterAlignment::is_default")]
    pub footer_alignment: FooterAlignment,
    #[serde(skip_serializing_if = "is_false")]
    pub footer_pages_left_include_current: bool,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub footer_percentage_digits: u8,
    #[serde(skip_serializing_if = "FooterTrackPosition::is_default")]
    pub footer_track_position: FooterTrackPosition,
    #[serde(skip_serializing_if = "FooterTrackThickness::is_default")]
    pub footer_track_thickness: FooterTrackThickness,
    /// Minimum share reserved for the progress track; `None` keeps KOReader's 20% default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer_track_min_width_pct: Option<u8>,
    /// Anchor the Alongside track to the minimum width instead of using all remaining space.
    #[serde(skip_serializing_if = "is_false")]
    pub footer_track_lock_min_width: bool,
    /// Horizontal progress-track inset; `None` keeps KOReader's 10 px default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer_track_margin_width: Option<u8>,
    /// KOReader's progress bar heights (`progress_style_thin_height`, 1 to 12,
    /// default 3; `progress_style_thick_height`, 5 to 28, default 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer_track_thin_height: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer_track_thick_height: Option<u8>,
    /// Show the reading session's starting location on the progress track.
    #[serde(skip_serializing_if = "is_false")]
    pub footer_initial_marker: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub footer_auto_refresh: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub footer_hide_inactive: bool,
    /// Use a 12-hour display clock in Reader. The device's clock and time zone remain system settings.
    #[serde(skip_serializing_if = "is_false")]
    pub twelve_hour_clock: bool,
    /// Hide the custom footer battery item when the charge is above this level; absent keeps 100%.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer_battery_hide_threshold: Option<u8>,
    /// KOReader-compatible logical footer text size; absent keeps 14 (28 px in Reader chrome).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer_item_font_size: Option<u8>,
    /// KOReader's optional bold weight for status footer text.
    #[serde(skip_serializing_if = "is_false")]
    pub footer_item_bold: bool,
    #[serde(skip_serializing_if = "FooterTextWidths::is_default")]
    pub footer_text_widths: FooterTextWidths,
    /// KOReader's status item container height in logical screen units (7–98).
    /// `None` keeps the stock default of 14.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer_container_height: Option<u8>,
    /// KOReader's bottom padding for the footer container in logical units (0–49).
    /// `None` keeps the stock default of 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer_container_bottom_margin: Option<u8>,
    #[serde(skip_serializing_if = "TopHeader::is_default")]
    pub top_header: TopHeader,
    #[serde(skip_serializing_if = "ChapterMarkerWidth::is_default")]
    pub chapter_marker_width: ChapterMarkerWidth,
    pub overlap_footer: bool,
    pub footer_scope: ProgressScope,
    pub hide_chapter_markers: bool,
    pub footer_all_at_once: bool,
    pub footer_combined_time: Option<ProgressScope>,
    pub footer_tap_locked: bool,
    pub skim_on_footer_hold: bool,
    pub menu_activation: MenuActivation,
    pub numbering: NumberingDefaults,
    pub end_action: EndAction,
    pub finish_at_end: bool,
    #[serde(default = "legacy_metadata_save")]
    pub metadata_save: MetadataSave,
}

fn is_default_duration_format(value: &DurationFormat) -> bool {
    *value == DurationFormat::default()
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SkimPosition {
    Top,
    #[default]
    Center,
    Bottom,
}

impl SkimPosition {
    pub(crate) const ALL: [Self; 3] = [Self::Top, Self::Center, Self::Bottom];

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Center => "Center",
            Self::Bottom => "Bottom",
        }
    }
}

/// KOReader keeps the list density separate from the document's layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ListDensity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows_per_page: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u8>,
}

impl ListDensity {
    pub(crate) const MIN_ROWS: u8 = 6;
    pub(crate) const MAX_ROWS: u8 = 24;
    pub(crate) const DEFAULT_ROWS: u8 = 14;
    pub(crate) const MIN_FONT: u8 = 10;
    pub(crate) const MAX_FONT: u8 = 72;

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn rows(self) -> u8 {
        self.rows_per_page
            .filter(|rows| (Self::MIN_ROWS..=Self::MAX_ROWS).contains(rows))
            .unwrap_or(Self::DEFAULT_ROWS)
    }

    pub(crate) fn automatic_font(self) -> u8 {
        // KOReader Menu.getItemFontSize, ranging from 24 at six rows to 14 at 24.
        ((24 * 18 - u16::from(self.rows() - Self::MIN_ROWS) * 10) / 18) as u8
    }

    pub(crate) fn explicit_font(self) -> Option<u8> {
        self.font_size
            .filter(|size| (Self::MIN_FONT..=Self::MAX_FONT).contains(size))
    }

    pub(crate) fn font(self) -> u8 {
        self.explicit_font()
            .unwrap_or_else(|| self.automatic_font())
    }
}

/// KOReader's optional top status line for reflowable documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct TopHeader {
    /// Activation in profiles written before the per-book control.
    #[serde(rename = "enabled")]
    pub legacy_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_default: Option<bool>,
    pub auto_refresh: bool,
    pub title: bool,
    pub author: bool,
    pub clock: bool,
    pub page_number: bool,
    pub page_count: bool,
    pub reading_percent: bool,
    pub chapter_marks: bool,
    pub battery: HeaderBattery,
    pub font_size: u8,
}

impl Default for TopHeader {
    fn default() -> Self {
        Self {
            legacy_enabled: false,
            book_default: None,
            auto_refresh: true,
            title: true,
            author: true,
            clock: true,
            page_number: true,
            page_count: true,
            reading_percent: false,
            chapter_marks: true,
            battery: HeaderBattery::Icon,
            font_size: Self::FONT_INITIAL,
        }
    }
}

impl TopHeader {
    pub(crate) const HEIGHT: u32 = 48;
    pub(crate) const FONT_MIN: u8 = 8;
    pub(crate) const FONT_MAX: u8 = 36;
    pub(crate) const FONT_INITIAL: u8 = 20;
    // KOReader's spinner reset differs from its initial rendering fallback.
    pub(crate) const FONT_PICKER_DEFAULT: u8 = 14;

    pub(crate) fn default_enabled(self) -> bool {
        self.book_default.unwrap_or(self.legacy_enabled)
    }

    pub(crate) fn height(enabled: bool, scrolling: bool) -> u32 {
        if enabled && !scrolling {
            Self::HEIGHT
        } else {
            0
        }
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn font_size(self) -> u8 {
        self.font_size.clamp(Self::FONT_MIN, Self::FONT_MAX)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HeaderBattery {
    Off,
    #[default]
    Icon,
    Percentage,
}

impl HeaderBattery {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Icon => "Battery icon",
            Self::Percentage => "Battery percentage",
        }
    }
}

/// Where the selected-text action panel appears over the reading page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SelectionPopupPosition {
    Top,
    #[default]
    Center,
    Bottom,
    Highlight,
}

/// The excerpt and note presentation used for saved highlights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AnnotationListText {
    HighlightedText,
    HighlightAndNote,
    #[default]
    NoteIfSet,
}

impl AnnotationListText {
    pub(crate) const ALL: [Self; 3] = [
        Self::HighlightedText,
        Self::HighlightAndNote,
        Self::NoteIfSet,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::HighlightedText => "Highlighted text",
            Self::HighlightAndNote => "Highlighted text and note",
            Self::NoteIfSet => "Note if set, otherwise highlighted text",
        }
    }
}

impl SelectionPopupPosition {
    pub(crate) const ALL: [Self; 4] = [Self::Top, Self::Center, Self::Bottom, Self::Highlight];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Center => "Center",
            Self::Bottom => "Bottom",
            Self::Highlight => "By selected text",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Default action for a held word when it is not handled by the single-word dictionary rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SelectionLongPressAction {
    #[default]
    Ask,
    Nothing,
    Highlight,
    Select,
    Note,
    Translate,
    Wikipedia,
    Dictionary,
    Search,
}

impl SelectionLongPressAction {
    pub(crate) const ALL: [Self; 9] = [
        Self::Ask,
        Self::Nothing,
        Self::Highlight,
        Self::Select,
        Self::Note,
        Self::Translate,
        Self::Wikipedia,
        Self::Dictionary,
        Self::Search,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ask => "Ask with popup dialog",
            Self::Nothing => "Do nothing",
            Self::Highlight => "Highlight",
            Self::Select => "Select and highlight",
            Self::Note => "Add note",
            Self::Translate => "Translate",
            Self::Wikipedia => "Wikipedia",
            Self::Dictionary => "Dictionary",
            Self::Search => "Full-text search",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Ask for a highlight's appearance before saving it, matching KOReader's
/// optional highlight prompt while keeping the reader's default one-tap flow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HighlightPrompt {
    #[default]
    None,
    Style,
    Color,
    StyleAndColor,
}

impl HighlightPrompt {
    pub(crate) const ALL: [Self; 4] = [Self::None, Self::Style, Self::Color, Self::StyleAndColor];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Style => "Style",
            Self::Color => "Color",
            Self::StyleAndColor => "Style and color",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MetadataSave {
    CloseOrSleep,
    FiveMinutes,
    #[default]
    FifteenMinutes,
    ThirtyMinutes,
    OneHour,
    AfterChange,
}

fn legacy_metadata_save() -> MetadataSave {
    MetadataSave::AfterChange
}

impl MetadataSave {
    pub const ALL: [Self; 6] = [
        Self::CloseOrSleep,
        Self::FiveMinutes,
        Self::FifteenMinutes,
        Self::ThirtyMinutes,
        Self::OneHour,
        Self::AfterChange,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CloseOrSleep => "On close or sleep",
            Self::FiveMinutes => "Every 5 minutes",
            Self::FifteenMinutes => "Every 15 minutes",
            Self::ThirtyMinutes => "Every 30 minutes",
            Self::OneHour => "Every 60 minutes",
            Self::AfterChange => "After each change",
        }
    }

    pub fn interval(self) -> Option<Duration> {
        let minutes = match self {
            Self::FiveMinutes => 5,
            Self::FifteenMinutes => 15,
            Self::ThirtyMinutes => 30,
            Self::OneHour => 60,
            Self::CloseOrSleep | Self::AfterChange => return None,
        };
        Some(Duration::from_secs(60 * minutes))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EndAction {
    #[default]
    Ask,
    Stay,
    Status,
    Next,
    Beginning,
    Library,
    Finish,
    StatusThenLibrary,
    Delete,
}

impl EndAction {
    pub const ALL: [Self; 9] = [
        Self::Ask,
        Self::Stay,
        Self::Status,
        Self::Next,
        Self::Beginning,
        Self::Library,
        Self::Finish,
        Self::StatusThenLibrary,
        Self::Delete,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ask => "Show actions",
            Self::Stay => "Stay on the last page",
            Self::Status => "Show book status",
            Self::Next => "Open next file",
            Self::Beginning => "Go to beginning",
            Self::Library => "Return to Library",
            Self::Finish => "Mark as finished",
            Self::StatusThenLibrary => "Show book status, then Library",
            Self::Delete => "Ask to delete the file",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct NumberingDefaults {
    pub stride: Option<u16>,
    pub override_publisher: bool,
    pub prompt_publisher: bool,
    pub footer: bool,
    pub margins: bool,
    pub label_size: u8,
}

impl Default for NumberingDefaults {
    fn default() -> Self {
        Self {
            stride: None,
            override_publisher: false,
            prompt_publisher: false,
            footer: false,
            margins: false,
            label_size: 14,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MenuActivation {
    #[default]
    TapAndSwipe,
    Tap,
    Swipe,
}

impl MenuActivation {
    pub fn label(self) -> &'static str {
        match self {
            Self::TapAndSwipe => "Tap and swipe",
            Self::Tap => "Tap",
            Self::Swipe => "Swipe",
        }
    }

    pub(crate) fn allows_tap(self) -> bool {
        self != Self::Swipe
    }

    pub(crate) fn allows_swipe(self) -> bool {
        self != Self::Tap
    }

    pub(crate) fn toggle_tap(self) -> Self {
        if self.allows_tap() {
            Self::Swipe
        } else {
            Self::TapAndSwipe
        }
    }

    pub(crate) fn toggle_swipe(self) -> Self {
        if self.allows_swipe() {
            Self::Tap
        } else {
            Self::TapAndSwipe
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StatusBar {
    PageNumbers,
    Progress,
    #[default]
    Chapter,
    Remaining,
    ChapterTime,
    BookTime,
    Custom,
    Minimal,
}

impl StatusBar {
    pub fn label(self) -> &'static str {
        match self {
            Self::PageNumbers => "Page numbers",
            Self::Progress => "Book progress",
            Self::Chapter => "Chapter and page",
            Self::Remaining => "Chapter pages left",
            Self::ChapterTime => "Chapter time left",
            Self::BookTime => "Book time left",
            Self::Custom => "Custom items",
            Self::Minimal => "Minimal",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::PageNumbers => Self::Progress,
            Self::Progress => Self::Chapter,
            Self::Chapter => Self::Remaining,
            Self::Remaining => Self::ChapterTime,
            Self::ChapterTime => Self::BookTime,
            Self::BookTime => Self::Custom,
            Self::Custom => Self::Minimal,
            Self::Minimal => Self::PageNumbers,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct FooterItemCycle {
    /// The unselected step hides the status until the next tap.
    pub selected: Option<FooterItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub(crate) enum FooterItem {
    CurrentPage,
    ChapterTitle,
    BookProgress,
    ChapterPagesLeft,
    BookPagesLeft,
    ChapterTimeLeft,
    BookTimeLeft,
    BookTitle,
    Author,
    BookmarkCount,
    CurrentTime,
    BatteryPercentage,
    PageTurningInverted,
    CustomText,
    ChapterProgress,
    DynamicFiller,
    BrightnessLevel,
    WarmthLevel,
    MemoryUsage,
    WifiStatus,
}

impl FooterItem {
    pub(crate) const ALL: [Self; 20] = [
        Self::CurrentPage,
        Self::ChapterTitle,
        Self::BookProgress,
        Self::ChapterPagesLeft,
        Self::BookPagesLeft,
        Self::ChapterTimeLeft,
        Self::BookTimeLeft,
        Self::BookTitle,
        Self::Author,
        Self::BookmarkCount,
        Self::CurrentTime,
        Self::BatteryPercentage,
        Self::PageTurningInverted,
        Self::CustomText,
        Self::ChapterProgress,
        Self::DynamicFiller,
        Self::BrightnessLevel,
        Self::WarmthLevel,
        Self::MemoryUsage,
        Self::WifiStatus,
    ];

    pub(crate) const DEFAULT_MASK: u32 =
        Self::CurrentPage.bit() | Self::BookProgress.bit() | Self::ChapterPagesLeft.bit();

    pub(crate) const fn bit(self) -> u32 {
        1 << self as u8
    }

    pub(crate) fn ordered(order: FooterOrder) -> [Self; Self::ALL.len()] {
        let mut items = Self::ALL;
        let mut seen = 0u32;
        let mut count = 0;
        let mut append = |item: Self| {
            if seen & item.bit() == 0 {
                items[count] = item;
                count += 1;
                seen |= item.bit();
            }
        };
        match order {
            FooterOrder::Legacy(packed) => {
                for position in 0..16 {
                    append(Self::ALL[((packed >> (position * 4)) & 0xf) as usize]);
                }
            }
            FooterOrder::Explicit(explicit) => explicit.into_iter().for_each(&mut append),
        }
        Self::ALL.into_iter().for_each(&mut append);
        items
    }

    pub(crate) fn move_order(order: FooterOrder, item: Self, direction: i8) -> FooterOrder {
        let mut items = Self::ordered(order);
        let Some(index) = items.iter().position(|candidate| *candidate == item) else {
            return order;
        };
        let target = match direction {
            -1 => index.checked_sub(1),
            1 => (index + 1 < items.len()).then_some(index + 1),
            _ => None,
        };
        let Some(target) = target else {
            return order;
        };
        items.swap(index, target);
        FooterOrder::Explicit(items)
    }

    pub(crate) fn can_cycle(self) -> bool {
        self != Self::DynamicFiller
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::CurrentPage => "Current page",
            Self::ChapterTitle => "Chapter title",
            Self::BookProgress => "Book progress",
            Self::ChapterPagesLeft => "Pages left in chapter",
            Self::BookPagesLeft => "Pages left in book",
            Self::ChapterTimeLeft => "Time left in chapter",
            Self::BookTimeLeft => "Time left in book",
            Self::BookTitle => "Book title",
            Self::Author => "Author",
            Self::BookmarkCount => "Bookmark count",
            Self::CurrentTime => "Current time",
            Self::BatteryPercentage => "Battery percentage",
            Self::PageTurningInverted => "Page turning inverted",
            Self::CustomText => "Custom text",
            Self::ChapterProgress => "Current page in chapter",
            Self::DynamicFiller => "Dynamic filler",
            Self::BrightnessLevel => "Brightness level",
            Self::WarmthLevel => "Warmth level",
            Self::MemoryUsage => "Memory usage",
            Self::WifiStatus => "Wi-Fi status",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FooterTextItem {
    Author,
    BookTitle,
    ChapterTitle,
}

impl FooterTextItem {
    pub(crate) const ALL: [Self; 3] = [Self::Author, Self::BookTitle, Self::ChapterTitle];
    pub(crate) const MIN: u8 = 10;
    pub(crate) const MAX: u8 = 100;
    pub(crate) const DEFAULT: u8 = 30;

    pub(crate) fn for_item(item: FooterItem) -> Option<Self> {
        match item {
            FooterItem::Author => Some(Self::Author),
            FooterItem::BookTitle => Some(Self::BookTitle),
            FooterItem::ChapterTitle => Some(Self::ChapterTitle),
            _ => None,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Author => "Book author",
            Self::BookTitle => "Book title",
            Self::ChapterTitle => "Chapter title",
        }
    }

    pub(crate) fn width_label(self) -> &'static str {
        match self {
            Self::Author => "Book author width",
            Self::BookTitle => "Book title width",
            Self::ChapterTitle => "Chapter title width",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct FooterTextWidths {
    author: u8,
    book_title: u8,
    chapter_title: u8,
}

impl Default for FooterTextWidths {
    fn default() -> Self {
        Self {
            author: FooterTextItem::DEFAULT,
            book_title: FooterTextItem::DEFAULT,
            chapter_title: FooterTextItem::DEFAULT,
        }
    }
}

impl FooterTextWidths {
    pub(crate) fn get(self, item: FooterTextItem) -> u8 {
        let width = match item {
            FooterTextItem::Author => self.author,
            FooterTextItem::BookTitle => self.book_title,
            FooterTextItem::ChapterTitle => self.chapter_title,
        };
        width.clamp(FooterTextItem::MIN, FooterTextItem::MAX)
    }

    pub(crate) fn set(&mut self, item: FooterTextItem, width: u8) {
        let stored = match item {
            FooterTextItem::Author => &mut self.author,
            FooterTextItem::BookTitle => &mut self.book_title,
            FooterTextItem::ChapterTitle => &mut self.chapter_title,
        };
        *stored = width.clamp(FooterTextItem::MIN, FooterTextItem::MAX);
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The existing numeric order stores sixteen four-bit item indexes. Explicit
/// orders support newer items while still opening old settings and presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(crate) enum FooterOrder {
    Legacy(u64),
    Explicit([FooterItem; FooterItem::ALL.len()]),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum FooterOrderRepr {
    Legacy(u64),
    Explicit(Vec<FooterItem>),
}

impl<'de> Deserialize<'de> for FooterOrder {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let representation = FooterOrderRepr::deserialize(deserializer)?;
        match representation {
            FooterOrderRepr::Legacy(packed) => Ok(Self::Legacy(packed)),
            FooterOrderRepr::Explicit(saved) => {
                let mut items = FooterItem::ALL;
                let mut seen = 0u32;
                let mut count = 0;
                for item in saved.into_iter().take(items.len()) {
                    if seen & item.bit() == 0 {
                        items[count] = item;
                        count += 1;
                        seen |= item.bit();
                    }
                }
                for item in FooterItem::ALL {
                    if seen & item.bit() == 0 {
                        items[count] = item;
                        count += 1;
                        seen |= item.bit();
                    }
                }
                Ok(Self::Explicit(items))
            }
        }
    }
}

impl Default for FooterOrder {
    fn default() -> Self {
        Self::Legacy(0)
    }
}

impl FooterOrder {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FooterSeparator {
    #[default]
    Hyphen,
    Bar,
    Bullet,
    Dot,
    None,
}

/// Prefixes for the selected custom status items, following KOReader's three styles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FooterSymbolStyle {
    #[default]
    Icons,
    Letters,
    Compact,
}

impl FooterSymbolStyle {
    const ALL: [Self; 3] = [Self::Icons, Self::Letters, Self::Compact];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Icons => "Icons",
            Self::Letters => "Letters",
            Self::Compact => "Compact",
        }
    }

    pub(crate) fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|value| *value == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub(crate) fn prefix(self, item: FooterItem) -> &'static str {
        match self {
            Self::Icons => match item {
                FooterItem::CurrentPage
                | FooterItem::ChapterTitle
                | FooterItem::BookProgress
                | FooterItem::ChapterPagesLeft
                | FooterItem::BookPagesLeft
                | FooterItem::ChapterTimeLeft
                | FooterItem::BookTimeLeft
                | FooterItem::BookTitle
                | FooterItem::Author
                | FooterItem::BookmarkCount
                | FooterItem::CurrentTime
                | FooterItem::BatteryPercentage
                | FooterItem::PageTurningInverted
                | FooterItem::CustomText
                | FooterItem::ChapterProgress
                | FooterItem::DynamicFiller
                | FooterItem::BrightnessLevel
                | FooterItem::WarmthLevel
                | FooterItem::MemoryUsage
                | FooterItem::WifiStatus => "",
            },
            Self::Letters => match item {
                FooterItem::CurrentPage => "P: ",
                FooterItem::ChapterTitle => "C: ",
                FooterItem::BookProgress => "R: ",
                FooterItem::ChapterPagesLeft => "=> ",
                FooterItem::BookPagesLeft => "-> ",
                FooterItem::ChapterTimeLeft => "TC: ",
                FooterItem::BookTimeLeft => "TB: ",
                FooterItem::BookTitle => "B: ",
                FooterItem::Author => "A: ",
                FooterItem::BookmarkCount => "BM: ",
                FooterItem::CurrentTime => "",
                FooterItem::BatteryPercentage => "B: ",
                FooterItem::BrightnessLevel => "L: ",
                FooterItem::WarmthLevel => "LW: ",
                FooterItem::MemoryUsage => "M: ",
                FooterItem::WifiStatus => "W: ",
                FooterItem::PageTurningInverted => "Pg: ",
                FooterItem::CustomText => "CT: ",
                FooterItem::ChapterProgress | FooterItem::DynamicFiller => "",
            },
            Self::Compact => match item {
                FooterItem::CurrentPage => "P ",
                FooterItem::ChapterTitle => "C ",
                FooterItem::BookProgress => "",
                FooterItem::ChapterPagesLeft => "> ",
                FooterItem::BookPagesLeft => ">> ",
                FooterItem::ChapterTimeLeft => "T ",
                FooterItem::BookTimeLeft => "",
                FooterItem::BookTitle | FooterItem::Author | FooterItem::CurrentTime => "",
                FooterItem::BookmarkCount => "BM ",
                FooterItem::BatteryPercentage => "B ",
                FooterItem::BrightnessLevel => "L ",
                FooterItem::WarmthLevel => "W ",
                FooterItem::MemoryUsage => "M ",
                FooterItem::WifiStatus => "W ",
                FooterItem::PageTurningInverted => "⇄ ",
                FooterItem::CustomText
                | FooterItem::ChapterProgress
                | FooterItem::DynamicFiller => "",
            },
        }
    }

    pub(crate) fn prefix_for(self, item: FooterItem, inverted: bool) -> &'static str {
        if item == FooterItem::PageTurningInverted && self == Self::Compact {
            if inverted { "⇄ " } else { "⇉ " }
        } else {
            self.prefix(item)
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Horizontal placement for the status text inside the reading footer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FooterAlignment {
    #[default]
    Left,
    Center,
    Right,
}

impl FooterAlignment {
    const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }

    pub(crate) fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|value| *value == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl FooterSeparator {
    const ALL: [Self; 5] = [Self::Hyphen, Self::Bar, Self::Bullet, Self::Dot, Self::None];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Hyphen => "Hyphen (-)",
            Self::Bar => "Vertical bar (|)",
            Self::Bullet => "Bullet (•)",
            Self::Dot => "Dot (·)",
            Self::None => "No separator",
        }
    }

    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Hyphen => " - ",
            Self::Bar => " | ",
            Self::Bullet => " • ",
            Self::Dot => " · ",
            Self::None => "  ",
        }
    }

    pub(crate) fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|value| *value == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Where the reading progress track sits within the compact page footer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FooterTrackPosition {
    Above,
    Alongside,
    #[default]
    Below,
}

impl FooterTrackPosition {
    const ALL: [Self; 3] = [Self::Above, Self::Alongside, Self::Below];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Above => "Above status text",
            Self::Alongside => "Alongside status text",
            Self::Below => "Below status text",
        }
    }

    pub(crate) fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|value| *value == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Height of the visible progress track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FooterTrackThickness {
    Thin,
    #[default]
    Thick,
}

impl FooterTrackThickness {
    const ALL: [Self; 2] = [Self::Thin, Self::Thick];

    /// The editable height range for this style (KOReader's spinner limits).
    pub(crate) const fn height_range(self) -> std::ops::RangeInclusive<u8> {
        match self {
            Self::Thin => 1..=12,
            Self::Thick => 5..=28,
        }
    }

    pub(crate) const fn height(self) -> i32 {
        match self {
            Self::Thin => 3,
            Self::Thick => 7,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Thin => "Thin",
            Self::Thick => "Thick",
        }
    }

    pub(crate) fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|value| *value == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Chapter tick thickness in the progress track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ChapterMarkerWidth {
    Thin,
    #[default]
    Medium,
    Thick,
}

impl ChapterMarkerWidth {
    const ALL: [Self; 3] = [Self::Thin, Self::Medium, Self::Thick];

    pub(crate) const fn width(self) -> i32 {
        match self {
            Self::Thin => 1,
            Self::Medium => 2,
            Self::Thick => 3,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Thin => "Thin",
            Self::Medium => "Medium",
            Self::Thick => "Thick",
        }
    }

    pub(crate) fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|value| *value == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProgressScope {
    #[default]
    Book,
    Chapter,
    Off,
}

impl ProgressScope {
    pub fn next(self) -> Self {
        match self {
            Self::Book => Self::Chapter,
            Self::Chapter => Self::Off,
            Self::Off => Self::Book,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Book => "Whole book",
            Self::Chapter => "Current chapter",
            Self::Off => "Off",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReadingOrientation {
    #[default]
    FollowLauncher,
    Upright,
    UpsideDown,
    LandscapeLeft,
    LandscapeRight,
}

impl ReadingOrientation {
    pub const ALL: [Self; 3] = [Self::FollowLauncher, Self::Upright, Self::UpsideDown];

    pub fn is_landscape(self) -> bool {
        matches!(self, Self::LandscapeLeft | Self::LandscapeRight)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::FollowLauncher => "Follow Launcher",
            Self::Upright => "Upright",
            Self::UpsideDown => "Upside down",
            Self::LandscapeLeft => "Landscape left",
            Self::LandscapeRight => "Landscape right",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::FollowLauncher => Self::Upright,
            Self::Upright => Self::UpsideDown,
            Self::UpsideDown | Self::LandscapeLeft | Self::LandscapeRight => Self::FollowLauncher,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScreenPalette {
    #[default]
    FollowLauncher,
    Light,
    Dark,
}

impl ScreenPalette {
    pub fn label(self) -> &'static str {
        match self {
            Self::FollowLauncher => "Follow Launcher",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::FollowLauncher => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::FollowLauncher,
        }
    }

    pub fn inverted(self) -> Option<bool> {
        match self {
            Self::FollowLauncher => None,
            Self::Light => Some(false),
            Self::Dark => Some(true),
        }
    }
}

/// The theme of Primitive Launcher, the system layer. Opened from the launcher (`PRIMITIVE_LAUNCHER=1`), the whole
/// Reader follows the launcher's dark mode, its menus and its pages, and has no light or dark switch of its own.
/// The launcher asks for a redraw (SIGUSR1) when its theme changes; the app kit reads the theme again for the menus,
/// and Reader reads it again for the pages each time it draws.
#[derive(Debug)]
pub(crate) struct SystemTheme {
    settings: PathBuf,
    dark: Cell<bool>,
    rotation: Cell<LauncherRotation>,
    auto_rotation: Cell<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LauncherRotation {
    #[default]
    Upright,
    UpsideDown,
}

impl SystemTheme {
    /// The launcher's theme, or `None` when Reader was not opened from the launcher.
    pub fn from_env() -> Option<Self> {
        if std::env::var("PRIMITIVE_LAUNCHER").as_deref() != Ok("1") {
            return None;
        }
        let launcher = std::env::var_os("KL_DIR")
            .map_or_else(|| PathBuf::from("/mnt/us/launcher"), PathBuf::from);
        let theme = Self::new(launcher.join("settings.txt"));
        theme.refresh();
        Some(theme)
    }

    pub fn new(settings: PathBuf) -> Self {
        Self {
            settings,
            dark: Cell::new(false),
            rotation: Cell::new(LauncherRotation::Upright),
            auto_rotation: Cell::new(true),
        }
    }

    /// Read shared launcher display settings again. Reader keeps these values read-only.
    pub fn refresh(&self) {
        let text = fs::read_to_string(&self.settings).unwrap_or_default();
        self.dark.set(launcher_dark_mode(&text));
        self.rotation.set(launcher_rotation(&text));
        self.auto_rotation.set(launcher_auto_rotation(&text));
    }

    pub fn dark(&self) -> bool {
        self.dark.get()
    }

    pub fn rotation(&self) -> LauncherRotation {
        self.rotation.get()
    }

    pub fn auto_rotation(&self) -> bool {
        self.auto_rotation.get()
    }
}

/// Whether the launcher's settings turn dark mode on (`dark_mode=on`).
pub(crate) fn launcher_dark_mode(settings: &str) -> bool {
    settings.lines().any(|line| {
        line.split_once('=')
            .is_some_and(|(key, value)| key.trim() == "dark_mode" && value.trim() == "on")
    })
}

fn launcher_rotation(settings: &str) -> LauncherRotation {
    settings
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(key, value)| {
            if key.trim() != "rotation" {
                return None;
            }
            match value.trim() {
                "upright" => Some(LauncherRotation::Upright),
                "upside-down" => Some(LauncherRotation::UpsideDown),
                _ => None,
            }
        })
        .unwrap_or_default()
}

fn launcher_auto_rotation(settings: &str) -> bool {
    settings
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(key, value)| (key.trim() == "auto_rotation").then(|| value.trim() != "off"))
        .unwrap_or(true)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PageRefresh {
    #[default]
    Default,
    EveryPage,
    #[serde(alias = "every_five_pages")]
    EverySixPages,
    CustomOne,
    CustomTwo,
    CustomThree,
    /// Retained for settings written by earlier Reader builds; not a stock preset.
    EveryTenPages,
    EveryChapter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct CustomRefreshRates {
    #[serde(skip_serializing_if = "all_refresh_rates_unset")]
    regular: [Option<i16>; 3],
    #[serde(skip_serializing_if = "all_refresh_rates_unset")]
    night: [Option<i16>; 3],
}

fn all_refresh_rates_unset(rates: &[Option<i16>; 3]) -> bool {
    rates.iter().all(Option::is_none)
}

impl CustomRefreshRates {
    const DEFAULTS: [i16; 3] = [12, 22, 99];

    pub(crate) fn is_default(&self) -> bool {
        all_refresh_rates_unset(&self.regular) && all_refresh_rates_unset(&self.night)
    }

    pub(crate) fn value(self, slot: u8, night: bool) -> i16 {
        let Some(default) = Self::DEFAULTS.get(usize::from(slot)).copied() else {
            return 12;
        };
        let regular = self.regular[usize::from(slot)]
            .filter(|value| (-1..=200).contains(value))
            .unwrap_or(default);
        if night {
            self.night[usize::from(slot)]
                .filter(|value| (-1..=200).contains(value))
                .unwrap_or(regular)
        } else {
            regular
        }
    }

    pub(crate) fn set(&mut self, slot: u8, night: bool, value: i16) -> Result<(), &'static str> {
        if !(-1..=200).contains(&value) {
            return Err("A custom refresh interval must be -1 or between 0 and 200");
        }
        let Some(rate) = (if night {
            self.night.get_mut(usize::from(slot))
        } else {
            self.regular.get_mut(usize::from(slot))
        }) else {
            return Err("That custom refresh preset is unavailable");
        };
        *rate = Some(value);
        Ok(())
    }

    pub(crate) fn night_follows_regular(self, slot: u8) -> bool {
        self.night
            .get(usize::from(slot))
            .is_some_and(Option::is_none)
    }

    pub(crate) fn has_night_overrides(self) -> bool {
        !all_refresh_rates_unset(&self.night)
    }

    pub(crate) fn clear_night_overrides(mut self) -> Self {
        self.night = [None; 3];
        self
    }
}

impl PageRefresh {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::EveryPage,
            Self::EveryPage => Self::EverySixPages,
            Self::EverySixPages => Self::CustomOne,
            Self::CustomOne => Self::CustomTwo,
            Self::CustomTwo => Self::CustomThree,
            Self::CustomThree => Self::EveryChapter,
            Self::EveryTenPages => Self::EveryChapter,
            Self::EveryChapter => Self::Default,
        }
    }

    pub(crate) fn custom_slot(self) -> Option<u8> {
        match self {
            Self::CustomOne => Some(0),
            Self::CustomTwo => Some(1),
            Self::CustomThree => Some(2),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Never",
            Self::EveryPage => "Every page",
            Self::EverySixPages => "Every 6 pages",
            Self::CustomOne => "Custom 1 · 12 pages",
            Self::CustomTwo => "Custom 2 · 22 pages",
            Self::CustomThree => "Custom 3 · 99 pages",
            Self::EveryTenPages => "Every 10 pages",
            Self::EveryChapter => "Every chapter",
        }
    }

    pub fn after_page(self, since_last: &mut u8) -> Change {
        self.after_page_with_custom_rate(None, since_last)
    }

    pub(crate) fn after_page_with_custom_rate(
        self,
        custom_rate: Option<i16>,
        since_last: &mut u8,
    ) -> Change {
        let interval = match self {
            Self::Default => return Change::Partial,
            Self::EveryPage => 1,
            Self::EverySixPages => 6,
            Self::CustomOne => custom_rate.unwrap_or(12),
            Self::CustomTwo => custom_rate.unwrap_or(22),
            Self::CustomThree => custom_rate.unwrap_or(99),
            Self::EveryTenPages => 10,
            Self::EveryChapter => return Change::Partial,
        };
        if interval <= 0 {
            return Change::Partial;
        }
        *since_last += 1;
        if i16::from(*since_last) >= interval {
            *since_last = 0;
            Change::Full
        } else {
            Change::Partial
        }
    }
}

impl ReadingControls {
    /// The visible progress track height for the selected style.
    pub(crate) fn footer_track_height(&self) -> i32 {
        let custom = match self.footer_track_thickness {
            FooterTrackThickness::Thin => self.footer_track_thin_height,
            FooterTrackThickness::Thick => self.footer_track_thick_height,
        };
        custom
            .filter(|height| self.footer_track_thickness.height_range().contains(height))
            .map_or(self.footer_track_thickness.height(), i32::from)
    }
}

impl ReadingControls {
    /// Cycle the night rate through the shared refresh presets, returning to
    /// the inherited regular rate after the final preset.
    pub(crate) fn next_night_page_refresh(self) -> Option<PageRefresh> {
        match self.night_page_refresh {
            None => Some(self.page_refresh.next()),
            Some(rate) if rate.next() == self.page_refresh => None,
            Some(rate) => Some(rate.next()),
        }
    }
}

impl ReadingControls {
    pub(crate) fn high_memory_alert_interval_minutes(self) -> u8 {
        self.high_memory_alert_interval_minutes
            .filter(|value| (1..=MAX_MEMORY_ALERT_INTERVAL_MINUTES).contains(value))
            .unwrap_or(DEFAULT_MEMORY_ALERT_INTERVAL_MINUTES)
    }

    pub(crate) fn high_memory_alert_threshold_mib(self) -> u16 {
        self.high_memory_alert_threshold_mib
            .filter(|value| {
                (MIN_MEMORY_ALERT_THRESHOLD_MIB..=MAX_MEMORY_ALERT_THRESHOLD_MIB).contains(value)
            })
            .unwrap_or(DEFAULT_MEMORY_ALERT_THRESHOLD_MIB)
    }

    pub(crate) fn page_browser_preloads_thumbnails(self) -> bool {
        self.page_browser_preload_thumbnails.unwrap_or(false)
    }

    pub(crate) fn book_map_uses_alternative_theme(self) -> bool {
        self.book_map_alternative_theme.unwrap_or(false)
    }

    pub(crate) fn book_map_opens_at_current(self) -> bool {
        self.book_map_open_at_current.unwrap_or(true)
    }

    pub(crate) fn book_map_uses_flat_pages(self) -> bool {
        self.book_map_flat_pages.unwrap_or(false)
    }

    pub(crate) fn book_map_ten_page_markers(self) -> u8 {
        self.book_map_ten_page_markers
            .filter(|value| *value <= 3)
            .unwrap_or(0)
    }

    pub(crate) fn auto_shows_bottom(self, center_tap: bool) -> bool {
        self.auto_show_bottom_menu
            .unwrap_or(center_tap || self.legacy_both_toolbars.unwrap_or(true))
    }

    pub(crate) fn bookmark_max_lines(self) -> Option<u8> {
        self.bookmark_max_lines
            .filter(|count| (1..=MAX_BOOKMARK_LINES).contains(count))
    }

    pub(crate) fn selection_corner_scroll_enabled(self) -> bool {
        self.selection_corner_scroll.unwrap_or(true)
    }

    pub(crate) fn very_long_press_tenths(self) -> u16 {
        self.very_long_press_tenths
            .unwrap_or(DEFAULT_VERY_LONG_PRESS_TENTHS)
            .clamp(MIN_VERY_LONG_PRESS_TENTHS, MAX_VERY_LONG_PRESS_TENTHS)
    }

    pub(crate) fn double_tap_interval_ms(self) -> u16 {
        self.double_tap_interval_ms
            .filter(|value| {
                (MIN_DOUBLE_TAP_INTERVAL_MS..=MAX_DOUBLE_TAP_INTERVAL_MS).contains(value)
            })
            .unwrap_or(DEFAULT_DOUBLE_TAP_INTERVAL_MS)
    }

    pub(crate) fn tap_interval_ms(self) -> u16 {
        self.tap_interval_ms
            .filter(|value| *value <= MAX_TAP_INTERVAL_MS)
            .unwrap_or(DEFAULT_TAP_INTERVAL_MS)
    }

    pub(crate) fn keyboard_tap_interval_ms(self) -> u16 {
        self.keyboard_tap_interval_ms
            .filter(|value| *value <= MAX_TAP_INTERVAL_MS)
            .unwrap_or(DEFAULT_KEYBOARD_TAP_INTERVAL_MS)
    }

    pub(crate) fn selection_refresh_rate_hz(self) -> u8 {
        self.selection_refresh_rate_hz
            .filter(|value| {
                (MIN_SELECTION_REFRESH_RATE_HZ..=MAX_SELECTION_REFRESH_RATE_HZ).contains(value)
            })
            .unwrap_or(DEFAULT_SELECTION_REFRESH_RATE_HZ)
    }

    pub(crate) fn two_finger_tap_duration_ms(self) -> u16 {
        self.two_finger_tap_duration_ms
            .filter(|value| {
                (MIN_TWO_FINGER_TAP_DURATION_MS..=MAX_TWO_FINGER_TAP_DURATION_MS).contains(value)
            })
            .unwrap_or(DEFAULT_TWO_FINGER_TAP_DURATION_MS)
    }

    pub(crate) fn long_press_interval_ms(self) -> u16 {
        let maximum = self
            .very_long_press_millis()
            .saturating_sub(100)
            .min(u32::from(MAX_LONG_PRESS_INTERVAL_MS)) as u16;
        self.long_press_interval_ms
            .filter(|value| {
                (MIN_LONG_PRESS_INTERVAL_MS..=maximum).contains(value) && value % 100 == 0
            })
            .unwrap_or(DEFAULT_LONG_PRESS_INTERVAL_MS.min(maximum))
    }

    pub(crate) fn swipe_interval_ms(self) -> u16 {
        self.swipe_interval_ms
            .filter(|value| {
                (MIN_SWIPE_INTERVAL_MS..=MAX_SWIPE_INTERVAL_MS).contains(value) && value % 100 == 0
            })
            .unwrap_or(DEFAULT_SWIPE_INTERVAL_MS)
    }

    pub(crate) fn very_long_press_millis(self) -> u32 {
        u32::from(self.very_long_press_tenths()) * 100
    }

    pub(crate) fn very_long_press_label(self) -> String {
        let tenths = self.very_long_press_tenths();
        format!("{}.{:01} seconds", tenths / 10, tenths % 10)
    }

    pub(crate) fn auto_turn_distance_tenths(self) -> i16 {
        if self.auto_turn_distance_tenths == 0
            || self.auto_turn_distance_tenths.unsigned_abs() > MAX_AUTO_TURN_DISTANCE_TENTHS as u16
        {
            10
        } else {
            self.auto_turn_distance_tenths
        }
    }

    pub(crate) fn auto_turn_interval(self) -> Option<Duration> {
        (self.auto_turn_enabled && (1..=MAX_AUTO_TURN_SECONDS).contains(&self.auto_turn_seconds))
            .then(|| Duration::from_secs(u64::from(self.auto_turn_seconds)))
    }

    pub fn load(path: &Path, existing_library: bool) -> Self {
        with_storage(|| {
            let file = fs::File::open(path)?;
            let mut bytes = Vec::new();
            file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(io::Error::other("Reading controls settings are too large"));
            }
            let mut controls: Self = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
            if controls
                .hyphenation_limits
                .is_some_and(|value| !value.valid())
            {
                controls.hyphenation_limits = None;
            }
            if !controls.reading_guides.valid() {
                controls.reading_guides = Default::default();
            }
            if !controls.footnote_font_size.valid() {
                controls.footnote_font_size = crate::footnotes::font_size::FontSize::default();
            }
            if controls.auto_turn_seconds > MAX_AUTO_TURN_SECONDS {
                controls.auto_turn_seconds = 0;
                controls.auto_turn_enabled = false;
            }
            if controls.auto_turn_distance_tenths.unsigned_abs()
                > MAX_AUTO_TURN_DISTANCE_TENTHS as u16
            {
                controls.auto_turn_distance_tenths = 0;
            }
            controls.page_turn_sizes = controls.page_turn_sizes.normalize();
            Ok(controls)
        })
        .unwrap_or_else(|_| {
            // Fresh profiles match the stock note-preview behavior. Existing
            // valid files (including an explicit false or sparse legacy file)
            // were deserialized above and retain their saved choice.
            // KOReader's DEFAULT_FULL_REFRESH_COUNT: without saved settings, a full refresh every 6
            // pages. A saved file without the field keeps the earlier partial refresh.
            let mut controls = Self {
                footnote_popups: true,
                page_refresh: PageRefresh::EverySixPages,
                ..Self::default()
            };
            if existing_library {
                controls.metadata_save = MetadataSave::AfterChange;
            }
            controls
        })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        primitive_app::save(path, &bytes)
    }

    pub fn invert_page_turn_input(self, input: Input) -> Input {
        if !self.invert_page_turn_buttons {
            return input;
        }
        match input {
            Input::PageForward => Input::PageBack,
            Input::PageBack => Input::PageForward,
            other => other,
        }
    }
}

fn legacy_bookmark_separators() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_memory_alert_defaults_match_koreader_and_persist_bounded_choices() {
        let defaults = ReadingControls::default();
        assert!(!defaults.high_memory_alert);
        assert_eq!(defaults.high_memory_alert_interval_minutes(), 5);
        assert_eq!(defaults.high_memory_alert_threshold_mib(), 100);

        let configured = ReadingControls {
            high_memory_alert: true,
            high_memory_alert_interval_minutes: Some(12),
            high_memory_alert_threshold_mib: Some(225),
            ..defaults
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&configured).unwrap()).unwrap();
        assert!(reopened.high_memory_alert);
        assert_eq!(reopened.high_memory_alert_interval_minutes(), 12);
        assert_eq!(reopened.high_memory_alert_threshold_mib(), 225);

        let invalid = ReadingControls {
            high_memory_alert_interval_minutes: Some(0),
            high_memory_alert_threshold_mib: Some(501),
            ..configured
        };
        assert_eq!(invalid.high_memory_alert_interval_minutes(), 5);
        assert_eq!(invalid.high_memory_alert_threshold_mib(), 100);
        assert!(
            serde_json::to_value(defaults)
                .unwrap()
                .get("high_memory_alert")
                .is_none()
        );
    }

    #[test]
    fn fresh_note_previews_are_on_and_saved_or_sparse_legacy_choices_are_preserved() {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "primitive-note-default-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("reading-controls.json");
        for existing in [false, true] {
            assert!(ReadingControls::load(&path, existing).footnote_popups);
        }
        for enabled in [false, true] {
            let controls = ReadingControls {
                footnote_popups: enabled,
                ..Default::default()
            };
            controls.save(&path).unwrap();
            let before = std::fs::read(&path).unwrap();
            for existing in [false, true] {
                assert_eq!(
                    ReadingControls::load(&path, existing).footnote_popups,
                    enabled
                );
            }
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        std::fs::write(&path, b"{}").unwrap();
        assert!(!ReadingControls::load(&path, true).footnote_popups);
        assert_eq!(std::fs::read(&path).unwrap(), b"{}");
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn the_system_theme_is_the_launchers_dark_mode() {
        assert!(launcher_dark_mode("rotation=upright\ndark_mode=on\n"));
        assert!(launcher_dark_mode(" dark_mode = on "));
        assert!(!launcher_dark_mode("dark_mode=off"));
        assert!(!launcher_dark_mode(""), "no setting is light");

        let path = std::env::temp_dir().join(format!("reader-theme-{}.txt", std::process::id()));
        let theme = SystemTheme::new(path.clone());
        fs::write(
            &path,
            "rotation=upside-down\nauto_rotation=off\ndark_mode=on\n",
        )
        .unwrap();
        theme.refresh();
        assert!(theme.dark());
        assert_eq!(theme.rotation(), LauncherRotation::UpsideDown);
        assert!(!theme.auto_rotation());
        fs::write(&path, "rotation=upright\nauto_rotation=on\ndark_mode=off\n").unwrap();
        theme.refresh();
        assert!(!theme.dark(), "a change is read again");
        assert_eq!(theme.rotation(), LauncherRotation::Upright);
        assert!(theme.auto_rotation());
        fs::remove_file(&path).unwrap();
        theme.refresh();
        assert!(!theme.dark(), "no settings file is light");
        assert_eq!(theme.rotation(), LauncherRotation::Upright);
        assert!(
            theme.auto_rotation(),
            "older or missing settings use defaults"
        );
    }

    #[test]
    fn fresh_profiles_flash_every_six_pages_like_koreader() {
        let directory =
            std::env::temp_dir().join(format!("reader-refresh-default-{}", std::process::id()));
        let missing = directory.join("reading-controls.json");
        assert_eq!(
            ReadingControls::load(&missing, false).page_refresh,
            PageRefresh::EverySixPages
        );
        // The same without saved settings on the next start, when the library has books.
        assert_eq!(
            ReadingControls::load(&missing, true).page_refresh,
            PageRefresh::EverySixPages
        );
    }

    #[test]
    fn old_settings_keep_the_default_partial_page_refresh() {
        let controls: ReadingControls = serde_json::from_str(r#"{"night_pages":true}"#).unwrap();
        assert!(controls.night_pages);
        assert_eq!(
            controls.selection_popup_position,
            SelectionPopupPosition::Center
        );
        assert_eq!(controls.auto_turn_seconds, 0);
        assert_eq!(controls.auto_turn_interval(), None);
        assert_eq!(controls.page_refresh, PageRefresh::Default);
        let mut since_last = 0;
        assert_eq!(
            controls.page_refresh.after_page(&mut since_last),
            Change::Partial
        );
        assert_eq!(since_last, 0);
    }

    #[test]
    fn page_refresh_presets_count_pages_and_keep_the_legacy_alias() {
        use PageRefresh::*;

        for (preset, interval) in [(EveryPage, 1), (EverySixPages, 6), (EveryTenPages, 10)] {
            let mut since_last = 0;
            for page in 1..=interval {
                let expected = if page == interval {
                    Change::Full
                } else {
                    Change::Partial
                };
                assert_eq!(preset.after_page(&mut since_last), expected, "{preset:?}");
                assert_eq!(since_last, if page == interval { 0 } else { page });
            }
        }

        for preset in [Default, EveryChapter] {
            let mut since_last = 0;
            assert_eq!(preset.after_page(&mut since_last), Change::Partial);
            assert_eq!(since_last, 0);
        }

        let legacy: PageRefresh = serde_json::from_str("\"every_five_pages\"").unwrap();
        assert_eq!(legacy, EverySixPages);
        assert_eq!(legacy.label(), "Every 6 pages");
        assert_eq!(EveryTenPages.next(), EveryChapter);
    }

    #[test]
    fn custom_refresh_rates_apply_bounds_defaults_and_independent_night_overrides() {
        let mut rates = CustomRefreshRates::default();
        assert_eq!([0, 1, 2].map(|slot| rates.value(slot, false)), [12, 22, 99]);
        assert!(rates.night_follows_regular(0));
        assert_eq!(rates.value(0, true), 12);

        rates.set(0, false, 5).unwrap();
        assert_eq!(rates.value(0, false), 5);
        assert_eq!(rates.value(0, true), 5, "night inherits the regular rate");
        rates.set(0, true, 2).unwrap();
        assert!(!rates.night_follows_regular(0));
        assert_eq!((rates.value(0, false), rates.value(0, true)), (5, 2));
        for boundary in [-1, 0, 200] {
            rates.set(1, false, boundary).unwrap();
            assert_eq!(rates.value(1, false), boundary);
        }
        assert!(rates.set(0, false, -2).is_err());
        assert!(rates.set(0, false, 201).is_err());
        assert!(rates.set(3, false, 12).is_err());

        rates = rates.clear_night_overrides();
        assert!(rates.night_follows_regular(0));
        assert_eq!(rates.value(0, true), 5);
        assert!(!rates.has_night_overrides());
        let controls = ReadingControls {
            custom_refresh_rates: rates,
            ..ReadingControls::default()
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.custom_refresh_rates, rates);
    }

    #[test]
    fn night_refresh_cycles_without_losing_the_regular_preset() {
        use PageRefresh::*;

        let regular = CustomTwo;
        let mut current = None;
        let expected = [
            CustomThree,
            EveryChapter,
            Default,
            EveryPage,
            EverySixPages,
            CustomOne,
        ];
        for preset in expected {
            current = ReadingControls {
                page_refresh: regular,
                night_page_refresh: current,
                ..ReadingControls::default()
            }
            .next_night_page_refresh();
            assert_eq!(current, Some(preset));
        }
        current = ReadingControls {
            page_refresh: regular,
            night_page_refresh: current,
            ..ReadingControls::default()
        }
        .next_night_page_refresh();
        assert_eq!(current, None, "night refresh returns to the regular preset");
    }

    #[test]
    fn selection_popup_position_defaults_to_stock_center_and_round_trips() {
        for position in SelectionPopupPosition::ALL {
            let controls = ReadingControls {
                selection_popup_position: position,
                ..ReadingControls::default()
            };
            let bytes = serde_json::to_vec(&controls).unwrap();
            let reopened: ReadingControls = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(reopened.selection_popup_position, position);
        }
        assert_eq!(
            serde_json::from_str::<ReadingControls>(r#"{"selection_popup_position":"bogus"}"#)
                .unwrap_err()
                .classify(),
            serde_json::error::Category::Data
        );
    }

    #[test]
    fn highlight_prompt_defaults_to_one_tap_and_persists_each_choice() {
        assert_eq!(
            ReadingControls::default().highlight_prompt,
            HighlightPrompt::None
        );
        for prompt in HighlightPrompt::ALL {
            let controls = ReadingControls {
                highlight_prompt: prompt,
                ..ReadingControls::default()
            };
            let reopened: ReadingControls =
                serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
            assert_eq!(reopened.highlight_prompt, prompt);
        }
        let legacy: ReadingControls =
            serde_json::from_str(r#"{"selection_long_press_action":"highlight"}"#).unwrap();
        assert_eq!(legacy.highlight_prompt, HighlightPrompt::None);
    }

    #[test]
    fn long_press_actions_round_trip_and_keep_stock_single_word_dictionary_default() {
        let defaults = ReadingControls::default();
        assert_eq!(
            defaults.selection_long_press_action,
            SelectionLongPressAction::Ask
        );
        assert_eq!(defaults.dictionary_on_single_word, None);
        assert_eq!(defaults.selection_corner_scroll, None);
        assert!(defaults.selection_corner_scroll_enabled());
        for action in SelectionLongPressAction::ALL {
            let controls = ReadingControls {
                selection_long_press_action: action,
                dictionary_on_single_word: Some(false),
                selection_corner_scroll: Some(false),
                ..defaults
            };
            let bytes = serde_json::to_vec(&controls).unwrap();
            let reopened: ReadingControls = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(reopened.selection_long_press_action, action);
            assert_eq!(reopened.dictionary_on_single_word, Some(false));
            assert_eq!(reopened.selection_corner_scroll, Some(false));
            assert!(!reopened.selection_corner_scroll_enabled());
        }
        let legacy: ReadingControls = serde_json::from_str(r#"{"night_pages":true}"#).unwrap();
        assert_eq!(
            legacy.selection_long_press_action,
            SelectionLongPressAction::Ask
        );
        assert_eq!(legacy.dictionary_on_single_word, None);
        assert_eq!(legacy.selection_corner_scroll, None);
        assert!(legacy.selection_corner_scroll_enabled());
    }

    #[test]
    fn very_long_press_interval_defaults_to_three_seconds_and_is_bounded() {
        let mut controls = ReadingControls::default();
        assert_eq!(controls.very_long_press_tenths(), 30);
        assert_eq!(controls.very_long_press_millis(), 3_000);
        assert_eq!(controls.very_long_press_label(), "3.0 seconds");

        controls.very_long_press_tenths = Some(9);
        assert_eq!(controls.very_long_press_tenths(), 9);
        controls.very_long_press_tenths = Some(201);
        assert_eq!(controls.very_long_press_tenths(), 200);

        controls.very_long_press_tenths = Some(45);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.very_long_press_tenths(), 45);
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.very_long_press_tenths(), 30);
    }

    #[test]
    fn book_map_preferences_default_to_current_grouped_view_and_bound_markers() {
        let defaults = ReadingControls::default();
        assert!(!defaults.book_map_uses_alternative_theme());
        assert!(defaults.book_map_opens_at_current());
        assert!(!defaults.book_map_uses_flat_pages());
        assert_eq!(defaults.book_map_ten_page_markers(), 0);

        let custom = ReadingControls {
            book_map_alternative_theme: Some(true),
            book_map_open_at_current: Some(false),
            book_map_flat_pages: Some(true),
            book_map_ten_page_markers: Some(3),
            ..defaults
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&custom).unwrap()).unwrap();
        assert!(reopened.book_map_uses_alternative_theme());
        assert!(!reopened.book_map_opens_at_current());
        assert!(reopened.book_map_uses_flat_pages());
        assert_eq!(reopened.book_map_ten_page_markers(), 3);

        let invalid = ReadingControls {
            book_map_ten_page_markers: Some(4),
            ..custom
        };
        assert_eq!(invalid.book_map_ten_page_markers(), 0);
    }

    #[test]
    fn page_browser_thumbnail_preloading_defaults_off_and_persists() {
        let defaults = ReadingControls::default();
        assert!(!defaults.page_browser_preloads_thumbnails());

        let enabled = ReadingControls {
            page_browser_preload_thumbnails: Some(true),
            ..defaults
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&enabled).unwrap()).unwrap();
        assert!(reopened.page_browser_preloads_thumbnails());

        let disabled = ReadingControls {
            page_browser_preload_thumbnails: Some(false),
            ..reopened
        };
        assert!(!disabled.page_browser_preloads_thumbnails());
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert!(!legacy.page_browser_preloads_thumbnails());
    }

    #[test]
    fn physical_gesture_intervals_match_stock_defaults_and_respect_long_hold_limit() {
        let mut controls = ReadingControls::default();
        assert_eq!(controls.long_press_interval_ms(), 500);
        assert_eq!(controls.swipe_interval_ms(), 900);

        controls.long_press_interval_ms = Some(2_900);
        controls.swipe_interval_ms = Some(1_600);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.long_press_interval_ms(), 2_900);
        assert_eq!(reopened.swipe_interval_ms(), 1_600);

        controls.very_long_press_tenths = Some(9);
        assert_eq!(controls.long_press_interval_ms(), 500);
        controls.long_press_interval_ms = Some(800);
        assert_eq!(controls.long_press_interval_ms(), 800);
        controls.long_press_interval_ms = Some(850);
        assert_eq!(controls.long_press_interval_ms(), 500);
        controls.swipe_interval_ms = Some(2_100);
        assert_eq!(controls.swipe_interval_ms(), 900);

        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.long_press_interval_ms(), 500);
        assert_eq!(legacy.swipe_interval_ms(), 900);
    }

    #[test]
    fn double_tap_page_jump_defaults_off_and_uses_a_bounded_interval() {
        let mut controls = ReadingControls::default();
        assert!(!controls.double_tap_page_jump);
        assert_eq!(controls.double_tap_interval_ms(), 300);

        controls.double_tap_page_jump = true;
        controls.double_tap_interval_ms = Some(100);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert!(reopened.double_tap_page_jump);
        assert_eq!(reopened.double_tap_interval_ms(), 100);

        controls.double_tap_interval_ms = Some(2_001);
        assert_eq!(controls.double_tap_interval_ms(), 300);
        let legacy: ReadingControls = serde_json::from_str(r#"{"night_pages":true}"#).unwrap();
        assert!(!legacy.double_tap_page_jump);
        assert_eq!(legacy.double_tap_interval_ms(), 300);
    }

    #[test]
    fn tap_bounce_interval_defaults_to_off_and_rejects_out_of_range_values() {
        let mut controls = ReadingControls::default();
        assert_eq!(controls.tap_interval_ms(), 0);
        controls.tap_interval_ms = Some(2_000);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.tap_interval_ms(), 2_000);
        controls.tap_interval_ms = Some(2_001);
        assert_eq!(controls.tap_interval_ms(), 0);
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.tap_interval_ms(), 0);
    }

    #[test]
    fn keyboard_tap_bounce_interval_defaults_to_off_and_is_bounded() {
        let mut controls = ReadingControls::default();
        assert_eq!(controls.keyboard_tap_interval_ms(), 0);
        controls.keyboard_tap_interval_ms = Some(1_500);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.keyboard_tap_interval_ms(), 1_500);
        controls.keyboard_tap_interval_ms = Some(2_001);
        assert_eq!(controls.keyboard_tap_interval_ms(), 0);
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.keyboard_tap_interval_ms(), 0);
    }

    #[test]
    fn selection_refresh_rate_defaults_to_low_refresh_hardware_and_is_bounded() {
        let mut controls = ReadingControls::default();
        assert_eq!(
            controls.selection_refresh_rate_hz(),
            DEFAULT_SELECTION_REFRESH_RATE_HZ
        );
        controls.selection_refresh_rate_hz = Some(60);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.selection_refresh_rate_hz(), 60);
        controls.selection_refresh_rate_hz = Some(0);
        assert_eq!(
            controls.selection_refresh_rate_hz(),
            DEFAULT_SELECTION_REFRESH_RATE_HZ
        );
        controls.selection_refresh_rate_hz = Some(61);
        assert_eq!(
            controls.selection_refresh_rate_hz(),
            DEFAULT_SELECTION_REFRESH_RATE_HZ
        );
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(
            legacy.selection_refresh_rate_hz(),
            DEFAULT_SELECTION_REFRESH_RATE_HZ
        );
    }

    #[test]
    fn two_finger_tap_duration_matches_stock_default_and_range() {
        let mut controls = ReadingControls::default();
        assert_eq!(controls.two_finger_tap_duration_ms(), 300);
        controls.two_finger_tap_duration_ms = Some(2_000);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.two_finger_tap_duration_ms(), 2_000);
        controls.two_finger_tap_duration_ms = Some(99);
        assert_eq!(controls.two_finger_tap_duration_ms(), 300);
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.two_finger_tap_duration_ms(), 300);
    }

    #[test]
    fn custom_footer_items_round_trip_and_old_settings_keep_the_legacy_mode() {
        let controls = ReadingControls {
            status_bar: StatusBar::Custom,
            footer_items: FooterItem::DEFAULT_MASK
                | FooterItem::BookmarkCount.bit()
                | FooterItem::BatteryPercentage.bit(),
            footer_battery_hide_threshold: Some(80),
            footer_item_font_size: Some(18),
            footer_item_bold: true,
            footer_symbol_style: FooterSymbolStyle::Letters,
            ..ReadingControls::default()
        };
        let bytes = serde_json::to_vec(&controls).unwrap();
        let reopened: ReadingControls = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(reopened.status_bar, StatusBar::Custom);
        assert_eq!(reopened.footer_items, controls.footer_items);
        assert_eq!(reopened.footer_battery_hide_threshold, Some(80));
        assert_eq!(reopened.footer_item_font_size, Some(18));
        assert!(reopened.footer_item_bold);
        assert_eq!(reopened.footer_symbol_style, FooterSymbolStyle::Letters);
        assert_eq!(FooterItem::BatteryPercentage.label(), "Battery percentage");
        assert!(
            FooterItem::ordered(FooterOrder::default()).contains(&FooterItem::BatteryPercentage)
        );

        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.status_bar, StatusBar::Chapter);
        assert_eq!(legacy.footer_items, 0);
        assert_eq!(legacy.footer_symbol_style, FooterSymbolStyle::Icons);
        assert!(!legacy.footer_item_bold);
        assert_eq!(StatusBar::BookTime.next(), StatusBar::Custom);
        assert_eq!(StatusBar::Custom.next(), StatusBar::Minimal);
    }

    #[test]
    fn custom_footer_symbol_styles_match_stock_modes_and_cycle() {
        assert_eq!(FooterSymbolStyle::Icons.label(), "Icons");
        assert_eq!(FooterSymbolStyle::Letters.label(), "Letters");
        assert_eq!(FooterSymbolStyle::Compact.label(), "Compact");
        assert_eq!(FooterSymbolStyle::Icons.next(), FooterSymbolStyle::Letters);
        assert_eq!(
            FooterSymbolStyle::Letters.next(),
            FooterSymbolStyle::Compact
        );
        assert_eq!(FooterSymbolStyle::Compact.next(), FooterSymbolStyle::Icons);

        assert_eq!(
            FooterSymbolStyle::Icons.prefix(FooterItem::BookProgress),
            ""
        );
        assert_eq!(
            FooterSymbolStyle::Letters.prefix(FooterItem::BookProgress),
            "R: "
        );
        assert_eq!(
            FooterSymbolStyle::Compact.prefix(FooterItem::BookProgress),
            ""
        );
        assert_eq!(
            FooterSymbolStyle::Letters.prefix(FooterItem::MemoryUsage),
            "M: "
        );
        assert_eq!(
            FooterSymbolStyle::Compact.prefix(FooterItem::MemoryUsage),
            "M "
        );
        assert_eq!(
            FooterSymbolStyle::Letters.prefix(FooterItem::WifiStatus),
            "W: "
        );
        assert_eq!(
            FooterSymbolStyle::Compact.prefix(FooterItem::WifiStatus),
            "W "
        );
        assert_eq!(
            FooterSymbolStyle::Letters.prefix(FooterItem::ChapterTimeLeft),
            "TC: "
        );
        assert_eq!(
            FooterSymbolStyle::Compact.prefix(FooterItem::ChapterPagesLeft),
            "> "
        );
        for item in FooterItem::ALL
            .into_iter()
            .filter(|item| *item != FooterItem::PageTurningInverted)
        {
            assert!(FooterSymbolStyle::Letters.prefix(item).is_ascii());
            assert!(FooterSymbolStyle::Compact.prefix(item).is_ascii());
        }
        assert_eq!(
            FooterSymbolStyle::Compact.prefix_for(FooterItem::PageTurningInverted, false),
            "⇉ "
        );
        assert_eq!(
            FooterSymbolStyle::Compact.prefix_for(FooterItem::PageTurningInverted, true),
            "⇄ "
        );
    }

    #[test]
    fn page_turn_button_inversion_is_off_by_default_and_swaps_only_page_keys() {
        let defaults = ReadingControls::default();
        assert!(!defaults.invert_page_turn_buttons);
        assert_eq!(
            defaults.invert_page_turn_input(Input::PageForward),
            Input::PageForward
        );
        assert_eq!(
            defaults.invert_page_turn_input(Input::PageBack),
            Input::PageBack
        );
        assert!(
            !serde_json::to_string(&defaults)
                .unwrap()
                .contains("invert_page_turn_buttons")
        );

        let inverted = ReadingControls {
            invert_page_turn_buttons: true,
            ..defaults
        };
        assert_eq!(
            inverted.invert_page_turn_input(Input::PageForward),
            Input::PageBack
        );
        assert_eq!(
            inverted.invert_page_turn_input(Input::PageBack),
            Input::PageForward
        );
        assert_eq!(
            inverted.invert_page_turn_input(Input::Tap(42.0, 84.0)),
            Input::Tap(42.0, 84.0)
        );
        assert_eq!(
            inverted.invert_page_turn_input(Input::Swipe {
                dx: 12.0,
                dy: -30.0,
                start_y: 800.0,
            }),
            Input::Swipe {
                dx: 12.0,
                dy: -30.0,
                start_y: 800.0,
            }
        );
        assert_eq!(inverted.invert_page_turn_input(Input::Sleep), Input::Sleep);
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&inverted).unwrap()).unwrap();
        assert!(reopened.invert_page_turn_buttons);
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert!(!legacy.invert_page_turn_buttons);
    }

    #[test]
    fn footer_alignment_matches_stock_options_and_preserves_the_left_default() {
        use FooterAlignment::{Center, Left, Right};

        assert_eq!(Left.label(), "Left");
        assert_eq!(Center.label(), "Center");
        assert_eq!(Right.label(), "Right");
        assert_eq!(Left.next(), Center);
        assert_eq!(Center.next(), Right);
        assert_eq!(Right.next(), Left);

        let controls = ReadingControls {
            footer_alignment: Center,
            ..ReadingControls::default()
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.footer_alignment, Center);
        assert_eq!(
            serde_json::from_str::<ReadingControls>("{}")
                .unwrap()
                .footer_alignment,
            Left
        );
    }

    #[test]
    fn top_header_matches_stock_item_defaults_and_persists_configuration() {
        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert!(!legacy.top_header.default_enabled());
        assert!(legacy.top_header.auto_refresh);
        assert!(legacy.top_header.title);
        assert!(legacy.top_header.author);
        assert!(legacy.top_header.clock);
        assert!(legacy.top_header.page_number);
        assert!(legacy.top_header.page_count);
        assert!(!legacy.top_header.reading_percent);
        assert!(legacy.top_header.chapter_marks);
        assert_eq!(legacy.top_header.battery, HeaderBattery::Icon);
        assert_eq!(legacy.top_header.font_size(), 20);

        let controls = ReadingControls {
            top_header: TopHeader {
                legacy_enabled: true,
                book_default: Some(false),
                auto_refresh: false,
                title: false,
                author: true,
                clock: false,
                page_number: true,
                page_count: false,
                reading_percent: true,
                chapter_marks: false,
                battery: HeaderBattery::Percentage,
                font_size: 34,
            },
            ..ReadingControls::default()
        };
        let bytes = serde_json::to_vec(&controls).unwrap();
        let reopened: ReadingControls = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(reopened.top_header, controls.top_header);
        assert!(
            !serde_json::to_string(&ReadingControls::default())
                .unwrap()
                .contains("top_header")
        );
    }

    #[test]
    fn top_header_font_clamps_legacy_values() {
        let mut header = TopHeader::default();
        assert_eq!(header.font_size(), 20);
        header.font_size = 0;
        assert_eq!(header.font_size(), 8);
        header.font_size = 255;
        assert_eq!(header.font_size(), 36);
    }

    #[test]
    fn footer_presentation_preferences_round_trip_and_keep_stock_defaults() {
        let controls = ReadingControls {
            footer_separator: FooterSeparator::Bullet,
            footer_pages_left_include_current: true,
            footer_percentage_digits: 2,
            footer_auto_refresh: true,
            ..ReadingControls::default()
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.footer_separator, FooterSeparator::Bullet);
        assert!(reopened.footer_pages_left_include_current);
        assert_eq!(reopened.footer_percentage_digits, 2);
        assert!(reopened.footer_auto_refresh);

        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.footer_separator, FooterSeparator::Hyphen);
        assert!(!legacy.footer_pages_left_include_current);
        assert_eq!(legacy.footer_percentage_digits, 0);
        assert!(!legacy.footer_auto_refresh);

        assert_eq!(FooterSeparator::Hyphen.label(), "Hyphen (-)");
        assert_eq!(FooterSeparator::Hyphen.text(), " - ");
        assert_eq!(FooterSeparator::Hyphen.next(), FooterSeparator::Bar);
        assert_eq!(FooterSeparator::Bar.next(), FooterSeparator::Bullet);
        assert_eq!(FooterSeparator::None.text(), "  ");
        assert!(
            !serde_json::to_string(&ReadingControls::default())
                .unwrap()
                .contains("footer_symbol_style")
        );
    }

    #[test]
    fn footer_track_preferences_round_trip_and_keep_existing_layout() {
        let controls = ReadingControls {
            footer_track_position: FooterTrackPosition::Above,
            footer_track_thickness: FooterTrackThickness::Thin,
            footer_track_min_width_pct: Some(35),
            footer_track_margin_width: Some(24),
            chapter_marker_width: ChapterMarkerWidth::Thick,
            ..ReadingControls::default()
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(reopened.footer_track_position, FooterTrackPosition::Above);
        assert_eq!(reopened.footer_track_thickness, FooterTrackThickness::Thin);
        assert_eq!(reopened.footer_track_min_width_pct, Some(35));
        assert_eq!(reopened.footer_track_margin_width, Some(24));
        assert_eq!(reopened.chapter_marker_width, ChapterMarkerWidth::Thick);

        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.footer_track_position, FooterTrackPosition::Below);
        assert_eq!(legacy.footer_track_thickness, FooterTrackThickness::Thick);
        assert_eq!(legacy.footer_track_min_width_pct, None);
        assert_eq!(legacy.footer_track_margin_width, None);
        assert_eq!(legacy.chapter_marker_width, ChapterMarkerWidth::Medium);
    }

    #[test]
    fn footer_item_order_moves_metrics_and_repairs_partial_or_duplicate_orders() {
        let mut order = FooterOrder::default();
        for _ in 0..9 {
            order = FooterItem::move_order(order, FooterItem::BookmarkCount, -1);
        }
        let ordered = FooterItem::ordered(order);
        assert_eq!(ordered.len(), FooterItem::ALL.len());
        assert_eq!(ordered[0], FooterItem::BookmarkCount);
        assert_eq!(ordered[1], FooterItem::CurrentPage);
        assert_eq!(
            FooterItem::move_order(order, FooterItem::BookmarkCount, -1),
            order
        );

        let controls = ReadingControls {
            footer_order: order,
            ..ReadingControls::default()
        };
        let reopened: ReadingControls =
            serde_json::from_slice(&serde_json::to_vec(&controls).unwrap()).unwrap();
        assert_eq!(FooterItem::ordered(reopened.footer_order), ordered);

        // Older explicit orders contain the 18 original footer item names;
        // later additions are appended without changing saved item indices.
        let old_explicit_order = serde_json::to_string(&FooterItem::ALL[..18]).unwrap();
        let migrated: FooterOrder = serde_json::from_str(&old_explicit_order).unwrap();
        assert_eq!(
            FooterItem::ordered(migrated).last(),
            Some(&FooterItem::WifiStatus)
        );
        assert_eq!(
            FooterItem::ordered(migrated)[FooterItem::ALL.len() - 2],
            FooterItem::MemoryUsage
        );
        let order_before_wifi = serde_json::to_string(&FooterItem::ALL[..19]).unwrap();
        let migrated: FooterOrder = serde_json::from_str(&order_before_wifi).unwrap();
        assert_eq!(
            FooterItem::ordered(migrated).last(),
            Some(&FooterItem::WifiStatus)
        );

        let legacy: ReadingControls = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.footer_order, FooterOrder::Legacy(0));
        assert_eq!(FooterItem::ordered(FooterOrder::Legacy(0)), FooterItem::ALL);
        let legacy: ReadingControls =
            serde_json::from_str(r#"{"footer_order":9,"footer_items":512}"#).unwrap();
        let ordered = FooterItem::ordered(legacy.footer_order);
        assert_eq!(ordered[0], FooterItem::BookmarkCount);
        assert_eq!(ordered[1], FooterItem::CurrentPage);
        assert_eq!(legacy.footer_items, FooterItem::BookmarkCount.bit());
        assert!(!legacy.footer_hide_inactive && !legacy.twelve_hour_clock);
    }

    #[test]
    fn auto_turn_timeout_round_trips_and_rejects_out_of_range_values() {
        let mut controls = ReadingControls {
            auto_turn_seconds: 75,
            auto_turn_enabled: true,
            ..ReadingControls::default()
        };
        assert_eq!(controls.auto_turn_interval(), Some(Duration::from_secs(75)));
        let bytes = serde_json::to_vec(&controls).unwrap();
        controls = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(controls.auto_turn_seconds, 75);
        assert_eq!(controls.auto_turn_interval(), Some(Duration::from_secs(75)));

        controls.auto_turn_enabled = false;
        assert_eq!(controls.auto_turn_seconds, 75);
        assert_eq!(controls.auto_turn_interval(), None);
        controls.auto_turn_enabled = true;
        controls.auto_turn_seconds = MAX_AUTO_TURN_SECONDS + 1;
        assert_eq!(controls.auto_turn_interval(), None);
    }

    #[test]
    fn automatic_scroll_distance_defaults_to_one_page_and_preserves_signed_tenths() {
        let mut controls = ReadingControls::default();
        assert_eq!(controls.auto_turn_distance_tenths(), 10);
        controls.auto_turn_distance_tenths = -17;
        let bytes = serde_json::to_vec(&controls).unwrap();
        controls = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(controls.auto_turn_distance_tenths(), -17);

        controls.auto_turn_distance_tenths = i16::MIN;
        assert_eq!(controls.auto_turn_distance_tenths(), 10);
    }
}

/// KOReader's "Start with" choices (`filemanagermenu.lua`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartWith {
    #[default]
    Documents,
    RecentlyRead,
    Favorites,
    BookShortcuts,
    LastBook,
}

impl StartWith {
    pub const ALL: [Self; 5] = [
        Self::Documents,
        Self::RecentlyRead,
        Self::Favorites,
        Self::BookShortcuts,
        Self::LastBook,
    ];

    fn is_default(&self) -> bool {
        *self == Self::Documents
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Documents => "Documents",
            Self::RecentlyRead => "Recently read",
            Self::Favorites => "Favorites",
            Self::BookShortcuts => "Book shortcuts",
            Self::LastBook => "Last book",
        }
    }

    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|item| *item == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}
