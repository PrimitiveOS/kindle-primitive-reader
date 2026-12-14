# KOReader source inventory for Kindle reading

The [current workflow comparison](koreader-controls-parity.md#current-reading-workflows) summarizes what works in original publications and where comparison is still needed.

The [reading controls audit](reading-control-evidence.md) ties seven distinct Oasis
screen states to Rust and Lua handlers and identifies the next acceptance tests.

KOReader commit `9192014d8bd82a91dc1012473be0f238dedfdb54` is the baseline for the Oasis captures. Each row names upstream identifiers, the Reader behavior to compare, and any remaining acceptance work. Some menu registrations depend on the document or device. Counts describe source entries. Functional parity requires a matching result with a real document. [Upstream tree](https://github.com/koreader/koreader/tree/v2026.07.1) · [Reader test evidence and feature comparisons](koreader-controls-parity.md)

This is a source inventory, not a build-every-module checklist. Only reading
workflows selected by the [scope and completion checklist](reading-parity-plan.md#scope-and-completion-checklist)
count toward the goal. Items explicitly marked **excluded** are reference-only
and must not be reopened as missing features or release blockers.

To check the named-identifier census, run `python3 scripts/check-koreader-inventory.py ../build/koreader-reference-v2026.07.1`. It reads the pinned Git objects and currently matches **531 entries**, including 207 static dispatcher actions. It covers reader modules, document and file manager modules, bundled plug-ins, dispatcher actions, top-menu registrations and the outer rows in both configuration dialogs. This proves the identifiers are listed; it does not inventory every behavior behind them. Dynamic submenus, runtime-registered or option-generated actions, setting dependencies, translation services, rendering engines and platform-specific hooks still require behavior-level reconciliation in the [coverage audit](koreader-coverage-audit.md).

The [pinned native KOReader interface inventory](koreader-sdl-reference.md) adds
128 complete desktop frames, including six lower configuration tabs, selection
and dictionary popups. Its [774-control matrix](koreader-sdl-reference-controls.json)
pairs visible controls with pinned source handlers and explicit workflow, partial,
gap, excluded or audit states. The capture is a stock macOS SDL reference,
separate from Oasis acceptance. Schedule only in-scope reading contracts from
it; the excluded rows and inventory counts do not measure completed parity.

## Reader modules

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `readerannotation`, `readerbookmark`, `readerdogear`, `readerhighlight` | Reader stores bookmarks, highlights and notes. The [named colors and global note-marker candidate](highlight-colors-and-note-markers.md) has desktop rendering, persistence and original-file checks. The [selection and bulk color workflows](highlight-workflows.md) add temporary colors, confirmed transactional apply-all, bookmark color filters and multi-color exports. Native tests remain pending. Check remaining cross-page/provider cases separately. |
| `readerback`, `readerflipping`, `readergoto`, `readerlink`, `readerthumbnail` | Location history, page jumps, links and thumbnail skimming are available. Check cancellation, forward history after branching, footnote previews and nonlinear flows. |
| `readerhandmade`, `readerpagemap`, `readertoc` | Publisher, generated and custom contents have dedicated workflows. The print list follows the publisher’s exact targets and exposes per-book footer and margin controls. Publisher non-linear fragments have per-book controls, a reader-wide default and explicit destinations. Reader-authored hidden ranges provide source-anchored boundary editing, inactive-marker cleanup, masked page/scroll/spread navigation and flow-relative status. Reference algorithms and private original EPUB/PDF workflows have separate desktop checks; aggregate native and foreground acceptance remain pending. [Print page evidence](publisher-page-numbers.md) · [Non-linear fragments](nonlinear-reading.md) · [Custom hidden flows](custom-hidden-flows.md) |
| `readerdictionary`, `readerwikipedia` | Installed dictionary checks cover English inflections, spelling suggestions, per-book source preferences, grouped source and nested result selection, and restoration of the selected passage. Compare remaining language-specific candidate generators and remote lookup failures separately. [Dictionary evidence](dictionary-word-forms.md) · [Grouped sources](shared-dictionaries.md#choosing-among-matching-sources) · [Network lookups](online-lookups.md) |
| `readerfooter`, `readerstatus`, `readeractivityindicator`, `readerdevicestatus` | Reader's custom footer exposes selectable reading metrics, including battery percentage, charging state and a saved hide threshold, with optional clock/battery refresh. It supports item text size 8–36 (default 14), optional bold, selectable local TTF/OTF face (Noto Sans default), named presets, container height 7–98 (default 14), bottom margin 0–49 (default 1), and the owner-requested `Chapter x of y - Page m of n` caption above a horizontal progress track with vertical chapter ticks; Exit stays at the right. EPUB/PDF simulator coverage is complete; Kindle appearance remains open. [Footer text size and layout](footer-font-size.md) · [Footer container geometry](footer-container-layout.md) · [Battery footer capture](battery-footer.md) |
| `readerconfig`, `readermenu` | Compare upper groups, lower format controls, remembered selections, current values, outside dismissal and page-button behavior on both document types. |
| `readerfont`, `readertypeset`, `readertypography`, `readeruserhyph`, `readerstyletweak` | Reader provides font selection, shaping, publisher CSS, authored hyphens and user exceptions. The 53 main language choices include a publication-language row, new-book default and fallback, and an embedded-tag switch. The user-style candidate supports live global presets, per-book overrides and reviewed CSS. Internal in-page notes and text-only inline blocks have bounded native comparisons. Broader language rules, CSS layout and Kindle acceptance remain open. [Typography](english-hyphenation.md#typography-language) · [Style tweaks](style-tweaks.md) · [In-page notes](in-page-footnotes.md) · [Inline blocks](render-modes.md#text-only-inline-blocks) |
| `readerhinting`, `readerpaging`, `readerrolling`, `readerscrolling`, `readerview` | Exercise eager and delayed pagination, continuous scroll, mixed writing directions, overlap, source anchors and cache behavior. |
| `readercoptlistener`, `readerkoptlistener`, `readercropping`, `readerpanning`, `readerzooming` | Compare each provider option, pan to source corners, follow a link, mark text and reopen at the same source position. |
| `readerkeyselection` | Oasis 3 has two page buttons and no D-pad. Test configured physical page-button functions; exclude D-pad crosshair speed/acceleration controls for this hardware target. Reassess if a future declared Kindle target has a D-pad. |
| `readersearch` | Search with case matching, Unicode text, repeated phrases, multiple chapters, cancellation and back navigation. Ignore accents retains the original UTF-8 selection in reflow and PDF text. Directional traversal and regular expressions have been compared with original EPUBs. The full-list result limit is tracked independently. [Reflow search](reflow-search.md) · [Expression tests](regular-expression-search.md) |

## File manager modules

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `filemanager`, `filemanagerbookinfo`, `filemanagercollection`, `filemanagerfilesearcher`, `filemanagerhistory` | Reader browses supported documents and tracks book info, recents and collections. Compare filtering, metadata edits, opening and resuming renamed files. |
| `filemanagermenu`, `filemanagersetdefaults`, `filemanagershortcuts`, `filemanagerutil` | Compare per-folder display defaults, book shortcuts and return from a book to its originating folder. File operations also exist in the standalone Files app. |
| `filemanagerconverter` | Open comparison for convertible documents and errors. Track each conversion separately from native reading. |

## Document modules

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `credocument` | Compare EPUB and other reflowable formats with source-anchored selection, type settings, image and direction fixtures. |
| `pdfdocument`, `djvudocument`, `koptinterface` | Compare PDF and DjVu page rasters, text and link geometry, zoom/crop, OCR, scanned reflow and page changes. |
| `picdocument` | Compare grayscale raster support, orientation and supported encodings per format. |
| `document`, `documentregistry`, `canvascontext`, `doccache`, `tilecacheitem` | Check format routing, document lifecycle, unsupported-file feedback, viewport coordinates, cache invalidation and Kindle memory against the same corpus. |

## Bundled plugins

This table is a source-reading aid, not a requirement to reproduce the plug-in
system. Implement individual reading tasks as native Reader features. Do not
add a generic Lua/extension runtime, plug-in manager or third-party plug-in
catalogue. File-format extensions remain part of document support.

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `gestures`, `hotkeys`, `externalkeyboard` | Assignable single-contact gestures and Oasis page buttons have Rust paths. Multi-contact gestures, sequences, external keyboard and hardware remapping require separate evidence. |
| `autoturn`, `readtimer` | Timed turns use the ordinary paced page handler. Read timer supports intervals, local alarms, repeat, expiry messages and resume in the normal Tools menu. [Clock semantics and verification](read-timer.md) |
| `exporter`, `vocabbuilder`, `statistics`, `profiles` | Reader exports annotations and retains time and profiles. The vocabulary development candidate adds source context, exact review scheduling, due/book/search filters, explicit existing-word choices and per-word undo. [Vocabulary evidence](vocabulary-review.md). Compare SQLite migration/sync, additional export formats, calendars, daily histories and profile action sequences separately. |
| `opds`, `calibre`, `kosync`, `cloudstorage`, `wallabag` | Network acquisition and remote sync are outside the current local-reading goal. Keep the upstream modules as comparison references only; they are not active milestones or parity gaps. |
| `newsdownloader` | RSS/news reading is outside the agreed Reader scope. |
| `coverbrowser`, `bookshortcuts`, `movetoarchive`, `archiveviewer` | Check browse views, document shortcuts, completed-book filing and supported archive content through Reader and Files. |
| `japanese`, `perceptionexpander`, `docsettingtweak` | Compare language deinflection, focused reading guides and per-book overrides on synthetic documents. |
| `autodim`, `autostandby`, `autosuspend`, `autowarmth`, `batterystat`, `coverimage`, `keepalive`, `timesync`, `systemstat` | System capabilities belong to Primitive Launcher. Verify access, return to the same page and device behavior for applicable Kindle workflows. |
| `SSH`, `terminal`, `httpinspector`, `hello`, `texteditor`, `qrclipboard` | Explicitly excluded shell/terminal, server/inspection, developer, clipboard and unrelated utilities. Listed for inventory completeness only; do not implement them in Reader. |

An earlier Reader candidate followed the pinned browser/parser reading path for Atom and JSON catalogs, advertised search, explicit format/destination selection and cancellable validated acquisition. Its implementation was removed from the current source candidate; the note remains product history. [OPDS source map, UI and evidence](opds-acquisition.md)

The K24 backup candidate covers non-secret local reading state beyond the Library, with per-component preview, strict typed validation and startup recovery for interrupted multi-file writes. It retains existing book/mark merge behavior and accepts library-only v1 input. [Data scope and recovery evidence](reading-data-backups.md)

## Dispatcher actions

The pinned `frontend/dispatcher.lua` declares 207 static action identifiers in `settingsList`. Runtime-registered actions and option-generated actions still need their own source and scope audit. The identifiers below are a census only; use the [coverage audit](koreader-coverage-audit.md) to map each in-scope behavior to a gap ID or explicit disposition.

| Static action identifiers | Coverage state |
| --- | --- |
| `add_location_to_history`, `b_page_margin`, `back`, `block_rendering_mode`, `book_cover`, `book_description`, `book_info`, `book_map`, `book_map_overview`, `book_metadata_archive`, `book_status`, `bookmark_browser`, `bookmark_search`, `bookmarks`, `clear_location_history`, `cloud_storage`, `collections`, `collections_search`, `cycle_dictionary_preset`, `cycle_highlight_action`, `cycle_highlight_style`, `cycle_overlap_style`, `decrease_font`, `decrease_frontlight`, `decrease_frontlight_warmth`, `dictionary_lookup`, `edit_book_tweak`, `embedded_css`, `embedded_fonts`, `exit`, `exit_screensaver`, `export_annotations`, `favorites`, `file_search`, `file_search_results` | Static dispatcher identifiers; behavior mapping remains open. |
| `filemanager`, `first_bookmark`, `first_page`, `flush_settings`, `fm_back`, `fm_go_to`, `folder_shortcuts`, `folder_up`, `follow_nearest_internal_link`, `follow_nearest_link`, `font_base_weight`, `font_gamma`, `font_hinting`, `font_kerning`, `font_size`, `full_refresh`, `fulltext_search`, `fulltext_search_findall_results`, `fulltext_search_start_page`, `gesture_overview`, `go_to`, `go_to_pinned_page`, `h_page_margins`, `history`, `history_search`, `ignore_hold_corners`, `increase_font`, `increase_frontlight`, `increase_frontlight_warmth`, `invert_rotation`, `iterate_rotation`, `iterate_rotation_ccw`, `kopt_auto_straighten`, `kopt_contrast`, `kopt_defect_size` | Static dispatcher identifiers; behavior mapping remains open. |
| `kopt_doc_language`, `kopt_font_fine_tune`, `kopt_font_size`, `kopt_forced_ocr`, `kopt_hw_dithering`, `kopt_justification`, `kopt_line_spacing`, `kopt_max_columns`, `kopt_nightmode_document`, `kopt_page_gap_height`, `kopt_page_margin`, `kopt_page_opt`, `kopt_page_scroll`, `kopt_quality`, `kopt_sw_dithering`, `kopt_text_wrap`, `kopt_trim_page`, `kopt_word_spacing`, `kopt_writing_direction`, `kopt_zoom_direction`, `kopt_zoom_factor`, `kopt_zoom_mode_genus`, `kopt_zoom_mode_type`, `kopt_zoom_overlap_h`, `kopt_zoom_overlap_v`, `kopt_zoom_range_number`, `last_bookmark`, `last_page`, `latest_bookmark`, `line_spacing`, `load_dictionary_preset`, `load_footer_preset`, `lock_gsensor`, `menu_search`, `next_bookmark` | Static dispatcher identifiers; behavior mapping remains open. |
| `next_chapter`, `next_location`, `night_mode`, `nightmode_images`, `notebook_file`, `open_next_document_in_folder`, `open_previous_document`, `open_previous_document_in_folder`, `page_browser`, `page_jmp`, `panel_zoom_toggle`, `pin_current_page`, `poweroff`, `prev_bookmark`, `prev_chapter`, `previous_location`, `random_page`, `reboot`, `refresh_content`, `render_dpi`, `restart`, `rotation_mode`, `screenshot`, `select_next_page_link`, `select_prev_page_link`, `set_day_refresh_rate`, `set_display_mode`, `set_flash_on_chapter_boundaries`, `set_flash_on_pages_with_images`, `set_flat_view`, `set_font`, `set_frontlight`, `set_frontlight_warmth`, `set_highlight_action`, `set_inverse_reading_order` | Static dispatcher identifiers; behavior mapping remains open. |
| `set_lock_gsensor`, `set_mixed_sorting`, `set_night_mode`, `set_night_refresh_rate`, `set_no_flash_on_second_chapter_page`, `set_overlap_style`, `set_page_turn_buttons`, `set_refresh_rate`, `set_reverse_sorting`, `set_sort_by`, `set_typography_lang`, `show_config_menu`, `show_frontlight_dialog`, `show_menu`, `show_network_info`, `show_plus_menu`, `skim`, `smooth_scaling`, `start_usbms`, `status_line`, `suspend`, `swap_left_page_turn_buttons`, `swap_page_turn_buttons`, `swap_right_page_turn_buttons`, `sync_t_b_page_margins`, `t_page_margin`, `temp_gsensor_on`, `text_selection`, `toc`, `toggle_book_tweak`, `toggle_bookmark`, `toggle_bookmark_flipping`, `toggle_chapter_progress_bar`, `toggle_flash_on_chapter_boundaries`, `toggle_flash_on_pages_with_images` | Static dispatcher identifiers; behavior mapping remains open. |
| `toggle_frontlight`, `toggle_fullscreen`, `toggle_gsensor`, `toggle_handmade_flows`, `toggle_handmade_toc`, `toggle_hanging_punctuation`, `toggle_hold_corners`, `toggle_inverse_reading_order`, `toggle_key_repeat`, `toggle_no_flash_on_second_chapter_page`, `toggle_page_change_animation`, `toggle_page_flipping`, `toggle_reflow`, `toggle_rotation`, `toggle_select_mode`, `toggle_status_bar`, `toggle_style_tweaks`, `toggle_tap_links`, `toggle_touch_input`, `toggle_wifi`, `touch_input_off`, `touch_input_on`, `translate_page`, `view_mode`, `visible_pages`, `wifi_off`, `wifi_on`, `wikipedia_lookup`, `word_expansion`, `word_spacing`, `zoom`, `zoom_factor_change` | Static dispatcher identifiers; behavior mapping remains open. |

## Reflow controls

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `rotation_mode`, `visible_pages`, `view_mode` | Portrait orientation, facing pages, page turns and continuous reading. Compare anchors, selected text and links after each transition. |
| `h_page_margins`, `t_page_margin`, `b_page_margin` | Reader exposes independent left, right, top and bottom values, stock-scaled presets for paired horizontal and separate vertical margins, exact per-edge pixel entry, and one- and twelve-pixel fine adjustments. The stock paired left/right numeric editor remains a gap. The same word and all rendered rows moved by the chosen offset on two actual EPUBs. New controls are unverified. [Verification](reflow-page-margins.md) |
| `sync_t_b_page_margins` | The normal controls link the two edges at their rounded average, adjust either and restore separate changes after unlinking. [Controls and screenshots](reflow-page-margins.md) |
| `font_size`, `font_fine_tune`, `line_spacing`, `word_spacing`, `font_gamma`, `font_base_weight`, `font_hinting`, `font_kerning` | [Numeric gamma and base-weight candidate](font-contrast-and-weight.md) covers reference presets, fine ranges, coverage tables and persistence. Native outline checks remain open. Other typography controls have separate comparisons. |
| `embedded_css`, `embedded_fonts` | Check publisher styles and font override independently in reflow and mixed-script titles. |
| Custom stylesheet controls | The user-style slice adds explicit origin/importance, live defaults and book overrides, strict CSS diagnostics and atomic source-anchor-preserving apply. An unverified candidate accepts bounded display roles, vertical `margin-top`/`margin-bottom` through the margin-collapse path, the four-side `margin` shorthand plus physical `margin-left`/`margin-right` on simple `<body>`, `<div>`, `<section>`, and `<article>` containers (positive margins only) plus eligible plain-text `<p>` blocks (positive or signed margins) independent of the publisher-margin preference, and `float`/`clear` through bounded layout planners. Unsupported box shapes, general margin-box semantics and float geometry outside those guards remain open. [Controls, input limits and comparison](style-tweaks.md) |
| `status_line` | Reader has an optional CRE-style top header for paged reflow documents, with configurable metadata, page and progress information, clock, chapter marks and battery. It is hidden in continuous scroll. The KOReader About dialog and Kindle acceptance remain open. [Behavior and screenshots](top-status-header.md) |
| `word_expansion` | Justified paragraphs have the 0–20% expansion control, sampled through live settings and original text anchors. Compare word-space reduction and nested script behavior separately. [Word expansion](word-expansion.md) |
| `block_rendering_mode`, `render_dpi`, `cjk_width_scaling` | [Content DPI](render-dpi.md) and [CJK advance scaling](cjk-width.md) have separate source comparisons and desktop workflows. User-style `display:inline`, text-only `inline-block`, supported list-item markers, and bounded table roles now enter existing layout paths; broader box reclassification and integrated behavior checks remain open. |
| `smooth_scaling`, `nightmode_images` | Compare standalone and embedded pictures in day/night pages with a diagnostic image and both scaling filters. |

## Fixed-page controls

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `rotation_mode`, `trim_page`, `page_margin`, `auto_straighten` | Compare orientation, crop modes, post-crop margins and bounded deskew. Retain source geometry for links, word selections and annotations. |
| `zoom_overlap_h`, `zoom_overlap_v`, `zoom_mode_type`, `zoom_range_number`, `zoom_factor`, `zoom_mode_genus`, `zoom_direction` | Reader offers fit, zoom, pans, comic spreads and RTL. Unverified candidates separate Page/Content targets from Full/Width/Height fit axes, add the content-based Manual target and stock 0.1×–20× factor controls, and detect bounded ink for fixed-page providers. Source/format comparison and device behavior remain open. Generic rows, columns, reading order and overlap have separate comparisons. [Content zoom](content-fit.md) · [Zoom factor](manual-zoom-factor.md) |
| `page_scroll`, `page_gap_height` | Exercise continuous mode and the selectable inter-page gap across pages of different sizes. |
| `line_spacing`, `justification`, `font_size`, `font_fine_tune`, `word_spacing`, `text_wrap` | Embedded-text and OCR scan reflow are available in subsets. Scan reflow has saved line spacing, Small/Auto/Large word gaps, Auto/Left/Center/Right/Justify alignment, and a saved 0.20×–2.00× text scale in 0.05× steps. Compare text width, stock spacing behavior, and return to the original word. |
| `contrast`, `white_threshold`, `sw_dithering` | Compare raster changes, text legibility, blank areas and unchanged source geometry. |
| `doc_language`, `forced_ocr`, `writing_direction`, `defect_size`, `detect_indent`, `max_columns` | OCR language packs, recognizing over an existing layer, LTR/RTL and TBRTL writing direction, indentation, and multi-column scans. Reader's current unverified candidate applies LTR/RTL/TBRTL to both embedded-text PDF reflow and OCR scan word-image reflow; broader source comparisons remain open. |
| `saturation`, `hw_dithering` | Model-dependent. The Oasis display is grayscale. Hardware waveform effects need physical evidence. |
| `page_opt`, `background_cleanup`, `quality`, `nightmode_document` | Compare scan cleanup, quality levels, page optimization and document-only inversion with repeatable images. |

## Menu navi

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `autoturn`, `book_map`, `bookmark_browsing_mode`, `bookmarks`, `go_to`, `go_to_next_location`, `go_to_previous_location`, `hide_nonlinear_flows`, `navi_settings`, `page_browser`, `skim_to`, `table_of_contents`, `toggle_bookmark` | Navigation overlays, bookmark modes, map, skim and location history. Test individual commands and enabled conditions before declaring the group matched. |

## Menu navi_settings

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `bookmarks_settings`, `handmade_hidden_flows`, `handmade_settings`, `handmade_toc`, `page_map`, `toc_alt_toc`, `toc_items_font_size`, `toc_items_per_page`, `toc_items_show_chapter_length`, `toc_items_with_dots`, `toc_ticks_level_ignore` | Contents hierarchy, per-page display options, generated and hand-built navigation, reference page maps and bookmark preferences. Test individual commands and enabled conditions before declaring the group matched. |

## Menu typeset

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `change_font`, `djvu_render_mode`, `document_settings`, `highlight_options`, `page_overlap`, `panel_zoom_options`, `selection_text`, `set_render_style`, `speed_reading_module_perception_expander`, `start_content_selection`, `style_tweaks`, `switch_zoom_mode`, `typography` | Document-specific typography, zoom, styles, selection, highlighting and panel view. Test individual commands and enabled conditions before declaring the group matched. |

## Menu setting

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `device`, `document`, `frontlight`, `language`, `navigation`, `network`, `night_mode`, `screen`, `status_bar`, `taps_and_gestures` | Reader settings, system settings in Launcher and document-specific preferences have different return paths. Test individual commands and enabled conditions before declaring the group matched. |

## Menu document

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `document_end_action` | End-of-book dialog, automatic or manual reading status, next file, beginning, Library, and confirmed deletion. The same end boundary is checked for paged and continuous reading against original EPUB, AZW3 and PDF files. [Controls and reference tests](document-end.md) |
| `document_auto_save` | Close and sleep saves and the 5, 15, 30 and 60 minute intervals. Checked the timing against installed KOReader and verified original EPUB and PDF positions. [Save reading data](metadata-save.md) |
| `document_metadata_arc`, `document_metadata_location`, `language_support`, `partial_rerendering` | Durable metadata, language settings and rerender behavior. Test individual commands and enabled conditions before declaring the group matched. |

## Menu device

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `autoshutdown`, `autostandby`, `autosuspend`, `charging_led`, `cover_events`, `device_status_alarm`, `external_keyboard`, `file_ext_assoc`, `font_ui_fallbacks`, `ignore_battery_optimizations`, `ignore_open_sleepcover`, `ignore_sleepcover`, `keyboard_layout`, `mass_storage_settings`, `pageturn_power`, `screenshot`, `time`, `units` | Device-conditional controls. Compare Oasis capabilities and Launcher ownership independently. Test individual commands and enabled conditions before declaring the group matched. |

## Menu navigation

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `android_back_button`, `android_haptic_feedback`, `android_volume_keys`, `back_in_filemanager`, `back_in_reader`, `back_to_exit`, `backspace_as_back`, `opening_page_location_stack`, `physical_buttons_setup`, `skim_dialog_position` | Page keys, touch and location-stack behavior on Oasis. Android-only controls remain platform entries. Test individual commands and enabled conditions before declaring the group matched. |

## Menu network

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `network_after_wifi_action`, `network_before_wifi_action`, `network_dismiss_scan`, `network_info`, `network_powersave`, `network_proxy`, `network_restore`, `network_wifi`, `ssh` | Connectivity and SSH are managed by Launcher. Compare opt-in reading network actions offline and online. Test individual commands and enabled conditions before declaring the group matched. |

## Menu screen

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `autodim`, `autowarmth`, `color_rendering`, `coverimage`, `fullscreen`, `screen_dpi`, `screen_eink_opt`, `screen_notification`, `screen_rotation`, `screen_timeout`, `screensaver` | System overlay, display rotation, screen color, e-ink refresh, interruptions and power. Test individual commands and enabled conditions before declaring the group matched. |

## Menu taps_and_gestures

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `follow_links`, `gesture_intervals`, `gesture_manager`, `gesture_overview`, `ignore_hold_corners`, `long_press`, `menu_activate`, `page_turns`, `screen_disable_double_tap`, `scrolling` | Reading gesture assignment, links, page turns, selection and menu activation. Test individual commands and enabled conditions before declaring the group matched. |

## Menu tools

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `calibre`, `cloudstorage`, `exporter`, `more_tools`, `move_to_archive`, `news_downloader`, `profiles`, `progress_sync`, `qrclipboard`, `read_timer`, `statistics`, `text_editor`, `wallabag` | Compare reading tasks only: timed reading, statistics, export, profiles, and optional acquisition/sync. Exclude RSS/news, text-editor, clipboard and unrelated utilities. Test included commands and enabled conditions individually. |

## Menu more_tools

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `auto_frontlight`, `battery_statistics`, `book_shortcuts`, `doc_setting_tweak`, `keep_alive`, `patch_management`, `plugin_management`, `synchronize_time`, `terminal` | Route device controls to Launcher; keep reading-related document tweaks in Reader. Exclude patch management, generic plug-in management and Terminal. These menu entries do not add an extension-host milestone. |

## Menu search

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `bookmark_search`, `dictionary_lookup`, `dictionary_lookup_history`, `find_book_in_calibre_catalog`, `fulltext_search`, `fulltext_search_findall_results`, `search_settings`, `translate_current_page`, `vocabbuilder`, `wikipedia_history`, `wikipedia_lookup` | Per-document text search, dictionary lookup, reference services and result navigation. Test individual commands and enabled conditions before declaring the group matched. |

## Menu search_settings

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `dictionary_settings`, `fulltext_search_settings`, `translation_settings`, `wikipedia_settings` | Per-service languages, dictionary source and text-search preferences. Test individual commands and enabled conditions before declaring the group matched. |

## Menu main

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `book_info`, `book_status`, `bookmark_browser`, `collections`, `exit_menu`, `favorites`, `help`, `history`, `mass_storage_actions`, `open_previous_document`, `ota_update` | Open from history, collections or favorites, view book information and return safely to Launcher. Test individual commands and enabled conditions before declaring the group matched. |

## Menu help

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `about`, `plugins_disable_external`, `quickstart_guide`, `report_bug`, `search_menu`, `system_statistics`, `version` | Discovery, version information and access to help for the applicable reading interfaces. Test individual commands and enabled conditions before declaring the group matched. |

## Menu exit_menu

| Upstream identifiers | Reader behavior and acceptance |
| --- | --- |
| `exit`, `poweroff`, `reboot`, `restart_koreader`, `sleep`, `start_bq` | Visible Reader exit and return. Launcher owns system sleep, power and restart. Test individual commands and enabled conditions before declaring the group matched. |
