# Core reading controls compared with KOReader

This audit compares Reader 0.1.6 and the subsequent dictionary changes with KOReader v2026.07.1 at commit `9192014d8bd82a91dc1012473be0f238dedfdb54`. It covers controls used while reading. The evidence combines full 1264 × 1680 Oasis 3 reference frames, the tagged Lua handlers and the Rust paths that consume an action. Proposed acceptance checks below remain open until each passes. [KOReader menu order](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/elements/reader_menu_order.lua) · [Reader source inventory](koreader-source-inventory.md)

The custom footer also includes a selectable local clock. Optional minute-boundary refresh defaults Off, pauses during sleep and resumes on wake; the automated Mac workflow and screenshot are recorded at [current-time-footer.png](screenshots/current-time-footer.png). Kindle acceptance remains open.

Custom footer items now follow KOReader's **Icons**, **Letters**, and **Compact** symbol modes. Icon mode draws native vector symbols, so it does not depend on a device font containing private-use glyphs. The Mac workflow verifies mode cycling, settings persistence, and item reordering; the [footer capture](screenshots/footer-item-symbols.png) and [settings capture](screenshots/footer-item-symbols-settings.png) show the result. Kindle foreground acceptance remains open.

The footer can now align its status text Left, Center, or Right, matching KOReader's three `ReaderFooter` container choices while keeping the progress track and Exit target fixed. Left remains the default so the requested `Chapter x of y - Page m of n` footer is unchanged. The saved setting, geometry and default pass Mac and ARMHF Kindle suites. Compare [Left](screenshots/footer-alignment-left.png), [Center](screenshots/footer-alignment-center.png), and [Right](screenshots/footer-alignment-right.png). The updated binary is installed; foreground visual acceptance remains open. [Pinned KOReader footer layout](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerfooter.lua#L3656-L3684)

## What the Oasis frames establish

| Captured state | Observed controls | Evidence boundary |
| --- | --- | --- |
| Upper Navigation | The top edge holds a strip of category icons. The active panel groups Contents and Bookmarks, navigation settings, Book Map and Page Browser, Go to and Skim, automatic turning and location history. Unavailable navigation is visibly dimmed. | The frame establishes the hierarchy and disabled state. Opening the settings subtree and following an actual destination require separate checks. |
| Upper Search | Dictionary lookup and history, vocabulary, Wikipedia lookup and history, translate page, full-text search, previous results and bookmark search occupy distinct rows. The reading page remains visible underneath. | The capture establishes entry points. Provider availability and search semantics come from code and runnable tests. |
| Upper Main | History, previous document, favorites, collections, bookmark browsing, book status and information appear before the application-level entries. | Reader's Library is the relevant comparator for document management. |
| Lower Screen and Text | The selected tab is visible at the bottom edge. Screen offers four orientation icons and a two-column toggle. Text shows directly selectable font sizes, word spacing and maximum word expansion. The final control on a row opens more choices. | These are reflowable-book frames. PDF/DjVu options below are based on their tagged provider tables. |
| Dictionary over a selected word | The definition is in a bordered overlay with the page visible around it. The expanded source chooser offers two dictionaries. The panel includes a result counter, scrolling content, vocabulary, previous/next, Wikipedia, search and close. | The retained definition, result and recovered copies have identical file hashes. They show one state. The separate full frame labelled for selection shows the reading page without an action sheet. Selection commands below are attributed to Lua and tested Reader handlers. |

