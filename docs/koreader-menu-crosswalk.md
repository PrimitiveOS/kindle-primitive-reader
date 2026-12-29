# KOReader reader-menu crosswalk
Written for: the Reader maintainers choosing and verifying parity work.

This maps every entry id in KOReader's `frontend/ui/elements/reader_menu_order.lua` (commit `9192014d8bd82a91dc1012473be0f238dedfdb54`, 275 lines) to what Reader does for it. It covers the menu-structure part of the [coverage audit](koreader-coverage-audit.md) row "Top-level reader menus". Tables follow the sections of that file in file order, and rows follow the order inside each section. Separator lines (`"----"`) are left out. KOReader builds the menu with `MenuSorter`, which skips any id that no module registers, so the second column names the registering file and line. Bare `reader*.lua` names are in `frontend/apps/reader/modules/`; `common_settings_menu_table.lua`, `common_info_menu_table.lua` and `common_exit_menu_table.lua` are in `frontend/ui/elements/`; plug-ins are `<name>.koplugin/main.lua`. Device gates use the Oasis 3 profile in `frontend/device/kindle/device.lua:1056-1068` and the defaults in `frontend/device/generic/device.lua:91-178`: touch, front light, warmth, page keys and a hall sensor; no D-pad, keyboard, mass storage, charging LED, reboot or power-off; always full screen; OTA updates yes. Reader paths are relative to the repository root. The top bar has six groups: Navigation, Appearance, Settings, Tools, Search and Library (`src/app/top_config.rs:28-46`). The bottom bar has the Text and View panels (`src/app/bottom_config.rs:164-181`). The top bar Controls button opens the reading settings screen (`src/app/reading_bars.rs:642-643`). "Found in source" is not a runtime test; the gap ID says what verification is still open. The conventions follow the [dispatcher crosswalk](koreader-dispatcher-crosswalk.md) and the [settings crosswalk](koreader-settings-crosswalk.md).

How to read the dispositions:

- `ported`: Reader has a menu entry with the same effect, found in source at the cited line.
- `partial`: Reader has the behavior but misses a stated part.
- `missing`: in scope, but no counterpart was found. The note says what was searched.
- `launcher`: owned by Primitive Launcher, the Kindle system layer (theme and night mode, front light, Wi-Fi, power, sleep, rotation lock, USB, screensaver, restart).
- `excluded`: out of scope by the plan's direction reset or the [source inventory](koreader-source-inventory.md) (acquisition, sync, cloud, plug-in management, developer utilities, interface-wide settings that are not reading features), or registered by no module at the pinned commit so KOReader shows nothing.
- `n/a-device`: KOReader hides the entry on the Oasis 3. The note names the failing condition.
- `heading`: a tab or a submenu container. Its children have their own rows.

## Where the menus live

