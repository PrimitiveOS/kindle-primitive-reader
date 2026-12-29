//! Actions available from the reading view's grouped top menu.

use super::{
    Action, BookList, Item, NumberField, Reader, Screen, chapter_navigation::Direction, text_items,
};
use crate::library::FixedContentFit;
use crate::reading_controls::ReadingControls;

pub(super) use crate::book_menus::TopGroup;

fn refresh_interval_label(
    preset: crate::reading_controls::PageRefresh,
    custom_rate: Option<i16>,
) -> String {
    if preset == crate::reading_controls::PageRefresh::EveryChapter || custom_rate == Some(-1) {
        return "Every chapter".into();
    }
    if custom_rate == Some(0) || preset == crate::reading_controls::PageRefresh::Default {
        return "Never".into();
    }
    if let Some(rate) = custom_rate {
        return format!("Every {rate} pages");
    }
    preset.label().to_owned()
}

impl TopGroup {
    pub(super) const ALL: [Self; 6] = [
        Self::Navigation,
        Self::Appearance,
        Self::Settings,
        Self::Tools,
        Self::Search,
        Self::Library,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Navigation => "Navigation",
            Self::Appearance => "Appearance",
            Self::Settings => "Settings",
            Self::Tools => "Tools",
            Self::Search => "Search",
            Self::Library => "Library",
        }
    }
}

impl Reader {
    pub(super) fn top_config_items(&self, group: TopGroup) -> Vec<Item> {
        let mut items = match group {
            TopGroup::Navigation => self.navigation_items(),
            TopGroup::Appearance if self.fixed.is_some() => self.fixed_display_items(),
            TopGroup::Appearance => self.text_display_items(),
            TopGroup::Settings => {
                let mut items = self.reading_settings_items();
                // The full list uses a heading before the custom intervals.
                // In the overlay those items already live in Screen refresh.
                items.retain(|item| {
                    !matches!(
                        item.action,
                        Action::Show(Screen::StyleTweaks | Screen::FontRendering(_))
                    ) && !(matches!(item.action, Action::Heading) && item.detail.is_none())
                });
                items.insert(
                    0,
                    Item::new("Highlight style", Action::HighlightStyle)
                        .detail(self.effective_highlight_style().label()),
                );
                items.sort_by_key(|item| match &item.action {
                    Action::AdjustDisplayLevel(..) => 0,
                    Action::SetReadingControls(next)
                        if next.night_pages != self.controls.night_pages =>
                    {
                        1
                    }
                    Action::Show(Screen::FooterSettings) => 2,
                    Action::Show(Screen::Gestures | Screen::PageTurns) => 3,
                    Action::HighlightStyle => 4,
                    Action::OpenQuickstart => 6,
                    _ => 5,
                });
                items
            }
            TopGroup::Tools => self.document_tool_items(),
            TopGroup::Search => self.document_search_items(),
            TopGroup::Library => self.reading_library_items(),
        };
        if group == TopGroup::Appearance && self.active.is_some() {
            items.extend(self.typography_options());
        }
        if matches!(
            group,
            TopGroup::Appearance | TopGroup::Settings | TopGroup::Tools
        ) {
            let language = self.controls.interface_language;
            for item in &mut items {
                // The allowlist covers fixed UI titles only; detail may contain
                // a user font, archive path, or live status and stays untouched.
                item.title = language.top_control_title(&item.title).to_owned();
            }
        }
        items
    }