The retained screenshots contain personal reading material. The public [Reader control screenshots](../README.md#preview) use authored fixtures. The capture set does not establish gesture timing, physical refresh behavior or the absence of a feature from a different tab.

## Comparison and acceptance

| Area | Current Rust behavior | Remaining work and acceptance |
| --- | --- | --- |
| **Menu access and recall** | The upper edge opens a single header. Tap the bookmark beside Exit or open [More](screenshots/reader-book-actions-sheet.png) for Navigation, Tools, Search and Library. Settings opens preferences. A lower-edge gesture restores the bottom panel. Tap activation, both-bars preference and per-book recall already have handlers. [Reader bars](../src/app/reading_bars.rs) · [Saved tabs](../src/book_menus.rs) | Exercise tap-only, swipe-only and combined modes over a hyperlink, an active selection, both page-turn zones and a long scroll. Reopen two books with different remembered groups. Compare the actual dispatched action and restored position, including the close gesture and Done. [KOReader upper swipe](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readermenu.lua#L478) · [Lower swipe](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerconfig.lua#L148) |
| **Contents, book map and page browser** | More › Navigation opens publisher, generated or custom contents, a map, previews, bookmark search and location history. The footer derives chapter boundaries from provider information. [Navigation items](../src/app/top_config.rs) · [Custom contents](../src/app/custom_contents.rs) · [Footer sections](../src/app/reading_footer.rs) | Honor custom chapter boundaries across EPUB spine changes in the reflow map and footer. The fixed-page map and footer share the active outline. Add selectable outline depth and chapter-length indicators. Test nested headings with duplicate destinations, a PDF with custom chapters and EPUB repagination. Browsing an overview must preserve the original position until a destination is chosen. [KOReader navigation settings](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/elements/reader_menu_order.lua#L32) · [Outline expansion](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readertoc.lua#L1113) |
| **Internal links and footnotes** | Text and illustrated links resolve to a chapter or fragment. EPUB note links can open a separate reflow popup when enabled: semantic noteref metadata is preferred, with bounded raised-marker and label heuristics for unmarked links. The popup preserves the source viewport, can open the target in book context, and supports selection and lookup. Normal links, missing targets, ambiguous source context, oversized notes and unsupported providers retain ordinary link behavior. The existing in-page note renderer is a separate feature. Source implementation: [link dispatch](../src/app/link_taps.rs), [popup workflow](../src/app/footnote_popup.rs), [note extraction](../src/footnotes.rs). Runtime and pinned-KOReader verification remain open. | Compare explicit and unmarked notes, short and multi-paragraph targets, ordinary links, missing/ambiguous targets, close-without-navigation, and Open in book/return-to-reference behavior. [KOReader note-popup preferences and dispatch](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerlink.lua#L309) |
| **Search and Library under More** | Search offers typed dictionary and Wikipedia lookup, online history, document and bookmark search, and page translation on supported providers. Library has previous document, history, favorites, collections and book details. A saved vocabulary entry can be looked up again. [Upper groups](../src/app/top_config.rs) · [Lookup history](../src/app/lookup_history.rs) · [Online panel](../src/app/online_panel.rs) | Add a review workflow with due dates and review results if targeting KOReader's vocabulary builder. For page translation, retain the source location while switching languages, cancelling or failing offline. Verify availability separately for EPUB, selectable PDF and a scan without OCR. [KOReader search group](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/elements/reader_menu_order.lua#L204) · [Vocabulary builder](https://github.com/koreader/koreader/blob/v2026.07.1/plugins/vocabbuilder.koplugin/main.lua) |
| **Lower orientation and columns** | Reflow offers paged facing pages, respects EPUB spine order and preserves anchors. Reader's interface choices are Follow Launcher, Upright and Upside down. Fixed pages also have document-content rotation. [Screen and layout options](../src/app/bottom_config.rs) · [Facing-page layout](../src/session.rs) | Align Launcher’s overlay input with the app’s effective portrait turn before adding both landscape orientations. Verify viewport resize, source anchors, touch, page buttons and overlay handoff. [Rotation evidence and acceptance](reading-orientation-contract.md) |
| **Lower typography and defaults** | Reader applies type size, margins, line/word/letter spacing, justification, weight, contrast, publisher styles, kerning, image scaling and night-image mode. Justified word expansion and horizontal CJK width have independent precise values. Profiles group settings. EPUB and Kindle-format books support publisher discretionary points and US and British English dictionaries for eligible horizontal text. Personal rules can change or suppress a selected word’s breaks in its language. [Configuration rows](../src/app/bottom_config.rs) · [Word expansion](word-expansion.md) · [CJK width](cjk-width.md) | Compare CREngine’s word-space reduction and its effect on justification. Test additional automatic hyphenation dictionaries, mixed-script paragraphs and per-control defaults. Reopen and verify font-independent anchors with the saved settings. [KOReader word spacing and expansion](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/data/creoptions.lua#L457) · [Hold-to-configure behavior](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/widget/configdialog.lua#L104) |
| **Fixed-page and scan controls** | PDF and DjVu expose fit, crop, rotation, contrast and available scan tools. Reader offers bounded deskew and scanned-text reflow and distinguishes forced OCR from the embedded layer. [Provider-specific controls](../src/app/bottom_config.rs) · [Scan verification](scan-controls.md) | Compare manual crop and reading order on a two-column scan, a landscape PDF and a mixed image/text page. Test the destination and selection rectangle after fit changes, deskew, crop, restore, and forced OCR. Remaining separate controls include defect-size processing and broader segmentation. [KOReader fixed-page options](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/data/koptoptions.lua#L620) |
| **Quick gestures, display and footer** | The gesture editor offers corner taps/holds and directional edge swipes. It supports a fixed action list and per-binding reset. PrimitiveOS Quick Settings controls the front light and warmth. The footer can display both levels, cycle metrics and show reading progress. [Gesture dispatch](../src/app/gestures.rs) · [Display controls](../src/app/quick_display.rs) · [Footer](../src/app/reading_footer.rs) | Compare short and long drags at mapped boundaries, unavailable hardware, direction reversal and locked input. Verify that movement within the document remains scrolling or panning. Check footer progress, history and ETA against an EPUB anchor and a numbered PDF page. Additional configurable gesture families, actions and footer composition require separate coverage. [KOReader touch regions](https://github.com/koreader/koreader/blob/v2026.07.1/defaults.lua#L54) · [Footer event priority](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerfooter.lua#L918) |
| **Word and passage selection** | Holding a word opens icon-and-label actions for Highlight, Note, Dictionary, Wikipedia, Translate, Find and Cancel. Find searches the selected words in the current book and retains the query in Recent searches. Long selections open an editable excerpt. Chapter is conditional on custom contents. A tap can extend the active range. PDF/OCR and reflow store different location types. [Selection actions](../src/app/selection_popup.rs) · [Word and range geometry](../src/selection.rs) | Add a configurable default long-press action. Implement controlled advancement and retraction of either selection boundary, including crossing a page. Test cancellation, both directions, RTL, a fixed-page selection and OCR coordinates. Verify saved text and endpoints after reopen. [KOReader long-press actions](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerhighlight.lua#L364) · [Release dispatch](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerhighlight.lua#L2037) |
| **Dictionary result overlay** | Results lists each StarDict headword, source and preview. The panel can scroll, expand, find text, open another definition from a word, preview a Wikipedia lookup or search the original selection in the book. Returning from a nested lookup restores the result, scroll offset and search match. Closing the original restores the EPUB range or PDF selection. [Reader overlay](../src/app/dictionary_panel.rs) · [Updated popup screenshot](screenshots/dictionary.png) · [Desktop comparisons](#dictionary-navigation-checks) | Opt-in fuzzy matching, rich HTML/media definitions and drag selection of multiple words within a definition remain open. Compare the updated overlay on the Oasis, including an OCR selection. [KOReader result navigation](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/widget/dictquicklookup.lua#L1433-L1495) · [Result chooser](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/widget/dictquicklookup.lua#L1976-L2034) · [Find in definition](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/ui/widget/dictquicklookup.lua#L1760-L1809) · [Fuzzy lookup setting](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerdictionary.lua#L329) |

## Searching annotations

KOReader’s bookmark search starts with page bookmarks, highlights and notes enabled. A highlight carrying a note belongs to the Notes category. Its selected passage and its written note are both searchable. The upper Search menu and the lower Bookmarks list now open the same Rust form. It uses the document-search matcher, accepts an empty query to browse the enabled categories, and returns to the same query and filters when the results list closes. A result opens the bookmark, the anchored EPUB selection or the PDF region. **Previous location** returns to the source. [KOReader search controls](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerbookmark.lua#L1525-L1612) · [KOReader annotation matching](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerbookmark.lua#L1680-L1690) · [Reader search implementation](../src/app/annotation_search.rs)

The authored EPUB check finds a term present only in the written note, changes case sensitivity, excludes annotated highlights when Notes is off, and opens the search form through both reading bars. The PDF check opens an annotation on a different page and returns to its source. [Search filters](screenshots/annotation-search-filters.png) · [Bookmark, note and highlight results](screenshots/annotation-search-results.png)

From an EPUB's saved-highlight detail, **Extend highlight** opens the existing passage. Tap a word before or after it and choose **Apply** to save the range including the intervening text. The original note stays attached, even across spine chapters. **Cancel** returns to the previous location and detail view with the original annotation and location history intact. The authored test checks that cancellation, persistence, different chapter revisions and both endpoint geometries. [Reading view while extending](screenshots/extend-epub-highlight.png) · [KOReader saved-range action](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerhighlight.lua#L2460-L2533)


A saved PDF or DjVu selection uses the same detail action. Reader keeps one annotation and its note across pages. It reconstructs the selected words between the original and touched endpoints using normalized source rectangles, including text already recognized by OCR. An unrecognized page, incomplete intervening text layer, unresolved endpoint or oversized range leaves the original intact. When exporting a PDF copy, each selected page gets its own standard highlight with that page’s quotation and the shared note. The three-page authored PDF test checks the visible controls, exact Cancel frame, saved data, native export and duplicate-free re-export. [Extending across PDF pages](screenshots/extend-pdf-highlight.png) · [KOReader fixed-page selection](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerhighlight.lua#L2460-L2556)

On an Oasis 3, the same edit was exercised against two original files in Documents using temporary profiles. The EPUB check spanned two consecutive spine items. The PDF check selected text across consecutive fixed pages. Each check cancelled and compared the complete annotation-detail frame and navigation history, then applied, reopened the profile and verified one saved note. Original file checksums and the active Reader and Browser data checksums matched afterward. The opt-in tests accept local paths through `READER_TEST_RANGE_EPUB` and `READER_TEST_RANGE_PDF`. [Original-document checks](../src/app/external_range_tests.rs)

## Tapping a saved highlight

Tapping highlighted text opens the saved annotation over the current page. If several marks cover the same spot, Reader shows the passages and their note or highlight icons. Select a row to read the note or manage the highlight. Long notes can be paged with the controls or the Kindle page buttons. Edit, extend and removal use the selected mark. Removing a note keeps its highlight. Tapping outside or choosing Close returns to the same viewport. Links inside a highlight retain priority, including when the same tap falls inside a corner assigned to a different action. Both reading engines use the actual rectangles drawn on screen, including fixed-page annotations at high zoom and on subsequent pages of a selection. [Overlap chooser](screenshots/overlapping-highlights.png) · [Note over the document](screenshots/tapped-note.png) · [Rust interaction tests](../src/app/saved_highlight_popup_tests.rs)

KOReader checks visible boxes before normal page-turn and menu zones, gives links priority, and lists each intersected annotation once. A single annotated passage opens its note directly. Reader displays notes as plain text. KOReader also offers rich note formatting and per-highlight line styles and colors. [Tap precedence and hit testing](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerhighlight.lua#L290-L311) · [Overlap chooser, note viewer and highlight actions](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerhighlight.lua#L1260-L1420)

The Oasis 3 ran these same normal input and rendering paths offscreen against an original EPUB and an original PDF from its Documents directory. The checks opened overlapping annotations in the eighth spine item and on PDF page 9 at 3× zoom, paged a note, cancelled its editor, compared the restored reading frame and exercised page turns outside the marks. An additional authored PDF tested an annotated link in a corner bound to Contents. All three passed against commit `6052631` using temporary profiles. The two originals and the active Reader and Browser data matched their prior checksums.

## Opening Contents at the reading position

Both **More › Navigation › Contents** and the bottom Contents button open the list containing the current section. The authored 48-chapter EPUB test opens Day 38 through each control, browses to the previous list page and confirms that the book and its location history stay at Day 38. On a page with multiple publisher headings, Reader identifies the first heading on that page. Between headings it identifies the last preceding one. The same rule applies to PDF outlines and enabled custom contents. Entries with missing targets in the open chapter do not claim the reading position. The same headless test accepts a local long EPUB through `READER_TEST_CONTENTS_EPUB`, selects the middle Contents row and compares all 1264 × 1680 pixels after each return. It uses a temporary profile and saves screenshots only with the authored default fixture. [Desktop capture at Day 38](screenshots/current-contents.png) · [Reader position matching](../src/app/contents_position.rs) · [KOReader current-node selection](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readertoc.lua#L770-L790) · [KOReader opening the active list page](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readertoc.lua#L1021-L1038)


On the Oasis 3, an ARMHF build exercised both toolbar paths with three original EPUBs from Documents. Their active rows were 17 of 33, 29 of 57 and 63 of 124, on list screens two, three and six. Each of the six returns restored every pixel of the 1264 × 1680 reading frame and preserved its navigation history. This used isolated profiles and checked both the real library and the Browser session afterward. The directly installed 0.1.8 release also passed a separate foreground check for chapter navigation, bookmarks, word selection, search, the hardware Back control and Exit to Launcher.

## Fixed-page book map

KOReader draws chapter spans, page slots and annotation markers in its book map. Its status bar reads the active contents ticks, including handmade chapters. Reader’s fixed-page map now uses the same publisher or custom chapter boundaries as its status bar. It draws a grid of page ranges for the entire document, narrows a range to individual pages, and marks the current page, bookmarks and highlights. Choosing a page records one return location. Browsing ranges or closing the map preserves the current page. The PDF progress bar and remaining-page count immediately follow a change of contents. [KOReader page slots](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/bookmapwidget.lua#L372-L414) · [KOReader status ticks](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerfooter.lua#L2184-L2204) · [Authored simulator capture](screenshots/fixed-book-map.png)

The simulator exercised the upper Navigation control with an authored 96-page atlas and the original 1,066-page PDF. It entered a group, moved forward and back with the page buttons, opened a page, and returned to the starting framebuffer. The atlas check also switched between eight custom chapters and a document without a publisher outline. Both tests used isolated profiles. A separate layout test checks nested groups in a 12,543-page range, including the last partial group. Reading-time heatmaps and selectable outline depth remain open.

## Dictionary navigation checks

The desktop tests create two StarDict dictionaries with three definitions of the same headword. They drive the reading app through the same input and rendering interfaces used by the Kindle. [Test fixtures and input sequences](../src/app/dictionary_panel/tests.rs)

| Interaction | Observed on desktop |
| --- | --- |
| Hold a word in an EPUB and open Dictionary | The first exact or case-folded result appears over the original page. Results lists both dictionaries, including the two distinct entries from the second source. Each row opens its own definition. [Result chooser](screenshots/dictionary-sources.png) |
| Scroll and find a word in the longer definition | A vertical swipe scrolls text. A horizontal swipe changes result. The on-screen keyboard searches the displayed entry, and the forward page key reaches the second occurrence near the end. [Search result](screenshots/dictionary-find.png) |
| Hold the word under the search highlight | A second lookup opens. Looking up a missing word from there creates a third level. Two taps on Back restore the earlier result and search highlight with an identical framebuffer. [Nested result](screenshots/dictionary-nested.png) |
| Open Wikipedia from a result, then close | The confirmation sheet uses the dictionary headword, including its capitalization. Opening the sheet starts zero network jobs. Closing restores the dictionary framebuffer. |
| Toggle Highlight/Unhighlight, then close the dictionary popup | Highlight saves the selected EPUB or PDF passage as a persistent mark on close. Toggling it back cancels the save. Both document formats pass automated interactions; the [popup screenshot](screenshots/dictionary-highlight.png) shows the armed state. |
| Tap the dictionary pencil, replace the original query, and submit | A nested result opens; Back restores the previous dictionary entry and original EPUB selection. Long pressing the pencil starts with the current result headword instead. [Query editor screenshot](screenshots/dictionary-edit-query.png) |
| Close the original lookup | The selected EPUB source range, page position and framebuffer match the starting state. A separate PDF test compares the document page, each selected word rectangle and the framebuffer after a nested lookup. |

The screenshots use the authored Field Notes EPUB and test dictionaries. The KOReader Oasis reference contains personal reading material. This round of automated verification ran on the desktop.

## Implementation order

1. **Selection, dictionary and note navigation.** Start with a linked note and two small dictionaries in an authored EPUB. Compare the action surface, each nested back step, the exact anchor, the selected quotation and saved result state. Repeat the selection subset on embedded PDF text and OCR.
2. **Landscape and bottom typography.** Verify viewport transforms, input geometry and RTL spread order in each supported orientation. Compare the remaining typography controls under the same fonts and dimensions.
3. **Contents, book map and footer.** Give each consumer the same effective chapter list, test custom and publisher outlines, then add depth, chapter-length and progress preferences. Check sparse outlines and mixed front matter.
4. **Provider and system verification.** Run the path matrix on EPUB, PDF and DjVu. Capture each visible overlay using an authored book. Include callbacks, exact saved locations, framebuffer checks and separate observations for physical buttons and e-ink refresh. A screenshot alone cannot establish persistence or gesture behavior.

## Documented behaviors

The Documents picker labels unsupported formats, oversized files and recognized protected
AZW containers. Damage inside an otherwise supported publication can first become
visible on opening a chapter. An upper swipe opens the upper menu by default and can
be configured to show both bars. [Reader instructions](../README.md#reading-on-kindle)


## Oasis release verification for Reader 0.1.10

All 396 integrated Reader tests passed on both the Mac and the Oasis. On the Kindle, the physical ARM build exercised both reading-bar entries for saved-mark search and opened a note attached to a word from a PDF text layer. In a separate test using the original 1,066-page PDF, Book map opened from Navigation. Browsing the map with the page buttons left the source unchanged. Selecting a page and returning restored the original reading frame. All three tests used isolated reading profiles.

On the Mac, eleven original EPUB entries produced 9,436 pages across 344 sections. All 9,433 available page anchors returned to their source page. The two blank publisher leaves and the missing image members in the damaged publication remain recorded in the [original-document comparison](real-document-verification.md). On the previous installed 0.1.9 package, all 117 readable Documents entries opened and resumed, with 212 interior section checks. The normal foreground test used an original EPUB and confirmed both Contents controls, a physical forward/back turn, and Exit to Launcher. The first sample immediately after loading differed from the settled frame. The settled reading area matched after each return.


## Oasis release verification for Reader 0.1.11

The integrated build passed 411 tests on both the Mac and the Oasis. Four additional original-document workflows ran separately in isolated profiles. In six EPUBs, Preview, Apply, save and reopen resolved the twelve surrounding text samples independently recorded by KOReader. In a 1,041-page PDF, Reader found the adjacent metadata, previewed page 32, opened it and returned to the prior view. The books and their original metadata retained their checksums. An EPUB highlight across two chapters and a PDF highlight across two pages each kept one saved note after reopening. Cancelling each edit restored the earlier frame. A separate DjVu comparison used publicly distributed books since the original collection has no DjVu files. [Original-document verification](real-document-verification.md)


## Oasis release verification for Reader 0.1.12

All 420 integrated tests passed on both the Mac and the Oasis. In eleven original EPUB entries, the Mac rendered 9,461 pages across 344 sections and returned all 9,458 available page anchors to their source pages. The independent typography checks used the publisher's paragraph and sibling structure. In the three original books with KOReader annotations, preview, repeat import and reopen retained the expected two highlights and one bookmark.

On the Oasis, tapping all sixteen external URI annotations in three original PDFs revealed the addresses independently extracted from the publications. The offline QR dialog and Copy preserved Reader's page and history. A separate four-PDF comparison verified wrapped phrase search and both zoomed reading modes against the installed KOReader. Screenshots in the repository use redistributable authored publications. [Original-document evidence](real-document-verification.md) · [Paragraph measurements](paragraph-indentation.md)

## Oasis release verification for Reader 0.1.13

On the Mac and the Oasis, 432 tests passed. Separate real-book runs held a word, opened its dictionary and checked all 37 returned entries, including headword-only results, for 13 selections against the installed KOReader. The books exercised four StarDict dictionaries, duplicate headwords, aliases, HTML and XDXF pronunciation. Closing each popup restored the same passage and selection. The tests retained the original books, dictionaries and saved profile. [Offline dictionary comparison](shared-dictionaries.md)

An original EPUB and a 1,066-page PDF exercised overlapping highlights, multi-page notes and page turns outside the popup. Two original EPUBs exercised Previous and Next matches beyond the first 100 results, including Unicode source offsets. [Directional search](reflow-search.md)

The full Mac chapter sweep used the actual Kindle publications. SHA-256 grouped 49 EPUB, AZW3 and MOBI file entries into 48 distinct editions. All 1,509 sections completed, with 27,643 painted pages and 27,638 exact page-anchor returns. The previously reported 130-entry device sweep remains a separate open-and-resume test.

## Reader 0.1.14 on the Oasis 3

The final Mac and ARM suites each passed 446 tests. Separate device tests exercised four installed dictionaries with global and per-book ordering on two original EPUBs, language-specific word breaks in a third, literal punctuation search, and regular expressions against installed KOReader. The original files and existing reading profiles were retained. [Dictionary controls](shared-dictionaries.md) · [Search comparisons](reflow-search.md)

The Mac rendered 27,652 pages in 1,509 sections across 48 distinct EPUB, AZW3 and MOBI editions. The remaining 31 illustration placeholders point to unavailable resources in one damaged EPUB. All 80 referenced GIF placements in three other books rendered. Both Reader and the installed KOReader GIF inspector produced the independent reference pixels for all 82 packaged GIFs, including two out-of-spine assets. [Illustration comparison](epub-gif-illustrations.md)

## Reader 0.1.15 on the Oasis 3

The Mac and Oasis each passed 456 automated tests. Across nine original EPUBs, both systems resolved all 3,238 available publisher page labels and followed 27 first, middle and last jumps. Eight intact editions agreed with KOReader on the order of every label. In the damaged edition, 927 destinations remained usable. [Publisher page numbers](publisher-page-numbers.md)

For searches in two original EPUBs, the Oasis returned the same 4,983 and 2,371 ordered matches as installed KOReader. The first, middle and last results opened at their source passages. For two editions that assign embedded fonts to regular, bold and italic text, all 31,258 examined Latin glyph groups used the intended face. [Search checks](reflow-search.md) · [Font comparisons](embedded-font-families.md)

## Reader 0.1.16 on the Oasis 3

The Mac and Oasis each passed 471 automated tests. In three original EPUBs, Rust matched 4,328 character-count page boundaries returned by the installed CREngine across three strides. The normal list followed 27 first, middle and last locations and returned to the starting passages. [Stable page tests](character-count-pages.md)

Four original PDFs agreed with installed KOReader on all 16 directional search displays and highlighted word counts. Five Kindle editions and an EPUB exercised embedded font loading and original source preservation. [Fixed-page search](fixed-page-search.md) · [Publisher fonts](kf8-publication-fonts.md)

The complete Mac reflow sweep rendered 27,745 pages in 1,509 sections across 48 original editions. [Original-document evidence](real-document-verification.md)

## Reader 0.1.17 on the Oasis 3

The Mac and Oasis each passed 478 automated tests. Four original EPUBs provided 30 paired glyph locations for comparison with installed KOReader. Reader reproduced all of its desktop displacements on the Oasis. KOReader agreed exactly at 24 locations and differed by two pixels at six. [Footnotes and formulas](inline-text-baselines.md)

Eight searches on two original PDFs matched the installed KOReader word-box counts. Two PDF reading-time checks agreed on remaining physical pages. At one EPUB passage, each reader reported its own reflowed page counts and agreed on the pace calculation. Four original PDFs exercised the print-image route or its full-decoding fallback. [Word boundaries](fixed-page-search.md) · [Reading time](reading-time-estimates.md) · [Print images](print-image-decoding.md)

The desktop sweep painted 27,741 pages in 1,509 sections across 48 editions.

## Reader 0.1.18 on the Oasis 3

The Mac and Oasis each passed 486 automated tests. In two original EPUBs, both Reader and installed KOReader moved all 1,606 rows of page content exactly 12 pixels after adjusting the horizontal margins. In five original EPUBs, the two readers agreed on the line decoration at all 36 sampled passages. [Page margins](reflow-page-margins.md) · [Publisher text decoration](publisher-text-decoration.md)

Four original PDFs exercised endpoint search. A further 36 Unicode search and case combinations in three original PDFs returned the same 31 word occurrences as installed KOReader. Reader used the same source ranges and coordinates on the Mac and the Oasis. The intersection with each KOReader word rectangle covered at least 98.2 percent of the smaller rectangle. [Fixed-page search](fixed-page-search.md)

The desktop reflow run inspected 1,509 sections and painted 27,741 pages across 48 editions.

## Reader 0.1.19 on the Oasis 3

The Mac and Oasis each passed 501 automated tests. Two original MOBI books exposed 59 embedded illustrations and 1,136 internal links, while all 7,107 previously indexed text blocks retained their positions. Both books opened, turned pages and resumed from the library picker. [Kindle book comparison](kindle-format-reading.md)

Dictionary selections from eight original EPUBs returned the same 77 visible definitions as installed KOReader across 55 inflected-word cases. Footer comparisons used two EPUBs and two PDFs. [Dictionary results](dictionary-word-forms.md) · [Status bar geometry](status-bar-overlap.md)

Reader and installed KOReader returned 360, 1,150, 4,131 and 5,000 results across four original PDFs. The fourth total reached the result limit. All four returned to the original viewport. The 1,066-page document took Reader 319 seconds to finish, compared with 44 seconds in KOReader. The first selectable result appeared in 0.64 seconds. [Search results and word-boundary differences](fixed-page-search.md)

The desktop run checked 1,509 sections and painted 27,779 pages across 48 distinct original reflowable editions.

## Reader 0.1.20 on the Oasis 3

The Mac and Oasis each passed 515 automated tests. Original EPUBs supplied 31 explicit interior page breaks and 36 requests to keep passages together. The Oasis reproduced all 16 checked repairs to split paragraphs and retained the original source positions. [Publisher page breaks](publisher-page-breaks.md) · [Paragraph ends](paragraph-ends.md)

Dictionary lookups found all 82 definitions from installed sdcv across nine spelling cases and recovered one independently verified headword. Holding a match on two original EPUBs and two original PDFs displayed the same emphasized words and nested chapter paths as KOReader. [Dictionary suggestions](dictionary-word-forms.md) · [Find result context](search-result-context.md)

Eight Kindle-format controls opened, turned pages and resumed in the native picker. The 58 distinct public HUFF/CDIC text records matched independent libmobi output. [Compressed Kindle reading](kindle-format-reading.md)

The desktop run inspected 1,509 sections and painted 27,911 pages across 48 distinct original reflowable editions.

## Cross-book saved marks

Reader adds a grouped browser for page bookmarks, highlights and notes across History, collections, selected books, archived records and chosen folders. Its simulator checks cover the normal source chooser, author selection, case-sensitive and Unicode searches, per-book date order, full-text previews, password retry and cancel, and saved source locations. Two original EPUBs and two original PDFs passed bookmark navigation and return checks in isolated Mac profiles. Twenty checks against the installed KOReader data and preview methods confirmed reference filtering, sorting, navigation and history-before-jump behavior. The Mac suite passed 558 library, 14 integration and four system tests. The full comparison retains open color and metadata filtering requirements. [Bookmark browser behavior and remaining gaps](bookmark-browser.md)

## Oasis foreground preflight

Run `scripts/verify-oasis-foreground.sh preflight` through the Kindle shell
before a foreground test. The probe checks active power, the supported grayscale
framebuffer, input device names, mounted user storage and Launcher availability.
On the Oasis 3 it reported the 1,264 × 1,680 display, stride 1,280, upright
rotation and the two input devices. It returned `foreground=busy` while an app
was open. An attempted capture from the ordinary Reader home produced no output.

The `capture` operation is for a Launcher-started Reader session with an
isolated `PRIMITIVE_READER_HOME` under `/mnt/us/reader/tests/*/foreground`.
Use an authored document. A successful call streams 1,680 rows of 1,280 bytes
from the visible framebuffer. Keep the first 1,264 bytes of each row for a
visible grayscale image. The helper checks the process and framebuffer again
before returning those bytes. The successful foreground capture, touch and
physical panel timing gates require a separate on-device run.
[Oasis probe and capture](../scripts/verify-oasis-foreground.sh)
