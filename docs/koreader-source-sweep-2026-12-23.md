# KOReader source sweep, 2026-12-23

Written for: the Reader owner and whoever continues the port.

The gap register, the dispatcher, menu and settings crosswalks had no open rows left (one partial: interface
languages). The owner asked for the port to be finished: every proposed feature, then a check of KOReader's own
source for anything else Reader should have. Five read-only reviews read the pinned KOReader source
(`9192014d`) module by module and searched Reader's source and docs for each user-facing behaviour. This file lists
what they found missing and tracks each item to done. KOReader paths are relative to `frontend/apps/reader/modules/`
unless they start with `plugins/` or `frontend/`.

Out of scope for the sweep (earlier owner decisions or the target device): Kindle system-layer features (front
light, Wi-Fi, rotation lock, night mode, sleep), network services (OPDS, sync, cloud, online lookups), colour-only
features (greyscale Oasis 3), keyboard-only input, new work on the frozen office formats, file-browser gestures,
developer options.

Status: `todo`, `done` (with commit), `decided` (kept different, with reason).

## Understand and search

| ID | Behaviour | KOReader | Size | Status |
| --- | --- | --- | --- | --- |
| K-1 | Tap the dictionary popup title to make that dictionary this book's preferred one (or drop it), with a notice | `frontend/ui/widget/dictquicklookup.lua:1588`, `readerdictionary.lua:1910` | S | done: tap the popup title (`definition_title_area`); test `tapping_the_popup_title_toggles_this_books_preferred_dictionary_like_koreader` |
| K-2 | Hold and drag across words inside a definition to look up the phrase | `frontend/ui/widget/dictquicklookup.lua:268` | M | todo |
| K-3 | Follow Link button in the dictionary popup when the held word is a link | `frontend/ui/widget/dictquicklookup.lua:921, 1031` | S | done: a held word inside a link adds a full-width "Follow link" row below the popup buttons (never saved in the layout); it closes the popup and follows the link (EPUB and other reflow books; PDF selections carry no link context yet) (test `dictionary_popup_offers_follow_link_for_a_linked_word_like_koreader`) |
| K-4 | Move the dictionary popup by dragging; hold-release toggles see-through | `frontend/ui/widget/dictquicklookup.lua:1674-1760` | S-M | todo |
| K-5 | Vocabulary list: inline Forgot / Got it on due rows; tap a row to look the word up | `plugins/vocabbuilder.koplugin/main.lua:831, 1083, 1943` | S-M | done: due rows show Forgot / Got it, every row a "…" details button, and a tap elsewhere on the row looks the word up without counting a new lookup (test `listed_words_review_inline_and_look_up_on_tap_like_koreader`) |
| K-6 | Vocabulary quick-delete mode | `plugins/vocabbuilder.koplugin/main.lua:174, 816` | S | done: "Quick deletion" row; tapped words are removed; test `quick_deletion_removes_tapped_words_and_books_can_be_selected_in_bulk` |
| K-7 | Vocabulary book filter: select only this book, all, all on page, none on page | `plugins/vocabbuilder.koplugin/main.lua:346` | S | done: "Select all books" and "Deselect all books" in the book filter (same test as K-6) |
| K-8 | Vocabulary search wildcards `%` and `_`, with help | `plugins/vocabbuilder.koplugin/main.lua:1503` | S | done: `word_matches` (LIKE with `%` and `_`, else substring) and a hint in the search box; test `vocabulary_search_takes_koreaders_like_wildcards` |
| K-9 | Find box opens with this book's last search (saved per book) | `readersearch.lua:253, 299` | S | done: `BookState::last_search`, saved per book; test `find_opens_with_this_books_last_search_like_koreader` |
| K-10 | Copy a vocabulary word | `plugins/vocabbuilder.koplugin/main.lua:592` | S | done: "Copy word" on a saved word; test `a_saved_word_can_be_copied_like_koreader` |

## Mark and review

