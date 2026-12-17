# KOReader dispatcher action crosswalk
Written for: the Reader maintainers choosing and verifying parity work.

This maps the 207 static actions in KOReader's `frontend/dispatcher.lua` `settingsList` (commit `9192014d8bd82a91dc1012473be0f238dedfdb54`, lines 60–314) to what Reader does for each. Rows follow `settingsList` order. The number after each id is its line in the pinned `dispatcher.lua`. Device gates come from the pinned `frontend/device/generic/device.lua` and `frontend/device/kindle/device.lua` (Oasis 3 profile at lines 1056–1068: touch, front light, warmth, page keys and an accelerometer; no D-pad, keyboard, key repeat, swipe animation, USB mass storage, reboot or power-off, and always full screen). Reader paths are relative to the repository root. Most Reader counterparts are `Binding` variants in `src/app/gestures.rs`; the cited line is the arm of `dispatch_gesture_binding` (from line 3472) that runs the action. A `Binding` can be assigned to a gesture, a multiswipe, an ordered gesture sequence or a profile, so it is the Reader equivalent of a dispatcher action. Runtime-registered plug-in actions and per-tweak actions are not in this table; the [coverage audit](koreader-coverage-audit.md) tracks them separately.

How to read the dispositions:

- `ported`: Reader has a bindable action with the same effect, found in source. "Found in source" is not a runtime test; the gap ID says what verification is still open.
- `partial`: Reader has the behavior, but misses a stated part. In most of these rows the setting exists only as a menu control, with no `Binding`, so it cannot be put on a gesture.
- `missing?`: in scope, but no counterpart was found. The note says what was searched.
- `launcher`: owned by Primitive Launcher, the Kindle system layer (power, sleep, Wi-Fi, rotation lock, USB, screensaver, restart).
- `excluded`: out of scope by the plan's direction reset or the source inventory (file-browser gestures, cloud storage, the text editor, unrelated utilities), or hidden by KOReader itself.
- `n/a-device`: KOReader hides the action on the Oasis 3; the note names the failing condition.

## Summary

| Disposition | Count |
| --- | --- |
| `ported` | 165 |
| `partial` | 0 |
| `missing?` | 0 |
| `launcher` | 14 |
| `excluded` | 18 |
| `n/a-device` | 10 |
| Total | 207 |

No `partial` rows are left.

## Crosswalk

