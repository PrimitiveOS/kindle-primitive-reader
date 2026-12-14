# Vocabulary review

Vocabulary keeps saved dictionary words with their source book, reading context and review progress. Open **Vocabulary** from the upper Search category. A word offers its definition, context, Got it, Forgot, Undo, removal and an individual progress reset. Returning from a definition keeps the word under review and the reading passage. In the vocabulary list, tap the page counter to enter a page number; **Back** cancels and restores the list page you came from.

The reference is KOReader `9192014d8bd82a91dc1012473be0f238dedfdb54`, especially [`db.lua`](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/vocabbuilder.koplugin/db.lua) and [`main.lua`](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/vocabbuilder.koplugin/main.lua). Reader independently implements the observed behavior in Rust.

Virtual source books are stored separately from words. Create one from **Review options › Filter by book › Add virtual book**, hold its title to rename it, or select it from a word's **Change source book** list. Duplicate names are rejected. Clearing all vocabulary also removes virtual titles and book filters.

## Compared behavior

| Workflow | Reader behavior |
| --- | --- |
| Add a word | Manual saving is available in the dictionary overlay. Automatic capture is off initially and can be enabled in Review options. Context is on initially. |
| Look up a saved word | Existing progress stays intact until Got it, Forgot or Replace is chosen. Cancel leaves the record intact. Looking up the current review word, including nested dictionary lookup, does not schedule it again. |
| Context | Reflow source anchors identify the selected passage. PDF word boxes identify the selection in its text layer. Each side retains up to 15 Unicode word segments and 512 Unicode scalars. The complete retained context has its own readable view and physical page-button controls. |
| Review | Got it increases the review count and consecutive streak. Forgot reduces the review count to a minimum of zero and clears the streak. Each word retains its own in-memory undo snapshot. |
| Schedule | Consecutive successful reviews schedule 30 minutes, 12 hours, 1, 2, 4, 7 and 15 days, followed by 30 days doubled per success, capped at 1,920 days. Forgot schedules 5 minutes. |
| Replace | An explicitly replaced lookup updates the source and creation time, reduces the review count to a minimum of zero, clears the streak and schedules 5 minutes. Missing incoming context preserves previously saved context. |
| Filter | Review options select all scheduled words or due words. All words use ascending due order. Due-only uses descending due order. Book inclusion and a case-insensitive Unicode word search combine with that selection. |
| Remove, reset or clear all | A confirmation overlays the current screen. Removal clears the chosen word and its review history. An individual reset keeps the source and context and makes that word due. A full reset keeps every word and context. **Clear all words** removes vocabulary entries, saved context, review schedules and book filters while keeping review preferences. Cancel changes nothing. |
| Dictionary quick-delete | The dictionary popup button changes between **Add word** and **Remove word**. Removing asks for confirmation, deletes the saved lookup and review record, and leaves the current definition and reading position open. |
| Page navigation | When the list spans more than one page, the footer counter is tappable. Enter a one-based list page and tap **Go**; invalid pages keep the editor open with the allowed range. **Back** returns to the page from which the editor was opened. |
| Virtual books | Add source titles without words, rename them by holding the title, and assign saved words to them. Titles and assignments persist across reopen. |
| Import from KOReader | Open **Review options › Import KOReader vocabulary** after copying a closed `vocabulary_builder.sqlite3` file into Documents. Preview it or browse to another database before importing. Legacy `book_title` and current `title_id` layouts are supported; review dates, counts, streaks, context, highlights, title filters, and empty titles are retained. Existing Reader words win on duplicates. A source checksum is rechecked before import, and the database is read through a read-only memory snapshot. |
| Lifecycle | Sleep and wake events continue through the modal routing to the Reader lifecycle handler. |

Dates from older saved-word lists remain unknown. Those words become available for review without a fabricated creation date. The previous 256-word truncation no longer applies. Lookup history and vocabulary share an atomic JSON save, bounded at 8 MiB. A failed save keeps both the prior in-memory state and the existing file.