| ID | Behaviour | KOReader | Size | Status |
| --- | --- | --- | --- | --- |
| K-11 | Saving a whole-sentence highlight adds its surrounding punctuation and quotes | `readerhighlight.lua:2211`, `base/cre.cpp` `extendXPointersToSentenceSegment` | S-M | done: saving a reflow highlight extends a selection that starts a sentence segment to the opening punctuation before it and the closing punctuation after it (quotes, brackets, full stop), within each block, as crengine does; mid-sentence selections are saved as selected (tests `whole_sentences_take_their_punctuation_like_koreader`, `saved_highlights_take_their_sentence_punctuation_like_koreader`). PDF highlights keep the selected words, as in KOReader |
| K-12 | Annotation limits: 256 highlights/bookmarks per book, 4 KiB notes, 8 KiB quotes; KOReader has none | (none in KOReader) | M | decided: kept. Reader saves every book's data in one state file of at most 4 MiB that is loaded at start; KOReader writes one sidecar per book, so it needs no bound. The per-book bounds keep the file loadable on the device; a book over a bound shows a message instead of losing data |
| K-13 | Saved highlight menu: "…" (full selection menu for the mark) and Details | `readerhighlight.lua:1365-1420, 1492` | S | partly done: "…" on a saved EPUB highlight reopens it as a selection with every selection action; test `saved_highlight_more_button_reopens_the_full_selection_menu_like_koreader`. PDF marks and the Details button still todo |
| K-14 | Notes starting with `<` show as HTML, with `#`, `*`, `[` as Markdown | `readerhighlight.lua:1287` | S-M | done: a saved note starting with `<` shows as HTML and one starting with `#`, `*` or `[` as Markdown (paragraphs, headings, list markers and entities laid out as the dictionary lays out HTML, markup removed), with a Plain text / Formatted switch in the note view (tests `notes_pick_koreaders_format_from_their_first_character`, `formatted_notes_drop_their_markup`, `markdown_and_html_notes_show_formatted_with_a_plain_text_switch_like_koreader`). Reader's note text has one style, so bold and italics show as plain words |
| K-15 | Note editor Paste inserts the highlight's own text | `readerbookmark.lua:1415` | S | done: Paste inserts the highlight (or selection) text when the clipboard is empty; test `note_editor_paste_inserts_the_highlighted_text_like_koreader` |
| K-16 | Tapping outside the style prompt saves; Select mode saves on hold release | `readerhighlight.lua:2049, 2433` | S | partly done: a tap outside the style/color prompt saves with the current choice (color step follows a style when both are asked); test `tapping_outside_highlight_appearance_prompt_saves_like_koreader`. Select-mode save on hold release still todo |
| K-17 | Default for "Write highlights into PDF" across all PDFs (hold to set) | `readerhighlight.lua:609-665` | S | done: "Write highlights into new PDFs" (`pdf_writeback_default`) applied on first open; test `new_pdfs_start_with_the_global_write_back_choice_like_koreader` |
| K-18 | In-book export with author, chapter, page, date, style, every enabled format, filters | `plugins/exporter.koplugin/main.lua:314`, `clip.lua` | S | todo |
| K-19 | Exporter: Markdown style formatting, chapter/page/date layout, backlinks; JSON md5; several formats per run | `plugins/exporter.koplugin/target/markdown.lua:64`, `template/md.lua:39`, `target/json.lua:26` | S-M | todo |
| K-20 | Dog-ear sized to the margins (1/40 to 1/32 of the short side), below the top status bar | `readerdogear.lua:68-96` | S | done: dog-ear between 1/40 and 1/32 of the short side, sized to the larger of the top and right margins in reflow; test `size_follows_the_larger_of_the_top_and_right_margins_like_koreader` |

## Reflow and navigation