    pub(super) fn navigation_items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        let bookmarks = if self.fixed.is_some() {
            items.push(Item::new("Contents", Action::Show(Screen::FixedContents)));
            Screen::FixedBookmarks
        } else if self.active.is_some() {
            items.push(Item::new("Contents", Action::Show(Screen::Contents)));
            Screen::Bookmarks
        } else {
            return items;
        };
        if self.annotation_transfer_available() {
            items.insert(
                0,
                Item::new(
                    "Review annotation transfer",
                    Action::AnnotationExchange(
                        super::annotation_exchange::Command::PreviewBackground,
                    ),
                ),
            );
        }
        items.extend([
            Item::new("Bookmarks", Action::Show(bookmarks)),
            Item::new("Contents settings", Action::Show(Screen::ContentsSettings)),
            Item::new(
                if self.page_is_bookmarked() {
                    "Remove bookmark"
                } else {
                    "Add bookmark"
                },
                Action::ToggleBookmark,
            ),
            Item::new("Go to page", Action::Show(Screen::GoToPage)),
            Item::new("Previous chapter", Action::Chapter(Direction::Previous)),
            Item::new("Next chapter", Action::Chapter(Direction::Next)),
            Item::new("Book map", Action::Show(Screen::BookMap)),
            Item::new("Book map overview", Action::BookMapOverview)
                .detail("Browse the whole book at a glance"),
            Item::new("Custom hidden flows", Action::Show(Screen::HiddenFlows)),
            Item::new("Page browser", Action::Overview).detail("Browse page thumbnails"),
            Item::new("Skim", Action::Skim).detail("Preview a position, then keep it or return"),
            Item::new("Bookmark browsing", Action::ToggleBookmarkFlipping).detail(
                if self.bookmark_flipping_active() {
                    "On · turn pages between bookmarks"
                } else {
                    "Off"
                },
            ),
            Item::new(
                "Chapter navigation",
                Action::Show(Screen::ChapterNavigation),
            )
            .detail("Choose Contents levels"),
            Item::new("Auto turn", Action::Show(Screen::AutoTurn)).detail(
                self.auto_turn.interval().map_or_else(
                    || "Off".to_owned(),
                    |interval| format!("Every {} seconds", interval.as_secs()),
                ),
            ),
        ]);
        let has_saved_marks = self
            .open_book_id()
            .and_then(|id| self.library.state(id))
            .is_some_and(|state| {
                !state.bookmarks.is_empty()
                    || !state.highlights.is_empty()
                    || !state.pdf_highlights.is_empty()
            });
        if has_saved_marks {
            items.push(Item::new(
                "Previous saved mark",
                Action::SavedMark(Direction::Previous),
            ));
            items.push(Item::new(
                "Next saved mark",
                Action::SavedMark(Direction::Next),
            ));
            items.push(Item::new(
                "First saved mark",
                Action::SavedMarkEdge(Direction::Previous),
            ));
            items.push(Item::new(
                "Last saved mark",
                Action::SavedMarkEdge(Direction::Next),
            ));
            items.push(Item::new("Latest saved mark", Action::LatestSavedMark));
        }
        if self
            .open_book_id()
            .and_then(|id| self.library.state(id))
            .is_some_and(|state| !state.bookmarks.is_empty())
        {
            items.push(Item::new(
                "Previous page bookmark",
                Action::PageBookmark(Direction::Previous),
            ));
            items.push(Item::new(
                "Next page bookmark",
                Action::PageBookmark(Direction::Next),
            ));
        }
        if let Some(book) = self
            .active
            .as_ref()
            .filter(|book| book.entry.format == crate::library::DocumentFormat::Epub)
        {
            if book.reading.has_nonlinear_fragments()
                && !book.reading.config.hidden_flows.enabled
                && !book.reading.config.scroll
                && !book.reading.config.facing_pages
            {
                items.push(
                    Item::new("Hide non-linear fragments", Action::ToggleNonlinear).detail(
                        if book.reading.config.hide_nonlinear {
                            "On"
                        } else {
                            "Off"
                        },
                    ),
                );
                items.push(
                    Item::new(
                        "Default for non-linear fragments",
                        Action::SetReadingControls(ReadingControls {
                            hide_nonlinear_default: !self.controls.hide_nonlinear_default,
                            ..self.controls
                        }),
                    )
                    .detail(if self.controls.hide_nonlinear_default {
                        "Hidden"
                    } else {
                        "Shown"
                    }),
                );
            }
            let mode = book.numbering.as_ref().map_or_else(
                || {
                    if book.reading.probe.printed_pages.is_empty() {
                        "Screen pages".into()
                    } else {
                        "Publisher labels".into()
                    }
                },
                |map| format!("{} characters per page", map.stride),
            );
            items.push(
                Item::new("Page numbering", Action::Show(Screen::PageNumbering)).detail(mode),
            );
        }
        if let Some(book) = self.active.as_ref().filter(|book| book.page_labels() > 0) {
            let label = if book.numbering.is_some() {
                "Stable"
            } else {
                "Printed"
            };
            items.push(
                Item::new(
                    "Stable page number list",
                    Action::Show(Screen::PublisherPages),
                )
                .detail(format!(
                    "{} {} pages",
                    book.page_labels(),
                    label.to_lowercase()
                )),
            );
            items.push(
                Item::new(
                    format!("{label} pages in footer"),
                    Action::TogglePublisherFooter,
                )
                .detail(if self.publisher_footer_enabled() {
                    "On"
                } else {
                    "Off"
                }),
            );
            items.push(
                Item::new(
                    format!("{label} pages in margin"),
                    Action::TogglePublisherMargins,
                )
                .detail(if self.publisher_margins_enabled() {
                    "On"
                } else {
                    "Off"
                }),
            );
        }
        if !self.page_link_items().is_empty() {
            items.push(Item::new("Links on this page", Action::Show(Screen::Links)));
        }
        if !self.back.is_empty() {
            items.push(Item::new("Previous location", Action::ReturnToLocation));
        }
        if !self.forward.is_empty() {
            items.push(Item::new("Next location", Action::NextLocation));
        }
        if !self.back.is_empty() || !self.forward.is_empty() {
            items.push(Item::new(
                "Location history",
                Action::Show(Screen::LocationHistory),
            ));
        }
        if self.active.is_some() {
            items.push(
                Item::new(
                    "Footnote previews",
                    Action::SetReadingControls(ReadingControls {
                        footnote_popups: !self.controls.footnote_popups,
                        ..self.controls
                    }),
                )
                .detail(if self.controls.footnote_popups {
                    "On"
                } else {
                    "Off"
                }),
            );
            if self.controls.footnote_popups {
                items.push(
                    Item::new(
                        "Preview more links",
                        Action::SetReadingControls(ReadingControls {
                            prefer_footnotes: !self.controls.prefer_footnotes,
                            ..self.controls
                        }),
                    )
                    .detail(if self.controls.prefer_footnotes {
                        "On"
                    } else {
                        "Off"
                    }),
                );
            }
        }
        // Every title and detail in this group is Reader-owned, including the
        // numeric status strings. Preserve actions and order for menu search.
        let language = self.controls.interface_language;
        for item in &mut items {
            item.title = language.navigation_title(&item.title).to_owned();
            if let Some(detail) = &mut item.detail {
                *detail = language.navigation_detail(detail);
            }
        }
        items
    }

    pub(super) fn text_display_items(&self) -> Vec<Item> {
        let Some(active) = &self.active else {
            return Vec::new();
        };
        let reading = &active.reading;
        let settings = reading.config.settings;
        let mut items = text_items(
            settings,
            reading.config.scroll,
            active.id,
            self.pending_logical_size(active.id),
        );
        if reading.probe.is_vertical() {
            items.retain(|item| match item.action {
                Action::ReadingMode(_) => false,
                Action::Text(next) => {
                    next.alignment == settings.alignment
                        && next.hyphenation_mode() == settings.hyphenation_mode()
                }
                _ => true,
            });
        }
        let current_font = self
            .library
            .state(active.id)
            .and_then(|book| book.preferences.font_file.as_deref())
            .unwrap_or("Device fonts");
        items.insert(
            0,
            Item::new("Reading font", Action::ShowFonts).detail(current_font),
        );
        items.insert(
            1,
            Item::new("Reading profiles", Action::Show(Screen::ReadingProfiles)),
        );
        items.insert(2, self.reading_guide_entry());
        items.insert(
            3,
            Item::new("Typography rules", Action::Show(Screen::TypographyRules)),
        );
        items
    }

    pub(super) fn fixed_display_items(&self) -> Vec<Item> {
        let Some(fixed) = &self.fixed else {
            return Vec::new();
        };
        let reading = &fixed.reading;
        let preferences = reading.preferences();
        let mut items = Vec::new();
        if !reading.is_spread() {
            items.extend([
                Item::new("Zoom to page", Action::ZoomTargetContent(false)),
                Item::new("Zoom to content", Action::ZoomTargetContent(true)),
                Item::new(
                    "Zoom to columns",
                    Action::SetFixedTileZoom(
                        crate::library::FixedTileAxis::Columns,
                        reading.tile_zoom_count_tenths(crate::library::FixedTileAxis::Columns),
                    ),
                ),
                Item::new(
                    "Zoom to rows",
                    Action::SetFixedTileZoom(
                        crate::library::FixedTileAxis::Rows,
                        reading.tile_zoom_count_tenths(crate::library::FixedTileAxis::Rows),
                    ),
                ),
                Item::new("Manual zoom", Action::ZoomTargetManual),
                Item::new(
                    "Change zoom factor",
                    Action::Show(Screen::NumberingValue(NumberField::KoreaderZoomFactor)),
                ),
            ]);
            if !preferences.manual_zoom && preferences.tile_zoom.is_none() {
                items.extend([
                    Item::new("Fit full", Action::SetFixedFitAxis(FixedContentFit::Full)),
                    Item::new("Fit width", Action::SetFixedFitAxis(FixedContentFit::Width)),
                    Item::new(
                        "Fit height",
                        Action::SetFixedFitAxis(FixedContentFit::Height),
                    ),
                ]);
            }
        }
        items.push(Item::new("Rotate", Action::RotatePage));
        if reading.supports_spreads() {
            let spread = reading.is_spread();
            items.push(Item::new(
                if spread { "One page" } else { "Two pages" },
                Action::ComicSpread(!spread),
            ));
        }
        if reading.supports_continuous() {
            let scroll = reading.is_continuous();
            items.push(Item::new(
                if scroll { "Page turns" } else { "Scroll" },
                Action::FixedScroll(!scroll),
            ));
        }
        if reading.supports_rtl() {
            let rtl = reading.preferences().right_to_left;
            items.push(Item::new(
                if rtl {
                    "Left to right"
                } else {
                    "Right to left"
                },
                Action::ReversePageDirection,
            ));
        }
        items.push(self.reading_guide_entry());
        if self.fixed_profiles_available() {
            items.push(Item::new(
                "Reading profiles",
                Action::Show(Screen::ReadingProfiles),
            ));
        }
        items
    }

    fn typography_options(&self) -> [Item; 2] {
        let language = self.controls.interface_language;
        [
            Item::new("Style tweaks", Action::Show(Screen::StyleTweaks))
                .detail(language.top_settings_detail("Supported user CSS and live defaults")),
            Item::new(
                "Font size rendering",
                Action::Show(Screen::FontRendering(super::eager_typography::Scope::Book)),
            )
            .detail(language.typography_settings_text(self.font_rendering_label())),
        ]
    }

    pub(super) fn reading_settings_items(&self) -> Vec<Item> {
        let current = self.controls;
        let language = current.interface_language;
        let mut items = vec![
            Self::quickstart_item(),
            Item::new(
                "Interface language",
                Action::Show(Screen::InterfaceLanguage),
            )
            .detail(match current.interface_language {
                super::interface_language::InterfaceLanguage::English => "English",
                super::interface_language::InterfaceLanguage::Vietnamese => "Tiếng Việt (partial)",
                super::interface_language::InterfaceLanguage::Catalan => "Català (partial)",
                super::interface_language::InterfaceLanguage::Arabic => "Arabic (partial)",
                super::interface_language::InterfaceLanguage::Spanish => "Español (partial)",
                super::interface_language::InterfaceLanguage::Japanese => "日本語（部分対応）",
            }),
            Item::new(
                "Duration format",
                Action::Show(Screen::DurationFormatSettings),
            )
            .detail(current.duration_format.label()),
            Item::new(
                "Bookmarks and notes",
                Action::Show(Screen::BookmarkListSettings),
            )
            .detail(if current.bookmark_sort_by_date {
                language.top_settings_detail("By date")
            } else {
                language.top_settings_detail("By page in reading order")
            }),
            Item::new(
                "Selection dialog position",
                Action::Show(Screen::SelectionPosition),
            )
            .detail(current.selection_popup_position.label()),
            Item::new(
                "Long-press on text",
                Action::Show(Screen::LongPressSettings),
            )
            .detail(if current.dictionary_on_single_word.unwrap_or(true) {
                format!(
                    "Dictionary on one word · otherwise {}",
                    current.selection_long_press_action.label()
                )
            } else {
                current.selection_long_press_action.label().to_owned()
            }),
            Item::new("Document defaults", Action::Show(Screen::DocumentDefaults)).detail(
                language
                    .top_settings_detail("Settings for new books; existing books stay unchanged"),
            ),
            Item::new("Reading gestures", Action::Show(Screen::Gestures))
                .detail(language.top_settings_detail("Assign taps, holds and swipes")),
            Item::new("Page turns", Action::Show(Screen::PageTurns)).detail(
                language.top_settings_detail("Touch controls, tap zones and reading direction"),
            ),
            Item::new(
                "Navigation settings",
                Action::Show(Screen::NavigationSettings),
            )
            .detail(
                language.top_settings_detail("Back action, opening location and Skim position"),
            ),
            self.reading_notifications_item(),
            Item::new(
                "High memory warning",
                Action::Show(Screen::MemoryAlertSettings),
            )
            .detail(if current.high_memory_alert {
                format!(
                    "On · every {} min · {} MiB",
                    current.high_memory_alert_interval_minutes(),
                    current.high_memory_alert_threshold_mib()
                )
            } else {
                "Off · optional warning during long reading sessions".into()
            }),
            Item::new("Links", Action::Show(Screen::LinkSettings))
                .detail(language.top_settings_detail("Link taps and return gesture")),
            Item::new(
                "Invert page-turn buttons",
                Action::SetReadingControls(ReadingControls {
                    invert_page_turn_buttons: !current.invert_page_turn_buttons,
                    ..current
                }),
            )
            .detail(if current.invert_page_turn_buttons {
                language.top_settings_detail("Previous and next buttons are swapped")
            } else {
                language.top_settings_detail("Standard physical button directions")
            }),
            Item::new(
                "At the end of a book",
                Action::Show(Screen::EndActionSettings),
            )
            .detail(language.end_document_text(current.end_action.label())),
            Item::new(
                "Save reading data",
                Action::Show(Screen::MetadataSaveSettings),
            )
            .detail(language.metadata_settings_text(current.metadata_save.label())),
            self.live_metadata_item(),
            self.metadata_archive_item(),
        ];
        if self.active.is_some() {
            let [style, rendering] = self.typography_options();
            items.insert(1, style);
            items.push(rendering);
        }
        items.extend(self.quick_display_items());
        // Under Primitive Launcher the pages follow the launcher's theme: no Night pages switch here.
        if !self.under_launcher() {
            items.push(
                Item::new(
                    "Night pages",
                    Action::SetReadingControls(ReadingControls {
                        night_pages: !current.night_pages,
                        ..current
                    }),
                )
                .detail(if current.night_pages {
                    language.top_settings_detail("Light text on dark pages")
                } else {
                    language.top_settings_detail("Dark text on light pages")
                }),
            );
        }
        items.extend([
            Item::new(
                "Reading toolbar size",
                Action::SetReadingControls(ReadingControls {
                    large_toolbar: !current.large_toolbar,
                    ..current
                }),
            )
            .detail(if current.large_toolbar {
                language.top_settings_detail("Large labels and controls")
            } else {
                language.top_settings_detail("Compact labels and controls")
            }),
            Item::new(
                "Full screen refresh",
                Action::SetReadingControls(ReadingControls {
                    page_refresh: current.page_refresh.next(),
                    ..current
                }),
            )
            .detail(refresh_interval_label(
                current.page_refresh,
                current
                    .page_refresh
                    .custom_slot()
                    .map(|slot| current.custom_refresh_rates.value(slot, false)),
            )),
            Item::new(
                "Night full screen refresh",
                Action::SetReadingControls(ReadingControls {
                    night_page_refresh: current.next_night_page_refresh(),
                    ..current
                }),
            )
            .detail({
                let rate = current.night_page_refresh.unwrap_or(current.page_refresh);
                let custom = rate
                    .custom_slot()
                    .map(|slot| current.custom_refresh_rates.value(slot, true));
                let label = refresh_interval_label(rate, custom);
                if current.night_page_refresh.is_some() {
                    format!("{label} · night pages")
                } else if rate
                    .custom_slot()
                    .is_some_and(|slot| !current.custom_refresh_rates.night_follows_regular(slot))
                {
                    format!("Regular preset · night interval {label}")
                } else {
                    format!("Follow regular preset · {label}")
                }
            }),
            Item::new(
                "Refresh on chapter boundaries",
                Action::SetReadingControls(ReadingControls {
                    refresh_on_chapter_boundaries: !current.refresh_on_chapter_boundaries,
                    ..current
                }),
            )
            .detail(if current.refresh_on_chapter_boundaries {
                "On · full refresh"
            } else {
                "Off"
            }),
            // KOReader's "except on the second page of a new chapter" (refresh_menu_table.lua).
            Item::new(
                "Except the second page of a chapter",
                Action::SetReadingControls(ReadingControls {
                    no_refresh_on_second_chapter_page: !current.no_refresh_on_second_chapter_page,
                    ..current
                }),
            )
            .detail(
                if !(current.refresh_on_chapter_boundaries
                    || current.page_refresh == crate::reading_controls::PageRefresh::EveryChapter)
                {
                    "Used with chapter refreshes"
                } else if current.no_refresh_on_second_chapter_page {
                    "On · no extra flash on page two"
                } else {
                    "Off · page two flashes too"
                },
            ),
            Item::new(
                "Refresh on pictures",
                Action::SetReadingControls(ReadingControls {
                    no_refresh_on_pictures: !current.no_refresh_on_pictures,
                    ..current
                }),
            )
            .detail(if current.no_refresh_on_pictures {
                "Off"
            } else {
                "On · full refresh"
            }),
            Item::new(
                "Menu activation",
                Action::Show(Screen::MenuActivationSettings),
            )
            .detail(current.menu_activation.label()),
        ]);
        items.push(Item::new("Custom refresh intervals", Action::Heading));
        for night in [false, true] {
            for slot in 0..3 {
                let rate = current.custom_refresh_rates.value(slot, night);
                let rate_label = match rate {
                    -1 => "Every chapter".to_string(),
                    0 => "Never".to_string(),
                    value => format!("Every {value} pages"),
                };
                let label = format!(
                    "Custom {} {} interval",
                    slot + 1,
                    if night { "night" } else { "regular" }
                );
                let detail = if night && current.custom_refresh_rates.night_follows_regular(slot) {
                    format!("Follows regular · {rate_label}")
                } else {
                    rate_label
                };
                items.push(
                    Item::new(
                        label,
                        Action::Show(Screen::NumberingValue(NumberField::RefreshRate(
                            slot, night,
                        ))),
                    )
                    .detail(detail),
                );
            }
        }
        if current.custom_refresh_rates.has_night_overrides() {
            items.push(
                Item::new(
                    "Use regular custom rates at night",
                    Action::SetReadingControls(ReadingControls {
                        custom_refresh_rates: current.custom_refresh_rates.clear_night_overrides(),
                        ..current
                    }),
                )
                .detail("Clear night-specific custom interval overrides"),
            );
        }
        if self.active.is_some() || self.fixed.is_some() {
            items.push(Item::new("Lock page touch", Action::LockTouch).detail(
                language.top_settings_detail(
                    "Physical page buttons, Unlock touch and Done stay available",
                ),
            ));
        }
        // KOReader's `version` menu entry: which build is installed.
        items.push(
            Item::new("Reader version", Action::Heading)
                .detail(concat!("PrimitiveOS Reader ", env!("CARGO_PKG_VERSION"))),
        );
        items
    }

    pub(super) fn memory_alert_items(&self) -> Vec<Item> {
        let current = self.controls;
        vec![
            Item::new(
                "High memory warning",
                Action::SetReadingControls(ReadingControls {
                    high_memory_alert: !current.high_memory_alert,
                    ..current
                }),
            )
            .detail(if current.high_memory_alert {
                "On · asks whether to exit Reader when memory is high"
            } else {
                "Off · monitor Reader's resident memory"
            }),
            Item::new(
                "Check interval",
                Action::Show(Screen::NumberingValue(NumberField::MemoryAlertInterval)),
            )
            .detail(format!(
                "Every {} minutes",
                current.high_memory_alert_interval_minutes()
            )),
            Item::new(
                "Alert threshold",
                Action::Show(Screen::NumberingValue(NumberField::MemoryAlertThreshold)),
            )
            .detail(format!(
                "{} MiB resident memory",
                current.high_memory_alert_threshold_mib()
            )),
        ]
    }

    pub(super) fn scan_items(&self) -> Vec<Item> {
        let Some(fixed) = &self.fixed else {
            return Vec::new();
        };
        let reading = &fixed.reading;
        let mut items = Vec::new();
        if reading.supports_scan_contrast() {
            let higher = reading.scan_contrast();
            items.push(Item::new(
                if higher {
                    "Normal contrast"
                } else {
                    "Higher contrast"
                },
                Action::ScanContrast(!higher),
            ));
        }
        if reading.supports_crop() {
            items.extend([
                Item::new("Crop", Action::CropPage),
                Item::new("Columns", Action::ScanColumns),
            ]);
            if reading.supports_semi_auto_crop() {
                items.push(Item::new("Semi-auto crop", Action::SemiAutoCrop));
            }
            if self.ocr_assets.is_some() && self.ocr.is_none() {
                items.push(Item::new("Recognize text", Action::RecognizeText));
                if let Some(language) = reading.ocr_language.as_deref()
                    && self
                        .ocr_assets
                        .as_ref()
                        .is_some_and(|assets| assets.languages().len() > 1)
                {
                    items.push(
                        Item::new("Recognition language", Action::Show(Screen::OcrLanguage))
                            .detail(super::ocr_language_display(language)),
                    );
                }
            }
        }
        if reading.supports_text() {
            items.extend([
                Item::new("Toggle reflow", Action::ToggleReflow),
                Item::new("Read text", Action::ReadFixedText),
                Item::new("Reflow scan", Action::ReflowScan),
            ]);
        }
        items
    }

    fn document_tool_items(&self) -> Vec<Item> {
        let mut items = self.scan_items();
        let timer = self
            .read_alarm
            .caption(std::time::Instant::now())
            .unwrap_or_else(|| "Set an interval or alarm".into());
        items.insert(0, Item::new("Read timer", Action::ReadAlarm).detail(timer));
        items.insert(
            1,
            Item::new(
                "Reading statistics",
                Action::ReadingHistory(super::reading_history::Command::Open(self.open_book_id())),
            ),
        );
        items.push(Item::new("Save reading data", Action::SaveBookData));
        if self.searchable_document() {
            items.push(Item::new("Saved marks", Action::Show(Screen::Highlights)));
        }
        if self.active.is_some() || self.fixed.is_some() {
            items.push(
                Item::new("Import KOReader position", Action::PreviewKoReaderPosition)
                    .detail("Preview the saved position for this book"),
            );
        }
        items.push(Item::new("Reading data", Action::Show(Screen::ReadingData)));
        items.push(Self::book_shortcuts_item());
        items
    }

    fn searchable_document(&self) -> bool {
        self.active.is_some()
            || self
                .fixed
                .as_ref()
                .is_some_and(|document| document.reading.supports_text())
    }

    pub(super) fn preferred_dictionary_item(&self) -> Item {
        Item::new("Dictionaries", Action::ShowDictionaries)
            .detail("Display, sources and book preferences")
    }

    fn document_search_items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        if self.searchable_document() {
            items.push(Item::new("Find in document", Action::Show(Screen::Find)));
            items.push(Item::new(
                "Search settings",
                Action::Show(Screen::SearchSettings),
            ));
            items.push(Item::new("Translate page", Action::TranslatePage));
            let has_matches = if self.fixed.is_some() {
                !self.pdf_hits.is_empty()
            } else {
                !self.hits.is_empty()
            };
            if has_matches {
                items.push(Item::new("Search results", Action::Show(Screen::Matches)));
            }
            items.push(Item::new(
                "Search history",
                Action::Show(Screen::SearchHistory),
            ));
        }
        if self.active.is_some() || self.fixed.is_some() {
            items.push(Item::new(
                "Find bookmarks",
                Action::Show(Screen::BookmarkFind),
            ));
        }
        items.extend([
            Item::new("Find a document", Action::Show(Screen::LibraryFind)),
            self.file_search_options_item(),
            Item::new("Dictionary lookup", Action::Show(Screen::DictionaryEntry)),
            Item::new("Wikipedia", Action::Wikipedia).detail("Look up a topic"),
            Item::new(
                "Wikipedia settings",
                Action::Show(Screen::WikipediaSettings),
            ),
            Item::new("Online history", Action::Show(Screen::OnlineHistory)),
            Item::new(
                "Translation settings",
                Action::Show(Screen::TranslationSettings),
            ),
            Item::new(
                "Dictionary history",
                Action::Show(Screen::DictionaryHistory),
            ),
            Item::new("Vocabulary", Action::Show(Screen::Vocabulary)),
            self.preferred_dictionary_item(),
        ]);
        // This group contains only Reader-owned fixed titles and descriptions.
        // Leave search queries, book text and dictionary data untouched.
        let language = self.controls.interface_language;
        for item in &mut items {
            item.title = language.search_title(&item.title).to_owned();
            if let Some(detail) = &mut item.detail {
                *detail = language.search_detail(detail).to_owned();
            }
        }
        items
    }

    fn reading_library_items(&self) -> Vec<Item> {
        let mut items = vec![
            Item::new("Browse Documents", Action::Show(Screen::Library)),
            Item::new("Recently read", Action::ListBooks(BookList::Recent)),
            Item::new(
                "Bookmark browser",
                Action::BookmarkBrowser(super::bookmark_browser::Command::Open),
            ),
        ];
        if self.has_previous_document() {
            items.push(Item::new(
                self.previous_document_title(),
                Action::OpenPreviousDocument,
            ));
        }
        items.extend([
            Item::new("Favorites", Action::ListBooks(BookList::Favorites)),
            Item::new(
                "Collections and reading lists",
                Action::Show(Screen::OrganizeLibrary),
            ),
        ]);
        if self.active.is_some() || self.fixed.is_some() {
            items.insert(
                1,
                Item::new("Current book folder", Action::CurrentBookFolder),
            );
            if self.controls.folder_order.supports_adjacent_files() {
                items.splice(
                    2..2,
                    [
                        Item::new(
                            "Previous file in folder",
                            Action::OpenFolderFile(super::FolderDirection::Previous),
                        ),
                        Item::new(
                            "Next file in folder",
                            Action::OpenFolderFile(super::FolderDirection::Next),
                        ),
                    ],
                );
            }
            if self
                .current_document()
                .is_some_and(|(book, _)| book.can_delete_file())
            {
                items.push(Item::new(
                    "Move to archive",
                    Action::BookArchive(super::book_archive::Command::Open),
                ));
            }
            items.push(Item::new("Book details", Action::OrganizeCurrent));
        }
        items.sort_by_key(|item| match item.action {
            Action::OrganizeCurrent => 0,
            Action::ListBooks(_) => 1,
            Action::Show(Screen::OrganizeLibrary) => 2,
            _ => 3,
        });
        // All these are built-in action labels; actual book and file names are
        // presented elsewhere and must remain untouched.
        let language = self.controls.interface_language;
        for item in &mut items {
            item.title = language.library_title(&item.title).to_owned();
        }
        items
    }
}