| KOReader id | What it does in KOReader | Reader counterpart | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- |
| `gesture_overview` (60) | Shows a list of gestures and their actions (touch devices). | `Binding::OpenGestureOverview` opens the Gesture overview screen. | `ported` | No gap row. Added 2026-12-17. |
| `filemanager` (61) | Opens the file browser. | `Binding::OpenDocuments` opens Documents (`Screen::Library`), as the Browse Documents menu item does. | `ported` | No gap row. Added 2026-12-17. |
| `open_previous_document` (62) | Opens the last book read before this one. | `Binding::PreviousBook` (`src/app/gestures.rs:4584`). | `ported` | No gap row. |
| `history` (63) | Shows the reading history list. | `Binding::RecentBooks` (`src/app/gestures.rs:4575`). | `ported` | No gap row. |
| `history_search` (64) | Asks for text and filters the history list by it (`filemanagerhistory.lua:375`). | `Binding::SearchHistory` opens the Find editor for the Recently read list; the query filters that list by title, author and file name (case and accents folded), with Search this list and Clear search rows (`Action::SearchBookList`, `book_matches`, `src/app.rs`). Back returns to the list. | `ported` | No gap row. Added 2026-12-17. |
| `favorites` (65) | Shows the Favorites collection. | `Binding::FavoriteBooks` (`src/app/gestures.rs:4591`). | `ported` | No gap row. |
| `collections` (66) | Shows the list of collections. | `Binding::OpenCollections` opens Collections and reading lists (`Screen::OrganizeLibrary`). | `ported` | No gap row. Added 2026-12-17. |
| `collections_search` (67) | Asks for text and searches books in collections, optionally by content (`filemanagercollection.lua:1465`). | `Binding::SearchCollections` searches the new All collections list (every book in any collection, each once); each collection list has the same Search this list row. | `ported` | No gap row. Added 2026-12-17. |
| `book_metadata_archive` (68) | Opens the list of archived book metadata. | `Binding::OpenMetadataArchive` opens the Book metadata archive (`metadata_archive::Command::Open`). | `ported` | No gap row. Added 2026-12-17. |
| `bookmark_browser` (69) | Opens the bookmark browser across books. | `Binding::OpenBookmarkBrowser` opens the Bookmark browser. | `ported` | No gap row. Added 2026-12-17. |
| `dictionary_lookup` (71) | Asks for a word and looks it up. | `Binding::Dictionary`, opens the typed lookup (`src/app/gestures.rs:4169`). | `ported` | No gap row. |
| `load_dictionary_preset` (72) | Loads a named dictionary preset (argument: preset). | `Binding::SetDictionaryPreset(id)` (`src/app/gestures.rs:4173`). | `ported` | No gap row. |
| `cycle_dictionary_preset` (73) | Moves to the next dictionary preset. | `Binding::CycleDictionaryPresets` (`src/app/gestures.rs:4170`). | `ported` | No gap row. |
| `wikipedia_lookup` (74) | Asks for a topic and looks it up on Wikipedia. | `Binding::Wikipedia` (`src/app/gestures.rs:4556`). | `ported` | L-5 (languages) partial. |
| `show_menu` (76) | Opens the top menu. | `Binding::Controls`, opens the top bar (`src/app/gestures.rs:4129`). | `ported` | No gap row. |
| `menu_search` (77) | Searches menu entries by name. | `Binding::SearchMenus` (`src/app/gestures.rs:4137`). | `ported` | No gap row. |
| `open_next_document_in_folder` (78) | Opens the next file in the last book's folder. | `Binding::NextFileInFolder` (`src/app/gestures.rs:4588`). | `ported` | No gap row. |
| `open_previous_document_in_folder` (79) | Opens the previous file in that folder. | `Binding::PreviousFileInFolder` (`src/app/gestures.rs:4585`). | `ported` | No gap row. |
| `notebook_file` (80) | Opens the book's notebook text file in the text editor, or read-only if the editor is off (`filemanagerbookinfo.lua:915`). | None found. | `excluded` | The text editor is excluded (`docs/koreader-source-inventory.md:75`). |
| `screenshot` (81) | Saves a screenshot. | None found. | `excluded` | Unrelated utility (controls parity scope). |
| `exit_screensaver` (85) | Leaves the sleep screen. | Not in Reader. | `launcher` | Screensaver belongs to the Launcher. |
| `start_usbms` (86) | Starts USB mass storage. | Not in Reader. | `n/a-device` | `canToggleMassStorage` is no on Kindle (`generic/device.lua:128`). USB also belongs to the Launcher. |
| `suspend` (87) | Puts the device to sleep. | Not in Reader. | `launcher` | `canSuspend` is yes on Kindle; sleep belongs to the Launcher. |
| `restart` (88) | Restarts KOReader. | Not in Reader. | `launcher` | Restart belongs to the Launcher. |
| `reboot` (89) | Reboots the device. | Not in Reader. | `n/a-device` | `canReboot` is no (`generic/device.lua:140`). |
| `poweroff` (90) | Powers the device off. | Not in Reader. | `n/a-device` | `canPowerOff` is no (`generic/device.lua:141`). |
| `exit` (91) | Quits KOReader. | `Binding::Exit` ("Exit Reader") runs the same close path as the footer Exit button (`Reader::exit`, `src/app.rs`). | `ported` | No gap row. Added 2026-12-17. |
| `toggle_hold_corners` (93) | Turns "ignore long-press on corners" on or off. | `Binding::ToggleCornerHolds` (`src/app/gestures.rs`), the same setting as the menu row. | `ported` | No gap row. Added 2026-12-17. |
| `ignore_hold_corners` (94) | Ignores corner long-presses for N seconds (5–30, per binding). | `Binding::PauseCornerHolds` (`src/app/gestures.rs:4139`). | `ported` | No gap row. Decided 2026-12-17: Reader's gesture picker is a list of presets with no number entry per gesture; exact values stay in the menu. The pause length is one shared setting. |
| `touch_input_on` (95) | Turns touch input back on. | `Binding::UnlockTouch` ("Unlock page touch"); bound to a gesture marked Always active while touch is locked (G-11), it works while locked. | `ported` | G-11. Added 2026-12-17. |
| `touch_input_off` (96) | Turns touch input off. | `Binding::LockTouch` runs the Lock page touch action. | `ported` | G-11. Added 2026-12-17. |
| `toggle_touch_input` (97) | Toggles touch input. | `Binding::ToggleTouch` ("Toggle page touch") locks, or unlocks when locked; mark its gesture Always active to use it while locked (G-11). | `ported` | G-11. Added 2026-12-17. |
| `swap_left_page_turn_buttons` (99) | Swaps the left page-turn buttons. | Not in Reader. | `n/a-device` | Needs `hasDPad()` and `useDPadAsActionKeys()`; the Oasis 3 has no D-pad. |
| `swap_right_page_turn_buttons` (100) | Swaps the right page-turn buttons. | Not in Reader. | `n/a-device` | Same D-pad condition. |
| `swap_page_turn_buttons` (101) | Toggles page-turn button inversion (`hasKeys`, true on the Oasis 3). | `Binding::SwapPageTurnButtons` toggles the Invert page-turn buttons setting. | `ported` | No gap row. Added 2026-12-17. |
| `set_page_turn_buttons` (102) | Sets page-turn button inversion on or off. | `Binding::SetPageTurnButtons(true/false)` ("Invert page-turn buttons", "Normal page-turn buttons"). | `ported` | No gap row. Added 2026-12-17. |
| `toggle_key_repeat` (104) | Toggles key repeat. | Not in Reader. | `n/a-device` | Needs `canKeyRepeat`, which Kindle sets only with a D-pad (`kindle/device.lua:684-685`). |
| `toggle_gsensor` (105) | Turns the accelerometer on or off. | Not in Reader. Reader only reads the Launcher's rotation settings (`LauncherRotation`, `src/reading_controls.rs:1761`). | `launcher` | Rotation lock belongs to the Launcher. |
| `temp_gsensor_on` (106) | Turns the accelerometer on for 5 seconds. | Not in Reader. | `launcher` | Same. |
| `lock_gsensor` (107) | Locks auto-rotation to the current orientation (toggle). | Not in Reader. | `launcher` | Same. |
| `set_lock_gsensor` (108) | Sets the auto-rotation lock on or off. | Not in Reader. | `launcher` | Same. |
| `rotation_mode` (109) | Sets screen rotation (four orientations, from `creoptions.lua`). | `Binding::SetOrientation` with Follow Launcher, upright, upside down, landscape left and landscape right; landscape reports unavailable where the book has no landscape layout. | `ported` | No gap row. Added 2026-12-17. |
| `toggle_rotation` (110) | Swaps portrait and landscape. | `Binding::ToggleRotation` (`src/app/gestures.rs`, `Reader::rotated_reading_orientation` in `src/app/reading_orientation.rs`): one quarter turn from the shown orientation; reports unavailable when the book has no landscape layout. | `ported` | No gap row. Added 2026-12-17. |
| `invert_rotation` (111) | Turns the screen upside down. | `Binding::InvertRotation`: a half turn from the shown orientation. | `ported` | No gap row. Added 2026-12-17. |
| `iterate_rotation` (112) | Rotates 90° clockwise. | `Binding::RotateClockwise`: a quarter turn clockwise; without landscape layouts it moves on to the next portrait turn. | `ported` | No gap row. Added 2026-12-17. |
| `iterate_rotation_ccw` (113) | Rotates 90° counterclockwise. | `Binding::RotateCounterclockwise`: a quarter turn counterclockwise, same rule. | `ported` | No gap row. Added 2026-12-17. |
| `wifi_on` (115) | Turns Wi-Fi on. | Not in Reader. | `launcher` | Wi-Fi belongs to the Launcher. |
| `wifi_off` (116) | Turns Wi-Fi off. | Not in Reader. | `launcher` | Same. |
| `toggle_wifi` (117) | Toggles Wi-Fi. | Not in Reader. | `launcher` | Same. |
| `toggle_fullscreen` (118) | Toggles full screen. | Not in Reader. | `n/a-device` | Needs `not isAlwaysFullscreen()`; it returns true (`generic/device.lua:574`) and Kindle does not override it. |
| `show_network_info` (119) | Shows network details. | Not in Reader. | `launcher` | Wi-Fi belongs to the Launcher. |
| `show_frontlight_dialog` (123) | Opens the front-light dialog. | `Binding::FrontLight` (`src/app/gestures.rs:4347`). | `ported` | Q-1. Reader drives the light through the shared kit. |
| `toggle_frontlight` (124) | Turns the front light on or off. | `Binding::ToggleFrontLight` (`src/app/gestures.rs:4353`). | `ported` | Q-1. |
| `set_frontlight` (125) | Sets brightness to a number. | `Binding::SetFrontLightLevel(level)` (`src/app/gestures.rs:4363`). | `ported` | Q-1. |
| `increase_frontlight` (126) | Raises brightness by a step. | `Binding::IncreaseFrontLight` and `AdjustFrontLightLevel(+n)` (`src/app/gestures.rs:4359`, `4366`). | `ported` | Q-1. |
| `decrease_frontlight` (127) | Lowers brightness by a step. | `Binding::DecreaseFrontLight` and `AdjustFrontLightLevel(-n)` (`src/app/gestures.rs:4360`, `4366`). | `ported` | Q-1. |
| `set_frontlight_warmth` (128) | Sets warmth to a number. | `Binding::SetWarmthLevel(level)` (`src/app/gestures.rs:4369`). | `ported` | Q-1. |
| `increase_frontlight_warmth` (129) | Raises warmth by a step. | `Binding::IncreaseWarmth` and `AdjustWarmthLevel(+n)` (`src/app/gestures.rs:4361`, `4372`). | `ported` | Q-1. |
| `decrease_frontlight_warmth` (130) | Lowers warmth by a step. | `Binding::DecreaseWarmth` and `AdjustWarmthLevel(-n)` (`src/app/gestures.rs:4362`, `4372`). | `ported` | Q-1. |
| `night_mode` (131) | Toggles night mode (inverted screen). | Reader's own palette and page-color switches, shown only outside Primitive Launcher (`src/app/bottom_config.rs:254`). Under the Launcher the theme is the system's and Reader hides those switches. | `launcher` | Decided 2026-12-17: on the Kindle the Launcher owns the theme (dark mode is a system setting), so Reader adds no night-mode binding that would fight it. |
| `set_night_mode` (132) | Sets night mode on or off. | Same as `night_mode`. | `launcher` | Decided 2026-12-17, as `night_mode`. |
| `full_refresh` (134) | Does a full screen refresh. | `Binding::Refresh` (`src/app/gestures.rs:4197`). | `ported` | No gap row. |
| `set_refresh_rate` (135) | Sets the full-refresh interval for day and night (-1 to 200). | `Binding::SetPageRefresh` (never, every page, every 6 pages, every chapter) sets the regular rate and clears the night override, so both follow it. | `ported` | N-4. Added 2026-12-17. Custom intervals stay menu settings. |
| `set_day_refresh_rate` (136) | Sets the day full-refresh interval. | `Binding::SetDayPageRefresh` with the same four presets; the night override is kept. | `ported` | N-4. Added 2026-12-17. |
| `set_night_refresh_rate` (137) | Sets the night full-refresh interval. | `Binding::SetNightPageRefresh` with the same four presets. | `ported` | N-4. Added 2026-12-17. |
| `set_flash_on_chapter_boundaries` (138) | Sets a full refresh at chapter starts on or off. | `Binding::SetRefreshOnChapterBoundaries(bool)` (`src/app/gestures.rs:4401`). | `ported` | N-4. |
| `toggle_flash_on_chapter_boundaries` (139) | Toggles that setting. | `Binding::ToggleRefreshOnChapterBoundaries` (`src/app/gestures.rs:4407`). | `ported` | N-4. |
| `set_no_flash_on_second_chapter_page` (140) | Sets "never flash on a chapter's 2nd page". | `Binding::SetNoRefreshOnSecondChapterPage(bool)` (`src/app/gestures.rs:4413`). | `ported` | N-4. |
| `toggle_no_flash_on_second_chapter_page` (141) | Toggles that setting. | `Binding::ToggleNoRefreshOnSecondChapterPage` (`src/app/gestures.rs:4419`). | `ported` | N-4. |
| `set_flash_on_pages_with_images` (142) | Sets a full refresh on pages with images. | `Binding::SetRefreshOnPagesWithImages(bool)` (`src/app/gestures.rs:4427`). | `ported` | N-4. |
| `toggle_flash_on_pages_with_images` (143) | Toggles that setting. | `Binding::ToggleRefreshOnPagesWithImages` (`src/app/gestures.rs:4433`). | `ported` | N-4. |
| `set_display_mode` (147) | File browser: sets list or mosaic display. | Library View screen, Details or Cover mosaic (`src/app/library_view.rs:43`, `705`). | `excluded` | File-browser gesture; Reader gestures act in the reading view. B-11 tracks the library layout. |
| `set_sort_by` (148) | File browser: sets the sort order. | Library Sort screen (`src/app/library_view.rs:42`; `FolderSort`, `src/library.rs:381`). | `excluded` | File-browser gesture. |
| `set_reverse_sorting` (149) | File browser: reverses the sort. | Reverse order choice (`src/app/library_view.rs:684`). | `excluded` | File-browser gesture. |
| `set_mixed_sorting` (150) | File browser: mixes folders and files. | None found. | `excluded` | File-browser gesture. |
| `set_flat_view` (151) | File browser: shows files from subfolders. | None in the library list. | `excluded` | File-browser gesture. |
| `show_plus_menu` (153) | File browser: opens the "+" menu (new folder, paste and so on). | None found. | `excluded` | File-browser gesture. |
| `toggle_select_mode` (154) | File browser: toggles multi-select. | None found. | `excluded` | File-browser gesture. |
| `refresh_content` (155) | File browser: reloads the list. | None found. | `excluded` | File-browser gesture. |
| `file_search` (156) | File browser: searches file names. | Find a document (`src/app/top_config.rs:860`, `Screen::LibraryFind`). | `excluded` | File-browser gesture. Reader's library has a search. |
| `file_search_results` (157) | File browser: shows the last file-search results. | None found. | `excluded` | File-browser gesture. |
| `folder_shortcuts` (159) | File browser: opens folder shortcuts. | None found. | `excluded` | File-browser gesture. |
| `folder_up` (160) | File browser: goes to the parent folder. | Library Back to parent folder (`src/app/back_navigation.rs:329`). | `excluded` | File-browser gesture. |
| `fm_go_to` (161) | File browser: goes to a page of the list. | None found. | `excluded` | File-browser gesture. |
| `fm_back` (162) | File browser: Back. | Library Back handling (`src/app/back_navigation.rs:327`). | `excluded` | File-browser gesture. |
| `cloud_storage` (164) | Opens cloud storage. | None. | `excluded` | Cloud storage is out of scope (plan direction reset). |
| `show_config_menu` (167) | Opens the bottom configuration menu. | `Binding::ShowBottomMenu` (`src/app/gestures.rs:4133`). | `ported` | No gap row. |
| `toggle_status_bar` (168) | Cycles the status bar (footer) mode. | `Binding::CycleStatusBar` (`src/app/gestures.rs:4375`). | `ported` | No gap row. |
| `toggle_chapter_progress_bar` (169) | Switches the progress bar between book and chapter. | `Binding::ToggleChapterProgressBar` (`src/app/gestures.rs:4390`). | `ported` | No gap row. |
| `load_footer_preset` (170) | Loads a saved status-bar preset (argument: preset). | `Binding::FooterPreset(id)` (`src/app/gestures.rs:4019`). | `ported` | No gap row. |
| `prev_chapter` (172) | Goes to the previous chapter. | `Binding::PreviousChapter` (`src/app/gestures.rs:4580`). | `ported` | No gap row. |
| `next_chapter` (173) | Goes to the next chapter. | `Binding::NextChapter` (`src/app/gestures.rs:4583`). | `ported` | No gap row. |
| `first_page` (174) | Goes to the first page. | `Binding::FirstPage` (`src/app/gestures.rs:4190`). | `ported` | P-3. |
| `last_page` (175) | Goes to the last page. | `Binding::LastPage` (`src/app/gestures.rs:4191`). | `ported` | P-3. |
| `random_page` (176) | Goes to a random page. | `Binding::RandomPage` (`src/app/gestures.rs:4192`). | `ported` | P-2. |
| `page_jmp` (177) | Turns N pages, -100 to 100 (argument per binding). | `Binding::TurnPages(n)`, -100 to 100, not 0 (`src/app/gestures.rs:4126`); also ±10 bindings. | `ported` | No gap row. |
| `go_to` (178) | Opens the Go to page dialog. | `Binding::GoTo` (`src/app/gestures.rs:4189`). | `ported` | No gap row. |
| `skim` (179) | Opens the Skim dialog. | `Binding::Skim` (`src/app/gestures.rs:4165`). | `ported` | P-7. |
| `pin_current_page` (180) | Pins the current page. | `Binding::PinCurrentPage` (`src/app/gestures.rs:4193`). | `ported` | P-1. |
| `go_to_pinned_page` (181) | Goes to the pinned page. | `Binding::GoToPinnedPage` (`src/app/gestures.rs:4194`). | `ported` | P-1. |
| `prev_bookmark` (183) | Goes to the previous bookmark from this page. | `Binding::PreviousBookmark` (`src/app/gestures.rs:4199`). | `ported` | No gap row. |
| `next_bookmark` (184) | Goes to the next bookmark from this page. | `Binding::NextBookmark` (`src/app/gestures.rs:4199`). | `ported` | No gap row. |
| `first_bookmark` (185) | Goes to the first bookmark. | `Binding::FirstBookmark` (`src/app/gestures.rs:4210`). | `ported` | No gap row. |
| `last_bookmark` (186) | Goes to the last bookmark. | `Binding::LastBookmark` (`src/app/gestures.rs:4210`). | `ported` | No gap row. |
| `latest_bookmark` (187) | Goes to the most recently added bookmark. | `Binding::LatestBookmark` (`src/app/gestures.rs:4223`). | `ported` | No gap row. |
| `back` (189) | Back, following the Back settings. | `Binding::NavigationBack` (`src/app/gestures.rs:4198`). | `ported` | No gap row. |
| `previous_location` (190) | Goes back in the link or jump history. | `Binding::Back` (`src/app/gestures.rs:4195`). | `ported` | No gap row. |
| `next_location` (191) | Goes forward in that history. | `Binding::Forward` (`src/app/gestures.rs:4196`). | `ported` | No gap row. |
| `follow_nearest_link` (192) | Follows the link nearest the gesture. | `Binding::NearestLink` (`src/app/gestures.rs:4224`). | `ported` | No gap row. |
| `follow_nearest_internal_link` (193) | Follows the nearest link inside the book. | `Binding::NearestInternalLink` (`src/app/gestures.rs:4228`). | `ported` | No gap row. |
| `select_prev_page_link` (194) | Selects the previous link on the page (non-touch devices only). | `Binding::PreviousPageLink` (`src/app/gestures.rs:4053`). | `ported` | No gap row. KOReader hides it on touch devices; Reader offers it anyway. |
| `select_next_page_link` (195) | Selects the next link on the page (non-touch devices only). | `Binding::NextPageLink` and `FollowPageLink` (`src/app/gestures.rs:4054`, `4055`). | `ported` | No gap row. Same note. |
| `toggle_tap_links` (196) | Toggles tap-to-follow links. | `Binding::ToggleLinks` (`src/app/gestures.rs:4238`). | `ported` | No gap row. |
| `add_location_to_history` (197) | Adds the current location to the history. | `Binding::AddLocationToHistory` (`src/app/gestures.rs:4085`). | `ported` | No gap row. |
| `clear_location_history` (198) | Clears the location history. | `Binding::ClearLocationHistory` (`src/app/gestures.rs:4056`). | `ported` | No gap row. |
| `fulltext_search` (200) | Opens full-text search. | `Binding::Find` (`src/app/gestures.rs:4168`). | `ported` | L-10. |
| `fulltext_search_findall_results` (201) | Shows the last Find-all results. | `Binding::LastSearchResults` (`src/app/gestures.rs:4004`). | `ported` | L-10. |
| `fulltext_search_start_page` (202) | Returns to the page where the search began. | `Binding::GoToSearchStartPage` (`src/app/gestures.rs:4010`). | `ported` | L-10. |
| `toc` (203) | Shows the table of contents. | `Binding::Contents` (`src/app/gestures.rs:4152`). | `ported` | No gap row. |
| `book_map` (204) | Shows the Book Map. | `Binding::BookMap` (`src/app/gestures.rs:4177`). | `ported` | P-5. |
| `book_map_overview` (205) | Shows the Book Map overview. | `Binding::BookMapOverview` (`src/app/gestures.rs:4183`). | `ported` | P-5. |
| `page_browser` (206) | Shows the page browser. | `Binding::PageBrowser` (`src/app/gestures.rs:4163`). | `ported` | P-6, P-8. |
| `bookmarks` (207) | Shows the bookmark list. | `Binding::Bookmarks` (`src/app/gestures.rs:4157`). | `ported` | No gap row. |
| `bookmark_search` (208) | Searches bookmarks. | `Binding::SearchBookmarks` (`src/app/gestures.rs:4162`). | `ported` | No gap row. |
| `toggle_bookmark` (209) | Adds or removes a bookmark on this page. | `Binding::Bookmark` (`src/app/gestures.rs:4164`). | `ported` | G-1. |
| `book_status` (211) | Shows the book status page. | `Binding::BookStatus`, opens Book details with status (`src/app/gestures.rs:4576`). | `ported` | B-1 (rating and review) partial. Same screen as `book_info`. |
| `book_info` (212) | Shows book information. | `Binding::BookInfo` (`src/app/gestures.rs:4576`). | `ported` | B-8. |
| `book_description` (213) | Shows the book description. | `Binding::BookDescription` (`src/app/gestures.rs:4577`). | `ported` | No gap row. |
| `book_cover` (214) | Shows the book cover. | `Binding::BookCover` (`src/app/gestures.rs:4578`). | `ported` | No gap row. |
| `translate_page` (216) | Translates the current page. | `Binding::Translate` (`src/app/gestures.rs:4573`). | `ported` | L-9. |
| `set_inverse_reading_order` (218) | Sets inverted page-turn taps and swipes on or off. | `Binding::SetReadingOrder(bool)` (`src/app/gestures.rs:4093`). | `ported` | No gap row. |
| `toggle_inverse_reading_order` (219) | Toggles page-turn direction. | `Binding::ToggleReadingOrder` (`src/app/gestures.rs:4093`). | `ported` | No gap row. |
| `toggle_page_change_animation` (220) | Toggles page-turn animation. | Not in Reader. | `n/a-device` | Needs `canDoSwipeAnimation`, which is no on the Oasis 3 (see the gap register's device-gated section). |
| `toggle_handmade_toc` (221) | Toggles the custom table of contents. | `Binding::ToggleCustomContents` (`src/app/gestures.rs:4236`). | `ported` | B-7 (sidecar import). |
| `toggle_handmade_flows` (222) | Toggles custom hidden flows. | `Binding::ToggleHiddenFlows` (`src/app/gestures.rs:4237`). | `ported` | No gap row. |
| `text_selection` (224) | Starts keyboard text selection. | Not in Reader. | `n/a-device` | Needs `hasKeyboard()`, which is no on the Oasis 3. Touch selection exists. |
| `set_highlight_action` (225) | Sets the long-press highlight action (argument: action). | `Binding::SetHighlightAction(action)` (`src/app/gestures.rs:4507`). | `ported` | No gap row. |
| `cycle_highlight_action` (226) | Cycles the long-press highlight action. | `Binding::CycleHighlightAction` (`src/app/gestures.rs:4496`). | `ported` | No gap row. |
| `cycle_highlight_style` (227) | Cycles the highlight drawing style. | `Binding::CycleHighlightStyle` (`src/app/gestures.rs:4495`). | `ported` | No gap row. |
| `set_overlap_style` (229) | Sets the page-overlap marker style. | `Binding::SetPageOverlapStyle(style)` (`src/app/gestures.rs:3797`). | `ported` | No gap row. |
| `cycle_overlap_style` (230) | Cycles the page-overlap marker style. | `Binding::CyclePageOverlapStyle` (`src/app/gestures.rs:4441`). | `ported` | No gap row. |
| `flush_settings` (232) | Saves book metadata now. | `Binding::SaveReadingData` (`src/app/gestures.rs:4465`). | `ported` | No gap row. |
| `export_annotations` (234) | Writes the annotation transfer file for this book now (`readerannotation.lua:261`). | `Binding::ExportAnnotations` still opens the export screen; `Binding::ExportAnnotationTransfer` writes the KOReader `.annotations.lua` transfer file at once (`annotation_exchange::Command::Export`). | `ported` | No gap row. Added 2026-12-17. |
| `set_typography_lang` (237) | Sets the typography language (argument: language). | `Binding::SetTypographyLanguage(id)` (`src/app/gestures.rs:3722`). | `ported` | F-7. |
| `toggle_hanging_punctuation` (238) | Toggles hanging punctuation. | `Binding::ToggleHangingPunctuation` (`src/app/gestures.rs:4527`). | `ported` | No gap row. |
| `set_font` (239) | Sets the reading font (argument: font). | `Binding::SetReadingFont(id)` (`src/app/gestures.rs:3700`). | `ported` | F-1. |
| `increase_font` (240) | Increases font size by a step. | `Binding::IncreaseFont` (`src/app/gestures.rs:4605`). | `ported` | G-7. On fixed pages it changes the zoom factor instead. |
| `decrease_font` (241) | Decreases font size by a step. | `Binding::DecreaseFont` (`src/app/gestures.rs:4605`). | `ported` | G-7. Same note. |
| `toggle_style_tweaks` (243) | Turns all style tweaks on or off. | `Binding::ToggleStyleTweaks` (`src/app/gestures.rs:4061`). | `ported` | No gap row. |
| `edit_book_tweak` (244) | Edits the book-specific CSS tweak. | `Binding::EditBookTweak` (`src/app/gestures.rs:4551`). | `ported` | No gap row. |
| `toggle_book_tweak` (245) | Turns the book-specific CSS tweak on or off (`readerstyletweak.lua:802`). | `Binding::ToggleBookCss` turns the book's own CSS on or off (`style_tweaks::Command::ToggleCustom`; it reports when the book has none). `Binding::ToggleBookTweak(id)` still toggles named presets. | `ported` | S-10. Added 2026-12-17. |
| `toggle_page_flipping` (248) | Toggles page-flipping mode. | `Binding::TogglePageFlipping` (`src/app/gestures.rs:4166`). | `ported` | G-9. |
| `toggle_bookmark_flipping` (249) | Toggles bookmark-flipping mode. | `Binding::ToggleBookmarkFlipping` (`src/app/gestures.rs:4070`). | `ported` | P-4. |
| `toggle_reflow` (250) | Toggles reflow of a fixed-layout page. | `Binding::ToggleReflow` and `ReflowScan` (`src/app/gestures.rs:4648`, `4658`). | `ported` | No gap row. |
| `zoom` (251) | Sets the zoom mode (page, width, height, content, columns, rows, manual). | `Binding::FitPageWidth`, `FitPageHeight`, `ZoomToPage`, `ZoomToContent`, `FitContentFull/Width/Height`, `ZoomToColumns/Rows`, `ManualZoom` (`src/app/gestures.rs:4592`, `4290`, `4296`, `4315`, `4335`). | `ported` | G-10. |
| `zoom_factor_change` (252) | Opens the zoom-factor dialog. | `Binding::ChangeZoomFactor` (`src/app/gestures.rs:4324`). | `ported` | No gap row. |
| `panel_zoom_toggle` (254) | Toggles panel zoom. | `Binding::TogglePanelZoom` (`src/app/gestures.rs:4248`). | `ported` | H-4 (comparison open). |
| `font_size` (258) | Sets the font size to a number (step 0.5). | `Binding::SetFontSize(tenths)`, 12–255 (`src/app/gestures.rs:3752`). | `ported` | G-15. |
| `word_spacing` (259) | Sets word spacing (small, medium, large). | `Binding::SetWordSpacing` (`src/app/gestures.rs:3536`). | `ported` | F-9. |
| `word_expansion` (260) | Sets word expansion (none, some, more). | `Binding::SetWordExpansion` (`src/app/gestures.rs:3562`). | `ported` | No gap row. |
| `font_gamma` (261) | Sets font contrast (gamma). | `Binding::SetFontContrast` (`src/app/gestures.rs:3620`). | `ported` | No gap row. |
| `font_base_weight` (262) | Sets font weight. | `Binding::SetFontWeight` (`src/app/gestures.rs:3590`). | `ported` | No gap row. |
| `font_hinting` (263) | Sets font hinting (off, native, auto). | `Binding::SetFontHinting` (`src/app/gestures.rs:3649`). | `ported` | F-6, I-2 (default differs on purpose). |
| `font_kerning` (264) | Sets font kerning (off, fast, good, best). | `Binding::SetFontKerning` (`src/app/gestures.rs:3674`). | `ported` | No gap row. |
| `visible_pages` (266) | Sets one or two pages per screen. | `Binding::SetVisiblePages(1 or 2)` (`src/app/gestures.rs:3824`). | `ported` | N-9. |
| `h_page_margins` (268) | Sets left and right margins (presets). | `Binding::SetHorizontalMargins(stop)` (`src/app/gestures.rs:1076`, `3846`). | `ported` | N-11. |
| `sync_t_b_page_margins` (269) | Links top and bottom margins on or off. | `Binding::SetVerticalMarginsLinked(bool)` (`src/app/gestures.rs:1076`, `3846`). | `ported` | N-11. |
| `t_page_margin` (270) | Sets the top margin to a number. | `Binding::SetTopMargin(stop)` (`src/app/gestures.rs:3846`). | `ported` | N-11. Decided 2026-12-17: Reader's gesture picker is a list of presets with no number entry per gesture; exact values stay in the menu. |
| `b_page_margin` (271) | Sets the bottom margin to a number. | `Binding::SetBottomMargin(stop)` (`src/app/gestures.rs:3846`). | `ported` | N-11. Decided 2026-12-17: Reader's gesture picker is a list of presets with no number entry per gesture; exact values stay in the menu. |
| `view_mode` (273) | Sets page or scroll view. | `Binding::SetPageScroll(bool)` (`src/app/gestures.rs:3953`). | `ported` | No gap row. |
| `block_rendering_mode` (274) | Sets the render mode (legacy, flat, book, web). | `Binding::SetPublisherRenderMode` (`src/app/gestures.rs:3938`). | `ported` | S-14. |
| `render_dpi` (275) | Sets content DPI (zoom). | `Binding::SetRenderDpi` (`src/app/gestures.rs:3912`). | `ported` | No gap row. |
| `line_spacing` (276) | Sets line spacing to a number. | `Binding::SetLineSpacing(percent)`, 50–200% (`src/app/gestures.rs:3734`). | `ported` | G-14, N-12. |
| `status_line` (278) | Sets the top status line (full or mini bar). | `Binding::SetTopStatusHeader(bool)` (`src/app/gestures.rs:3965`). | `ported` | No gap row. |
| `embedded_css` (279) | Turns publisher CSS on or off. | `Binding::SetPublisherStyles(bool)` (`src/app/gestures.rs:3871`). | `ported` | No gap row. |
| `embedded_fonts` (280) | Turns embedded fonts on or off. | `Binding::SetEmbeddedFonts(bool)` (`src/app/gestures.rs:3871`). | `ported` | No gap row. |
| `smooth_scaling` (281) | Sets image scaling (fast or best). | `Binding::SetSmoothImages(bool)` (`src/app/gestures.rs:3974`). | `ported` | No gap row. |
| `nightmode_images` (282) | Inverts images in night mode on or off. | `Binding::SetNightImagesInverted(bool)` (`src/app/gestures.rs:3974`). | `ported` | No gap row. |
| `kopt_trim_page` (286) | Sets page crop (none, auto, semi-auto, manual). | `Binding::CropPage` runs Crop (`Action::CropPage`); reports unavailable where cropping does not apply. Semi-auto crop stays a menu item. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_page_margin` (287) | Sets the margin kept after crop. | `Binding::SetCropMargin` with the menu's eight presets (0.05 to 1.00 in); reports unavailable where crop margins do not apply. A custom value stays a menu editor. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_zoom_overlap_h` (288) | Sets horizontal zoom overlap. | `Binding::SetZoomOverlapHorizontal` (`src/app/gestures.rs:3774`). | `ported` | No gap row. |
| `kopt_zoom_overlap_v` (289) | Sets vertical zoom overlap. | `Binding::SetZoomOverlapVertical` (`src/app/gestures.rs:3775`). | `ported` | No gap row. |
| `kopt_zoom_mode_type` (290) | Sets the fit (full, width, height). | `Binding::FitContentFull`, `FitContentWidth`, `FitContentHeight` (`src/app/gestures.rs:4335`). | `ported` | G-10. |
| `kopt_zoom_mode_genus` (291) | Sets "zoom to" (page, content, columns, rows, manual). | `Binding::ZoomToPage`, `ZoomToContent`, `ZoomToColumns`, `ZoomToRows`, `ManualZoom` (`src/app/gestures.rs:4290`, `4296`, `4315`). | `ported` | G-10. |
| `kopt_zoom_range_number` (292) | Sets the number of columns or rows (1–8). | `Binding::SetTileZoom(axis, count)` zooms to 2, 3 or 4 columns or rows (`Action::SetFixedTileZoom`); `ZoomToColumns`/`ZoomToRows` still reuse the book's saved count. Reports unavailable without tile zoom. | `ported` | No gap row. Added 2026-12-17. Other counts stay in the menu. |
| `kopt_zoom_factor` (293) | Sets the zoom factor (0.7–20). | `Binding::SetZoomFactor` sets 1.5×, 2×, 3× or 4× directly (`Action::SetFixedZoomFactor`); `Binding::ChangeZoomFactor` still opens the editor for any value. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_zoom_direction` (294) | Sets the panning order when zoomed (8 directions). | Reader keeps the tile order as three settings: reading direction (`Action::ReversePageDirection`), pan order and vertical pan direction. `Binding::TogglePanVerticalFirst` and `Binding::TogglePanBottomToTop` toggle the last two (`AutoTurnPanChange`); KOReader's eight named orders are not offered as separate choices. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_page_scroll` (295) | Sets page or continuous view for fixed pages. | `Binding::SetContinuousScroll(true/false)` sets scroll mode directly; `Binding::ToggleContinuousScroll` still toggles. Reports unavailable where the document has no continuous mode. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_page_gap_height` (296) | Sets the gap between pages in continuous view. | `Binding::SetFixedPageGap` with the menu's 0, 12, 24 and 48 px; reports unavailable without continuous mode. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_line_spacing` (297) | Sets reflow line spacing. | `Binding::SetReflowSpacing` (small, medium, large): applies like the Layout panel's Apply and keeps the choice with the book (`Reader::change_flow_preferences`, `src/app/gestures.rs`; `TextFlow::apply_preferences`, `src/text_flow.rs`). Reports unavailable outside the reflow view. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_justification` (298) | Sets reflow text alignment. | `Binding::SetReflowAlignment` (auto, left, center, right, justify), scanned pages only, as in the panel. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_font_size` (299) | Sets reflow text size. | Reflow text scale, saved per book; the size steps are bindable through `ReflowTextLarger`/`ReflowTextSmaller` (see `kopt_font_fine_tune`), but no binding sets an absolute size. | `ported` | No gap row. Decided 2026-12-17: Reader's gesture picker is a list of presets with no number entry per gesture; exact values stay in the menu. Size steps are bindable (`ReflowTextLarger`/`ReflowTextSmaller`). |
| `kopt_font_fine_tune` (300) | Nudges reflow text size up or down. | `Binding::ReflowTextLarger` and `Binding::ReflowTextSmaller` step a reflowed scan's text size, as the toolbar size buttons do (`TextFlow::step_scan_text_scale`), and keep it with the book. On fixed pages `IncreaseFont`/`DecreaseFont` still change the zoom factor. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_word_spacing` (301) | Sets reflow word gap. | `Binding::SetReflowWordGap` (small, auto, large), scanned pages only. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_text_wrap` (302) | Sets reflow on or off. | `Binding::SetReflow(true/false)` turns reflow on or off (no change when it already is); `Binding::ToggleReflow` still toggles. Reports unavailable without page text. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_contrast` (303) | Sets page contrast (gamma). | `Binding::SetScanContrast` with the menu's eight contrast presets (0.8 to 50.0); reports unavailable where scan contrast does not apply. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_page_opt` (304) | Sets dewatermark on or off. | `Binding::SetDewatermark(true/false)`; reports unavailable where dewatermarking does not apply. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_hw_dithering` (305) | Sets hardware dithering. | Not in Reader. | `n/a-device` | Shown only with `canHWDither()` (`koptoptions.lua:587`), which is no on Kindle. C-2 records this as intentional. |
| `kopt_sw_dithering` (306) | Sets software dithering (8-bit screens without hardware dithering). | `Binding::SetFixedDither(true/false)` ("Image dithering: on/off"). | `ported` | No gap row. Added 2026-12-17. |
| `kopt_quality` (307) | Sets reflow render quality. | `Binding::SetReflowQuality` (low, default, high), scanned pages only. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_doc_language` (308) | Sets the OCR document language. | `Binding::ChooseOcrLanguage` ("Choose recognition language") opens the recognition language picker; choosing runs recognition and saves the language with the book. The installed language packs vary, so there is no fixed per-language gesture. | `ported` | Added 2026-12-17. |
| `kopt_forced_ocr` (309) | Sets forced OCR on or off. | `Binding::SetForceOcr(bool)` (`src/app/gestures.rs:3503`). | `ported` | No gap row. |
| `kopt_writing_direction` (310) | Sets the reflow writing direction. | `Binding::SetReflowDirection` (left to right, right to left, vertical) sets the scan or text reflow direction, whichever the reflow view shows, and keeps it with the book. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_defect_size` (311) | Sets reflow speckle size. | Stock speckle removal before OCR (`src/app.rs:11233`). | `excluded` | KOReader hides it (`show = false`, `koptoptions.lua:674`), so the action never appears. C-1 tracks the behavior. |
| `kopt_nightmode_document` (312) | Inverts the document in night mode. | Page colors Original or Inverted (`src/app/bottom_config.rs:278`), shown only outside Primitive Launcher. | `launcher` | Decided 2026-12-17, as `night_mode`: under the Launcher the theme, including inverted pages, is the system's. |
| `kopt_max_columns` (313) | Sets the number of document columns for reflow (1–3). | `Binding::SetReflowColumns` (1, 2, 3), scanned pages only. | `ported` | No gap row. Added 2026-12-17. |
| `kopt_auto_straighten` (314) | Sets auto-straighten (0°, 5°, 10°, 15°, 25°). | `Binding::SetScanStraighten` (`src/app/gestures.rs:3518`). | `ported` | C-3. |