| ID | Behaviour | KOReader | Size | Status |
| --- | --- | --- | --- | --- |
| K-21 | Per-book font-family fonts (tap for this book, hold for all books, uncheck to turn a family off for one book) | `readerfont.lua:596-640` | S-M | done: "<family> · this book" rows cycle default, each font and off for this book (`BookState::font_family_fonts`, `FontDefaults::roles_for_book`); test `font_family_fonts_can_be_set_for_one_book_like_koreader` |
| K-22 | Book CSS editor helpers: snippet menu, Use sample, Prettify, Condense | `readerstyletweak.lua:836-1010` | M | todo |
| K-23 | Newly installed fonts listed first with NEW; clear the recent-fonts history | `readerfont.lua:60, 681, 803` | S | done: fonts seen since the last run listed first with "New"; history kept up to 256 fonts and clearable; test `newly_installed_fonts_come_first_marked_new_and_history_can_be_cleared` |
| K-24 | Bottom-menu tab remembered per book across restarts | `readerconfig.lua:170` | S | present: `remember_bottom_panel` saves the tab in the book state (`menus.bottom`), restored on open |

## Library, book management and reading plugins

| ID | Behaviour | KOReader | Size | Status |
| --- | --- | --- | --- | --- |
| K-25 | Statistics gesture actions: turn on, off or toggle; open progress, time range, calendar, today's timeline, current book | `plugins/statistics.koplugin/main.lua:95-111` | S | done: eight bindings (enable, disable, toggle, progress, time range, calendar, today, current book); test `statistics_bindings_switch_recording_and_open_reports_like_koreader` |
| K-26 | Move to archive as a gesture action; copy the book to the archive | `plugins/movetoarchive.koplugin/main.lua:48, 73` | S | done: "Move current book to archive" binding; "Copy current book" in Move to archive keeps the book open, adds the copy to the library and remembers the source folder; books are identified by content, so the copy shares the reading data as KOReader copies the sidecar (test `copying_the_book_to_the_archive_keeps_it_open_like_koreader`) |
| K-27 | Run a saved profile from a gesture; per-profile "show notification" | `plugins/profiles.koplugin/main.lua:64, 180, 191` | S | partly done: "Profile: <name>" gesture action (`Binding::ApplyProfile`, a stable name hash); test `a_gesture_runs_a_saved_profile_by_name_like_koreader`. Per-profile notification switch still todo |
| K-28 | Current statistics: pages read today, book start date, distinct pages read and %, finished date replacing estimates, tappable rows, estimate help | `plugins/statistics.koplugin/main.lua:1604-1673` | S-M | partly done: pages read today, book start date (days ago), and "Book marked as finished" with its date replacing the estimates (`BookState::status_changed_at`); test `current_statistics_summarize_book_session_today_progress_and_saved_marks`. Distinct pages read and the estimate help still todo |
| K-29 | Recently read: last-read date and collection star; hold for remove from history, reset, folder, bookmarks, export; filter by status or collection | `frontend/apps/filemanager/filemanagerhistory.lua:99-375` | S-M | partly done: rows show the last-read date and a ☆ for books in a collection; a Filter row chooses all books, a reading status or a collection; Book details offers Remove from history (keeps the reading data, the book returns when opened) and a Folder row that opens the book's folder (test `recently_read_shows_dates_stars_filters_and_removal_like_koreader`); bookmarks and export from the history hold still todo |
| K-30 | Per-book Reset of chosen parts: settings, position, bookmarks/highlights/notes, cover, metadata | `frontend/apps/filemanager/filemanagerutil.lua:194-240` | S-M | done: Book details > Reset (only for a closed book) chooses settings and reading data, custom cover and custom metadata separately, each offered only when saved; collections and favourites stay (test `reset_forgets_only_the_chosen_parts_of_a_book_like_koreader`) |
| K-31 | Collections: sort and manual order inside, reorder the list, bulk remove/move/copy, add a folder, connected folders, default collection, content search | `frontend/apps/filemanager/filemanagercollection.lua` | L | todo |
| K-32 | Cover browser: metadata title/author/series in the detailed list, mosaic grid size per orientation, items per page, series display, pages left, layouts in History and Collections, per-book refresh / ignore cover / ignore metadata | `plugins/coverbrowser.koplugin/main.lua:67-440` | M | todo |
| K-33 | Book information: file name, format, size, date, folder; screen, synthetic and publisher pages; current-page lines and words; language and keywords | `frontend/apps/filemanager/filemanagerbookinfo.lua:91-256` | S | partly done: Book details show file name, format, size, folder and pages (test `book_details_show_the_file_like_koreaders_book_information`); file date, screen/publisher page split, language and keywords outside the editor still todo |
| K-34 | File search options: scope, subfolders, case, metadata, `*`/`?` wildcards, last results | `frontend/apps/filemanager/filemanagerfilesearcher.lua:58-125` | S-M | done: Search > File search options: current folder only (with or without subfolders) or all of Documents, case sensitive, title and author on or off, `?` and `*` found anywhere in the name (`*` alone lists all), and Last file search results; the next Find starts from the last search. Defaults keep the earlier search (all of Documents, metadata on, case off) (tests `file_search_follows_koreaders_scope_case_metadata_and_wildcards`, `library_search_uses_the_options_and_remembers_the_last_search`) |
| K-35 | Folder shortcuts with names, rename, set folder, a marker in the list, add from a folder hold | `frontend/apps/filemanager/filemanagershortcuts.lua:302-574` | S | done: book shortcuts keep an optional name; holding a shortcut opens Rename / Remove; holding a folder in Documents adds it (a second hold manages it); shortcut folders show ☆ in Documents, with "Show marker in file list" to turn it off (test `folder_shortcuts_are_named_marked_and_added_from_a_folder_hold_like_koreader`). KOReader's "Set folder" is for its built-in Home and Download shortcuts, which Reader does not have |