To rename a vocabulary source, open **Review options › Filter by book** and
hold its title. Enter a nonempty replacement and tap **Save**. Reader updates
all saved words for that title and carries its Included or Excluded state to
the new name; review progress and reading context stay intact. A title already
used by another vocabulary source is rejected. **Back** cancels, and a failed
save leaves the editor open. This changes the vocabulary source label, not the
book file or its metadata. Rename and persistence are covered by the virtual-book
workflow test. [Pinned
KOReader rename dialog](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/vocabbuilder.koplugin/main.lua#L1795-L1830)

To move one saved word, open it and choose **Change source book**. Select an
existing title or choose **New book title** and type one. The change is saved
for that word alone; review counts, schedule, reading context and the book
filter remain intact. **Back** cancels. The previous review remains undoable
without restoring the old source. Reader also stores virtual titles separately,
so empty titles can be added, renamed and assigned to words. These workflows
are covered by `virtual_vocabulary_books_can_be_created_renamed_and_assigned`.
[Pinned KOReader book assignment](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/vocabbuilder.koplugin/main.lua#L1148-L1247)

## Acceptance evidence

The development tests cover schedule boundaries, long streaks, failed reviews, explicit replacement, per-word undo, due and source filters, 600-word legacy migration, atomic save failure, cancellation, confirmed reset and clear-all scope, Unicode context bounds, normal touch controls, persisted preferences and reading-position restoration. Dedicated UI regressions verify dictionary-popup quick-delete, vocabulary page jumps, virtual-book creation/rename/assignment, and KOReader database preview/import. SQLite tests cover legacy and current schemas, unsupported future versions, virtual titles, title filters, duplicate words and source-file preservation. `scripts/compare-vocabulary-review.py` runs the pinned upstream Lua scheduling method to generate 2,720 independent transitions for the opt-in Rust comparison.

The original-document opt-in workflow uses cached owner-authorized EPUB and PDF inputs. It selects source text, saves the context, reviews and undoes, reopens the state and checks both the reading position and original file bytes. Private documents and their extracted text remain outside the repository.

The earlier broad Reader validation passed **586 library, 14 package and four system tests** on the Mac, with 36 opt-in cases skipped in that suite. The latest focused vocabulary run passed **20 tests** with two opt-in owner-document/schedule-vector cases ignored; the separately run dictionary quick-delete regression also passed. The scheduling check matched all 2,720 upstream transitions. The original-document workflow passed on two EPUBs and two PDFs with unchanged source SHA-256 values and restored reading positions.

Ten authored framebuffer captures cover the word list, review in both themes, full context, the dark removal confirmation, the clear-all confirmation, page-jump editor and destination, the virtual-book list, and the SQLite import preview. The review and context views below use the generated Field Notes fixture. The long-context regression verifies both physical page commands and swipe navigation, followed by the visible Back control.

<img src="screenshots/vocabulary-review.png" width="340" alt="Saved word with its source book, context, review choices and dates">
<img src="screenshots/vocabulary-context.png" width="340" alt="The retained source passage around a saved word">
<img src="screenshots/vocabulary-clear-all-confirm.png" width="420" alt="Clear all vocabulary confirmation preserving review settings">
<img src="screenshots/vocabulary-page-jump.png" width="340" alt="Enter a vocabulary list page number">
<img src="screenshots/vocabulary-page-jump-result.png" width="340" alt="Vocabulary list after jumping to page three">
<img src="screenshots/vocabulary-virtual-books.png" width="340" alt="An independent virtual vocabulary source book">
<img src="screenshots/vocabulary-sqlite-import-preview.png" width="420" alt="Preview of a KOReader vocabulary database before import">

Native execution remains pending while the Kindle is disconnected. Export and synchronization retain separate acceptance work.