The [Reader menu map](reader-interface.md#where-do-i-find-it) gives the current routes. Line numbers in the original inventory refer to the earlier source snapshot. The comparison uses the pinned KOReader tree and [saved Mac reference frames](koreader-sdl-reference.md). The old Oasis captures are unavailable.

| KOReader reference in `frontend/` | Reader decision |
| --- | --- |
| `apps/reader/modules/readermenu.lua` and `ui/elements/reader_menu_order.lua` | Keep the Navigation, typesetting, Settings, Tools and Search groupings. Label typesetting **Appearance**. Put book details, history and collections under **Library**. Keep **Documents**, **Menu search** and **Done** above the tabs. **Exit** stays in the reading footer and Documents. The [Settings sections](screenshots/reader-controls.png) is shared by Documents and the reading controls. |
| [Stock submenus](screenshots/stock-menu-pager-first.png) and [activation](screenshots/stock-menu-activation.png) | A filled circle marks the active tab. [Command cards](screenshots/navigation.png) have a name and icon. An arrow opens a group with a Back row. [menu_tree.rs](../src/app/menu_tree.rs) supplies the paths for menu search. [browser_menu.rs](../src/app/browser_menu.rs) groups those commands under headings by task. |
| `ui/data/creoptions.lua` and `ui/widget/configdialog.lua` | Anchor section tabs above the reading shortcuts. Keep controls above those tabs. Reader separates spacing, supports format-specific **Text**, **View** and **Scan** controls and preserves the chapter ticks and Exit footer. |
| [`ui/data/creoptions.lua:416–454`](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/creoptions.lua#L416-L454) and `apps/reader/modules/readerfont.lua:203–210` | **Text › Type › Font size** combines `font_size` and `font_fine_tune` in [one control](../src/app/font_meter.rs). The eleven [presets](../src/logical_font.rs) are 12, 16, 20, 22 (default), 24, 26, 28, 30, 34, 38 and 44. Tap − or + for a half step or hold for four units. Tap the value for [decimal entry](../src/app/logical_font.rs) from 12 to 255. A half step preserves the fraction of a typed value such as 22.25. |
| Reader gestures and defaults | Swipe the bar for relative half steps. The direction reverses with the Arabic interface. Hold a segment to confirm a new-book default, or hold the label for help. Saved pixel sizes retain their units until a preset or an exact logical value is chosen. [Simulator tests](../src/app/logical_font/tests.rs) cover layout and scaling. Kindle raster comparison remains open. |
| `ui/elements/filemanager_menu_order.lua` | Show recent books, favorites and [inline search](screenshots/reader-library-search.png) in Documents. Group sorting with View, collections with Library and preferences under Settings. |

## Summary

| Disposition | Count |
| --- | --- |
| `ported` | 91 |
| `partial` | 1 |
| `missing` | 0 |
| `launcher` | 23 |
| `excluded` | 23 |
| `n/a-device` | 24 |
| `heading` | 17 |
| Total | 179 |

The one `partial` row is `language` (interface languages need native review). No row is `missing`.

Two differences recur and are not repeated in every row. KOReader greys out an entry that cannot run now (`enabled_func`); Reader usually hides it. KOReader often uses a long press on an entry to set its default (★); Reader keeps defaults in Document defaults and in separate default rows.

## KOMenu:menu_buttons

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `navi` | Navigation tab (`readermenu.lua:28`). | Navigation group (`src/app/top_config.rs:39`, items from `:82`). | `heading` | Rows in the navi table. |
| `typeset` | Typeset tab: how the document looks (`readermenu.lua:31`). | Appearance group (`src/app/top_config.rs:40`, `:53-54`) and the bottom bar Text and View panels. | `heading` | Rows in the typeset table. |
| `setting` | Settings tab (`readermenu.lua:34`). | Settings group (`src/app/top_config.rs:41`, `:55-63`). | `heading` | Rows in the setting table. |
| `tools` | Tools tab (`readermenu.lua:37`). | Tools group (`src/app/top_config.rs:42`, `:799`). | `heading` | Rows in the tools table. |
| `search` | Search tab (`readermenu.lua:40`). | Search group (`src/app/top_config.rs:43`, `:841`). | `heading` | Rows in the search table. |
| `filemanager` | Tab button. Closes the book and opens the file browser at the book's folder (`readermenu.lua:43-51`). | Library › In this folder › Current book folder (`src/app/top_config.rs:927`); Library › Browse Documents (`:904`). | `ported` | No gap row. |
| `main` | Main tab: history, book info, help, exit (`readermenu.lua:53`). | Library group (`src/app/top_config.rs:44`, `:902`). Exit is the top bar Exit button. | `heading` | Rows in the main table. |

## navi

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `table_of_contents` | Opens the table of contents (`readertoc.lua:1186`). | Navigation › Contents (`src/app/top_config.rs:85`, `:88`). | `ported` | No gap row. |
| `bookmarks` | Opens the bookmark list (`readerbookmark.lua:75`). | Navigation › Bookmarks (`src/app/top_config.rs:105`). | `ported` | No gap row. |
| `toggle_bookmark` | Adds or removes a bookmark on this page. Registered only on non-touch devices (`readerbookmark.lua:81-90`). | Navigation › Add bookmark / Remove bookmark (`src/app/top_config.rs:107-114`). | `n/a-device` | Oasis 3 is a touch device. Reader offers the row anyway. |
| `bookmark_browsing_mode` | Turns bookmark flipping on or off. Fixed-page documents only (`readerbookmark.lua:91-102`). | Navigation > Bookmark browsing, an On/Off row (`navigation_items`, `src/app/top_config.rs`; `Action::ToggleBookmarkFlipping`), plus the gesture binding. | `ported` | P-4. Added 2026-12-17. |
| `navi_settings` | Settings submenu for contents and bookmarks (`readertoc.lua:1195`). | Navigation › Chapters › Contents settings (`src/app/top_config.rs:106`) and Chapter navigation (`:125`). | `heading` | Rows in the navi_settings table. |
| `hide_nonlinear_flows` | Hides non-linear EPUB fragments. Shown only when the book has them; enabled in single-page mode without custom hidden flows; hold sets the default (`readerrolling.lua:418-443`). | Navigation › Navigation options › Hide non-linear fragments and Default for non-linear fragments (`src/app/top_config.rs:187-209`). | `ported` | No gap row. Reader hides the rows instead of greying them. |
| `book_map` | Opens the book map (`readerthumbnail.lua:72`). | Navigation › Book map and Navigation options › Book map overview (`src/app/top_config.rs:118-120`). | `ported` | P-5. |
| `page_browser` | Opens the page browser (`readerthumbnail.lua:85`). | Navigation › Page browser (`src/app/top_config.rs:122`). | `ported` | P-6, P-8. |
| `go_to` | Opens the Go to page dialog (`readergoto.lua:19`). | Navigation › Go to page (`src/app/top_config.rs:115`). | `ported` | No gap row. See [go to page](go-to-page.md). |
| `skim_to` | Opens the skim dialog (`readergoto.lua:25`). | Navigation › Skim (`src/app/top_config.rs:124`). | `ported` | P-7. |
| `autoturn` | Sets timed page turns (`autoturn.koplugin/main.lua:127`). | Navigation › Auto turn (`src/app/top_config.rs:129-134`). | `ported` | No gap row. See [auto turn](auto-turn-parity.md). |
| `go_to_previous_location` | Goes back in the location stack; disabled when empty (`readerlink.lua:472`). | Navigation › Back & forward › Previous location (`src/app/top_config.rs:268-270`). | `ported` | No gap row. Hidden when the stack is empty. Reader adds Location history (`:274-278`). |
| `go_to_next_location` | Goes forward in the location stack (`readerlink.lua:487`). | Navigation › Back & forward › Next location (`src/app/top_config.rs:271-273`). | `ported` | No gap row. Hidden when empty. |

## navi_settings

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `toc_ticks_level_ignore` | Chooses which contents levels give chapter ticks in the footer and skim progress bars (`readertoc.lua:1280`). | Navigation › Chapters › Chapter navigation: Contents level rows and Progress markers (`src/app/top_config.rs:125`; `src/app/chapter_navigation.rs:133`, `:157`, `:162`). | `ported` | No gap row. Reader also applies the levels to chapter jumps. |
| `toc_items_per_page` | Sets contents rows per page (`readertoc.lua:1345`). | Navigation › Chapters › Contents settings › Rows per page (`src/app/contents_density.rs:7`; `src/app/list_density.rs:286-291`). | `ported` | No gap row. |
| `toc_items_font_size` | Sets the contents font size (`readertoc.lua:1368`). | Contents settings › Entry font size (`src/app/list_density.rs:294-298`). | `ported` | No gap row. |
| `toc_items_show_chapter_length` | Shows each chapter's page count (`readertoc.lua:1389`). | Contents settings › Show chapter length (`src/app/contents_view/row_metadata.rs:28`). | `ported` | N-8 (unavailable lengths). |
| `toc_items_with_dots` | Dot leaders between title and page (`readertoc.lua:1400`). | Contents settings › Dot leaders (`src/app/contents_view/row_metadata.rs:36`). | `ported` | No gap row. |
| `toc_alt_toc` | Switches to a contents list built from headings (`readertoc.lua:1201`). | Contents settings › Alternative table of contents (`src/app/alternative_contents.rs:28`). | `ported` | S-1, N-8. |
| `handmade_toc` | Turns the custom table of contents on or off (`readerhandmade.lua:130`). | Contents › Custom contents (`src/app/contents_view.rs:236-240`) › Use custom contents / Use publisher contents (`src/app/custom_contents.rs:129-135`). | `ported` | No gap row. |
| `handmade_hidden_flows` | Turns custom hidden flows on or off (`readerhandmade.lua:137`). | Navigation › Navigation options › Custom hidden flows (`src/app/top_config.rs:121`), whose first row toggles them (`src/app/hidden_flows.rs:67-70`). | `ported` | No gap row. |
| `handmade_settings` | Custom layout features: about texts, edit mode, add multiple chapter start pages, clear the custom contents, clear inactive or all hidden-flow marks, custom page numbers (`readerhandmade.lua:152-330`). | Custom contents: Edit mode, Add current location, Add from bookmark, Edit chapters (`src/app/custom_contents.rs:110-139`). Hidden flows: Clear inactive markers, Clear all markers (`src/app/hidden_flows.rs:90`, `:102`). | `ported` | Clear custom contents added 2026-12-17 (two taps, `CustomAction::Clear`). KOReader's "Add multiple chapter start page numbers" is commented out as not yet implemented (`readerhandmade.lua:186-190`), so KOReader never shows it. |
| `page_map` | Reference page numbers: use them, show in margin, use in footer; stable character pages (`readerpagemap.lua:416`). | Navigation › Navigation options › Page numbering, Stable page number list, … pages in footer, … pages in margin (`src/app/top_config.rs:211-263`). | `ported` | N-3 (closed). |
| `bookmarks_settings` | Bookmark list settings: sort, max lines, font size and more (`readerbookmark.lua:104`). | Settings › Marks › Bookmarks and notes (`src/app/top_config.rs:467-475`; screen at `src/app.rs:4580`). | `ported` | No gap row. Lives under Settings, not Navigation. |

## typeset

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `document_settings` | Reset this book's settings to the defaults, or save them as the defaults, each after a confirmation (`readermenu.lua:181-218`). | Settings › Books › Document defaults (`src/app/top_config.rs:493`) › Save current, Reset book, Clear defaults (`src/app/default_settings.rs:350`). | `ported` | B-9 (folder templates). |
| `set_render_style` | Picks the base style sheet; hold sets the default (`readertypeset.lua:452`). | Text › Rendering › Base stylesheet (hold for default) and Obsolete sheets (`src/app/bottom_config.rs:818`, `:846`). | `ported` | S-12 (visual comparison open). |
| `style_tweaks` | Opens style tweaks (`readerstyletweak.lua:723`). | Appearance › Style tweaks (`src/app/top_config.rs:553`); Text › Style › Style tweaks (`src/app/bottom_config.rs:814`). | `ported` | S-1 to S-19. |
| `change_font` | Font list and font settings (`readerfont.lua:342`). | Appearance › Reading font (`src/app/top_config.rs:351-354`). | `ported` | F-1 to F-5. |
| `typography` | Typography rules: language, hyphenation and line breaking (`readertypography.lua:573`). | Appearance › Typography rules (`src/app/top_config.rs:360-363`). | `ported` | F-7 (line-breaking cases open). |
| `switch_zoom_mode` | Nothing. No module registers this id at the pinned commit (whole tree searched), so `MenuSorter` skips it. | None. | `excluded` | Hidden by KOReader itself. |
| `page_overlap` | Page overlap on or off, number of lines, marker style; only where overlap is allowed (`ui/elements/page_overlap.lua`; `readermenu.lua:267`). | Text › Layout › Page overlap, Repeated lines, Overlap marker, in scroll mode (`src/app/bottom_config.rs:523`, `:555`). | `ported` | No gap row. See [scroll page overlap](scroll-page-overlap.md). |
| `speed_reading_module_perception_expander` | Perception expander guide lines (`perceptionexpander.koplugin/main.lua:158`). | Appearance › Reading guides (`src/app/top_config.rs:359`; `src/app/reading_guides.rs:428`). | `ported` | No gap row. See [reading guides](reading-guides.md). |
| `highlight_options` | Highlights submenu: style, color, gray and selection opacity, selection color, line height, note marker, apply to all, write into PDF (`readerhighlight.lua:397-735`). | Settings › Marks › Highlight style (`src/app/top_config.rs:59`) opens the style screen: opacity and line height (`src/app/saved_highlight_popup.rs:32-37`), note marker (`:702`), selection color (`:996`), Apply to all highlights (`:1016`). PDF write-back (`src/app.rs:5568`). | `ported` | H-5, H-6. |
| `selection_text` | Key-driven text selection (`readerkeyselection.lua:311`). | None. | `n/a-device` | Needs a D-pad (`hasDPad` is no). |
| `panel_zoom_options` | Panel zoom for comics, with text fallback (`readerhighlight.lua:735`). | Controls › Panel zoom options, for comics and fixed pages with text (`src/app.rs:5332-5340`). | `ported` | H-4 (comparison open). |
| `djvu_render_mode` | DjVu render mode. DjVu only (`readermenu.lua:283-288`). | View › Layout › DjVu render mode (`src/app/bottom_config.rs:1341-1348`). | `ported` | X-6. |
| `start_content_selection` | Starts key-driven selection (`readerkeyselection.lua:216`). | None. | `n/a-device` | Needs a D-pad. |

## setting

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `frontlight` | Opens the front-light dialog (`common_settings_menu_table.lua:33`). | Use system Quick Settings for front light and warmth. [Reader](../src/app/quick_display.rs) can show the current values in the footer. Old light bindings load as inactive actions. | `launcher` | Q-1. |
| `night_mode` | Inverts the whole screen (`common_settings_menu_table.lua:266`). | Launcher theme. Reader shows Night pages only when not under the Launcher (`src/app/top_config.rs:565-581`). | `launcher` | No gap row. |
| `network` | Network submenu (`common_settings_menu_table.lua:273`). | None in Reader. | `heading` | Rows in the network table. |
| `screen` | Screen submenu (`common_settings_menu_table.lua:278`). | Spread over Settings (refresh rows) and the Launcher. | `heading` | Rows in the screen table. |
| `taps_and_gestures` | Taps and gestures submenu (`common_settings_menu_table.lua:287`). | Settings › Reading › Reading gestures, Page turns, Links, Long-press on text, Menu activation. | `heading` | Rows in the taps_and_gestures table. |
| `navigation` | Navigation submenu (`common_settings_menu_table.lua:396`). | Settings › Reading › Navigation settings (`src/app/top_config.rs:502-508`). | `heading` | Rows in the navigation table. |
| `document` | Document submenu (`common_settings_menu_table.lua:573`). | Settings rows listed in the document table. | `heading` | Rows in the document table. |
| `language` | Interface language list (`common_settings_menu_table.lua:803`). | Settings › General › Interface language (`src/app/top_config.rs:450-461`). | `partial` | No gap row. Reader has English and five partial catalogues; most KOReader languages are absent. See [interface language](interface-language.md). All six interface languages translate every fixed string (audit 2026-12-18: 0 fallbacks; Catalan, Arabic, Spanish and Japanese pending native review); KOReader offers more languages than Reader's six, and dynamic text remains. |
| `device` | Device submenu (`common_settings_menu_table.lua:805`). | None as a group. | `heading` | Rows in the device table. |
| `status_bar` | Status bar (footer) settings (`readerfooter.lua:1081`). | Settings › Display › Reading status bar (`src/app/quick_display.rs:298`), which opens the status bar settings screen. | `ported` | I-1 (default items differ on purpose). |

## document

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `document_metadata_location` | Where book sidecars live: book folder, settings folder or by hash (`common_settings_menu_table.lua:623`). | Settings › Books › Book metadata location (`src/app/top_config.rs:547`; `src/app/live_metadata.rs:48`). | `ported` | No gap row. See [book metadata location](book-metadata-location.md). |
| `document_auto_save` | How often reading data is saved (`common_settings_menu_table.lua:664`). | Settings › Books › Save reading data (`src/app/top_config.rs:542-546`). | `ported` | No gap row. See [metadata save](metadata-save.md). |
| `document_metadata_arc` | Book metadata archive: about, location and actions (`common_settings_menu_table.lua:700`). | Settings › Books › Book metadata archive (`src/app/top_config.rs:548`; `src/app/metadata_archive.rs:145`). | `ported` | No gap row. |
| `document_end_action` | What happens at the end of a book: pop-up, status, next file, delete, beginning, file browser, mark finished (`common_settings_menu_table.lua:765`). | Settings › Books › At the end of a book (`src/app/top_config.rs:537-541`). | `ported` | No gap row. See [document end](document-end.md). |
| `language_support` | Language support plug-ins and their settings; Japanese has a text scan length (`languagesupport.lua:283`; `japanese.koplugin/main.lua:205-242`). | No group. The scan length is Dictionaries › CJK selection look-ahead (`src/app/dictionary_sources.rs:367-369`); Japanese word forms are built in and the text conversions are under Dictionaries. | `ported` | L-4. Japanese deinflection matches KOReader's deinflector on its whole rule table (2026-12-18, `src/dictionary/word_forms/koreader_comparison_tests.rs`). A plug-in switch list does not apply (no plug-in layer). |
| `partial_rerendering` | Turns partial (chapter-first) renderings on or off (`readerrolling.lua:445`). | No menu switch. Chapter-first rendering is always on in source. | `ported` | Decided 2026-12-17: no switch. KOReader's partial rerendering defaults to on; Reader always renders chapter-first, which is that default (N-7). |

## device

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `keyboard_layout` | On-screen keyboard layouts and options (`common_settings_menu_table.lua:809`). | None. The keyboard comes from the shared app kit. | `excluded` | Interface-wide, not a reading feature. |
| `external_keyboard` | USB keyboard support; shown on Kindle (`externalkeyboard.koplugin/main.lua:102`, `:183`). | None. | `launcher` | USB belongs to the Launcher. |
| `font_ui_fallbacks` | Fallback fonts for the interface (`common_settings_menu_table.lua:814`). | None for the interface. Reading fallback fonts are F-1 and F-3. | `excluded` | Interface-wide, not a reading feature. |
| `time` | 12-hour clock, duration format, set date and time (`common_settings_menu_table.lua:76`). | 12-hour clock in the status bar settings (`src/app/reading_footer.rs:2437-2443`); Settings › General › Duration format (`src/app/top_config.rs:462-466`). | `ported` | B-13. Setting the date belongs to the Launcher. |
| `units` | Dimension units: mm, inches or pixels, optionally with pixels (`common_settings_menu_table.lua:816`). | None found. | `excluded` | Decided 2026-12-17: KOReader's choice of display units (pt, mm and so on) for its number dialogs; Reader shows its own units (px, inches). Not a reading behaviour. |
| `device_status_alarm` | Low-battery and high-memory alerts (`readerdevicestatus.lua:123`). | Settings › General › High memory warning (`src/app/top_config.rs:510-522`). | `ported` | B-6. The battery half belongs to the Launcher. |
| `charging_led` | Power LED while charging. | None. | `n/a-device` | `canToggleChargingLED` is no (`generic/device.lua:129`). |
| `autostandby` | Automatic standby (`autostandby.koplugin/main.lua:60`; `autosuspend.koplugin/main.lua:593`). | None. | `n/a-device` | PocketBook only, or `canStandby`, which Kindle lacks. |
| `autosuspend` | Sleep after inactivity (`autosuspend.koplugin/main.lua:528`). | None. | `launcher` | Sleep belongs to the Launcher. |
| `autoshutdown` | Power off after long sleep (`autosuspend.koplugin/main.lua:554`). | None. | `n/a-device` | `canPowerOff` is no (`generic/device.lua:141`). |
| `pageturn_power` | Wake on page-turn key. | None. | `n/a-device` | Kobo with MTK only (`common_settings_menu_table.lua:217-243`). |
| `ignore_sleepcover` | Ignore all sleep-cover events. | None. | `n/a-device` | Kobo only (`common_settings_menu_table.lua:217-219`). |
| `ignore_open_sleepcover` | Ignore cover wake-up events. | None. | `n/a-device` | Kobo only (`common_settings_menu_table.lua:230`). |
| `cover_events` | Turns the hall-effect sensor off (`common_settings_menu_table.lua:256`). | None. | `launcher` | Cover and sleep handling belong to the Launcher. |
| `ignore_battery_optimizations` | Android battery optimizations (`common_settings_menu_table.lua:379`). | None. | `n/a-device` | Android only. |
| `mass_storage_settings` | USB mass storage settings (`common_settings_menu_table.lua:45`). | None. | `n/a-device` | `canToggleMassStorage` is no (`generic/device.lua:128`). |
| `file_ext_assoc` | Associates file extensions with KOReader (`common_settings_menu_table.lua:69`). | None. | `n/a-device` | `canAssociateFileExtensions` is no (`generic/device.lua:142`). |
| `screenshot` | Screenshot folder and options (`common_settings_menu_table.lua:842`). | None. | `excluded` | Unrelated utility, as in the dispatcher crosswalk. |

## navigation

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `back_to_exit` | What Back does with nothing left to go back to: prompt, always, disable (`common_settings_menu_table.lua:416`). | Settings › Reading › Navigation settings, exit Back options (`src/app/back_navigation.rs:162-178`). | `ported` | No gap row. See [back navigation](back-navigation.md). |
| `back_in_filemanager` | What Back does in the file browser (`common_settings_menu_table.lua:427`). | Same screen, library Back options (`src/app/back_navigation.rs:162-178`). | `ported` | No gap row. |
| `back_in_reader` | What Back does while reading (`common_settings_menu_table.lua:455`). | Same screen, reading Back options (`src/app/back_navigation.rs:162-178`). | `ported` | No gap row. |
| `backspace_as_back` | Backspace works as Back (`common_settings_menu_table.lua:492`). | None. | `n/a-device` | Needs a keyboard (`hasKeyboard` is no). |
| `physical_buttons_setup` | Physical buttons: invert page-turn buttons; the D-pad and key-repeat rows are gated (`readermenu.lua:281`; `ui/elements/physical_buttons.lua:11-66`). | Settings › Reading › Invert page-turn buttons (`src/app/top_config.rs:525-536`). | `ported` | No gap row. Only the invert row exists on the Oasis 3. |
| `android_volume_keys` | Volume-key page turns (`common_settings_menu_table.lua:357`). | None. | `n/a-device` | Android only. |
| `android_haptic_feedback` | Forced haptic feedback (`common_settings_menu_table.lua:347`). | None. | `n/a-device` | Android only. |
| `android_back_button` | Ignore the back button (`common_settings_menu_table.lua:367`). | None. | `n/a-device` | Android only. |
| `opening_page_location_stack` | Adds the opening page to location history (`common_settings_menu_table.lua:504`). | Navigation settings › Add opening page to location history (`src/app/navigation_preferences.rs:12-18`). | `ported` | No gap row. |
| `skim_dialog_position` | Skim dialog at top, center or bottom (`common_settings_menu_table.lua:519`). | Navigation settings › Skim dialog position (`src/app/navigation_preferences.rs:20-36`). | `ported` | No gap row. |

## network

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `network_wifi` | Wi-Fi on or off (`ui/network/manager.lua:1092`). | None. | `launcher` | Wi-Fi belongs to the Launcher. |
| `network_proxy` | HTTP proxy (`ui/network/manager.lua:1095`). | None. | `launcher` | Network settings belong to the Launcher. |
| `network_powersave` | Turn Wi-Fi off after inactivity (`ui/network/manager.lua:1100`). | None. | `launcher` | Same. |
| `network_restore` | Restore Wi-Fi after resume (`ui/network/manager.lua`). | None. | `launcher` | Same. |
| `network_info` | Shows network information (`ui/network/manager.lua:1096`). | None. | `launcher` | Same. |
| `network_before_wifi_action` | What to do before Wi-Fi turns on (`ui/network/manager.lua`). | None. | `launcher` | Same. |
| `network_after_wifi_action` | What to do after Wi-Fi connects (`ui/network/manager.lua`). | None. | `launcher` | Same. |
| `network_dismiss_scan` | Dismiss the Wi-Fi scan pop-up (`ui/network/manager.lua`). | None. | `launcher` | Same. |
| `ssh` | SSH server (`SSH.koplugin/main.lua:247`). | None. | `excluded` | Shell utilities are excluded (source inventory). |

## screen

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `screensaver` | Sleep screen settings (`readermenu.lua:290`). | None. | `launcher` | Screensaver belongs to the Launcher. |
| `coverimage` | Writes the book cover as the sleep image (`coverimage.koplugin/main.lua:748`). | None. | `n/a-device` | Android, emulator, reMarkable and PocketBook only (`coverimage.koplugin/main.lua:9-10`). |
| `autodim` | Dims the front light after inactivity (`autodim.koplugin/main.lua:51`). | None. | `launcher` | Front light belongs to the Launcher. |
| `screen_rotation` | Rotation: ignore accelerometer, lock auto rotation, keep rotation across views, image viewer rotation (`common_settings_menu_table.lua:281`). | Reader has per-book orientation and Keep orientation in the bottom bar (`src/app/bottom_config.rs:219`, `:245`). | `launcher` | Rotation lock and the accelerometer belong to the Launcher. The settings crosswalk covers `rotation_mode`. |
| `screen_dpi` | Interface DPI scaling (`common_settings_menu_table.lua:282`). | None. Reader has Reading toolbar size (`src/app/top_config.rs:583-594`). | `excluded` | Interface-wide, not a reading feature. Content DPI is in the settings crosswalk. |
| `screen_eink_opt` | E-ink: full refresh rate and night rate, flash on chapters and pictures, smaller panning rate, avoid black flashes in the UI, sleep-screen flashes (`ui/elements/screen_eink_opt_menu_table.lua:8-72`; `refresh_menu_table.lua`). | Settings › Display › Screen refresh › Full screen refresh, Night full screen refresh, Refresh on chapter boundaries, Refresh on pictures, custom intervals (`src/app/top_config.rs:595-704`). | `ported` | N-4. Decided 2026-12-17: "Use smaller panning rate" (KOReader default on for e-ink, `device.lua:275-279`; 2 to 5 updates per second in scroll bars and pop-up hold pans) maps to Reader's selection refresh rate (G-6, `selection_refresh_rate_hz`), which paces hold-pan redraws; Reader's lists page instead of drag-scrolling. "Avoid mandatory black flashes in UI" (`uimanager.lua:1141-1152`) is Reader's fixed behaviour: pop-ups and menus never flash, only the theme switch does (PrimitiveOS design), so no switch. |
| `autowarmth` | Changes warmth by time of day (`autowarmth.koplugin/main.lua:574`). | None. | `launcher` | Front light and warmth belong to the Launcher. |
| `color_rendering` | Color rendering (`common_settings_menu_table.lua:314`). | None. | `n/a-device` | Needs a color screen; the Oasis 3 is grayscale. |
| `screen_timeout` | Screen timeout (`common_settings_menu_table.lua:344`). | None. | `n/a-device` | Android only. |
| `fullscreen` | Full screen on or off (`common_settings_menu_table.lua:319`). | None. | `n/a-device` | `isAlwaysFullscreen` is yes (`generic/device.lua:574`). |
| `screen_notification` | Which notifications appear, and past notifications (`common_settings_menu_table.lua:284`). | Settings › General › Notifications (`src/app/top_config.rs:509`; `src/app/reading_notifications.rs:130-138`). | `ported` | No gap row. See [reading notifications](reading-notifications.md). |

## taps_and_gestures

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `gesture_manager` | Assigns actions to gestures (`gestures.koplugin/main.lua:849`). | Settings › Reading › Reading gestures (`src/app/top_config.rs:497-498`). | `ported` | G-3, G-5, G-12. |
| `gesture_overview` | Lists gestures and their actions (`gestures.koplugin/main.lua:914`). | Reading gestures › Gesture overview (`src/app/gestures.rs:3599`). | `ported` | No gap row. |
| `gesture_intervals` | Seven gesture timing settings (`gestures.koplugin/main.lua:650`). | Reading gestures: tap, keyboard tap, text selection refresh, double tap, two-finger tap and swipe intervals (`src/app/gestures.rs:3539-3588`); Long-press on text › Long-press interval (`src/app.rs:4739`). | `ported` | G-6 (comparison open). |
| `ignore_hold_corners` | Ignores long presses on corners (`common_settings_menu_table.lua:290`). | Reading gestures › Ignore long-press on corners (`src/app/gestures.rs:3606-3612`). | `ported` | No gap row. |
| `screen_disable_double_tap` | Turns double tap off so single taps act at once; asks for a restart (`common_settings_menu_table.lua:299-308`). | No switch. Reader waits for a double tap only when one is bound or page flipping is on (`src/app/gestures.rs:3468-3476`). | `ported` | Decided 2026-12-17: no switch. KOReader's setting (default on, `common_settings_menu_table.lua:299-306`) exists to drop the wait for a second tap; Reader waits only when a double-tap gesture is bound, so single taps never wait. |
| `follow_links` | Link tap and return settings (`readerlink.lua:514`). | Settings › Reading › Links (`src/app/top_config.rs:523-524`). | `ported` | No gap row. See [link taps](link-taps.md). |
| `menu_activate` | Open the menus with a tap, a swipe or both (`common_settings_menu_table.lua:309`). | Settings › Reading › Menu activation (`src/app/top_config.rs:657-661`). | `ported` | No gap row. See [menu activation](menu-activation.md). |
| `page_turns` | Tap zones, swipe direction, inversion and page-turn options (`readermenu.lua:277`). | Settings › Reading › Page turns (`src/app/top_config.rs:499-501`). | `ported` | No gap row. See [page turn controls](page-turn-controls.md). |
| `scrolling` | Continuous-scroll method and options (`readerscrolling.lua:90`). | Reading gestures › Scrolling (`src/app/scrolling.rs:95-100`). | `ported` | No gap row. Only in continuous view. |
| `long_press` | Long-press on text: dictionary on one word, highlight action and more (`readerhighlight.lua:742`). | Settings › Marks › Long-press on text (`src/app/top_config.rs:481-492`; screen at `src/app.rs:4709`). | `ported` | No gap row. See [long press](long-press-behavior.md). |

## tools

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `read_timer` | Read timer (`readtimer.koplugin/main.lua:309`). | Tools › Read timer (`src/app/top_config.rs:805`). | `ported` | G-8. |
| `calibre` | Calibre wireless and metadata (`calibre.koplugin/main.lua:80`). | None. | `excluded` | Acquisition and sync are excluded. |
| `exporter` | Export highlights to files or services (`exporter.koplugin/main.lua:428`). | Library › Reading data › Export highlights (`src/app.rs:5393-5397`); Bookmarks › Export annotations (`src/app.rs:6153-6156`). | `ported` | M-2. Online export targets are excluded. |
| `statistics` | Reading statistics (`statistics.koplugin/main.lua:1050`). | Tools › Reading statistics (`src/app/top_config.rs:806-812`). | `ported` | B-2, B-3. Statistics sync is excluded. |
| `progress_sync` | Progress sync server (`kosync.koplugin/main.lua:206`). | None for sync. Tools › Import KOReader position reads a local copy (`src/app/top_config.rs:819-821`). | `excluded` | Sync is excluded. See [progress sync](progress-sync.md). |
| `cloudstorage` | Cloud storage (`cloudstorage.koplugin/main.lua:91`). | None. | `excluded` | Cloud services are excluded. |
| `move_to_archive` | Moves the book to an archive folder (`movetoarchive.koplugin/main.lua:52`). | Library › Move to archive (`src/app/top_config.rs:944-952`). | `ported` | B-12. Shown only when the file can be moved. |
| `wallabag` | Wallabag articles (`wallabag.koplugin/main.lua:205`). | None. | `excluded` | Acquisition is excluded. |
| `news_downloader` | RSS news (`newsdownloader.koplugin/main.lua:173`). | None. | `excluded` | RSS is excluded. |
| `text_editor` | Text editor (`texteditor.koplugin/main.lua:112`). | None. | `excluded` | Excluded utility. |
| `profiles` | Profiles: create, run, auto-run, edit actions (`profiles.koplugin/main.lua:90`). | Appearance › Reading profiles (`src/app/top_config.rs:355-358`; fixed pages `:436-441`). | `ported` | B-10 (comparison open). |
| `qrclipboard` | Shows the clipboard as a QR code (`qrclipboard.koplugin/main.lua:66`). | None. | `excluded` | Excluded utility. |
| `more_tools` | More tools submenu (`common_info_menu_table.lua:19`). | None as a group. | `heading` | Rows in the more_tools table. |

## more_tools

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `auto_frontlight` | Nothing. No module registers this id at the pinned commit (whole tree searched). | None. | `excluded` | Hidden by KOReader itself. Front light belongs to the Launcher anyway. |
| `battery_statistics` | Battery statistics (`batterystat.koplugin/main.lua:284`). | None. | `launcher` | Power belongs to the Launcher. |
| `book_shortcuts` | Shortcuts to chosen books (`bookshortcuts.koplugin/main.lua:104`). | Tools › Book shortcuts (`src/app/top_config.rs:824`; `src/app/book_shortcuts.rs:266`). | `ported` | No gap row. See [book shortcuts](book-shortcuts.md). |
| `synchronize_time` | Sets the clock from the network; root only (`timesync.koplugin/main.lua:9-11`, `:92`). | None. | `launcher` | Time and network belong to the Launcher. |
| `keep_alive` | Keeps the device awake (`keepalive.koplugin/main.lua:73`). | None. | `launcher` | Sleep belongs to the Launcher. |
| `doc_setting_tweak` | Edits a settings table applied to new books (`docsettingtweak.koplugin/main.lua:28`). | Settings › Books › Document defaults saves the open book's settings as a global or folder default (`src/app/top_config.rs:493`; `src/app/default_settings.rs:350`). | `ported` | B-9. Decided 2026-12-17: KOReader's entry is the docsettingtweak plugin, a raw Lua editor for per-folder defaults (`plugins/docsettingtweak.koplugin/main.lua:28-48`). Reader keeps per-folder defaults through its Document defaults screens (`document_defaults.rs`, applied at open); the plan has no plugin or Lua layer, so the raw editor is not ported. |
| `terminal` | Terminal emulator (`terminal.koplugin/main.lua:527`). | None. | `excluded` | Excluded utility. |
| `plugin_management` | Turns plug-ins on or off (`readermenu.lua:297`). | None. | `excluded` | Reader has no plug-in layer. |
| `patch_management` | User patches (`readermenu.lua:301`). | None. | `excluded` | Reader has no plug-in layer. |

## search

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `search_settings` | Search settings submenu (`readerdictionary.lua:252`). | None as a group. | `heading` | Rows in the search_settings table. |
| `dictionary_lookup` | Asks for a word and looks it up (`readerdictionary.lua:255`). | Search › Dictionary lookup (`src/app/top_config.rs:872`). | `ported` | No gap row. |
| `dictionary_lookup_history` | Dictionary history (`readerdictionary.lua:261`). | Search › Recent searches › Dictionary history (`src/app/top_config.rs:883-886`). | `ported` | L-3. |
| `vocabbuilder` | Vocabulary builder (`vocabbuilder.koplugin/main.lua:1964`). | Search › Vocabulary (`src/app/top_config.rs:887`). | `ported` | B-4, B-5. |
| `wikipedia_lookup` | Asks for a topic and looks it up (`readerwikipedia.lua:78`). | Search › Wikipedia (`src/app/top_config.rs:873`). | `ported` | L-5. |
| `wikipedia_history` | Wikipedia history (`readerwikipedia.lua:82`). | Search › Recent searches › Online history (`src/app/top_config.rs:878`). | `ported` | L-8. Reader's list also holds translations. |
| `translate_current_page` | Translates the current page (`readerhighlight.lua:878`). | Search › Translate page (`src/app/top_config.rs:849`). | `ported` | L-9. |
| `find_book_in_calibre_catalog` | Searches the Calibre catalog (`calibre.koplugin/main.lua:117`). | None. | `excluded` | Calibre is excluded. |
| `fulltext_search` | Full-text search in the book (`readersearch.lua:226`). | Bottom bar › Find opens above the page. Arrows and page buttons select matches. Options opens Find all (`src/app/inline_find.rs`). | `ported` | L-10. |
| `fulltext_search_findall_results` | Reopens the last Find all results (`readersearch.lua:232`). | Search › Search results (`src/app/top_config.rs:850-857`). | `ported` | L-10. Shown only when there are matches. |
| `bookmark_search` | Searches bookmarks; enabled when the book has annotations (`readerbookmark.lua:304`). | Search › Find bookmarks (`src/app/top_config.rs:863-868`). | `ported` | No gap row. |

## search_settings

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `dictionary_settings` | Dictionary settings (`readerdictionary.lua:292`). | Search › Lookup settings › Dictionaries (`src/app/top_config.rs:836-839`, `:888`). | `ported` | L-1, L-2. |
| `wikipedia_settings` | Wikipedia settings (`readerwikipedia.lua:137`). | Search › Lookup settings › Wikipedia settings (`src/app/top_config.rs:874-877`). | `ported` | L-5. |
| `translation_settings` | Translation settings (`readerhighlight.lua:877`). | Search › Lookup settings › Translation settings (`src/app/top_config.rs:879-882`). | `ported` | L-9. |
| `fulltext_search_settings` | Full-text search settings (`readersearch.lua:120`). | Search › Search settings (`src/app/top_config.rs:845-848`; screen at `src/app.rs:4407-4434`). | `ported` | L-10. |

## filemanager

The `filemanager` section is empty (`reader_menu_order.lua:228`). The tab button itself is in the KOMenu:menu_buttons table.

## main

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `history` | Reading history (`filemanagerhistory.lua:24`). | Library › Recently read (`src/app/top_config.rs:905`). | `ported` | No gap row. |
| `open_previous_document` | Opens the previous book; disabled when there is none; hold asks first (`readermenu.lua:313-336`). | Library › Open previous document (`src/app/top_config.rs:911-916`). | `ported` | No gap row. Hidden when there is none. The hold confirmation was not checked. |
| `favorites` | Favorites collection (`filemanagercollection.lua:40`). | Library › Favorites (`src/app/top_config.rs:918`). | `ported` | No gap row. |
| `collections` | Collections (`filemanagercollection.lua:46`). | Library › Collections and reading lists (`src/app/top_config.rs:919-922`). | `ported` | No gap row. |
| `bookmark_browser` | Bookmarks across books (`filemanagercollection.lua:52`). | Library › Bookmark browser (`src/app/top_config.rs:906-909`). | `ported` | No gap row. See [bookmark browser](bookmark-browser.md). |
| `book_status` | Book status page: status, rating, review (`readerstatus.lua:19`). | Library › Book details (`src/app/top_config.rs:953`): Mark as … (`src/app.rs:6807-6810`), Rating and review (`src/app.rs:6767`). | `ported` | B-1. |
| `book_info` | Book information (`filemanagerbookinfo.lua:62`). | Library › Book details (`src/app/top_config.rs:953`; screen at `src/app.rs:6637`). | `ported` | B-8. |
| `mass_storage_actions` | Starts USB mass storage (`common_settings_menu_table.lua:51`). | None. | `n/a-device` | `canToggleMassStorage` is no. USB also belongs to the Launcher. |
| `ota_update` | Checks for and installs KOReader updates (`common_info_menu_table.lua:24-26`). | None. | `excluded` | `hasOTAUpdates` is yes on Kindle, but Reader is updated through the PrimitiveOS Store, not from inside the app. |
| `help` | Help submenu (`common_info_menu_table.lua:29`). | None as a group. | `heading` | Rows in the help table. |
| `exit_menu` | Exit submenu (`common_exit_menu_table.lua:8`). | None as a group. | `heading` | Rows in the exit_menu table. |

## help

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `quickstart_guide` | Opens the quickstart guide (`common_info_menu_table.lua:32`). | Settings › first row, the built-in reading guide (`src/app/top_config.rs:449`; `src/app/quickstart.rs:200-202`). | `ported` | No gap row. See [quickstart guide](quickstart-guide.md). |
| `search_menu` | Searches menu entries (`common_info_menu_table.lua:40`). | Top bar › Menu search (`src/app/top_config.rs:870`). | `ported` | No gap row. See [menu search](menu-search.md). |
| `report_bug` | How to report a bug, plus debug logging (`common_info_menu_table.lua:47`). | None. | `excluded` | Developer utility. |
| `plugins_disable_external` | Turns off third-party plug-ins (`common_info_menu_table.lua:107`). | None. | `excluded` | Reader has no plug-in layer. |
| `system_statistics` | System information: uptime, memory, storage (`systemstat.koplugin/main.lua:318`). | None. | `launcher` | System information belongs to the Launcher. |
| `version` | Shows the KOReader version (`common_info_menu_table.lua:118`). | Reader version row at the end of the top Settings list: "PrimitiveOS Reader" and the version (`reading_settings_items`, `src/app/top_config.rs`). | `ported` | Added 2026-12-17. |
| `about` | About dialog (`common_info_menu_table.lua:127`). | None; the version is in Settings (see `version`). | `excluded` | Decided 2026-12-17: KOReader's About dialog is project credits and links, not a reading feature; the installed version is shown in Settings. |

## exit_menu

| KOReader menu id | What it opens or does | Reader counterpart (menu path and file:line) | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `restart_koreader` | Restarts KOReader (`common_exit_menu_table.lua:21`). | None. | `launcher` | Restart belongs to the Launcher. |
| `sleep` | Puts the device to sleep (`common_exit_menu_table.lua:32-38`). | None. | `launcher` | `canSuspend` is yes on Kindle; sleep belongs to the Launcher. |
| `poweroff` | Powers off (`common_exit_menu_table.lua:49-56`). | None. | `n/a-device` | `canPowerOff` is no (`generic/device.lua:141`). |
| `reboot` | Reboots (`common_exit_menu_table.lua:40-47`). | None. | `n/a-device` | `canReboot` is no (`generic/device.lua:140`). |
| `start_bq` | Starts the BQ reader app (`common_settings_menu_table.lua:21-31`). | None. | `n/a-device` | Cervantes only. |
| `exit` | Quits KOReader (`common_exit_menu_table.lua:15`). | Top bar Exit button (`src/app/reading_bars.rs:645`), which runs `Reader::exit` (`src/app.rs:10743`). | `ported` | No gap row. |