## View, footer and fixed-page navigation

| ID | Behaviour | KOReader | Size | Status |
| --- | --- | --- | --- | --- |
| K-36 | Corner state icons: page flipping, bookmark flipping, very long press reached, background re-rendering | `readerflipping.lua:20-117` | S-M | partly done: page-flipping (open book) and bookmark-flipping (bookmark) icons painted into the page raster (the earlier vector bookmark icon was hidden under the page picture); tests `icons_mark_the_top_left_corner_of_the_page`, `page_flipping_shows_koreaders_corner_icon`. Long-press and re-rendering icons still todo |
| K-37 | In page flipping, a tap on the footer progress bar jumps to that percentage | `readerfooter.lua:2469-2480` | S | done: `tap_footer` uses the drawn track; test `page_flipping_footer_tap_jumps_to_that_percentage_like_koreader` |
| K-38 | Skim on a fixed document shows the whole page and restores the view on close | `readerpaging.lua:304-336`, `skimtowidget.lua:27` | S-M | done: Skim shows a fixed document's whole page and restores the view on close (`skim::whole_page`, `restore_skim_view`); test `proportional_skimming_shows_whole_fixed_pages_and_cancel_restores_origin_and_zoom` |
| K-39 | Continuous fixed view turns by the visible height minus a 30-unit overlap (Reader: 0.9 of the frame) | `readerpaging.lua:36, 912-956` | S | done: `continuous_page_step` (visible height minus 30 units, 64 px on the Oasis); test `continuous_page_turns_keep_koreaders_small_overlap` |
| K-40 | Progress bar height editor (thin 1-12, thick 5-28) | `readerfooter.lua:1268-1300` | S | done: "Progress bar height" per style (thin 1-12, thick 5-28); test `progress_bar_height_is_editable_per_style_within_koreaders_limits` |
| K-41 | Zoom and continuous-view advice notices; Manual zoom turns continuous view off | `readerview.lua:936-951`, `readerzooming.lua:449, 629-650` | S | done: advice notices; Manual zoom leaves continuous view; tests `paged_zoom_modes_are_named_like_koreader`, `manual_zoom_leaves_continuous_view_and_paged_zoom_in_it_is_advised_like_koreader` |
| K-42 | "Current page: N lines, M words" in book information (part of K-33) | `readerview.lua:1463-1498` | S | done: Book details shows "Current page: N lines · M words" for the open book (reflow visible lines; PDF page text lines, CJK characters counted as words) |
