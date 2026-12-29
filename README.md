<div align="center">

<img src="icon.png" alt="Reader icon" width="110">

# Reader

**A native reader for books and documents on Kindle.**

[![CI](https://img.shields.io/github/actions/workflow/status/PrimitiveOS/kindle-primitive-reader/ci.yml?branch=main&label=CI)](https://github.com/PrimitiveOS/kindle-primitive-reader/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/PrimitiveOS/kindle-primitive-reader?label=release)](https://github.com/PrimitiveOS/kindle-primitive-reader/releases)
[![Tag](https://img.shields.io/github/v/tag/PrimitiveOS/kindle-primitive-reader?label=tag)](https://github.com/PrimitiveOS/kindle-primitive-reader/tags)
[![Licence: PolyForm Noncommercial 1.0.0](https://img.shields.io/badge/licence-PolyForm%20Noncommercial%201.0.0-blue)](LICENSE)
[![Stars](https://img.shields.io/github/stars/PrimitiveOS/kindle-primitive-reader?style=social)](https://github.com/PrimitiveOS/kindle-primitive-reader/stargazers)
[![Store downloads](https://img.shields.io/endpoint?url=https%3A%2F%2Fprimitiveos.github.io%2Fkindle-primitive-catalog%2Fv1%2Fbadges%2Fprimitive-reader.json)](https://primitiveos.github.io/kindle-primitive-catalog/v1/index.json)

[**Download**](https://github.com/PrimitiveOS/kindle-primitive-reader/releases/latest) ·
[**Install guide**](INSTALL.md)

</div>

---

## Preview

Choose a book, tap the upper middle of the page to see the reading bars, then adjust the page while the passage stays in view. Tap the page to hide the bars. **Exit** saves your place and returns to Launcher.

| Documents | Reading | Reading bars | Page settings |
| --- | --- | --- | --- |
| [<img src="docs/screenshots/documents.png" width="210" alt="Folders and books below the current book and reading progress">](docs/screenshots/documents.png) | [<img src="docs/screenshots/reading.png" width="210" alt="A page of text with the chapter and page location above a rule and Exit">](docs/screenshots/reading.png) | [<img src="docs/screenshots/reading-controls.png" width="210" alt="Compact top and bottom shortcuts with the passage still visible">](docs/screenshots/reading-controls.png) | [<img src="docs/screenshots/page-settings.png" width="210" alt="Font size bar with a numeric value, a slider and half-step buttons">](docs/screenshots/page-settings.png) |

| Book actions | Find in book | Select text | Dictionary |
| --- | --- | --- | --- |
| [<img src="docs/screenshots/reader-book-actions-sheet.png" width="210" alt="Book actions over the current page with shortcuts and four groups">](docs/screenshots/reader-book-actions-sheet.png) | [<img src="docs/screenshots/reader-find-inline.png" width="210" alt="Find bar above the passage with the current match highlighted and controls to step through matches">](docs/screenshots/reader-find-inline.png) | [<img src="docs/screenshots/selection.png" width="210" alt="Highlight, add a note, copy, look up or translate a passage">](docs/screenshots/selection.png) | [<img src="docs/screenshots/dictionary.png" width="210" alt="A definition next to its source passage with a close button and a link to other results">](docs/screenshots/dictionary.png) |

[**Explore the interface**](docs/reader-interface.md) · [Offline screenshot tour](docs/reader-tour.html) · [Settings](docs/screenshots/reader-controls.png) · [Search Documents](docs/screenshots/reader-library-search.png) · [Simulator checks](docs/simulation-review.md)

These images show the development version running in the desktop simulator. The downloadable release may look different.

### Where to find a feature

Tap the upper middle of a page to reveal both bars. **More** opens Book actions over the page in portrait or [landscape](docs/screenshots/reader-book-actions-landscape.png). Choose a shortcut or browse Navigation, Tools, Search or Library. **Settings** beside **Documents** opens reading preferences. Tap the page to hide the bars. Swipe up from the bottom to adjust the page while you read.

| I want to | Open |
| --- | --- |
| Find another book, change the sort order or see favorites | [Documents](docs/screenshots/documents.png) › Search field, View or Favorites |
| Save or unmark this page | Tap the bookmark beside Exit. A [filled bookmark](docs/screenshots/reader-bookmarked.png) marks a saved page. |
| Check the book map, start a timer or see reading statistics | [More](docs/screenshots/reader-book-actions-sheet.png) › Book map, Read timer or Reading statistics |
| Find a phrase in the open book | [Find](docs/screenshots/reader-find-inline.png) on the bottom bar. Use the arrows or Kindle page buttons to step through matches. |
| Jump to a page or percentage | [Go to](docs/screenshots/reader-goto-inline.png) on the bottom bar. Enter a target, then use the arrows to move one page at a time. |
| Jump to a chapter or pin a page | [Contents](docs/screenshots/reader-outline.png) on the bottom bar or More › [Navigation](docs/screenshots/navigation.png) › Pages |
| Change type size, margins or PDF zoom | [Text](docs/screenshots/page-settings.png) or View on the bottom bar |
| Choose fonts, styles and reading profiles | Settings › [Appearance](docs/screenshots/reader-appearance.png) |
| Adjust brightness or warmth | PrimitiveOS Quick Settings |
| Change tap zones or screen refresh | Settings › Reading › Page turns or Display › Screen refresh |
| Browse all preferences | [Documents › Settings](docs/screenshots/reader-settings-scroll.png) or Settings in a book |
| Find a setting by name | Tap the magnifying glass in [Settings](docs/menu-search.md) |

[Explore Book actions and reading shortcuts](docs/reader-interface.md#where-do-i-find-it)

## About Reader

Reader is a native Rust book and document reader for PrimitiveOS on Kindle.
It uses Parley for reflowable books and Hayro for PDF pages. The reading
workflows and format coverage are being compared with KOReader on the same
Kindle. Parity work covers local reading workflows, including explicit,
contextual Wikipedia and translation actions that preserve the book location.
Reflowable XHTML also has an initial MathML formula renderer; formula text
semantics, the configurable Math font role, and KOReader comparison remain in
the parity checklist.
Online book acquisition, remote sync or annotation services, Wikipedia
article-to-EPUB export, a general plug-in runtime or catalogue, and unrelated
utilities such as Terminal or shell access are outside the goal. Local
annotation export and reading-data migration remain in scope. Reading-specific
capabilities that KOReader packages as plug-ins can be implemented natively;
Reader will not add a general plug-in loader or catalogue. The
[scope checklist](docs/reading-parity-plan.md#scope-and-completion-checklist)
defines what counts toward completion.
[EPUB feasibility results](docs/epub-probe-results.md)

Bounded `.pptx` presentations now open as reflowable slide text with Contents
and safe web or internal slide links. The original slide canvas, images and
transitions are not rendered yet. [PPTX limits and coverage](docs/pptx-reading.md)

At fit page, Reader can decode large print-color PDF photographs at the resolution needed for the Kindle screen. Zoom selects the resolution again to preserve detail. [PDF image rendering](docs/print-image-decoding.md)

When you long-press an inflected English or supported Japanese word, Reader looks up its base form in each enabled dictionary. If the spelling and word forms have no entry, the popup suggests nearby spellings. You can close the popup while the search runs. Set the library or book preference in Dictionaries. [Dictionary popup and settings](docs/dictionary-word-forms.md) · [Japanese and Chinese word selection](docs/cjk-dictionary-selection.md)

Save separate text and page settings for new books under **Settings › Books › Document defaults**. Reset the current book explicitly, or clear a template for future books. Existing books retain their saved settings. [Document defaults](docs/document-defaults.md)

**Text › Spacing › Word expansion** redistributes part of the space on a justified line into the words. [Word expansion](docs/word-expansion.md)

The development candidate offers **Text › Type** presets and a decimal **More** picker for logical sizes 12–255. Existing books retain their saved pixel sizes. [Font controls, screenshots and rendering limits](docs/logical-font-size.md)

At the end of a book, Reader can show actions, mark the book as finished, open the next readable file or return to Library. [End-of-book actions](docs/document-end.md)

Use **More › Library › Move to archive** while reading to move the open book to a folder in Documents and retain its resume position and marks. [Archive workflow](docs/document-end.md#move-a-book-to-archive)

Choose **View › Sort** in Documents to browse by name, file type, last read, or reading progress. [Folder ordering](docs/document-end.md#choose-folder-order)

Choose when Reader saves your position, bookmarks and notes, or save them immediately from the reading tools. [Save reading data](docs/metadata-save.md)

Browse page bookmarks, highlights and notes across books from **More › Library › Bookmark browser**. Choose History, collections, selected books, archived records or a folder. Select books by author, series, language or keyword, and inspect available covers and descriptions. Preview a mark, then tap **View in book** to open its passage. [Bookmark browser](docs/bookmark-browser.md)

Open **More › Reading statistics** for daily reading history, a month calendar and hourly day timelines. Use Time range to browse weekly or monthly totals by book. Older screen-time totals remain explicitly undated. [Reading statistics and limits](docs/reading-statistics.md)

Publisher numeric references for quotation marks and dashes follow CREngine's compatibility table while preserving older saved positions. [Numeric character references](docs/numeric-character-references.md)

EPUB chapters can start a section on a fresh page and keep a heading with its opening paragraph when the publisher requests it. [Publisher page breaks](docs/publisher-page-breaks.md)

Use **Settings › Navigation settings › Custom hidden flows** to skip long notes or other source ranges while keeping links and explicit jumps available. Boundaries follow source locations when typography changes. [Controls, screenshots and comparison](docs/custom-hidden-flows.md)

In fixed-page books, Book map shows where you are and where you saved bookmarks and highlights. Open a group to see individual pages. [Book map on the Oasis display](docs/screenshots/fixed-book-map.png)

Preview a saved KOReader position before applying it, or extend a saved passage while keeping its note. [Position preview](docs/screenshots/koreader-position-preview.png) · [Extend an EPUB highlight](docs/screenshots/extend-epub-highlight.png) · [Extend a PDF highlight](docs/screenshots/extend-pdf-highlight.png)

Tap a PDF web link to inspect its address over the current page. **Copy** makes it available in Reader’s search and note fields for this session. **QR code** lets you scan it with another device. [Address preview](docs/screenshots/pdf-link-address.png) · [QR display](docs/screenshots/pdf-link-code.png)

**Settings › Display › Reading status bar › Overlap status bar** lets books, PDFs and comics fill the screen. Tap **Status** to reveal progress over the same page. [Status bar settings and screenshots](docs/status-bar-overlap.md)

The reading footer shows `Chapter x of y - Page m of n`, with the horizontal progress bar and vertical chapter ticks below and Exit at the far right. Choose a font, adjust the text size, add custom text, or save a status bar preset. [Oasis release capture](docs/screenshots/footer-release-oasis.png) · [Footer appearance](docs/footer-font-size.md) · [Custom footer text](docs/footer-custom-text.md)

Reading clocks, alarms, saved dates and the reading calendar follow the Kindle time zone. [Device clock and Oasis verification](docs/device-local-time.md)

Open **Contents** to expand chapter branches or search heading titles. Reader opens the branches leading to the current page. Use **Contents settings** to set the list density, entry size, dot leaders, and chapter lengths. **Previous chapter** and **Next chapter** use the active outline. [Contents](docs/searchable-contents.md) · [List settings](docs/contents-list-settings.md) · [Page labels and lengths](docs/contents-row-metadata.md) · [Chapter navigation](docs/chapter-navigation.md)

Publisher styling can keep a paragraph’s first or last lines together at a page break. [Paragraph settings and two-page comparison](docs/paragraph-ends.md)

Use **Settings › Appearance › Style tweaks** for live all-books defaults, per-book overrides and supported custom CSS. Review imported or edited CSS before applying it at the same reading position. [User styles, precedence and limits](docs/style-tweaks.md)

Use **Settings › Marks › Highlight style** to set how new passages appear. Tap a saved highlight and choose **Style** under its actions to change that passage. [Four highlight styles on a reading page](docs/highlight-drawing-styles.md) · [Named colors and margin note markers](docs/highlight-colors-and-note-markers.md)

Choose whether the selected-text actions appear at the top, center, bottom or beside the passage. [Selection dialog positions](docs/selection-dialog.md)

In **Settings › Marks › Long-press on text**, choose what a held word does. By default, holding a single word opens the local dictionary; turn that option off to use another default such as highlight, note, translation, Wikipedia or full-text search. [Long-press actions and current parity](docs/long-press-behavior.md)

Set **Highlight style and color prompt** to choose an appearance for each new mark. It stays off by default; Style, Color, and Style and color open a small chooser over the page. [Style chooser](docs/screenshots/highlight-style-prompt.png) · [Color chooser](docs/screenshots/highlight-color-prompt.png)

Use the book's color for temporary selections, or confirm **Apply to all highlights** to restyle its saved passages together. Filter the bookmark browser by color, and choose several colors when exporting highlights. [Selection and highlight workflows](docs/highlight-workflows.md)

Tap a saved passage to read its note. When marks overlap, Reader shows the matching passages so you can choose one. In **Find**, the arrows start at your current passage. [Overlapping highlights](docs/screenshots/overlapping-highlights.png) · [Note on the page](docs/screenshots/tapped-note.png) · [Find from this passage](docs/screenshots/nearby-find.png)

Read with publisher fonts on supported Kindle editions, or find the previous or next matching page directly from the current PDF or DjVu view. [Embedded font support](docs/kf8-publication-fonts.md) · [Fixed-page search](docs/fixed-page-search.md)

Open **More › Read timer** for a countdown or a local clock alarm. You can repeat an interval or dismiss the message and return to the same passage. [Read timer controls](docs/read-timer.md)

The reading footer can estimate how long the current chapter or book will take. Superscripts and subscripts follow the publisher's text, keeping footnotes and formulas legible. [Reading time](docs/reading-time-estimates.md) · [Sample reading page](docs/screenshots/inline-scripts.png)

Reader keeps the reading library local. Add books through Documents and Files. The current source has no online book acquisition or remote progress-sync implementation; local backup, restore, and reading-data migration remain available.

Back up book records together with local reading controls, profiles, vocabulary and daily history. Restore previews each saved component; existing local settings stay skipped until you choose replacement. [Backup scope, controls and recovery](docs/reading-data-backups.md)

## Reading on Kindle

Install Reader from PrimitiveOS Store or follow the manual install guide.
[Release downloads](https://github.com/PrimitiveOS/kindle-primitive-reader/releases) · [Install guide](INSTALL.md)

- Browse Documents one folder at a time. Rows show a folder or file icon and
  each file's type and size. Reader labels unsupported types, oversized files and
  protected AZW books in the list. A damaged book can report an error when opened.
  Tap the arrow beside the folder name to go up. Search the current folder by title,
  author or filename in the field above the list. Tap a match or choose **Find**
  to keep browsing the filtered list.
  Tap the three dots beside a book for **Book details**. **View** switches layouts.
  **Continue reading** on the Documents screen returns to your saved passage.
  Inside an extracted `.epub` folder, **Read this book** opens the publication.
  Choosing one of its XHTML chapters opens that chapter with its illustrations and links.
- Tap the upper center of the page to show the reading bars. For the upper menu
  alone, use the default downward swipe just below Launcher’s system gesture area.
  Use **Settings › Reading › Menu activation** to show both bars.
  **More › Navigation** has
  contents, bookmarks, location history, a book map, page previews, and
  automatic page turns with saved preset or custom intervals and an adjustable
  signed scroll distance. Zoomed fixed-page AutoTurn also has configurable
  horizontal and vertical overlap and reading direction. Manual page buttons
  and page-turn tap zones use those same saved settings to pan through enlarged
  PDF and scan pages before advancing. [Manual fixed-page pan](docs/screenshots/fixed-manual-pan.png).
  **More › Search** has full-text and bookmark search, recent
  queries, a typed dictionary lookup, and [vocabulary review](docs/vocabulary-review.md)
  with reading context, due dates and per-word undo.
- Swipe up from the bottom edge to reopen the last formatting panel for the
  current format. Text controls include font size, line and word spacing,
  [CJK character width](docs/cjk-width.md),
  [independent page margins](docs/reflow-page-margins.md), facing pages,
  [numeric contrast and weight](docs/font-contrast-and-weight.md), screen settings, and font profiles. Fixed-page
  controls include fit, zoom, rotation, scroll mode, and available scan tools.
  Make adjustments with the page visible. Tap the upper center to show both
  bars. Tap the page to dismiss them. **Exit** returns to Launcher.
- Use the Kindle's page buttons, tap the outer thirds of the page, or swipe.
  Text settings switch between paged and continuous reading in horizontal EPUBs.
  Supported `vertical-rl` chapters use right-to-left columns and page turns.
- **Settings › Display › Screen refresh** offers Never, every page, every six pages, KOReader's three custom
  defaults (12, 22, and 99 pages), and every chapter. Edit custom intervals
  from -1 (every chapter) to 200 pages; 0 means Never. Night pages can use
  separate preset and custom rates or follow the regular setting. Reader
  retains the older ten-page preference when opening existing settings.
- Choose **More › Navigation › Pages › Thumbnails** to browse thumbnails across EPUB chapters or
  a fixed-page document. Open a preview and return with Previous location.
- Open **Contents** from either reading bar. For EPUBs that omit their main table of
  contents, Reader can show the publisher's landmarks or printed page numbers.
  Choose **Generated outline** to browse book headings or chapter starts.
  [Landmark navigation and screenshot](docs/epub-landmarks.md)
- Long-press a framed panel in a single-page comic view to inspect it at a
  larger size. Done returns to the same page and zoom.
- At the end of a comic, Next comic opens the following archive in the same
  folder in natural filename order.
- Open a protected PDF with its document or owner password. Reader remembers
  your reading position and asks for the password again when you reopen the book.
  [Supported PDF encryption and password prompt](docs/protected-pdf.md)
- In a PDF or DjVu, search forward or backward from the visible page. **From start** and **From end** jump to the first earlier or last later match. Reader highlights each matching word and can return to the original viewport. **Find all** lists up to 5,000 occurrences, with page buttons and first/last shortcuts. [Fixed-page search](docs/fixed-page-search.md)
- In **Find all**, matching words appear in bold. Hold a result for its page and chapter path, then dismiss it with a tap or page button to return to the same row. [Result list and context preview](docs/search-result-context.md)
- Choose **Highlights** for highlighted passages and their notes. **Bookmarks** includes saved pages too. Find import and export below the saved entries.
- Open **More › Search › Find bookmarks**, or **Bookmarks › Find bookmarks** on the lower bar, to search page marks, highlighted passages and notes. Select the categories you want and switch on **Case sensitive** for an exact-case match. A result opens its passage in an EPUB or PDF.
- Hold a word to select it, then tap another word to extend the selection. Tap **Find** to search for the selected words throughout the book. A long selection opens an editable search excerpt.
  Use the selection popup to add a highlight or note, or look up a word in an
  installed offline dictionary.
  Definitions open over the current page, away from the selected words when
  space allows. Tap **Results** to choose a headword and dictionary. Swipe up
  to read more of an entry or sideways to switch results. **Find** jumps to
  matching text in the current definition. Hold a word inside a definition
  for another lookup. Use the cross in the corner to close a lookup. Hold it to return directly
  to the selected passage. **Wikipedia** previews the current headword before
  sending a request. Choose a preferred installed dictionary under **Settings › Lookup settings › Dictionaries**.
  [Result chooser](docs/screenshots/dictionary-sources.png) · [Find in a definition](docs/screenshots/dictionary-find.png) · [Nested lookup](docs/screenshots/dictionary-nested.png)
- **Wikipedia and translation** open over the selected passage. Search also includes
  typed Wikipedia topics, online lookup history and Translate page for selectable
  documents. The sheet previews the text and names the provider. Tap Search or
  Translate to send it. Choose the Wikipedia edition or translation languages
  before sending. Google Translate supports automatic source detection. MyMemory
  requires a source and target language. Cancel returns to the book.
  Wikipedia shows ranked introductions, the full article when available and
  paged text. Both providers can limit requests. Reader sends a request to the
  provider you choose. Online history lets you clear saved queries and switch
  recording off.
- Hold a local EPUB illustration to open it for zoom and pan. Done returns
  to the same passage.
- Search with or without case matching. **Ignore accents** finds a word such as
  *café* when you type *cafe*, and highlights its original spelling. Title and filename search also covers
  authors cached as books are opened.
- Hold a book in Library to set its reading status, add it to Favorites, or
  organize it into collections. Create collections from **Documents › Library**.
  Book details shows available EPUB series information, the cover preview, and
  local time spent on the reading screen.
- Tap **Settings** beside **Documents** while reading or open it from the file browser.
  Browse the full-width sections or search by name. Launcher manages
  the theme and rotation. Use system Quick Settings for front light and warmth.
- Tap the field above the folder list to search by title, author or filename.
  Results appear as you type. Tap a match to open it, or confirm to browse the
  filtered list. The clear button restores the folder.
- Tap the page to hide the bars. **Exit** on the reading bar, in the footer or in
  Documents saves your place and closes Reader.
- Copy a TTF or OTF of up to 12 MB to `reader/data/fonts/`. Pick it from Text ›
  Reading font. Use the font override in Text settings to apply the reading font
  when the book specifies its own fonts.
- Text › Hyphenation offers Automatic, Authored and Off. In horizontal text,
  Automatic uses the book’s US or British English spelling, including local
  language changes. Search and selection keep the original word across lines.
  In Text › Style, turn on Custom rules to edit a selected word’s breaks for
  its language. Long-press the word and tap Hyphenate.
  [Compare both page layouts](docs/english-hyphenation.md) · [Word break editor](docs/screenshots/custom-hyphenation.png) · [Optional hyphenation patterns](docs/multilingual-hyphenation.md#optional-armenian-patterns)
- Save a named preset in Settings › Appearance › Reading profiles and apply it to another book.
- The optional top status header counts rendered pages across supported EPUBs.
  [Page numbering and supported layouts](docs/whole-book-screen-pages.md)
- Open Settings › Reading › Links to set tap behavior, enlarge the tap area around local
  links in reflowable books, or enable swipes to follow a link and go back.
  More › Navigation › Links on this page lists links on the visible page. [Link controls](docs/link-taps.md)
- Choose Large window or Justify text in Settings › Lookup settings › Dictionaries to change the
  dictionary popup. [Dictionary settings and screenshots](docs/dictionary-popup-display.md)

Open Contents from either reading bar to see your current section in a long EPUB or PDF. Following a PDF link with an authored position brings that point into view when zoomed. [Current section](docs/screenshots/current-contents.png) · [PDF link target](docs/screenshots/pdf-link-destination.png)

Numbered and bulleted lists preserve their markers and nesting. In supported EPUB and Kindle tables, text stays under its column heading as the type size changes. Links, selection and bookmarks use the same source positions in both layouts. [List example](docs/screenshots/publisher-lists.png) · [Table example](docs/screenshots/publisher-table.png)

## Development status

The [KOReader controls checklist](docs/koreader-controls-parity.md) traces
Reader's controls to the KOReader v2026.07.1 source and the Oasis captures.

Reader 0.1.0 passed 249 ARMHF tests on a Kindle Oasis 3 running firmware 5.18.2.
An automated session opened Markdown and DOCX from Files 0.1.2, checked page
turns and resume, and returned to Launcher using both exit controls. The
bundled English OCR worker also recognised a grayscale test passage on the
device. [Reading parity and device results](docs/reading-parity-plan.md)

The table describes the current source candidate. Recent additions, including
ODT/DOCM, expanded TIFF support and the partial Vietnamese interface, have had
build-only checks and are not yet verified or released. The
[reading parity plan](docs/reading-parity-plan.md) tracks their limitations and
the deferred simulator and Kindle acceptance work.

| Format | Current implementation |
| --- | --- |
| EPUB 2 and EPUB 3 reflow | [Publisher page numbers](docs/publisher-page-numbers.md), [character-count pages and per-book defaults](docs/character-count-pages.md), publisher navigation, local links, saved text positions, per-book typography, bookmarks, search and notes. Embedded GIF diagrams retain their intrinsic dimensions and open at full size. Linked static SVG and short horizontal ruby annotations render within documented limits. [GIF illustrations and limits](docs/epub-gif-illustrations.md) |
| Fixed-layout EPUB 3 | Static XHTML and supported SVG spine pages, contents, zoom and rotation. Publisher page progression and facing-page hints control spreads. |
| PDF | Page turns or continuous scrolling, printed page labels, local outlines and links, bookmarks, passwords, page, width and height fit, crop, zoom, pan and rotation. Embedded text supports search, selection, highlights and notes. |
| DjVu | Fixed pages, crop, embedded text with search and annotations, and [publisher contents](docs/djvu-contents.md) with named page destinations |
| CBZ, CBT, CBR, JPEG, PNG, BMP, GIF and portable anymaps | Natural comic page order, single pages or two-page spreads, and selectable reading direction. CBT accepts standard uncompressed USTAR entries. CBR accepts supported single-volume, non-solid RAR4 and RAR5. Standalone animated GIFs offer bounded frame navigation; GIFs in comics use their first frame. Portable anymaps include PBM, PGM, PPM and PAM. [Animated GIF limits](docs/animated-gif-pages.md) |
| ZIP and RAR archives (.zip, .rar) | Browse nested supported standalone documents through Library-style folders, with archive and member type/size details. ZIP supports stored and deflated members; RAR supports bounded, non-solid, unencrypted, single-volume RAR4 and RAR5. Reader extracts only the selected member to its private cache, leaves the archive unchanged, and excludes generic nested archives. [Archive reading limits](docs/archive-reading.md) |
| SVG | Static geometry and local gradients in standalone files, linked EPUB illustrations, and fixed-layout EPUB pages. |
| JPEG 2000 (.jp2 and .j2k) | Open a grayscale or color still image directly from Library or read it as a comic page. Supports lossless and lossy Part 1 images with up to 16 bits per component. [Simulated Kindle page](docs/screenshots/jpeg2000-beacon.png) |
| JPEG XR (.jxr, .wdp and .hdp) | Open standalone images and comic pages with bounded decoding, grayscale output, alpha compositing and stored orientation support. [Format limits and implementation](docs/jpeg-xr-reading.md) |
| ICO and QOI | Open a bounded icon image or lossless QOI image from Library and supported comic archives. [Format limits](docs/icon-qoi-reading.md) |
| Farbfeld (.ff) | Open lossless 16-bit RGBA Farbfeld images as bounded grayscale pages in Library and supported comic archives. [Format limits](docs/farbfeld-reading.md) |
| TGA (.tga) | Open uncompressed and supported compressed Targa pages from Library and comic archives through the same bounded grayscale image path. |
| WebP and TIFF | Lossy, single-image VP8 WebP. Bounded single-page TIFF strips support grayscale, bilevel, indexed and RGB data, selected alpha formats, orientations 1–8 and several compression methods. [TIFF limits](docs/tiff-packbits.md) |
| TXT, HTML/XHTML/XML, HTMLZ, Markdown, FB2 and FB3 | Shared text search and reading positions. Generic XML displays its markup as readable source text, while XHTML is rendered as a document and FictionBook XML is recognized by its namespace. The current candidate accepts bounded TXT/LOG books up to 2 MiB and sections larger documents; older accepted files retain their existing conversion path. Single-document HTMLZ archives use local illustrations and stylesheets. FB2 preserves section navigation and supported embedded images, including ZIP and gzip packages. FB3 reads local package images, nested sections and linked notes. Markdown builds a contents list from headings and can load bounded local images, including from supported ZIP archives. [Large text limits](docs/large-text-reading.md) · [FB3 reading](docs/fb3-reading.md) |
| MOBI, PalmDOC and AZW3 | DRM-free legacy MOBI with publisher contents, paragraph alignment, HTML font sizes, embedded illustrations and local links, and PalmDOC text. Hybrids open their readable legacy edition and can fall back to supported KF8. Legacy MOBI and reflowable KF8/AZW3 open uncompressed, PalmDOC and HUFF/CDIC text. KF8 supports nested publisher contents with in-chapter destinations, local links, KindleGen stylesheets, JPEG, PNG, first-frame GIF and supported SVG artwork. Large chapters open in bounded sections that retain link destinations. |
| DOCX and DOCM | Supported Strict and Transitional Word documents, with text, headings, basic emphasis, table reading order, bookmarks and supported local images. DOCM active content is not executed; some embedded objects and controls are unsupported. [Word reading limits](docs/docx-reading.md) |
| ODT | A bounded OpenDocument Text subset with metadata, headings, lists, tables, local images and supported formatting. Long books use section splitting with conservative saved-state mapping. [ODT support and limits](docs/opendocument-text.md) |
| XLSX | A bounded, read-only reflowable text view in workbook sheet order, with cell references, shared and inline strings, cached formula values and safe links. It does not calculate formulas or reproduce spreadsheet formatting and print layout. [Supported subset and limits](docs/xlsx-reading.md) |
| CHM | Static help topics in single archives, with nested contents, headings, links and local JPEG or PNG illustrations. |
| RTF and TCR | RTF preserves paragraphs and basic character styling. TCR opens bounded 8-bit dictionary-compressed text in the reflow reader. |
| StarDict | Reader discovers existing dictionaries in `koreader/data/dict/` and `koreader/data/dict_ext/` alongside `reader/data/dictionaries/`. Select a word to see its offline definitions. In reading settings, choose the default sources and their order, or prefer dictionaries for one book. Gzip indexes, indexed dictzip data and synonym entries are supported. [Offline dictionaries](docs/shared-dictionaries.md) |

In Library, open Reading data to export or preview and restore a local backup
of progress, per-book settings, bookmarks and annotations.
Choose **Reading data › Export highlights** to collect quotations and notes from
History, selected books or collections. Export KOReader JSON, text, Markdown or
HTML with source locations and saved creation times. [Library exports](docs/library-highlights-export.md)
From Highlights, export quotations and notes as text, Markdown or HTML. Reader
can import visible embedded highlights from supported unencrypted PDFs up to
16 MiB and save a separate annotated PDF with the original annotations intact.
Use [Go to](docs/go-to-page.md) above the open page with a physical page number, a printed PDF or EPUB label, or a document percentage
such as `75%`. When both numbers and labels are numeric, type `label ` before
the printed number. For reflowable books, Reader estimates the whole-book
position from chapter lengths. The Pages grid browses other chapters while
keeping your place until you choose a thumbnail. Use History to return to
an earlier jump.

Find results offer previous and next match controls. Previous location returns
to the passage where you began exploring the results. Use Reading controls to
disable page turn taps while keeping swipes and physical page buttons available.

Use Contrast on the fixed-page reading bar for dim scans.
Columns enlarges each column of a clear two- or three-column PDF or DjVu scan.
Use the page buttons to move between columns and Done to return to the saved view.
PDF and DjVu can open in a reflowed text view that advances across pages with
embedded or previously recognized text. The current OCR package scripts bundle
English and Vietnamese and can use additional locally installed Tesseract
models to recognize scans.
Reflow scan uses the original word images from a page after OCR and supports
horizontal left-to-right text. [Offline OCR build](docs/ocr-build.md)

Open **Bookmarks › Import KOReader annotations** to import a JSON file for the current book. Reader previews uniquely matched quotations and reports unresolved
entries before applying the import. [KOReader JSON exporter](https://github.com/koreader/koreader/blob/042d9b39d4835408121970229cc37624e4f794bc/plugins/exporter.koplugin/target/json.lua)

To bring in marks kept beside an EPUB, open **Bookmarks › Import marks saved beside this book**. Reader previews the bookmarks and exact highlighted passages it can locate in this edition. Review them and tap **Add matched marks**. Repeating the import keeps a single copy. If a saved highlight points to different text, it counts as unavailable. [Annotation preview](docs/screenshots/koreader-mark-preview.png)

Open a book and choose **More › Tools › Import KOReader position**. Reader looks for KOReader’s metadata beside the book. For example, `Harbor.epub` uses `Harbor.sdr/metadata.epub.lua`. Preview the destination and choose **Apply reading position** to move there. Reader checks the edition fingerprint and leaves KOReader’s data in place. For metadata kept elsewhere, copy it to `reader/data/koreader-progress.lua` and choose **Reading data › Import a copied KOReader position**. Fixed-page imports also check the page count. For reflowable EPUBs, Reader understands supported EPUB CFIs and normalized CREngine positions saved with DOM version 20240114. [Verified EPUB imports](docs/real-document-verification.md#restoring-koreader-epub-positions)

To extend a saved highlight, open it in **Highlights**, select **Extend highlight**, turn to the other end of the passage, and tap a word. **Apply** saves the expanded highlight with its note. **Cancel** returns to the original selection. Text selections can cross chapters. In supported fixed-page books they can cross pages with selectable text.

The formats and workflows above are development features. The
[reading parity plan](docs/reading-parity-plan.md) lists the remaining work and
the acceptance checks for each feature. See [packaging instructions](INSTALL.md)
for a local ARMHF build.

## Reading controls

| Reading task | How it works |
| --- | --- |
| Preview an EPUB footnote | In Settings under Navigation settings, turn on **Footnote previews** and tap a note reference. Hold a word for its definition, close the note to keep reading, or choose **Open in book** and use **Previous location** to return. [Footnote preview](docs/screenshots/footnote-preview.png) |
| Track progress | Tap the footer for progress or time left in the chapter or book. Hold it to preview a position, return to your start, or choose where to continue. [Skim workflow and screenshot](docs/skim-navigation.md) · [Reading-time estimates](docs/reading-time-estimates.md) · [Footer screenshot](docs/screenshots/reading-footer.png) |
| Customize touch | Assign an action to a corner tap, hold or edge swipe in Reading gestures. [Gesture grid](docs/screenshots/reading-gestures.png) |
| Edit the outline | Add a named entry at a reading location and jump back from Contents. Hold a PDF thumbnail in Page browser to add or edit a chapter on that page. [Custom contents](docs/contents-list-settings.md#edit-a-pdf-chapter-from-page-browser) |
| Read a scan | Straighten a tilted PDF or DjVu page. Run offline OCR when the embedded text is missing or inaccurate. [Scan controls](docs/scan-controls.md) |
| Look up a passage | Open a dictionary, Wikipedia or translation from the selection sheet. Online lookup requires choosing a provider action. [Lookup controls and privacy](docs/online-lookups.md) |

## Design documents

[Illustrated interface guide](docs/reader-interface.md)

| Document | Contents |
|---|---|
| [System architecture](docs/architecture.md) | Rendering, document positions, persistence, and Kindle integration |
| [Requirements and KOReader parity](docs/requirements.md) | Kindle workflows, parity scope, and acceptance criteria |
| [Execution plan](docs/execution-plan.md) | EPUB feasibility experiments, device verification, and release milestones |
| [Reading parity plan](docs/reading-parity-plan.md) | Feature-by-feature Kindle implementation and acceptance checks |
| [EPUB probe](docs/epub-probe.md) | Commands for comparing the two renderers on desktop and Kindle |
| [EPUB feasibility results](docs/epub-probe-results.md) | Oasis 3 measurements, current engine choice, and remaining validation |

## Downloads

The badge at the top shows the number of Store downloads. It counts GitHub downloads of this app's release packages, across all versions and architectures, and is refreshed daily from the [Store catalog](https://primitiveos.github.io/kindle-primitive-catalog/v1/index.json).

## Licence

Project-owned software uses [PolyForm Noncommercial 1.0.0](LICENSE). Project-owned
documentation and artwork use [CC BY-NC-SA 4.0](LICENSE-DOCS). Third-party
dependencies retain their own terms.
