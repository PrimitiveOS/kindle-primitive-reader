# Changelog

## Unreleased

- Keep [one row above the page](docs/reader-interface.md#where-do-i-find-it). Settings beside Documents opens preferences. Tap the bookmark beside Exit to save or unmark a page. Tap the page to dismiss the bars and use Exit to leave Reader.
- Tap More for [Book actions](docs/screenshots/reader-book-actions-sheet.png) over the open page. Check book details, the book map or reading statistics, start a timer, look up a word or translate a supported page. Open Navigation, Tools, Search or Library for the full lists.
- Jump to a page with [Go to](docs/go-to-page.md) above the open book. Keep the destination in view while stepping through pages.
- Open the same [Settings sections](docs/screenshots/reader-controls.png) from Documents or a book. Use the magnifying glass to find a preference by name and see its location before changing it. Back restores your previous scroll position.
- Search Documents from a single-line field. Tap live matches above the keyboard or keep the results as a filtered list.
- Search the open book [above the page](docs/screenshots/reader-find-inline.png). Step through highlighted results with the arrows or Kindle page buttons and close Find at the passage you want.
- Use one segmented bar for font size, including half steps and numeric entry. Front light and warmth stay in system Quick Settings.
- Added Recently read and Favorites to Documents. View includes Sort. Settings is the single entry for preferences. Book details keeps the description near the title.

- Redesigned [Reader's interface](docs/reader-interface.md) for browsing, reading, finding a passage and taking notes. Documents shows progress and a shortcut to book details. Page adjustments keep their tabs in place along the bottom.
- Placed chapters before the outline tools and separated search options from navigation.
- **Highlights** shows passages and their notes. **Bookmarks** includes page marks too. Both put the content before import and export.

- 0.1.57: chapter layout is about 40% faster with the same pages (on the Mac, all chapters of a 1,393-page book: 1,211 ms to 720 ms). Font selection reads each face's metrics once per paragraph instead of once per character, and the word-boundary ink-collision pass skips paragraphs and lines that hold a single source text node and word pairs whose glyph boxes are apart. The 36-book corpus gives the same results, and debug builds still check every skipped pair.
- 0.1.56 (0.1.55 was not installed): a saved page no longer hides a highlight or bookmark made after it was captured; italic letters ending a line keep their overhang in the margin instead of being clipped, while backgrounds keep the text column (both found by device testing). Includes the parity workspace's dictionary fixes.
- 0.1.54: contents entries and links into a damaged chapter open its recovery page; footnote markers whose notes are kept out of the page open their popup; a doubled space after list markers in joined notes is gone; a cross-chapter highlight end can move back to a chapter start; tapping past a passage extends it by whole words (as KOReader); Book details shows the description of a book never opened; Catalan label fixes. Real-book checks: contents and links land on 36/36 books, and highlights keep their text across font, margin and reopen.
- Show the page a book was left on as soon as it is reopened. After the reading screen has been idle for 0.8 s with nothing drawn over the page (about 85 ms to capture on the Kindle), Reader keeps a picture of the screen; closing the book or saving (exit, sleep) writes it to `data/resume-pages` (PNG, newest 16 kept). Reopening the same EPUB in portrait shows the picture at once and lays the chapter out right after; input during that time acts on the real page. The picture is used only when the Reader version, book file, saved position, book preferences, reading controls, fonts, theme and rotation all match (`src/app/resume_page.rs`; host tests check that the picture equals the real page and that stale or changed layouts are not shown; device timing pending).
- Keep Reader's run copy on the ext3 `/var/local/primitive-reader` instead of the 64 MiB `/var` tmpfs, which could no longer hold the binary beside the system's files (41.8 MB free against a 46 MB 0.1.51 binary). The WOFF 2 worker is now copied beside it, so the decoder Reader looks up next to its own executable is found (the previous script left it behind). The copy is replaced only when an installed program's size or modification time changes (`deploy/Reader.sh`; simulated on the Mac, device run pending).
- Preserve nested MathML `box`, `roundedbox`, and `circle` enclosures in their own formula layout boxes with stylesheet-inspired padding and inherited ink color; unsupported nested partial-edge/strike forms remain readable without a frame (`src/mathml.rs`, `docs/mathml-reading.md`; regressions authored, not run).
- Match CRE's simple MathML 3 `menclose` framing for formula-wide enclosures, including edge borders, box variants, actuarial/madruwb corners, horizontal strike and stylesheet-inspired padding. Nested and inline enclosures remain on the readable fallback (`src/mathml.rs`, `docs/mathml-reading.md`; regressions authored, not run).
- Place floated raster images inside bounded nested text-float children using a child-local contour and an exact inline anchor. Image references may pass through transparent inline ancestry and one floated text child; simple decorated text wrappers can remain in that child layout when image sizing matches the precomputed CSS float geometry. Multiple floated ancestors, geometry-bearing image wrappers, cross-paragraph decorated children, and geometry mismatches still use fallback. The candidate and its source-mapping regression are uncompiled and unverified (`src/float_layout.rs`, `src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`, `src/parley_layout.rs`).
- Render bounded Ruby annotations and nested styled inline/block wrappers in cross-spine EPUB footnote bands through the normal source-mapped layout. Cap each note at 256 elements, 32 annotations and 2 KiB of annotation text; retain up to four raster or self-contained static SVG images with a 512 KiB aggregate asset cap. SVGs with nested image resources, computed tables, floats, nested lists and other unsupported structures remain on the original link path. Regressions authored but not run (`src/footnotes/cross_part.rs`, `src/footnotes/in_page.rs`).
- Recognize bounded cross-spine EPUB note targets from KOReader's `type` tokens and ARIA `doc-*note` roles regardless of the root element tag. Simple text, including a root list item marker, retains source mapping; richer note content still falls back. Regression authored but not run (`src/footnotes/cross_part.rs`, `src/footnotes/in_page.rs`).
- Accept publisher and user CSS `word-break: break-word`, matching CRE's normal word-breaking mode and emergency wrapping (`src/book_style.rs`; parsing and layout comparison remain deferred).
- Restrict the Unicode joining-script safeguard in source-node ink correction to the actual boundary glyph clusters, allowing correction elsewhere in mixed-script words when joining text is not at the boundary. Add a regression for nonjoining Latin edge clusters around an interior joining character; compilation and the regression remain deferred (`vendor/parley/src/layout/word_spacing.rs`).
- Keep `::before`/`::after` paragraph-edge text and its typography when a bounded text inline-block shares the host flow, provided source text stays contiguous. Child-generated content and host images exactly at a pseudo edge retain fallback; DOM-owned child images still map through the child layout. Regressions check both edge texts with atomic geometry, a child image and a full-line host image and remain unrun (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`, `src/parley_layout.rs`).
- Keep styled generated pseudo text between ordinary host text runs when a bounded text inline-block shares the paragraph, while preserving source mapping around the generated insertion. Co-flow is capped at 64 KiB and 64 internal insertions per paragraph. Insertions inside an atomic child, at its ambiguous boundaries, or inside ruby/first-letter ranges retain fallback. The regression checks internal typography, paragraph-edge content, and the atomic box; it is authored but unrun (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`, `src/parley_layout.rs`).
- Keep generated paragraph-edge text in the same inline-block host layout as non-overlapping ruby bases and unambiguous host images; DOM-owned child images can remain at the same source boundary as a paragraph pseudo edge because they map inside the child. Restore the legacy generated-text fallback when the inline composition cannot be used. The ruby/image regressions are authored but unrun (`src/parley_layout.rs`, `src/parley_layout/inline_blocks_tests.rs`).
- Keep a bounded full-line raster image outside a text inline-block in the same projected host paragraph, alongside atomic text boxes. Preserve its source offset, illustration record and hit position; images inside the atomic range remain assigned to the child layout. Added an unrun source and placement regression (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`, `src/parley_layout.rs`).
- Resolve `::first-letter` across adjacent visible DOM text nodes, then preserve a range crossing one text inline-block boundary by shaping the child and adjacent host portions with the same pseudo style. Drop-cap placement, multiple boxes and ranges with host text on both sides keep fallback; the split-range geometry regression is authored but not run (`src/flow_projection.rs`, `src/book_style/pseudo.rs`, `src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`).
- Apply non-percentage fixed `height` and `max-height` to bounded text-only inline-blocks when the resolved content box contains the complete child layout, including border-box edge deductions. Percentage constraints and cases requiring overflow or clipping retain fallback; regressions are authored but not run (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`).
- Keep a simple full-line raster image inside a bounded text-only inline-block when its rendered width fits the child content box; retain the image record and nested position. Overwide child media keeps fallback; source/selection regression authored, not run (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`, `src/parley_layout.rs`).
- Apply non-percentage CSS `min-height` to bounded text-only inline-blocks, extending the content box while accounting for padding and borders in border-box mode. Percentage height constraints and cases requiring overflow/clipping retain fallback; regressions are authored but not run (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`).
- Apply CSS `min-width` and `max-width` to bounded text-only inline-blocks, accounting for content-box versus border-box width and retaining fallback when the minimum exceeds the containing width. Width and selection regressions are authored but not run (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`).
- Keep text-only inline-blocks atomic for longer content, raising the per-box text bound from 1 KiB to 16 KiB and adding a 64 KiB aggregate paragraph bound. Source/selection regression authored, not run (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`).
- Expand bounded native/CSS inline-table co-flow from 8 to 16 rows and columns while retaining the 64-cell and geometry guards; add nine-column and sixteen-row source-flow regressions. Neither regression has been run, and larger grids, inline mixed media, and nested geometry remain open (`src/parley_layout/note_inline.rs`, `src/parley_layout/inline_blocks/note_table.rs`, `src/table_widths.rs`).
- Keep package image links in vertical Japanese chapters: a simple linked image remains a full-page illustration, and taps inside its displayed bounds return its href for normal Reader navigation. Compound, floated, cleared, inline-SVG and MathML media keep the existing fallback; the focused regression is authored but unrun (`src/lib.rs`, `src/vertical_layout.rs`).
- Compose simple nested CSS block-table and bounded inline-table grids instead of dropping the outer grid. Measure nested min/max track widths deepest-first and feed them into the containing parent cell, resolving separate-border padding and positive percentage margins against that cell while ignoring collapsed-border root padding; nested caption text also contributes to the parent width, and captions/column declarations split anonymous direct-cell rows. Inline mixed-content composition, unsupported child content, complex borders and broader nested geometry remain open (`src/table_layout/css.rs`, `src/table_widths.rs`; structural regressions authored, not run; rendering and pagination unverified).
- Keep nonnegative first-child top and last-child bottom margins inside bounded multi-block text floats, including the child's outer margin contribution and the float's recorded height. CollapseNegative mode also retains bounded signed edge margins. Complex geometry remains unsupported; planner regressions authored, rendering and pagination unverified (`src/float_layout.rs`, `src/parley_layout.rs`).
- Support leading nested raster image groups in successive child paragraphs of a bounded multi-block text float. Reflow each later paragraph's preview with contours from earlier groups, then include every measured image height in the final contour. Later-positioned images, nested text floats and complex geometry remain unsupported; planner/source-mapping regression authored, rendering and pagination unverified (`src/float_layout.rs`, `src/parley_layout.rs`).
- Apply the shared Ignore/Separate/Collapse margin policy to eligible vertical margins between source-mapped child paragraphs in bounded multi-block text floats, replacing the generic paragraph gap when the margin boundary is explicit. In CollapseNegative mode, bounded negative interior margins shift later joined lines and images while Parley spacers remain nonnegative, and signed first/last child edges stay inside the float. Decorated boxes and nested text floats remain open; planner regressions are authored, and layout and pagination verification have not run (`src/float_layout.rs`, `src/parley_layout.rs`, `src/parley_layout/note_inline.rs`).
- Honor CSS `clear` sides when placing admitted leading raster floats inside a bounded floated text block, so nested images can clear earlier nested floats by left, right, both, or logical side. Later-positioned images, nested text floats and complex geometry remain unsupported; no renderer or pagination verification has run (`src/float_layout.rs`, `src/parley_layout.rs`).
- Admit bounded text-only inline-block objects into RTL horizontal host paragraphs through Parley’s bidirectional inline-object flow. RTL visual ordering, baseline, selection/hit geometry, page carry and KOReader comparison remain unverified (`src/parley_layout/inline_blocks.rs`).
- Wrap text around up to 64 leading raster images floated in the first source block of a bounded text float when CSS/HTML sizing or bounded natural width is available; retain image source targets and include nested boxes in float height. Later-positioned images, nested floats in later blocks and complex nested-float cases remain on fallback (`src/float_layout.rs`, `src/parley_layout.rs`, `src/parley_layout/note_inline.rs`; planner regressions authored, not run; rendering and pagination unverified).
- Preserve explicit RTL direction when composing bounded horizontal inline, run-in, and inline-table host flow; keep auto-direction RTL and mixed-direction paragraphs separate so joined text retains the host's paragraph base direction (`src/parley_layout/note_inline.rs`; source-mapping and fallback regressions authored, not run).
- Compose bounded multi-block text floats when the owner and all child paragraphs explicitly use RTL, keeping their source mapping and paragraph breaks; auto-direction RTL paragraphs remain on fallback (`src/float_layout.rs`, `src/parley_layout/note_inline.rs`; regression authored, not run).
- Follow local CSS `@import` rules while discovering embedded EPUB font families, apply supported viewport media conditions with the active reading context, and scope cached font availability to that viewport while retaining the existing import, cycle, per-sheet and total-CSS bounds (`src/book_style/embedded_inventory.rs`, `src/app/embedded_fonts.rs`, `src/app/embedded_fonts/tests.rs`; regressions authored, not run).
- Preserve horizontal ruby through decorated block-to-inline joins and paint its annotation band with the ruby or nearest painted ancestor background; retain existing ruby width/placement guards (`src/flow_view.rs`, `src/parley_layout/note_inline.rs`, `src/parley_layout.rs`; structural and pixel regressions authored, not run).
- Keep simple inline media in horizontal block-to-inline joins through decorated inline ancestors, preserving source offsets and wrapper grayscale matte; keep block media, floats, and media-owned box edges on fallback (`src/parley_layout/note_inline.rs`; regression authored, not run).
- Use validated package-SVG viewport width when a standalone floated image has no CSS or HTML width; preserve bounded probing and reject unsupported external resources (`src/svg_image.rs`, `src/float_layout.rs`; validator and packaged-fixture regressions authored, not run).
- Preserve bounded computed CSS block-table grids for image-only cells with explicitly sized images, and include their width in intrinsic column sizing; mixed text/image, intrinsic-only, and inline-table media retain fallback (`src/table_layout/css.rs`, `src/table_widths.rs`, `src/publisher_padding.rs`; structural and sizing regressions authored, not run).
- Keep source-node ink-collision correction active on wrapped lines with a repeated soft hyphen; include the LTR prefix advance in source-glyph mask positions and leave RTL duplicates at the trailing edge (`vendor/parley/src/layout/word_spacing.rs`, `vendor/parley/tests/duplicate_hyphen.rs`; regression authored, not run).
- Preserve alpha-bearing inline raster and SVG/MathML media when block-to-inline joins move them into a simple painted wrapper, by compositing against its nearest grayscale background (`src/parley_layout/note_inline.rs`, `src/parley_layout.rs`, `src/svg_image.rs`; SVG renderer and alpha-raster regressions authored, not run; ruby and complex geometry retain fallback).
- Preserve bounded decoration on inline descendants inside text inline-blocks, including background-only spans. Fixed horizontal edges contribute to auto-width measurement; fixed and percentage edges are supported when the parent inline-block has a declared width. Percentage inner edges in auto-width parents and decorated ancestor composition remain on fallback; focused paint/source regressions are authored but unrun (`src/parley_layout/inline_blocks.rs`, `src/parley_layout.rs`, `src/parley_layout/inline_blocks_tests.rs`).
- Honor CSS `display:block` on simple image objects with full-line Parley boxes and apply bounded positive/signed paragraph margins around simple inline, inline-block, and block images (`src/parley_layout.rs`, `src/parley_layout/image_style_tests.rs`, `src/publisher_padding/horizontal_margins.rs`; regressions authored, not run).
- Apply bounded positive and signed paragraph margins to simple in-flow inline SVG and MathML as well as raster images; retain fallback for block-level and complex media (`src/publisher_padding/horizontal_margins.rs`; rendering regression authored, not run).
- Localize Catalan reading-history calendar controls, weekday choices, daily timeline settings, and fixed time-editor labels while leaving generated times and dated reading headings unchanged (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regression authored, not run).
- Preserve nested computed CSS `table-column-group` ancestry on descendant tracks for bounded group-width minimums and nearest painted-group backgrounds; cap nesting at 16 and keep fallback for unsupported child roles (`src/table_layout/css.rs`, `src/table_widths.rs`, `src/table_borders.rs`; structural regression authored, not run).
- Apply bounded positive and signed horizontal margin boxes to simple native and CSS-promoted text blocks without block descendants, and admit any simple computed block wrapper as a bounded full-width container; keep outer-container and text-box insets disjoint by routing only boxes with non-suppressed block descendants through the container path (`src/publisher_padding.rs`, `src/publisher_padding/horizontal_margins.rs`; candidate-routing regression authored, not run).
- Apply signed horizontal margins to simple block containers with non-suppressed block descendants when the resulting child origin remains representable on the page; containers that would start before the page-coordinate origin retain the existing fallback (`src/publisher_padding.rs`, `src/publisher_padding/horizontal_margins.rs`; regression authored, not run).
- Preserve bounded borders, padding, margins, and background for text-only native blocks computed as `display:inline`, including eligible geometric inline ancestors, in source-mapped horizontal joined flow; media, table/ruby, complex ancestor geometry, and visual comparison remain open (`src/parley_layout.rs`, `src/parley_layout/inline_blocks_tests.rs`; regressions authored, not run).
- Keep mixed-direction inline wrappers in host paragraph flow by deriving logical spacer widths and border edges from each wrapper's own direction; add an LTR/RTL source-mapping regression (`src/parley_layout/inline_blocks.rs`, `src/parley_layout/inline_blocks_tests.rs`; authored, not run; bidi-isolate and joined-demoted wrapper cases remain open).
- Keep source-node collision correction within its configured per-space shrink plus the separate one-tenth extra allowance; add an allocation regression (`vendor/parley/src/layout/word_spacing.rs`; authored, not run).
- Read native `<col span>` and `<colgroup span>` from uncapped source metadata for both width hints and background tracks; route suppressed computed CSS column roles through the native table projection (`src/source.rs`, `src/table_layout/css.rs`, `src/table_layout/flow.rs`; focused regressions authored, not run).
- Paint native HTML `<col>`/`<colgroup>` backgrounds, including span repetition, and computed CSS table-column/column-group backgrounds beneath row/cell fills using physical tracks; preserve column-over-group precedence and reverse logical tracks for RTL tables (`src/table_borders.rs`; native/CSS LTR/RTL pixel and group-span regressions authored, not run).
- Permit bounded text-float footprints up to the chapter-height limit, including publisher-specified heights above half a viewport (`src/float_layout.rs`, `src/parley_layout.rs`; tall-float regression authored, not run).
- Admit bounded text and standalone-image floats up to the containing-block width; the line contour moves text below when the residual column cannot fit the minimum line width (`src/float_layout.rs`; wide text/image contour regression authored, not run).
- Apply vertical margins to a CSS-promoted inline element when it owns all visible text in one canonical source block; keep mixed-text, image, ruby, and multi-block spans on the existing source-block fallback (`src/block_margins.rs`; sole-owner and mixed-owner regressions authored, not run).
- Apply vertical margins around a promoted inline block spanning multiple canonical child blocks when all visible text belongs to that promoted element; preserve the fallback for mixed-owner text, images, and ruby, and collapse its child block margins at the outer edges (`src/block_margins.rs`; ownership and margin-collapse regressions authored, not run).
- Size bounded standalone raster-image floats from a decoded intrinsic width when CSS and HTML provide no width; probe at most 32 resources and 4 MiB total, and keep SVG/data images on the existing fallback (`src/float_layout.rs`, `src/parley_layout.rs`; natural-width regression authored, not run).
- Extend bounded wrapper geometry and vertical-margin collapse to the pinned HTML5 block containers `main`, `aside`, `nav`, `header`, `footer`, `figure`, `figcaption`, `blockquote`, `address`, `center`, `dialog`, `form`, `hgroup`, and `search`; the existing display, paint, border, padding, and size guards still apply (`src/block_margins.rs`; regression authored, not run).
- Apply user-origin `margin-left` and `margin-right` to simple `<body>` and supported pinned HTML5 block containers (positive margins only) plus eligible plain-text `<p>` blocks (positive or signed margins) through bounded positive or signed horizontal-margin layout, without requiring the publisher-margin preference; publisher-origin margins remain preference-gated (computed-value and planner regressions authored, not run).
- Apply bounded positive and signed horizontal paragraph margins when a paragraph contains simple inline raster images as well as text; keep inline SVG/MathML and block images on the existing fallback (`src/publisher_padding/horizontal_margins.rs`, `src/publisher_padding.rs`; regression authored, not run).
- Expand the user four-side `margin` shorthand into the existing bounded horizontal-margin and vertical-collapse planners, including `auto` sides; general margin-box geometry remains limited to simple `<body>` and supported pinned HTML5 block containers (positive margins only) plus eligible plain-text `<p>` blocks (positive or signed margins) (expansion regression authored, not run).
- Accept user CSS `margin-top` and `margin-bottom` through Reader's configured vertical block-margin/collapse path, plus bounded `float` and `clear` declarations through the existing float planner.
- Accept user CSS for bounded block-to-inline and run-in sibling flow, text-only inline-block, direct-list-child marker, and CSS table-grid display roles; keep unsupported display values rejected.
- Keep sparse inline tables in the bounded co-flow path. Build the grid from structural cell coordinates, retain explicit empty-cell boxes, preserve uncovered slots as empty tracks, and resolve collapsed edges when only one side has a cell (`src/parley_layout/note_inline.rs`, `src/parley_layout/inline_blocks/note_table.rs`; native and reconstructed CSS regressions for empty cells and sparse slots are authored but not run).
- Keep an already-overfull line's deficit in the source-node collision-correction budget. The correction now spends only true free width plus eligible ordinary-space shrink, so collision spacing cannot make the existing line overflow worse (`vendor/parley/src/layout/word_spacing.rs`; no regression run).
- Compose nested geometric inline wrappers in one host paragraph. A bounded source-event pass preserves each wrapper's independent padding, borders, margins and background, including source ranges that overlap; spacer identities locate each wrapper's own physical edges. A nested-wrapper regression is authored, not run (`src/parley_layout/inline_blocks.rs`; mixed-direction and joined-demoted wrappers remain open).
- Keep ordinary same-direction RTL inline wrappers in host paragraph flow. Logical start/end spacers now reserve the physical right/left edges, and wrapped decoration fragments place the side borders on the matching RTL edges without changing source selection (`src/parley_layout/inline_blocks.rs`; regression authored, not run; mixed-direction and joined-demoted wrappers remain open).
- Use imported HTML `width` metadata to size bounded standalone image floats when no CSS width is set, matching the existing image sizing input (`src/float_layout.rs`; regression authored, not run; natural decoded-size images, nested floats and visual parity remain open).
- Support RTL native and reconstructed CSS inline tables in joined text flow. Take track direction from the table/grid owner, keep child text-direction overrides from changing physical column order, and reverse publisher-resolved widths for RTL placement (`src/table_layout/css.rs`, `src/parley_layout/note_inline.rs`, `src/parley_layout/inline_blocks/note_table.rs`, `src/publisher_padding.rs`; native and CSS layout regressions authored, not run; border and track parity comparisons remain open).
- Include inline-table root padding in width, cell-track inset, height and baseline calculations for separate-border tables; ignore table-owned padding with collapsed borders in both publisher track sizing and inline placement per CRE. Align the inline object's declared baseline to the measured last-row baseline (`src/parley_layout/inline_blocks/note_table.rs`, `src/parley_layout/note_inline.rs`, `src/publisher_padding.rs`; regressions authored, not run; explicit sizing, negative margins and visual comparison remain open).
- Include bounded signed inline-table root margins in the auto track-width budget, inline advance, painted table offset, row baseline, and line-box height; auto margins remain zero in inline co-flow and margin magnitudes are limited to the viewport bounds (`src/parley_layout/inline_blocks/note_table.rs`, `src/parley_layout/note_inline.rs`; positive and negative margin regressions authored, not run; explicit table sizing and visual comparison remain open).
- Preserve signed margins on bounded text-only inline-blocks in outer advance, content placement and baseline geometry; reject non-finite or non-positive outer dimensions (`src/parley_layout/inline_blocks.rs`; regression authored, not run; broader inline-wrapper geometry and pinned visual comparison remain open).
- Keep ordinary horizontal inline-wrapper text, including wrapper-owned collapsed leading whitespace, in source-mapped host flow and reserve horizontal margins, padding and borders with one-sided start/end spacers across natural wraps. Paint wrapper backgrounds and border edges on each line fragment without changing host line height or canonical selection offsets (`src/parley_layout/inline_blocks.rs`, `src/parley_layout.rs`, `vendor/parley/src/layout/line_break.rs`; single- and multi-line LTR, same-direction RTL, and nested geometric wrapper regressions authored, not run; mixed-direction and joined-demoted-block wrappers and broader composed geometry remain open).
- Accept CSS float inline-start/end and resolve them against the containing block's direction for regular and floating-table placement; this follows the pinned CRE inline-side mapping (src/float_layout.rs, src/float_layout/tables.rs, src/book_style.rs; directional placement regressions authored, not run).

- Accept CSS clear inline-start/end values and resolve them to the physical float sides using the containing block's direction, including floating-table placement (src/float_layout.rs, src/float_layout/tables.rs; logical-side regressions authored, not run; pinned CRE mapping inspected).

- Treat a computed CSS column-group width as a total minimum across its bounded child tracks; count child column widths toward that minimum instead of repeating the group width independently on every child (`src/table_layout/css.rs`, `src/table_widths.rs`; regressions authored, not run; nested and more complex groups remain open).
- Resolve computed CSS table-cell ownership through descendant source blocks so inline cell elements keep their own border, padding, background and alignment during inline-table layout (`src/table_layout/css.rs`, `src/parley_layout/note_inline.rs`; regressions authored, not run; per-cell paragraph margins and visual comparison remain open).
- Reconstruct an anonymous CSS table row when a computed table-row-group contains direct table-cell children; keep rowspan=0 bounded to that row group (`src/table_layout/css.rs`; regression authored, not run; broader nested table roles and visual comparison remain open).
- Join consecutive plain-text source blocks inside a bounded inline-table cell with layout line breaks and align the inline object to the final text baseline (`src/parley_layout/note_inline.rs`, `src/parley_layout/inline_blocks/note_table.rs`; native and CSS source-mapping regressions authored, not run; media, ruby, per-cell paragraph margins and KOReader comparison remain open).
- Include the bounded horizontal float owner's CSS padding, border and bounded signed margins in its outer contour; resolve auto margins to zero, reserve the content width for text and owned images, and clip negative-margin border-box paint at the viewport edge (`src/float_layout.rs`, `src/parley_layout.rs`, `src/block_margins.rs`; positive- and negative-margin regressions authored, not run; nested floats and pinned visual comparison remain open).
- Join CSS `display:run-in` headings to the following sibling in vertical writing as well as horizontal writing, retaining source offsets for navigation and selection (`src/parley_layout/note_inline.rs`, `src/vertical_layout.rs`; regression authored, not run; visual parity remains open).
- Include border widths in the bounded text-only `inline-block` content, baseline, hit and background geometry, and paint solid, double, dotted and dashed grayscale edges (`src/parley_layout/inline_blocks.rs`, `src/parley_layout.rs`; regression authored, not run; inline wrapper borders remain open).
- Admit non-block elements computed as `display:table` or `display:inline-table` into the bounded CSS table-grid builder when their direct children use supported table roles. Supported one-row CSS `inline-table` roots can now use the joined inline-object path; unsupported CSS table shapes retain standalone placement (`src/table_layout/css.rs`, `src/parley_layout/note_inline.rs`; not tested).
- Place bounded native and reconstructed CSS rectangular tables computed as `display:inline-table` inside their joined paragraph, including single-cell grids and bounded row/column spans across multi-row grids. Single-block cell text wraps over covered tracks, distributes spanning-cell height across rows, uses row baselines and supported vertical alignment, and paints per-segment collapsed rules while retaining source ranges and adjacent sibling text (`src/table_layout/css.rs`, `src/parley_layout/note_inline.rs`, `src/parley_layout/inline_blocks/note_table.rs`; native and CSS one-cell/rowspan/colspan/explicit-track regressions plus a separate-border paint regression authored, not run; resolved publisher track widths enter co-flow when geometry fits; bounded separate cell borders and table spacing are painted inline).
- Extend the bounded source-node word-collision pass in stable-source reflow. It now splits adjacent words at distinct DOM text-node edges even when no whitespace separates them, corrects regular and italic boundaries, and rasterizes faux-bold using the same signed weight strength and outline expansion as the Reader glyph painter. Collision masks also follow Reader's configured hinting mode, unhinted fallback, quarter-pixel x phase, pixel baseline and line-specific CJK glyph scale; each visual word mask is built at most once per line. It can draw remaining word-space shrink from elsewhere on the line after available slack. Shared Parley geometry carries the gap through paint and interaction before alignment. Other synthesis, line-edge cases, regressions and pinned-runtime comparison remain open (`src/font_synthesis.rs`, `src/gray_glyph.rs`, `src/source.rs`, `src/flow_view.rs`, `src/parley_layout.rs`, `vendor/parley/src/layout/{cluster.rs,word_spacing.rs}`; not tested).
- Keep bounded `display:inline` composition for ordinary paragraphs even when a chapter also contains a table; table ancestry and cell ownership continue to use local safety gates (`src/parley_layout/note_inline.rs`; regression authored, not run).
- Compose consecutive native block elements whose computed display is inline into one layout paragraph, including across plain inline wrapper ancestors. Preserve source whitespace across wrapper boundaries and keep per-block offsets for navigation and selection through the joined-source mapper. Wrappers with unrepresented box paint/geometry retain ordinary block layout (`src/parley_layout/note_inline.rs`, `src/source.rs`, `src/flow_projection.rs`, `src/parley_layout.rs`; regressions authored, not run; 64-block and 32-KiB bounds, styled wrappers and visual comparison remain open).
- Reuse bounded source-mapped inline composition in vertical writing when adjacent block elements compute to `display:inline`, including plain inline wrappers. Paint computed wrapper backgrounds behind vertical glyphs while retaining original block offsets for taps, selection and pagination. Wrapper borders, padding, generated content and media keep the safe per-block fallback (`src/vertical_layout.rs`, `src/parley_layout/note_inline.rs`, `src/flow_view.rs`; regression authored, not run).
- Apply projected inline-to-block hard breaks to vertical layout: synthetic separators no longer reach font shaping and start new columns while canonical offsets remain source-mapped (`src/vertical_layout.rs`, `src/flow_projection.rs`; regression authored, not run; blank-only vertical blocks and renderer comparison remain open).
- Paint computed grayscale backgrounds behind shaped inline text runs, including plain inline wrapper backgrounds on joined demoted blocks, retaining foreground ink, source spans and selection mapping (`src/parley_layout.rs`, `src/flow_view.rs`, `src/parley_layout/note_inline.rs`; run-style and pixel regressions authored, not run; margins, padding, borders and visual comparison remain open).
- Match CRE's registered text-bearing native block tags during source segmentation, display `<noscript>` fallback content, and retain native block/preformatted behavior for `<pre>`, `<listing>`, `<plaintext>`, `<textarea>`, and `<xmp>` even when the selected stylesheet is None. Apply CRE's wrapping `textarea` rule in the HTML sheet while keeping its native fixed whitespace in None mode. Raw source whitespace remains available to layout (`src/source.rs`, `src/book_style.rs`, `src/book_style/base_stylesheets.rs`, `src/source/raw_whitespace.rs`; regressions authored, not run; pinned references: `fb2def.h:91–160,166–195`, `html5.css:124–128,1042–1043`).
- Allow any computed block element to enter the existing bounded text-only float candidate path when its geometry and content satisfy the same safety checks; remove the extra source-tag allowlist. This follows CRE's generic floating-box dispatch (`lvrend.cpp:8627–8655`). Add an `<article>` candidate regression (authored, not run); general float geometry remains open.
- Place standalone image-only `<img>` blocks into the bounded float contour when CSS supplies a simple box with zero horizontal margins and explicit bounded width. The image is painted in the float column, and its rendered height determines the contour extent (`src/float_layout.rs`, `src/parley_layout.rs`; candidate regressions authored, not run; mixed text/image and intrinsic-width floats remain open).
- Allow a bounded text float to contain multiple simple inline images. Keep them inline within the float column and include their layout height in the float contour (`src/float_layout.rs`, `src/parley_layout.rs`; multi-image candidate regression authored, not run; nested floats and pinned visual parity remain open).
- Allow a simple floated block containing only multiple direct `<img>` children to stack them in the float column; use the last image's bottom edge for contour height so following text wraps around the full group (`src/float_layout.rs`, `src/parley_layout.rs`; candidate regression authored, not run; nested floats and visual parity remain open).
- Include reconstructed CSS table cells in the vertical row-track solver and use their computed baseline, top, middle, or bottom alignment, matching pinned CRE's cell policy (`lvrend.cpp:518–529`); preserve the existing native-table override path (`src/parley_layout/table_vertical.rs`; top/bottom placement regression authored, not run).
- Apply the bounded computed CSS table-grid reconstruction in the default Reader and Legacy layouts as well as enhanced render modes, so supported publisher table roles no longer depend on an optional diagnostic mode (`src/lib.rs`, `src/publisher_render_mode.rs`, `src/parley_layout.rs`; layout regression updated, not run).
- Keep CSS table captions and column declarations out of data-row assembly; place captions with supported top/bottom `caption-side` values around the reconstructed grid (`src/table_layout/css.rs`, `src/table_layout/captions.rs`; regression authored, not run; column spans and unsupported table shapes remain open).
- Apply width declarations on supported `table-column` children and columns inside a direct `table-column-group` to the bounded CSS grid track solver; honor HTML `<col span>` and childless `<colgroup span>`, and inherit a direct group's width for child columns without their own width (`src/table_layout/css.rs`, `src/table_layout/flow.rs`, `src/table_widths.rs`; regressions authored, not run; nested and more complex groups remain open).
- Place computed CSS table cells with their bounded `colspan`/`rowspan`, clamp positive spans to the current row group, treat `rowspan=0` as through-group, distribute spanning-cell intrinsic width across tracks, and preserve readable source order beyond the 64-column bound (`src/source.rs`, `src/table_layout/css.rs`, `src/table_widths.rs`; regressions authored, not run).
- Route repaired CSS table roots, row groups and cells through the table border/background painter; preserve collapsed-border metadata when CSS table fix-up creates anonymous rows, and reserve cell-border widths in reconstructed CSS track geometry (`src/table_borders.rs`, `src/publisher_padding.rs`; regressions authored, not run; collapsed-edge conflict parity remains open).
- Preserve DOM boundary events separately from canonical text, project inline `display:block` into layout-only line breaks, and allow that bounded value in ordinary user CSS. Source offsets remain stable; box geometry and other display roles stay open (`src/flow_projection.rs`, `src/source.rs`, `src/book_style/user_css.rs`; regressions authored, not run).
- Preserve direct list-child marker hosts so computed `display:list-item` can number and mark non-`<li>` children with nested paragraph content (`src/list_marker.rs`; regression authored, not run; ordinary box/table reclassification remains open).
- Translate all fixed reading-profile controls into Japanese, preserving English search aliases and leaving book metadata and user text unchanged (`src/app/interface_language/japanese.rs`, `src/app/interface_language.rs`; catalog round-trip regression authored, not run).
- Translate all fixed Japanese footer/status, auto-turn and text-selection settings, including status values and fixed-page pan guidance; preserve numeric values and English search aliases (`src/app/interface_language/japanese.rs`, `src/app/interface_language.rs`; catalog round-trip regression authored, not run).
- Translate the main Japanese Text Style, Text Layout, View Layout and bottom reading-setting labels, preserving dynamic numeric suffixes and English search aliases (`src/app/interface_language/japanese.rs`, `src/app/interface_language.rs`; coverage authored, not run).
- Translate and reverse-map every fixed label in the primary top-control, page-action, Navigation, Search and Library catalogs in Japanese (`src/app/interface_language/japanese.rs`, `src/app/interface_language.rs`; coverage authored, not run).
- Translate and reverse-map all 359 fixed Reader screen titles in Japanese while preserving book and user text (`src/app/interface_language/japanese.rs`, `src/app/interface_language.rs`; coverage authored, not run).
- Translate and reverse-map all 234 fixed gesture-dispatcher choices in the partial Japanese locale while preserving numeric values and English menu-search aliases (`src/app/interface_language/japanese.rs`, `src/app/interface_language.rs`; coverage authored, not run).
- Add a persisted partial Japanese interface locale for core reading, navigation, search, library and selection labels; preserve English fallback and user/document text (`src/app/interface_language.rs`, `src/app/interface_language/japanese.rs`, `src/app.rs`, `src/app/top_config.rs`; catalog, fallback and serde round-trip regression authored, not run).
- Reduce bounded classical negative `Vざる` forms and common `ざるを得ない / ざるをえない` inflections to dictionary candidates, retaining exact installed-dictionary validation and excluding a false `ござる` reduction (`src/dictionary/word_forms/japanese.rs`; regression authored, not run; full-corpus comparison remains open).
- Render bounded PPTX straight, bent (`bentConnector2`–`5`) and curved (`curvedConnector2`–`5`) connector presets with DrawingML bend adjustments and route-aware preset/custom-path endpoint markers; keep unknown presets fail-closed (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; route-family, signed-adjustment, preset-marker and custom-tangent regressions authored, not run; representative-file and pinned-KOReader comparison remain open).
- Add KOReader's absolute brightness/warmth dispatcher actions and signed relative increments across gestures, ordered actions, multiswipes, and profiles. Use the Kindle kit's 24-step device range, including KOReader's 1-step minimum for absolute warmth, and keep the existing live ±1 actions compatible (`src/app/gestures.rs`, `src/app/character_page_settings.rs`, `src/app/profile_panel.rs`, `src/app/quick_display.rs`; regressions authored, not run).
- Resolve bounded custom Word paragraph-style inheritance, including fixed Normal Table/No List styles, while preserving heading outline levels and rejecting active unsupported chains (`src/word_doc/visibility.rs`, `docs/word-binary-candidate.md`; execution and real-file comparison remain open).
- Match CRE's font-dependent curly-quote classification: U+2018/U+2019/U+201C/U+201D become CJK punctuation/justification candidates only in CJK text when the selected shaped glyph is at least 80% of an em. Gate all flexible CJK width reduction and punctuation gap restrictions on CRE's kerning setting; with kerning off, measured fullwidth quotes remain CJK and normal before/after opportunities remain available (`src/parley_layout/cjk_width.rs`, `src/parley_layout.rs`, `vendor/parley/src/layout/layout.rs`; regressions authored, not run; pinned comparison remains open).
- Match CRE's CJK language-tag precedence: Literary Chinese (`lzh`) uses Traditional Chinese; explicit `zh-Hans` overrides TW/HK/MO regions; those regions select Traditional Chinese only when no script is explicit (`src/parley_layout/cjk_width.rs`; regression authored, not run; line-fit comparisons remain open).
- Translate Catalan chapter-navigation controls and generated Contents-level/heading counts, and map translated labels back to English for menu search. Chapter titles and other book text stay unchanged (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regression authored, not run; regenerate the language audit in the deferred validation pass).
- Add CRE-style quarter-em spacing at eligible CJK/non-CJK-script boundaries outside justified lines; suppress it next to punctuation, whitespace, protected vertical/preformatted runs, and inline objects. The source offset remains intact, and the extra gap participates in layout (`src/parley_layout/cjk_width.rs`, `src/parley_layout.rs`, `vendor/parley/src/builder.rs`; regressions authored, not run; pinned comparison remains open).
- Carry alternate CRE CJK punctuation shrink limits for line-leading opening brackets and line-ending punctuation into Parley line fitting and completed-line reduction. A terminal CJK glyph can use its end-edge width to qualify for the line; the trial budget is not shared with following text (`src/parley_layout/cjk_width.rs`, `vendor/parley/src/layout/{data.rs,line_break.rs,word_spacing.rs}`, `vendor/parley/tests/first_break.rs`; regression authored, not run; pinned comparison remains open).
- Preserve CRE's signed CJK punctuation-width table behavior: positive targets narrow glyph outlines immediately, negative targets remain optional line-fit budgets, and selected reductions update the line advance consistently (`src/parley_layout/cjk_width.rs`, `vendor/parley/src/layout/{data.rs,line.rs,line_break.rs,run.rs,word_spacing.rs}`, `src/gray_glyph.rs`; forced-width and mode regressions authored, not run; corpus and pinned-runtime comparisons remain open).
- Preserve CRE's deferred CJK punctuation-width pool across non-CJK text and spend it only when a later CJK glyph needs width to fit (`src/parley_layout/cjk_width.rs`, `src/parley_layout.rs`, `vendor/parley/src/layout/{data.rs,line_break.rs,word_spacing.rs}`; line-state and line-break regressions authored, not run; full line-admission and contour comparison remain open).
- Match CRE's CJK punctuation context scan by skipping only repeated/trailing default U+0020 and CRE's ignored controls; preserve ordinary first spaces, NBSP, ideographic spaces and protected whitespace as context (`src/parley_layout/cjk_width.rs`, `src/parley_layout.rs`; focused regressions authored, not run; line-edge budgets are implemented; line-admission edge cases remain open).
- Expand Word 97 list reading with literal and ancestor/current marker templates for decimal, decimalZero, decimalFullWidth, decimalHalfWidth, English ordinal, Roman and letter formats; LVL `fLegal`; ten Unicode bullets; bounded counter progression and restart rules; ignore display-irrelevant LVLF `fIndentSav`, `fConverted` and reserved bits while rejecting tentative hybrid levels and non-left marker justification; supported LVLF `grpprlChpx` marker emphasis/decorations/script position/size; and list-level alignment, spacing, line height, pagination hints, indents and tab stops from `grpprlPapx` applied after direct paragraph formatting. Linked list styles, structural list/table overrides, unsupported number formats, invalid restart limits and orphaned nested resumes remain fail-closed (`src/word_doc/pieces.rs`, `src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; testing and real-file comparison deferred).
- Expand legacy MathML 3 `mfenced` into MathML Core rows/operators with default or custom delimiters, repeated separators, namespace preservation, and matching formula labels (`src/mathml.rs`, `docs/mathml-reading.md`; regressions authored, not run; pinned comparison remains open).
- Give CSS `font-family: math` a deterministic bundled STIX Two Math fallback while keeping a user-selected Math-role font first (`src/lib.rs`, `src/mathml.rs`; default and explicit-role regressions authored, not run; visual comparison remains open).
- Render PresentationML straight connector shapes (`p:cxnSp`) with `line`, `lineInv`, `straightConnector1`, and bounded custom geometry; support axis-aligned zero extents and fail closed on unsupported bent/curved presets (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; geometry and fail-closed regression authored, not run; visual comparison remains open).
- Resolve bounded PowerPoint shape-style `fillRef`, `lnRef`, `effectRef`, and `fontRef` entries through theme styles; inherit reference text color and major/minor Latin family while preserving direct formatting and fill/line precedence (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; shape-style reference, direct-precedence and no-fill regression authored, not run; visual comparison remains open).
- Render direct and theme-referenced DrawingML outer shadows and glow effects on PowerPoint preset and custom shapes, preserving placeholder color and alpha with bounded offsets, blur and glow radius (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; vector approximations; verification deferred).
- Add KOReader's fixed-page horizontal and vertical zoom-overlap dispatcher presets (0–84% in 12% steps) for gestures, multiswipes, and reading profiles; save each axis on the current book, allow exact whole-percentage action arguments from 0% to 84%, and preserve KOReader's 40% pan default. The argument editor now uses inline 1% tap and 5% hold controls from the pinned dispatcher (`src/app/gestures.rs`, `src/app/reader_timer.rs`, `src/app/character_page_settings.rs`, `src/app/zoom_overlap.rs`; regressions authored, not run; runtime comparison remains open).
- Match CRE punctuation classification for Japanese CJK spacing by including prime-style U+301D–U+301F quote brackets in the bounded adjacent-character width adjustment (`src/parley_layout/cjk_width.rs`; opening/closing class regressions authored, not run; broader JLReq/CLReq spacing and runtime comparisons remain open).
- Match CREngine's exact CJK punctuation target classes for line-fit reduction; stop shrinking unrecognized halfwidth and vertical presentation marks while retaining their independent CJK justification handling (`src/parley_layout/cjk_width.rs`, `src/parley_layout/cjk_width_tests.rs`; regression expectations updated, not run; full pair behavior and runtime parity remain open).
- Distribute justified width across horizontal Japanese, Chinese, and Korean text at locale-tagged inter-character gaps; include CRE-classified curly CJK quotes outside the core CJK blocks; suppress gaps after opening brackets and before flexible non-opening punctuation; exclude whitespace, preformatted/vertical runs and their boundaries, plus the final visible glyph (`src/parley_layout/cjk_width.rs`, `src/parley_layout.rs`, `vendor/parley/src/{builder.rs,layout/{data.rs,line_break.rs,run.rs,spacing.rs}}`; regressions authored, not run; exact KOReader parity remains open).
- Keep Japanese combining dakuten and ideographic variation selectors in CJK justification candidate ranges so spacing applies to the complete shaped grapheme (`src/parley_layout/cjk_width.rs`, `src/parley_layout/cjk_width_tests.rs`; regressions authored, not run; runtime comparison remains open).
- Classify nearby non-CJK punctuation as opening/closing brackets or comma context when selecting bounded CJK punctuation widths, matching CRE's Unicode punctuation handling without making ASCII punctuation an adjustment target (`src/parley_layout/cjk_width.rs`, `src/parley_layout/cjk_width_tests.rs`; regressions authored, not run; full pair parity remains open).
- Apply CRE's default Simplified Chinese CJK rules to embedded CJK in every other or untagged language, and allow inter-character justification across mixed-script boundaries when a line break is legal (`src/parley_layout/cjk_width.rs`, `src/parley_layout/cjk_width_tests.rs`; regressions authored, not run; mixed-language runtime comparison remains open).
- Score scan baseline density across bounded 0.05° angles for each selected straightening limit, reject flat or boundary-peaked candidates, refine one clear peak, and cache per-page limit results (`src/scan_deskew.rs`; blank/upright/slope/range regressions authored, not run; pinned 4°/8°/12° and representative-scan comparisons remain open).
- Move saved PDF/DjVu highlight edges across adjacent pages by word, rebuild the full bounded source range, and navigate to the new edge while retaining notes and styles (`src/fixed_selection_range.rs`, `src/app/extend_highlight.rs`; cross-page expansion/shrink regression authored, not run; popup persistence and pinned-KOReader comparison remain open).
- Read bounded XLSX SmartArt `diagramData` relationships and retain up to 128 ordered point labels per diagram at the worksheet anchor; indent labels from unambiguous `parOf` edges up to eight levels; cap diagrams at 128 per workbook and labels at 512 characters (`src/xlsx.rs`, `docs/xlsx-reading.md`; workbook-package tree regression authored, not run; native layout and styling remain unsupported).
- Preserve text-bearing XLSX drawing shapes as bounded, reflowable content at their starting row and column; combine DrawingML runs/paragraphs and retain nonempty descriptions or titles (`src/xlsx.rs`, `docs/xlsx-reading.md`; package placement/multi-run regression authored, not run; shape geometry and styling remain unsupported).
- Preserve bounded SmartArt diagram text and hierarchy when rendering PPTX: follow local `diagramData` relationships, render bounded node cards and elbow connectors for unambiguous branching `parOf` graphs with up to 16 leaves/eight levels, and keep labels searchable/selectable. Linear, invalid, or crowded graphs retain the text-list fallback; layout-specific algorithms, theme colors, and styles remain open (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; branch and fallback regressions authored, not run).
- Render all six DrawingML custom-path fill modes (`norm`, `none`, `lighten`, `lightenLess`, `darken`, `darkenLess`); bounded translucent overlays approximate light/dark fills while preserving per-path geometry and stroke (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; all-mode/output-bound regression authored, not run; exact shade values and visual comparison remain open).

- Interpolate adaptive fixed-page scan thresholds with bounded 16-bit fixed-point math instead of per-pixel floating-point calculations; retain tile-center sampling, smooth transitions, and clamped page edges (`src/scan_dewatermark.rs`; boundary/interpolation regression authored, not run; Kindle timing comparison remains open).
- Read supported XLSX chart relationships as searchable text near each chart anchor, including chart title/type, series names, cached category labels and values. Apply bounded cached `formatCode` values and the workbook date epoch to numeric chart data. Keep chart rendering and formula evaluation out of scope; cap charts, series, points and label lengths (`src/xlsx.rs`, `docs/xlsx-reading.md`; package and cached-data regressions authored, not run; representative workbook comparison remains open).
- Render bounded Word 97 vertical table merges from `TC80.vertMerge` and `sprmTVertMerge` as XHTML `rowspan`; combine matching horizontal and vertical groups into rectangular `colspan`/`rowspan` cells, suppress continuation-cell text while preserving row marks, and reject orphan, reserved, out-of-row or inconsistent states (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; parser and render regressions authored, not run; real `.doc` layout remains open).
- Preserve Word 97 `sprmTFCantSplit90` and `sprmTFCantSplit` as row-level `page-break-inside:avoid` hints, and `sprmTFKeepFollow` as `page-break-after:avoid`, with source-order Boolean overrides and fail-closed malformed/out-of-row properties (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; parser and XHTML regressions authored, not run; real Word pagination remains open).
- Render bounded Word 97 horizontal table merges from `TC80.horzMerge` and `sprmTMerge`/`sprmTSplit` as XHTML `colspan`; ignore continuation-cell content while retaining physical cell marks for row validation, and reject incomplete or out-of-row ranges (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; parser and XHTML regressions authored, not run; real `.doc` validation remains open).
- Render bounded DrawingML outer shadows on PPTX table backgrounds from table-style effects, table-background `effectRef`, and direct `effectLst`/`effectDag` entries; resolve at most 64 theme effect styles; preserve color transforms, alpha, direction and distance, cap blur/offset, and paint beneath table fills (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; theme/alpha/angle/bound/layering regressions authored, not run; blur and visual parity remain open).

- Resolve each PPTX table shared edge once after cell fills: wider adjacent borders win, with equal-width ties going to the later/right/lower cell; keep cell text above the resolved lines and split merged-cell edges at grid intervals (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; focused width/tie/emission regressions authored, not run; KOReader and PowerPoint comparison remains open).

- Preserve Word 97 table-cell top/center/bottom vertical alignment from bounded `TC80` descriptors; reject reserved values and unsupported sizing flags (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; parser and XHTML regressions authored, not run; real `.doc` validation remains open).

- Allocate reflow line-fit reductions in ordered per-line stages: ordinary spaces, CJK interpuncts, then other eligible punctuation; paint the same per-cluster reductions and keep a terminal punctuation mark from using its own trailing gap to fit (`vendor/parley/src/layout/{data.rs,line_break.rs,run.rs,spacing.rs,word_spacing.rs}`, `src/parley_layout/cjk_width.rs`; regressions authored, not run; complete JLReq/CLReq pair geometry remains open).
- Use adjacent punctuation classes to select bounded Japanese, Simplified/Traditional Chinese, and Korean line-fit widths; pass per-candidate 50%/75% floors and immediate/deferred priorities into Parley while preserving preformatted ranges, glyphs, and source bytes (`src/parley_layout/cjk_width.rs`, `src/parley_layout/cjk_width_tests.rs`, `src/parley_layout.rs`, `vendor/parley/src/layout/word_spacing.rs`, `docs/word-spacing.md`; pair and variable-limit regressions authored, not run; full locale coverage and pinned-runtime comparison remain open).
- Preserve bounded Word 97 multiplier line spacing from 1× through 3× in the clean-room `.doc` reader, including fixed-heading inheritance and direct overrides; reject exact/minimum twips forms outside the supported layout mapping (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; parser, bounds, inheritance and XHTML regressions authored, not run; real-file behavior remains open).
- Render conventional Word 97 bullet, hierarchical decimal, upper/lower Roman, and upper/lower letter lists as semantic XHTML lists; preserve bounded initial values from LVL/LFO overrides and keep custom templates and unsupported restart/continuation behavior fail-closed (`src/word_doc/pieces.rs`, `src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; implementation added, regression and real-file comparison queued).
- Extend per-book **Open with** engine selection across all reflow-session formats, available from Library details before first read; retain fixed-layout routing for paginated documents and report Blitz incompatibilities explicitly (`src/library.rs`, `src/app/book_renderer.rs`, `src/app.rs`; capability and first-open regressions authored, not run; pinned workflow comparison remains open).
- Cover fixed-page bookmark browsing in Skim: page keys step through saved marks and exiting mark mode restores its entry page without adding return history (`src/app/skim.rs`; regression authored, not run; pinned KOReader comparison remains open).
- Match pinned HTML Standard heading weights, margins and keep rules, including five-level nested `<h1>` scaling; retain paragraph, blockquote, figure and definition-list margins, outer-list spacing and nested-list resets, plus direction-aware `dd` margins; preserve whitespace in `<pre>`, `<listing>`, `<plaintext>` and `<xmp>`, with soft wrapping for `<pre wrap>` (`src/book_style/base_stylesheets.rs`, `src/book_style/base_stylesheet_tests.rs`; regressions authored, not run; runtime comparison remains open).
- Match pinned EPUB RTL quote/list and definition-list defaults in the Auto/Traditional base sheets, including bold definition terms, while preserving the None stylesheet behavior (`src/book_style/base_stylesheets.rs`, `src/book_style/base_stylesheet_tests.rs`; regressions authored, not run; external-margin spacing and pinned visual comparison remain open).
- Apply the pinned EPUB navy color to linked anchors in Auto/Traditional, with author CSS retaining cascade priority and None unstyled (`src/book_style/base_stylesheets.rs`, `src/book_style/base_stylesheet_tests.rs`; regressions authored, not run; link-ink visual comparison remains open).
- Add pinned EPUB half-em vertical whitespace around `pre` and `xmp` blocks in Auto/Traditional, retaining left alignment and the None baseline (`src/book_style/base_stylesheets.rs`, `src/book_style/base_stylesheet_tests.rs`; regression authored, not run; margin-collapse and visual comparison remain open).
- Apply pinned EPUB table defaults in Auto/Traditional even when Reader render mode is selected; keep the None stylesheet free of those defaults (`src/book_style/base_stylesheets.rs`, `src/book_style.rs`, `src/book_style/table_hints.rs`; regression authored, not run; page-layout comparison remains open).

- Match pinned EPUB `h1`–`h6` margins, zero paragraph margins, and the five-level nested `h1` scale in Auto/Traditional; update the shared-spine regression to target KOReader's paragraph 23 continuation (`src/book_style/base_stylesheets.rs`, `src/book_style/base_stylesheet_tests.rs`, `src/session.rs`, `docs/base-stylesheets.md`; authored but not run; refreshed pagination evidence remains open).

- Apply bounded PPTX shape and picture `effectLst/alphaModFix` opacity to each composited visual, including fill, outline, text, and accessible picture description (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; shape-renderer and picture-bound regressions authored, not run; drop shadows and visual parity remain open).

- Apply DrawingML table-style regions in the specified precedence order and gate each corner style on both corresponding row and column toggles; direct cell formatting continues to override the resolved style (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; overlap-order and corner-toggle regressions authored, not run; visual comparison remains open).

- Resolve PPTX table-background theme fill references through fill indexes 1–999 and every present background-fill index 1001+, preserving unsupported slots and `phClr` color substitution (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; slot-65, background-slot-1065 and background-slot-2000 regressions authored, not run; existing theme XML bounds and visual comparison remain open).

- Accept signed 32-bit DrawingML `fillToRect` offsets for PPTX table-cell path gradients, clip center-shade rectangles to cell bounds before emission, and retain fallback behavior for malformed or inverted focus rectangles (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; full-int32 parser and clipping regressions authored, not run; visual parity remains open).

- Read the Word 97 document-wide `DopBase.dxaTab` interval for automatic tabs; accept custom tab lists only when their exact uniform spacing continues that interval, and fail closed for indented custom tabs (`src/word_doc/pieces.rs`, `src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; regressions authored, not run; real-file and pinned-runtime comparisons remain open).

- Reduce bounded Japanese `Vてばかりいる` forms to dictionary-validated verb candidates while keeping them distinct from recent-completion `Vたばかり` and additive `ばかりか` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression authored, not run; full candidate-corpus comparison remains open).

- Use CREngine-style whole-pixel HarfBuzz glyph advances for line admission, hanging-whitespace fit and end-of-line condensing; apply the fit-derived per-cluster reductions to fractional painted gaps (`vendor/parley/src/layout/{line_break.rs,spacing.rs,whitespace.rs}`, `src/parley_layout.rs`, `docs/word-spacing.md`; regressions authored but unrun; float-contour and pinned-corpus comparisons remain open).

- Open supported Reader documents through up to four nested ZIP archive layers, retain parent-folder return navigation and active source caches, and enforce the same depth limit during listing and extraction (`src/app.rs`, `src/library.rs`, `src/app/library_view.rs`, `docs/archive-reading.md`; depth-boundary regression authored, not run; deeper ZIPs and ZIPs inside RAR remain excluded).

- Render common DrawingML flowchart alternate-process, decision, display, document, extract, input/output, magnetic-disk, magnetic-drum, magnetic-tape, manual-operation, multidocument, merge, offline-storage, off-page-connector, online-storage, punched-card, punched-tape, preparation, sort, terminator, manual-input, collate, delay, connector, predefined-process, internal-storage, summing-junction, and OR shapes with their corresponding bounded geometries instead of rectangular fallbacks (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; geometry, standard-mapping and internal-stroke rendering regressions authored, not run; remaining presets and visual comparison remain open).
- Resolve bounded PPTX table-style `tblBg/fillRef` indexes from theme fill and background-fill lists; treat indexes 0/1000 as no fill and apply reference colors to solid fills and `phClr` placeholders in gradient/pattern styles (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; index, solid override, empty/missing style, and placeholder substitution regressions authored, not run; broader effects remain open).

- Render bounded PPTX table-wide solid, linear-gradient, and pattern backgrounds from direct table fills or direct table-style `tblBg/fill` entries; paint beneath cells, let direct table fills override style backgrounds, and honor explicit `noFill` (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser, precedence, clear, gradient, pattern, and geometry regressions authored, not run; theme references, effect lists, and visual parity remain open).

- Match pinned CREEngine’s Japanese/Chinese `line-break: normal` and `loose` opportunity before U+30A0, using a bounded analysis shadow that leaves publication text and saved offsets unchanged; Parley already handles the U+301C normal-mode case (`src/parley_layout/cre_loose_breaks.rs`; regressions authored, not run; mixed-language comparison remains open).

- Preserve supported DrawingML preset/custom dash arrays, round-dot caps, bevel/round/miter joins with bounded miter limits, compound outlines, and bounded triangle/stealth/diamond/oval/open-arrow line ends on PPTX shapes, with line color, component widths, and group transforms; unknown dash presets fall back to a solid stroke (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; dash, join, miter-bound, compound-width, marker-type and transform regressions authored, not run; visual comparison remains open).

- Render common DrawingML PPTX presets as their own bounded paths for rounded rectangles, polygons, four/five/six/eight-point stars, hearts, lightning bolts, plus signs, chevrons, and directional arrows; apply bounded direct `val N` adjustments to selected preset corners, insets, star radii, and arrow proportions instead of substituting rectangles (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; geometry/adjustment/bounds regressions authored, not run; formula-based guides and less common presets remain open).

- Render up to 32 custom DrawingML paths per PPTX shape with independent fill/stroke flags, bounded guide formulas, lines, cubic/quadratic Beziers, elliptical arcs, close commands, and custom text rectangles; cap aggregate commands, points and path bytes, and omit unsupported geometry rather than substituting a rectangle (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; guide, multi-path, flag, arc, text-inset, count and rejection regressions authored, not run).

- Render bounded DrawingML linear/path gradients and 54 pattern presets on supported PPTX shape paths, retaining actual ellipse/rectangle geometry and group transforms; signed-outset rectangular focus rectangles are clipped to the path and retain bounded color-band rendering (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; ellipse fill and transform regressions authored, not run; smoothness and pinned visual parity remain open).

- Render bounded DrawingML rectangular and table-cell shape path gradients with up to 128 vector bands between inset focus rectangles and cell bounds, preserving alpha-aware stop interpolation; signed outsets are clipped to cell bounds before bounded color-band rendering (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser, band geometry/color and fallback regressions authored, not run; smoothness and parity comparisons remain open).

- Combine a bounded PPTX column-chart group with up to seven standard-line groups when category values, category/value axis IDs, and marker mode match; merge cached line series under existing group, series, point, and page-output limits while rejecting incompatible combinations (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; axis and rejection regressions authored, not run; representative presentation and pinned-KOReader comparison remain open).

- Render bounded circular DrawingML PPTX table-cell path gradients as centered elliptical XPS radial brushes, preserving ordered alpha-aware stops, signed `fillToRect` center shades clipped to the cell, and direct-cell precedence; malformed/out-of-range focus rectangles and unsupported path kinds retain the first-stop solid fallback (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser, radial/focus geometry, alpha-stop, and fallback regressions authored, not run; visual parity remains open).

- Render all 54 DrawingML PPTX table pattern-fill presets as bounded repeating XPS vector tiles, preserving foreground/background alpha and direct-cell precedence (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser, preset coverage, color, direct-override and output-bound regressions authored, not run; pixel parity remains open).

- Preserve bounded PPTX table-cell linear gradients with ordered alpha-aware stops, scaled or unscaled angle direction, table-style application, and direct-cell fill precedence; unsupported path geometry retains the prior first-stop solid fallback (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser, orientation, alpha-stop, and direct-override regression authored, not run).

- Preserve stacked-line grouping in bounded PPTX column/line and area/line combos, including cumulative values, per-category sign normalization, gap breaks, independent axis bounds, and right-side line scales (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser and mixed-render regressions authored, not run).

- Keep stacked and percent-stacked column series in the column group when dispatching bounded PPTX column/line combos, so the existing stack renderer receives the right series (`src/pptx/fixed.rs`; group-classification regression authored, not run).

- Render cached-data PPTX stacked and percent-stacked line charts with independent positive/negative cumulative boundaries, per-category sign normalization, missing-value gaps, optional markers, and searchable labels (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser, boundary, normalization, and render regressions authored, not run).

- Preserve stacked and percent-stacked columns when combined with a standard PPTX line group, including positive/negative accumulation, per-category normalization, and the shared or secondary numeric scale (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser and render regressions authored, not run).

- Render bounded PPTX standard or stacked/percent-stacked column plus standard, stacked, or percent-stacked area combos with shared or separate value scales, translucent fills, category labels, and right-axis labels (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; axis and render regressions authored, not run).

- Render bounded PPTX standard- or stacked-area plus standard-line combo charts when their cached groups share a category axis, with shared or separate bounded value axes and right-side labels for a secondary line scale (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; axis relationship, scale and render regressions authored, not run).

- Render bounded PPTX combos of two standard, stacked, or percent-stacked area groups on shared axes, retaining each group's filled regions, stack normalization, explicit axis bounds, searchable labels, and missing-value gaps (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; detection and mixed-render regressions authored, not run).

- Render bounded PPTX area/area combos on a shared category axis with separate value axes, using each group's own finite scale and honoring the right-axis position and labels (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; axis relationship and independent-scale regressions authored, not run).

- Render cached-data PPTX stacked and percent-stacked area charts with independent positive and negative accumulators, per-category percentage normalization, searchable series/category labels, and gaps at missing values (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; mode, boundary, normalization and gap regressions authored, not run).

- Preserve MathML `mathcolor` and `mathbackground` in formula SVG output, including inherited color and local overrides, before the existing grayscale e-ink raster path (`src/mathml.rs`, `docs/mathml-reading.md`; regression authored, not run).

- Match CREngine's default word-space condensing when no percentage pair is saved: keep additive spacing intact, and shrink eligible spaces by up to 50% only when needed to fit a line. Preformatted and locked spaces remain unchanged; the authored regression checks a retained 3 px additive gap (`src/parley_layout.rs`, `vendor/parley/src/layout/word_spacing.rs`, `docs/word-spacing.md`; not run).

- Read embedded PowerPoint SVG pictures through Reader's bounded renderer, prefer `asvg:svgBlip` over the PNG compatibility image, enforce a presentation-wide raster-pixel budget, and fall back to the raster blip when vector rendering fails (`src/pptx/fixed.rs`, `src/svg_image.rs`, `docs/pptx-reading.md`; regressions authored, not run).

- Honor bounded DrawingML `marR` paragraph margins when wrapping and aligning PowerPoint slide text and table-cell paragraphs, with direct, list-level and master-default precedence (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regressions authored, not run).

- Honor bounded PPTX bullet sizes that follow text or use DrawingML percentage/point values; direct paragraph and level settings override inherited master sizing (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regressions authored, not run).

- Inherit PPTX master title/body/other `<a:defPPr>` paragraph defaults beneath all nine text-style list levels, preserving each level’s more-specific overrides (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Resolve bounded DrawingML theme font faces for Japanese, Simplified/Traditional Chinese, Korean, Arabic, Hebrew, Indic and other supported scripts using each text run's language tag, with generic-theme fallback for unknown languages (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Honor explicit DrawingML `noFill` on PPTX table-style and direct cell borders so it clears inherited or less-specific edges, including active inside borders (`src/pptx/fixed.rs`; region, inside-edge and direct-clear regressions authored, not run).
- Preserve DrawingML compound line values on direct and themed PPTX table borders with width-bounded parallel strokes for double, thick/thin, thin/thick, and triple styles (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser and renderer regressions authored, not run; pinned-renderer comparison remains open).
- Render bounded DrawingML `custDash` patterns on direct and table-style PPTX borders, converting up to 32 positive dash/gap stops into stroke-relative lengths and omitting malformed or oversized patterns (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; direct/style resolution and bound regressions authored, not run).
- Resolve bounded PPTX table-style `lnRef` references through the theme line-style list, preserving supported width/dash and local theme-color overrides; omit index zero and invalid references (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; resolution and invalid-index regressions authored, not run).
- Apply PPTX table-style `insideH`/`insideV` borders only to internal edges within their active whole-table or conditional row/column region; keep direct cell edges authoritative (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; region and renderer regressions authored, not run).
- Render direct and table-style PPTX cell diagonals with bounded line styling, including dashed presets and direct-cell precedence (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; both directions and renderer regressions authored, not run).
- Preserve bounded DrawingML preset dash patterns on direct and themed PPTX table borders, draw dot presets with round caps, retain direct cell precedence, and omit unknown patterns (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; mapping, cap and renderer regressions authored, not run).
- Render bounded cached-data 2D clustered-column and standard-line PPTX combo charts with shared or separate primary/secondary value axes, preserving categories, explicit finite bounds, per-series colors, line markers and missing-value gaps (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regressions authored, not run).
- Preserve bounded FB2 table rows, cells and captions with validated spans and percentage column tracks; retain lists, reversed/explicit numbering, description lists, line breaks and common inline formatting; apply stock FictionBook table, list, code/pre, description-list and inline defaults plus the `spacing` element's 5 px letter spacing (`src/loose.rs`, `src/book_style/base_stylesheets.rs`, `docs/base-stylesheets.md`; import and computed-style regressions authored, not run).
- Keep accessible MathML labels aligned with rendered formulas: preserve paired `mmultiscripts` indices, use the rendered `maction` child, omit invisible `mphantom` content, and retain bounded malformed-input fallbacks (`src/mathml.rs`, `docs/mathml-reading.md`; regressions authored, not run; W3C MathML Core §3.4.3).
- Reduce classical Japanese `Vべし` prohibitive and continuative forms (`べからず / べからぬ / べからざる / べく / べし`) to bounded dictionary candidates, including `する` forms and `べからざるもの` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; NINJAL BESHI).
- Reduce bounded Japanese `Vて / Vでよかった` result clauses, including polite, explanatory, questioned and comma-separated forms, to exact-dictionary verb candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation Irodori Lesson 6).
- Preserve bounded XLSX picture alternative text from `cNvPr/@descr`, falling back to `@title`, with a 1,024-character limit (`src/xlsx.rs`, `docs/xlsx-reading.md`; regression authored, not run).
- Preserve bounded PowerPoint picture descriptions from `p:cNvPr/@descr` (or `@title`) in the fixed-page text layer as invisible positioned runs, making them searchable and selectable/copyable without changing slide pixels (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Preserve per-run PowerPoint table text size, color, typeface, emphasis, underline/strike, baseline shift, and safe links while wrapping mixed-style cell text (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Apply bounded DrawingML group alpha modulation as fixed-page group opacity, retaining nested group transforms and ignoring invalid percentages (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regressions authored, not run).
- Preserve PPTX table paragraph before/after spacing and point/percent line spacing in cell layout, alongside per-run typography (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Translate and reverse-map all 214 Vietnamese gesture-dispatcher choices so their values stay intact and menu search can recognize their English aliases (`src/app/interface_language.rs`, `docs/interface-language.md`; catalog round-trip regression authored, not run).
- Remove the duplicate Arabic `Reading progress` catalog key; its two identical entries produced no change in displayed text.
- Reduce the common ら抜き potential of irregular Japanese `来る` across kana and both kanji spellings, including bounded negative, past, te, conditional and polite forms (`src/dictionary/word_forms/japanese.rs`; regressions authored, not run; pinned KOReader Japanese deinflection reference reviewed).
- Reduce Japanese `Vないでいる` plus bounded past, polite, question and connective forms through existing negative-verb morphology; guard against stripping adjectives and copulas (`src/dictionary/word_forms/japanese.rs`; regressions authored, not run; pinned KOReader Japanese deinflection reference reviewed).
- Fetch up to 500 validated Wikipedia language links for full articles, paginate the picker ten at a time with hardware buttons, and start the selected language directly while preserving the prior article for Back (`src/online_lookup.rs`, `src/app/online_panel.rs`; request-bound, pagination, direct-switch and restore regressions authored, not run).
- Prioritize the explicitly configured Wikipedia edition and Reader interface-language edition in the cross-language picker while preserving the order of remaining links (`src/app/interface_language.rs`, `src/app/online_panel.rs`; ordering regression authored, not run).
- Add an editable, persisted Wikipedia language priority list with validation, deduplication and a 32-language limit; use it before the configured edition and interface-language fallback (`src/app/online_panel.rs`, `src/app.rs`; persistence and validation regression authored, not run).
- Reduce bounded Japanese dictionary-form/past-verb and `Nの` candidates before `ついでに / 序でに`, while keeping demonstrative phrases literal (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; focused regression cases authored, not run; full-corpus comparison remains open).
- Render bounded cached-data PPTX doughnut charts with validated hole sizes and concentric rings for multiple series; keep categories and percentages searchable (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; mode, hole-size, ring-geometry, and multi-series regressions authored, not run).
- Apply bounded PPTX theme table styles for whole-table, band, first/last row/column, and corner regions; support solid cell fills/borders plus basic themed text color, family, bold, and italic defaults, with direct cell formatting precedence (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Add initial bounded presentation MathML rendering for reflowable XHTML using OpenType MATH layout, the configured Math font role when supported, bundled STIX Two Math fallback, and Reader's SVG raster path; formula sizing participates in the image cache, and image actions receive bounded semantic labels (`src/mathml.rs`, `src/source.rs`, `src/parley_layout.rs`, `docs/mathml-reading.md`). Copy and selection behavior were implemented in a later change; runtime tests and KOReader comparison remain open.
- Index bounded MathML accessibility labels in full-text and nearby reflow search, routing matches to their formula illustrations; pass the configured Math font face through foreground, background pagination, and eager typography (`src/search.rs`, `src/search/nearby.rs`, `src/session.rs`, `src/session/screen_pages/background.rs`, `src/session/screen_pages/eager.rs`, `docs/mathml-reading.md`; regressions authored, not run). Formula copy and selection were implemented in a later change; runtime tests and KOReader comparison remain open.
- Make rendered MathML formulas selectable: formula taps select their bounded semantic labels, copy and saved highlights retain that label, larger text selections copy labels for included formulas, and highlight geometry covers formula artwork. Hide text-range-only actions for a formula object (`src/selection.rs`, `src/parley_layout.rs`, `src/app/selection_popup.rs`, `docs/mathml-reading.md`; regressions authored, not run). Pinned-runtime comparison remains open.
- Render supported nested PPTX shape groups with child-coordinate translation, nonuniform scaling, rotation, and reflection for contained text, shapes, pictures, and tables; bound depth, group count, and scale (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Resolve bounded PPTX major/minor theme font references for slide runs, table cells, and layout/master placeholder defaults; pass safe named families through the Reader font resolver with its configured fallback stack (`src/pptx/fixed.rs`, `src/xps.rs`, `docs/pptx-reading.md`; import, theme-reference, table-cell, inherited-family and family-bound regressions authored, not run).
- Render PPTX direct and per-shape list-style bullets plus Arabic, alphabetic and Roman ordered markers at the declared paragraph level; honor `buNone`, marker font/color, and wrapped-text hanging indentation (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; marker, numbering and positioned-render regressions authored, not run).
- Inherit PPTX list markers and list-level text size/emphasis/color/typeface plus marker font/color and hanging-indent metrics through matching layout/master placeholders and master title/body/other list styles; preserve direct and shape-style precedence and `buNone` suppression (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; master-style extraction and inherited-render regressions authored, not run).
- Inherit PPTX list-level alignment, left margin, first-line indent, before/after spacing, and point/percent line spacing through master `txStyles` and matching layout/master placeholder list styles; preserve more-local paragraph and shape-style precedence (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; inheritance regression authored, not run).
- Render bounded PPTX cached-data clustered column and bar charts from local chart relationships, with selectable/searchable titles, series, categories, and sparse value labels; cap 32 chart frames per slide, 16 series per chart and 128 points per series, and skip unsupported chart kinds (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; parser, renderer, and package-integration regressions authored, not run).
- Render bounded PPTX standard line charts from cached series/category data; preserve missing-value gaps, optional circular markers, series colors and searchable labels (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; chart-mode and renderer regressions authored, not run).
- Render bounded PPTX standard area charts with translucent series fills, searchable cached labels, and gap-separated filled regions (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; area-mode and gap-render regressions authored, not run).
- Render bounded PPTX standard pie charts from cached values and categories, honor `varyColors`, use per-point or theme colors, and show percentage labels when space permits (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; mode and rendering regressions authored, not run).
- Render bounded PPTX XY scatter charts from cached numeric pairs with numeric axes and marker, line, or line-marker styles; gaps break connecting lines (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Render bounded PPTX stacked and percent-stacked column/bar charts with separate positive and negative accumulators and per-category normalization (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; mode, range, normalization, and segment regressions authored, not run).
- Resolve each PPTX slide layout's related master color map for all twelve theme aliases, then apply slide-level `clrMapOvr` overrides. Cache the bounded map by layout path (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; regression authored, not run).
- Apply ordered DrawingML hue, saturation, and luminance transforms to direct and theme colors in bounded PPTX reading, including absolute values, signed offsets, and modulation above 100%; preserve the existing 64-operation cap (`src/pptx/fixed.rs`, `docs/pptx-reading.md`; three regressions authored, not run).
- Preserve repeated spaces, indentation, blank lines and tab stops in semantic `<pre>` blocks and cascaded CSS `white-space: pre/pre-wrap` in StarDict HTML definitions; lay blank lines out as nonsearchable spacer rows, permit CSS `normal` resets, and keep link hit ranges mapped to visible text. Long lines wrap to the Kindle viewport. Full CSS support and KOReader comparison remain open (`src/dictionary/article.rs`, `src/dictionary.rs`, `src/app/dictionary_panel.rs`, `docs/dictionary-html-articles.md`; regressions authored, not run).
- Route macro-free PPTX presentations through Reader's bounded fixed-page session using an in-memory slide conversion. Preserve slide canvas and order, positioned text, standard theme palette colors, slide-master color maps, and common ordered RGB/HSL/alpha transforms; resolve bounded major/minor theme fonts and direct/list-style bullets; inherit layout-placeholder geometry, basic text defaults, and list-level paragraph geometry/spacing; apply direct paragraph before/after and line spacing; render cached-data clustered column/bar, standard line/area/pie, XY scatter, and stacked/percent-stacked charts, simple table cell text/placement, direct solid cell fills/basic borders, merged-cell geometry and cell vertical anchoring, bounded nested shape groups, common shapes, supported cropped raster images, safe links, title outline entries, and core metadata; reuse fixed-page navigation, search, selection, zoom, bookmarks, and resume. Other master/layout-inherited text styles, master-only geometry, complex DrawingML, theme-driven table styling, smoothed/3D/combo charts and SmartArt, exact typography and real-file/KOReader comparisons remain open (`src/pptx.rs`, `src/pptx/fixed.rs`, `src/fixed_session.rs`, `src/reading_profiles.rs`, `docs/pptx-reading.md`; authored regressions not run).
- Preserve explicit PPTX paragraph and run bold, italic, underline, and strike-through in Reader's reading flow; explicit run settings override paragraph defaults (`src/pptx.rs`, `docs/pptx-reading.md`; regression and KOReader comparison remain deferred).
- Add KOReader's **Menu search** dispatcher action to gesture bindings, multiswipes, ordered action chains and profiles, using Reader's existing menu-search screen and search icon (`Binding::SearchMenus`; direct behavior comparison remains deferred).
- Keep rolling saved-highlight boundary edits within the visible custom flow selected when editing began. Word/grapheme stepping skips hidden source ranges, same-flow movement can cross adjacent chapters, tapped Start/End placement is flow-limited, and moved edges are revealed through visible flow coordinates (`src/app/extend_highlight.rs`, `src/selection.rs`, `src/session.rs`, `src/session/hidden_flows.rs`, `src/library/hidden_flows.rs`; implementation untested; popup, persistence and pinned-runtime comparison remain open).
- Add direct saved-highlight Start−/Start+/End−/End+ controls. Taps adjust word boundaries; continuous EPUB text can step across screen pages and adjacent spine chapters, revealing the moved edge; long presses adjust by grapheme only in rolling text. Paged and fixed-page highlights stay word-based and preserve annotation metadata (`src/app/extend_highlight.rs`, `src/selection.rs`, `src/session.rs`, `src/fixed_selection_range.rs`; EPUB/PDF and cross-spine regressions authored, not run; hidden-flow behavior is implemented but untested; popup, persistence, fixed-page continuation and KOReader comparison remain open).
- Reduce bounded Japanese exception phrases `Nを除いて / Nを除き / Nを除けば` and attributive `Nを除く` to exact-dictionary candidates; preserve one-character nouns and avoid residual `は / も` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; full corpus comparison remains open).
- Match KOReader's selection-popup action order and **Search** label for the shared actions, keep the Reader-only Chapter action after the stock sequence, and localize Search in the Vietnamese selection popup (`src/app/selection_popup.rs`, `src/app/interface_language.rs`; action-order regression authored, not run; popup timing and runtime comparison remain open).
- Preserve bounded DOCX/DOCM paragraph alignment, page-break-before, keep-next and suppress-auto-hyphenation through direct or inherited Word paragraph properties projected onto parsed source elements; generated XHTML revisions and saved anchors stay unchanged (`src/docx.rs`, `src/source.rs`, `src/word_paragraph.rs`, `src/epub.rs`, `docs/docx-reading.md`; regression authored, not run; spacing, indents and runtime comparison remain open).
- Preserve supported DOCX/DOCM numbered and bulleted list markers through bounded numbering-part parsing and source-side layout metadata, including paragraph-style inheritance, start overrides, nested lists across numbering IDs, KOReader-compatible marker-format selection, and a single indexed block pass; keep generated XHTML and saved anchors unchanged (`src/docx.rs`, `src/source.rs`, `src/list_marker.rs`, `src/epub.rs`, `src/book_style.rs`, `docs/docx-reading.md`; regressions authored, not run; custom formats and KOReader rendering comparison remain open).
- Preserve bounded Word 97 `.doc` table column proportions in an XHTML `<colgroup>` and initial contiguous flagged header rows as `<th scope="col">`; keep real-document and KOReader comparison work open (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; width, header-row, empty-cell and rendering regressions authored, not run; [MS-DOC TDefTable](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/de06ec41-a0ac-4046-9096-cdfaa0091ad9), [table-header property](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/b39a6648-501c-4361-8366-4f042f579469)).
- Preserve bounded Japanese verb lookup candidates through `Vことなく / 事なく` negative connectives (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation DNE00009).
- Reduce formal Japanese `N/V(dictionary form) + に際して / に際し` and `+ にあたって / にあたり` occasion phrases, including common polite and topic-marked forms, to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japanese grammar references).
- Reduce Japanese repeated-event `V(dictionary form) + たびに / 度に` and `Nの + たびに / 度に` phrases to bounded dictionary candidates; retain demonstratives as literal selections (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; positive and false-positive regressions authored, not run; MIT Tobira grammar lesson).
- Reduce bounded Japanese additive and locative `うえに / 上に` phrases to preceding dictionary candidates; keep ambiguous location/additive sense dependent on dictionary lookup (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation grammar inventory, DCH00004).
- Reduce Japanese `Nに伴って / に伴い`, kana and attributive `Nに伴う / Nに伴った` variants to the preceding noun phrase (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation Irodori).
- Reduce Japanese `N / V(dictionary form) + にしたがって / に従って` related-change and conformity phrases to the preceding noun or verb, including `にしたがい / に従い` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation writing-method resource).
- Reduce bounded Japanese `とは限らない` partial-negative clauses to their preceding predicate or noun, including common plain, polite, past, question and connective endings; keep installed-dictionary validation authoritative (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00015).
- Add a persisted Spanish partial locale for core Reader surfaces and all 213 static gesture-dispatcher choices; preserve reverse English search aliases and user text, with English fallback for uncovered controls (`src/app/interface_language/spanish.rs`, `src/app/interface_language.rs`, `src/app/top_config.rs`, `src/app.rs`; persistence/catalog and dispatcher coverage regressions authored, not run).
- Complete Catalan labels and reverse English search aliases for all 213 static gesture-dispatcher choices (`src/app/interface_language/catalan.rs`, `src/app/interface_language.rs`; dispatcher coverage regression authored, not run).
- Show saved status and completion percentage in Book status/details with Arabic, Vietnamese and Catalan labels, and import/export KOReader `summary.status` with fingerprint-checked status-only import, Reader/KOReader status mapping, and explicit `nil` clearing for unread books in copied sidecars (`src/app.rs`, `src/app/book_review.rs`, `src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`, `src/koreader_sidecar.rs`; regressions authored, not run).
- Add bounded Japanese `さえ / でさえ / さえ…ば` candidates for noun phrases, `Vます/potential-stem さえ すれば`, and `Vてさえ` auxiliary forms; retain the selected passage and require an exact dictionary entry (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BMA00040).
- Preserve Japanese `さえ` noun candidates inside full-sentence selections that continue past the conditional, and for noun phrases marked by a case particle before `さえ`; reject lexical-stem false positives such as `押さえれば` and preserve kana nouns ending in `と` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BMA00040).
- Add an opt-in Reader high-memory warning with KOReader interval and threshold settings, repeating confirmation, and an explicit save-and-exit action (`src/app/memory_alert.rs`, `src/app/reading_footer.rs`, `src/app/top_config.rs`; regressions authored, not run; runtime comparison remains open).
- Reduce Japanese bounded result clauses `Vた末(に)` / `Vたすえ(に)` and `Nの末(に)` / `Nのすえ(に)` to dictionary-validated candidates while preserving lexicalized nouns such as `年末` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation and Marugoto examples).
- Reduce Japanese `Vます-stem + 次第 / しだい` prompt-action clauses to bounded verb candidates, including irregular `来る` and verbal-noun `する`, while preserving noun `N次第` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation grammar explanation).
- Reduce Japanese immediate-event `Vたとたん(に)` / `Vた途端(に)` clauses to bounded past-predicate candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation grammar explanation).
- Reduce literary Japanese negative `Vぬ` forms through bounded godan, ichidan and irregular verb stems; keep the homographic completive reading ambiguous (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; NINJAL historical corpus morphology rules).
- Reduce Japanese appearance nouns in `-げ` to bounded adjective or noun dictionary candidates, including `悲しげ`, `楽しげ`, `不安げ`, `賢げ` and `寒げ` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Agency for Cultural Affairs, 送り仮名の付け方).
- Reduce Japanese `かぎり / 限り` condition and information-scope clauses to dictionary-validated predicate, noun and adjective candidates while preserving literal lookup (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00033).
- Reduce Japanese `につれて / につれ` change clauses to bounded noun and dictionary-form verb candidates, preserving literal lookup and exact dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00034).
- Reduce Japanese `とともに / と共に / と同時に` simultaneous/change clauses to bounded noun, dictionary-form verb and copular predicate candidates, retaining exact dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00073).
- Reduce Japanese noun-attached role, viewpoint, topic, relation, target, comparison and contrast clauses (`として`, `にとって`, `について`, `に関して`, `に対して`, `に比べて`, `と比べ`, `と違って`) to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00002, BMA00004, BMA00007, BMA00014, BMA00026, BMA00028, BMA00060).
- Reduce Japanese noun-attached place/scope, cause/method, mediation, dispute, exemplar and audience clauses (`において`, `によって`, `を通じて`, `をめぐって`, `をはじめ`, `向け`) to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00027, BMA00047, BMA00049, BMA00050, BMA00052, BMA00055).
- Reduce Japanese noun-attached limit, range and invariance clauses (`に限って`, `に限り`, `に限らず`, `にかかわらず`, `にもかかわらず`, `にかかわりなく`, `は問わず`, `を問わず`) to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00013, BMA00023, BMA00059).
- Keep the generic Japanese `限り` reducer from proposing an attached case particle such as `に` alongside the noun-specific `Nに限り` candidate; author a regression exclusion (`src/dictionary/word_forms/japanese.rs`; not run).
- Reduce bounded Japanese `Nの / V(dictionary form) / Vた + 上で` constructions and `上では / 上でも / 上での` continuations to dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00061).
- Reduce Japanese `Nの / V(dictionary form) / Vた + 際 / 際に / 際は` phrases to bounded dictionary candidates while keeping demonstrative `この際` forms literal (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation grammar inventory and JFS lesson material).
- Reduce Japan Foundation additive `だけでなく…も` and `ばかりか / ばかりでなく` clauses through bounded noun, adjective and predicate candidates, including documented `に / で / から` attachments and copula forms (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00003 and BMA00070).
- Reduce Japanese contrastive `反面 / 半面` and documented `Nは別として / Vかどうかは別として` clauses to bounded dictionary candidates; keep demonstrative `その反面` literal (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation DCH00010 and DCH00005).
- Reduce Japan Foundation `といっても / とはいえ` plain predicate clauses and `Nをうけて / Nを受けて` noun clauses to bounded lookup candidates, including copula variants (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation BMA00020, BMA00053 and DCH00004).
- Reduce Japanese `Vます-stem + つつある` change clauses and predicate-attached `ものだ / ものではない` forms to dictionary candidates; retain possessive `Nのものだ` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; Japan Foundation DCH00004 and BMA00021).
- Add the fixed Japan Foundation `言うまでもない / 言うまでもなく` expression's verb headword as a bounded candidate, including kana spelling (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run).
- Extend Japanese `こそ` focus candidates into longer selected clauses, including `Nこそ…`, `Vてこそ…`, `からこそ`, and `であればこそ`; guard the lexical substring in `起こそう` (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BMA00062).
- Add `Nより / Nよりも / Nよりは` comparative lookup candidates, including one-character nouns, alongside existing Japanese comparison connectors (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BTS00102).
- Add Japanese approximate quantity/time and degree lookup candidates for `Nぐらい / Nくらい / Nごろ / Nほど / N程`, retaining common particle, copular and kanji variants (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; comparison remains open; Japan Foundation BTS00019 and grammar inventory).
- Add bounded Japanese lookup candidates for `というより`, causal `せいだ / せいで / せいか` and `せいにする`, plus negative clauses headed by `決して / 必ずしも / あまり / あんまり`; preserve the original phrase and require exact dictionary entries (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation grammar inventory, BMA00019, BMA00015, BMA00066 and BTS00155).
- Read common XLSX built-in and custom number/date/time formats through bounded `cellXfs`/`cellStyleXfs` inheritance, honor the 1900/1904 date systems, and label top-left merged ranges; formula calculation, charts, vector drawing and print layout remain unsupported (`src/xlsx.rs`, `docs/xlsx-reading.md`; regression cases authored, not run).
- Render bounded PNG/JPEG/GIF pictures embedded in one-cell and two-cell XLSX drawing anchors at their starting worksheet row, preserve alt text, and reuse duplicate package images (`src/xlsx.rs`, `docs/xlsx-reading.md`; fixture authored, not run; exact image geometry, crop, overlap and column placement remain unsupported).
- Render bounded PNG/JPEG/GIF images embedded in XLSX one-cell and two-cell drawing anchors at the starting worksheet row, retaining alt text and reusing shared image parts (`src/xlsx.rs`, `docs/xlsx-reading.md`; fixture coverage authored, not run; exact image geometry and chart/vector drawing remain unsupported).
- Extend Japanese compound candidates with `かかる`, `きる`, `こなす`, and `そこなう / そこねる / 損じる` spellings; retain literal compounds and exact dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; NINJAL Compound Verb Lexicon).
- Compose Japanese compound candidates with bounded passive, causative, honorific and te-form first-verb reductions, including bare `おVになり` continuation; allow up to six reductions under the existing 128-candidate cap (`src/dictionary/word_forms/japanese.rs`; regression cases authored, not run; NINJAL Compound Verb Lexicon).
- Add dictionary-validated Japanese compound candidates for `そびれる / 遅れる / 忘れる / 残す / 誤る / あぐねる / 飽きる` through common inflections (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Asao compound-productivity study).
- Reduce Japanese `Vます-stem + 出る` and possibility `Vます-stem + 得る / うる` compounds through bounded conjugations to dictionary-validated verb candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Asao compound-productivity study).
- Add dictionary-validated candidates for documented Japanese compound endings `合う / 直す / かねる・兼ねる / つける / 抜く / 通す / 切る / 尽くす / 終える / 慣れる / まくる` through common conjugations (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Rikkyo University grammar study).
- Reduce productive Japanese `Vます-stem + 損なう / 損ねる / 損ずる` failure compounds, including conjugated `ずる`/`じる` forms, to dictionary-validated candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Rikkyo University grammar study).
- Add bounded Japanese inceptive `Vます-stem + かける` dictionary candidates for common conjugated and `かけ / かけだ / かけの` forms; retain literal compounds and require exact dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Rikkyo University grammar study).
- Preserve bounded top-level Word 97 table cells and rows as XHTML; validate explicit row cell definitions and reject nested, merged, rotated or malformed table structures (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; regressions authored, not run).
- Preserve horizontal rules as source-anchored blocks; paint centered 1px Traditional, HTML and FictionBook or 2px classic gray separators; keep **None** unstyled and honor declared widths with Publisher block sizing (`src/source.rs`, `src/book_style/base_stylesheets.rs`, `src/publisher_padding.rs`, `src/parley_layout.rs`; regressions authored, not run).
- Match pinned classic stylesheet insets for epigraphs, citations, stanzas, author lines and annotations; center dates at 80% and reduce note-body text to 80%. Keep these base-sheet insets when publisher styling is disabled (`src/book_style/base_stylesheets.rs`; regressions authored, not run).
- Preserve pinned Dictionary stylesheet emphasis semantics: render `emphasis`/`i` in italics and `strong`/`b` in bold (`src/book_style/base_stylesheets.rs`; regression authored, not run).
- Extend the classic CHM/DOC/HTM/RTF/TXT compatibility styles with pinned inline emphasis, strong, underline, strike-through, small/big and `nobr` behavior (`src/book_style/base_stylesheets.rs`; regression authored, not run).
- Add PDF/DjVu gesture and multiswipe actions for OCR preference and the five scan auto-straightening stops; expose them in PDF/DjVu profiles and hide them in other profile formats (`Binding::{SetForceOcr, SetScanStraighten}`; dispatch and profile regressions authored, not run).
- Add bounded Japanese inferential `らしい` deinflection for common plain, polite, negative, past and connective forms; exclude selected lexicalized adjectives and retain dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run).
- Add bounded Japanese desiderative `V-てほしい` / `V-でほしい` lookup candidates for positive, negative, past, conditional, polite and explanatory forms; require a te/de boundary and exact dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation Irodori).
- Add distinct bounded Japanese `V-てある` / `V-である` result-state candidates, keeping the construction separate from `V-ている` and validating the resulting headword (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BTS00124).
- Add bounded Japanese respectful `おVなさる` / `ごNなさる` and compound `お/ご…になっていらっしゃる` deinflection for common inflections; require the honorific prefix and retain dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run).
- Add bounded Japanese humble `お/ご…申し上げる` deinflection for common plain, te-form, polite, negative and past forms; require the honorific prefix and preserve dictionary validation (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run).
- Add bounded Japanese humble `おVいたす` / `ごNいたす` deinflection for common plain, te/de, polite, negative and past forms. Preserve dictionary validation and reject the Japan Foundation's listed `おV` exceptions (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run).
- Add Paged/Continuous view mode, top-status-header On/Off and all four Legacy/Flat/Book/Web publisher render-mode actions to gestures, multiswipes and compatible reflow profiles (`Binding::{SetPageScroll, SetTopStatusHeader, SetPublisherRenderMode}`; regressions authored, not run).
- Add KOReader's six content-DPI presets, Fast/Best image scaling, and Original/Inverted night-image actions to gestures, multiswipes, and reflow profiles; apply each through the existing per-book settings and anchored reflow (`Binding::{SetRenderDpi, SetSmoothImages, SetNightImagesInverted}`; dispatch and profile regressions authored, not run).
- Add KOReader's `embedded_css` and `embedded_fonts` On/Off dispatcher choices to gestures, multiswipes, and reflow profiles; update the existing per-book Text preferences through anchored reflow and omit them from fixed-page profiles (`Binding::{SetPublisherStyles, SetEmbeddedFonts}`; dispatch and profile regressions authored, not run).
- Add KOReader's nine size-scaled L/R, top and bottom margin presets and linked/independent vertical margins to gesture, multiswipe and reflow-profile actions; preserve the current reading passage (`Binding::{SetHorizontalMargins, SetTopMargin, SetBottomMargin, SetVerticalMarginsLinked}`; regressions authored, not run).
- Add KOReader's **Edit book-specific style tweak** dispatcher action; it opens the active reflowable book's CSS editor directly and is available to gestures, multiswipes and text profiles (`Binding::EditBookTweak`; regressions authored, not run).
- Add KOReader's **Set visible pages** dispatcher action as **Set one page** and **Set two columns** in gestures, multiswipes and reflow profiles. Reuse the per-book facing-page setting, preserve the reading anchor, and omit the actions from fixed-page profiles (`src/app/gestures.rs`, `src/app/profile_panel.rs`; regressions authored, not run).
- Add KOReader's **Show bottom menu** dispatcher action to gestures, multiswipes and saved profiles; it opens the bottom reading controls without opening the top menu (`src/app/gestures.rs`, `src/app/gestures/multiswipes.rs`; regressions authored, not run).
- Match KOReader's status-bar dispatcher toggle when combined status is enabled; it now alternates between the hidden footer and page/progress display (`src/app/gestures.rs`; regression authored, not run).
- Add KOReader's seven per-book font-weight, eight font-contrast, three font-hinting and four font-kerning presets to Reader gesture, multiswipe and text-profile actions; retain the reading anchor and clear conflicting bold/contrast modes (`src/app/gestures.rs`, `src/app/gestures/multiswipes.rs`, `src/app/profile_panel.rs`; regressions authored, not run).
- Protect a nested ZIP's cached parent directory while extracting one of its supported members, so cache pruning cannot delete the active source before the copy and CRC check finish (`src/library.rs`, `docs/archive-reading.md`; regression authored, not run).
- Add KOReader word-expansion gesture actions for its 0%, 5% and 15% presets; apply them to the current reflow book while preserving its reading anchor (`src/app/gestures.rs`; regression authored, not run).
- Add KOReader book status, information, description and cover dispatcher actions. Reuse current book details and status controls, include reading-page and active-day totals, and open description and cover views directly (`src/app/gestures.rs`, `src/app.rs`; routing regression authored, not run).
- Add KOReader's next/previous file-in-book-folder actions to Reader gesture, multiswipe and profile bindings; reuse current folder ordering and adjacent-document navigation (`src/app/gestures.rs`; routing regression authored, not run).
- Translate Catalan automatic page-turn and text-selection settings, preserve generated seconds and keep English menu-search aliases (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; round-trip regressions authored, not run).
- Translate the Catalan read timer and alarm controls, including the on-screen keyboard action, while leaving custom expiry text and generated time values untouched (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regression authored, not run).
- Translate Catalan bookmark-browser and saved-mark controls, including fixed filters, metadata labels, settings, counts, paging and selection-deletion prompts; preserve dynamic book text and user notes (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regressions authored, not run).
- Add bounded dictionary candidates for common Japanese colloquial long-e forms such as `すげえ`, `うるせえ`, `やべえ` and `見てえ`; require exact dictionary entries and keep the pinned GPL rule data out of Reader (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run).
- In fixed-page Page flipping mode, use an unassigned double tap to enter or exit regional zoom; preserve explicitly configured double-tap actions (`src/app/gestures.rs`; regression authored, not run).
- Render HTML dictionary ordered-list decimal, alphabetic and Roman markers and unordered disc, circle and square bullets, including per-item overrides and sequence restarts (`src/dictionary/article.rs`, `src/app/dictionary_panel.rs`; regressions authored, not run).
- Match KOReader's dictionary HTML block-fix elements so semantic, legacy, form and media containers preserve text boundaries and supported block margin/indent styles (`src/dictionary.rs`, `src/dictionary/article.rs`, `docs/dictionary-html-articles.md`; regression authored, not run).
- Resolve common polite, negative and ongoing Japanese contractions of `Vてしまう` / `Vでしまう` to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run).
- Localize the fixed read timer and alarm controls in Vietnamese while preserving user-entered expiry messages and numeric time values (`src/app/read_alarm/popup.rs`, `src/app/interface_language.rs`; regression authored, not run).
- Let applied CSS block margins provide inter-paragraph spacing instead of adding the Reader fallback gap on top, including zero-net signed collapses; publisher-margin Ignore keeps the native gap (`src/block_margins.rs`; regression authored, not run).
- Extend regional zoom to every fixed-page format, deriving scale and centering from transformed source geometry so rotation, page crop and scan straightening stay aligned. Enter from continuous PDF scrolling or a facing spread and restore the original multi-page view on exit (`src/fixed_session.rs`, `docs/regional-free-zoom.md`; transformed-view regressions authored, not run).
- Route fixed-page word selection, cross-page selection extension and PDF link taps through the touched page transform in a facing spread (`src/fixed_session.rs`; regressions authored, not run).
- Find text-like blocks in a bounded grayscale sample when a fixed page has no embedded text; keep the touched-location 2× fallback when no block is detected (`src/fixed_session.rs`; regressions authored, not run).
- Add optional ordered process-memory usage to the reading footer, with Linux resident-page accounting, one-minute refresh, unavailable-source hiding and migration for saved 18-item orders (`src/reading_controls.rs`, `src/app/reading_footer.rs`, `docs/footer-composition.md`; regressions authored, not run).
- Translate Catalan selection-popup actions, highlight style/color choices and selection guidance, with English aliases retained for menu search (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; round-trip regressions authored, not run).
- Match OpenXPS stroke caps across `IsStroked=false` gaps: restart dash phase at each stroked run, apply dash caps to truncated ends, and reserve line caps for eligible figure endpoints. Independently render bounded Flat/Square/Round/Triangle caps on line and Bézier paths (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Inherit bounded Word Heading emphasis and font size through fixed style chains; render bounded sprmCHps as a percentage of Reader's base size and apply direct CHPX toggle operands over the inherited style (src/word_doc/visibility.rs, src/word_doc.rs; style-chain and toggle regressions authored, not run).
- Resolve bounded inherited paragraph alignment, page-break, indent and spacing properties from Word Heading 1–9 styles and their fixed-heading base chain; direct paragraph properties override inherited values (`src/word_doc/visibility.rs`; inheritance, override, cycle and unsupported-base regressions authored, not run).
- Preserve all nine fixed Word Heading levels as stable XHTML anchors and Contents depths; use valid h6 markup for levels 7–9 while retaining their true outline hierarchy (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `src/generated_contents.rs`, `src/loose.rs`, `src/session/screen_pages.rs`, `docs/word-binary-candidate.md`; regressions authored, not run).
- Retain bounded Word 97 paragraph alignment, explicit page starts, indents and before/after spacing while keeping unsupported paragraph properties fail-closed (`src/word_doc/visibility.rs`, `src/word_doc.rs`, `docs/word-binary-candidate.md`; regressions authored, not run).
- Correct the XPS brush notes: `Stretch` is not an OpenXPS ImageBrush/VisualBrush attribute; the existing `Fill` tolerance is documented as a legacy extension (`docs/xps-reading.md`, `docs/plan.md`; ECMA-388 §§13.2–13.4).
- Resolve XPS named outline and hyperlink destinations through package-local Source-backed `StaticResource` transforms before creating page-space points (`src/xps.rs`, `docs/xps-reading.md`; XPS/OXPS regression authored, not run).
- Apply FixedPage opacity and bounded opacity masks to XPS vector page content inside the page transform, leaving the synthetic viewport background opaque (`src/xps.rs`, `docs/xps-reading.md`; opacity and gradient-mask regressions authored, not run).
- Preserve exact embedded XPS glyph-ID outlines under supported variable opacity masks and clip chains; group matching effects and charge glyph/mask/clip surfaces to the page pixel-work budget (`src/xps.rs`, `docs/xps-reading.md`; direct gradient-mask and clipped-outline regressions authored, not run).
- Reduce bounded Japanese `うちに` clauses after dictionary-form, `ている`, `ない`, i-adjective, na-adjective and `Nの` predicates, plus `間に` clauses after dictionary-form/`ている` verbs and adjective/noun connectors; reject negative `間に` and short noun false positives (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BMA00065).
- Reduce bounded Japanese `V(dictionary form) + 前に/まえに` and `Nの + 前に/まえに` phrases, rejecting negative verb forms and accidental `名前に` / `午前に` suffix matches (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BTS00130).
- Reduce bounded Japanese `とき/時` phrases for dictionary-form, `ている`, past, negative and i-adjective predicates plus `ANな` / `Nの` connectors, while guarding short clock-time suffix matches (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation Irodori).
- Reduce bounded Japanese contrastive `ものの`, `なものの`, `であるものの` and `とはいうものの` clauses to dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BMA00058).
- Reduce bounded Japanese contrastive `のに` and noun/na-adjective `なのに` phrases to dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BTS00029).
- Keep precise sideways XPS character and link hit regions under simulated italics by applying the XPS shear before the sideways transform (`src/xps.rs`, `docs/xps-reading.md`; regression authored, not run).
- Resolve Japanese `Vてから` and bounded `Vた後で/後に/あとで/あとに` sequences to existing te/de and past-form dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BTS00132 and BTS00129).
- Resolve bounded Japanese `Vた/Vない/Aい/ANな/Nの + まま` forms, including common state-preserving continuations, to dictionary lookup candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BMA00025).
- Reduce bounded Japanese negative `Vずに` forms through godan, ichidan and irregular `する`/`くる`/`ある` stems while preserving causative readings (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BMA00030).
- Reduce Japanese concessive `Vても` and bounded noun/na-adjective `でも` forms to exact dictionary lookup candidates, including te/de, negative connective and i-adjective cases (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; Japan Foundation BTS00107).
- Render VisualBrush Glyphs with bounded solid, linear/radial gradient, package-local ImageBrush or nested VisualBrush fills, including inline and StaticResource attribute/property forms (`src/xps.rs`; regression authored, not run).
- Match CRE's word-spacing fit order: a separator contributes its shrink capacity only after it fits with prior line capacity, so an overflowing separator cannot admit the next word (`vendor/parley/src/layout/line_break.rs`; regression authored, not run).
- Apply bounded signed CSS margins to dictionary blocks and collapse adjoining vertical margins with CSS sign rules before pagination (`src/dictionary/article.rs`, `src/app/dictionary_panel.rs`; regressions authored, not run).
- Render bounded XPS/OpenXPS Triangle dash caps along line and Bézier paths, including open-path endpoint rules, zero-length dash diamonds, and a cap-count limit. Regression cases are authored; verification remains deferred.

- Add anchored Small, Medium and Large word-spacing actions to Reader gestures, multiswipes and reflow profiles while preserving the current screen and reading panel (`src/app/gestures.rs`, `src/app/word_spacing.rs`; verification deferred).
- Edit exact word-spacing scaling and minimum percentages on gesture, ordered gesture, multiswipe and reflow-profile actions (`src/app/word_spacing.rs`; verification deferred).
- Resolve nested OpenXPS brush and geometry references from each resource's definition scope, respecting earlier dictionary entries and page/canvas shadowing for inline and Source-backed resources (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run; ECMA-388 §14.2.5).
- Read OpenXPS `sc#` color literals in solid vector brushes, gradient stops, VisualBrush paints and embedded Glyphs fills; clamp alpha, bound the implementation's linear-channel range and reject malformed values (`src/xps.rs`, `docs/xps-reading.md`; parser and rendering regressions authored, not run; ECMA-388 color syntax).
- Render OpenXPS linear and radial gradients with `ScRgbLinearInterpolation` by converting supported sRGB stops to bounded adaptive linear-light samples; alpha remains linear and generated SVG keeps its existing output cap.
- Japanese dictionary candidates now unwrap bounded `Vていく` / `Vてくる` motion and aspect forms, including common kana/kanji inflections and contractions. Lexicalized `持っていく／くる` and `連れていく／くる` compounds remain literal lookups.
- Render independent Flat, Square, Round and Triangle XPS/OpenXPS line-end caps on bounded undashed open paths, including mixed start/end pairs; closed paths receive no cap shapes, while unsupported triangular dash caps remain fail-closed (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run; OpenXPS §18.6.5).
- Decode bounded package-local TIFF and JPEG XR images in XPS/OpenXPS `ImageBrush` resources through Reader's orientation- and alpha-aware grayscale image path, retaining the eight-resource and 8 MiB package limits (`src/comic.rs`, `src/tiff_image.rs`, `src/svg_image.rs`; integration regression authored, not run; OpenXPS §13.2).
- Render package-local XPS/OpenXPS `ImageBrush` viewports in `Tile`, `FlipX`, `FlipY` and `FlipXY` modes with bounded repeated and mirrored SVG image tiles; retain `None` placement and reject unsupported modes (`src/xps.rs`, `src/svg_image.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Map required absolute XPS/OpenXPS `ImageBrush` `Viewbox` DIPs to source pixels using bounded image-resolution metadata and the 96-DPI fallback; clip each package-image tile to its viewport and preserve transparent out-of-source areas (`src/xps.rs`, `src/svg_image.rs`, `src/comic.rs`, `src/tiff_image.rs`; geometry, metadata, crop and invalid-unit regressions authored, not run; ECMA-388 §13.2 and §13.4.1).
- Resolve package-local `ResourceDictionary Source` references inside inline XPS/OpenXPS VisualBrush Canvas scopes, while rejecting nested remote-dictionary Source references (`src/xps.rs`, `docs/xps-reading.md`; positive and rejection regressions authored, not run).
- Resolve `{StaticResource key}` values written as text inside XPS/OpenXPS brush property elements, including nested VisualBrush Path paints, Glyphs fills and opacity masks (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Resolve XPS/OpenXPS clip geometry resources from property-element text as well as `Clip` attributes, including Source-backed dictionaries (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Resolve inline and Source-backed XPS/OpenXPS `PathGeometry` resources from `{StaticResource key}` text inside `Path.Data` property elements (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Apply bounded clips, solid/gradient/package-image Path paints, and solid/gradient/package-image alpha masks to XPS/OpenXPS VisualBrush Canvas/Path/Glyphs visuals; resolve nested inline and resource-backed VisualBrush paints and opacity masks up to depth 8 (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Paint bounded horizontal and sideways XPS/OpenXPS VisualBrush Glyphs from listed embedded fonts, with inline and static-resource visuals, HarfRust shaping, bounded vertical-origin metrics, bidi direction, bold and italic simulations, solid fills and supported clips; keep these decorative glyphs out of reading text and links (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Explain and regression-check rejection of missing or non-`Absolute` XPS/OpenXPS VisualBrush unit attributes, which ECMA-388 requires to be `Absolute` (`src/xps.rs`, `docs/xps-reading.md`; regression authored, not run).
- Match CREEngine's explicit `line-break: loose` CJK class substitutions in a bounded line-analysis shadow, preserving book text and saved UTF-8 offsets; skip ordinary blocks and traverse styled runs linearly (`src/parley_layout/cre_loose_breaks.rs`, vendored Parley; regression cases authored, not run).
- Combine XPS/OpenXPS clip `GeometryGroup` figures under the outermost group's fill rule; compose nested and per-geometry transforms through 16 levels, flatten differing transforms safely, and bound direct children and flattened paths (`src/xps.rs`, `docs/xps-reading.md`; regression cases authored, not run).
- Add live vertical page-flipping previews using KOReader's whole-book page proportion for fixed and reflowable documents, with release-to-commit and cancel-to-origin behavior (`src/app/skim.rs`; regressions authored, not run).
- Pan zoomed fixed pages live during page flipping instead of treating the drag as a proportional book jump; cancelling restores the original viewport, and completed swipes without live pan frames use the fixed-page pan handler (`src/app/scrolling.rs`, `src/fixed_session.rs`; regression cases authored, not run).
- Resolve XPS/OpenXPS `VisualBrush.Visual` static-resource references to bounded Canvas/Path trees in inline or package-local Source-backed resource dictionaries (`src/xps.rs`, `docs/xps-reading.md`; raster regressions authored, not run; ECMA-388 §13.3 and §14.2.3).
- Resolve XPS/OpenXPS `{StaticResource key}` clip attributes to bounded inline and Source-backed `PathGeometry`, `GeometryGroup`, `RectangleGeometry` and `EllipseGeometry` entries in active FixedPage/Canvas dictionaries (`src/xps.rs`, `docs/xps-reading.md`; regression cases authored, not run).
- Render bounded rounded XPS/OpenXPS `RectangleGeometry` clips with XPS radius normalization and square-corner fallback (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Apply XPS `Glyphs.Opacity` to Unicode-shaped fallback text as well as exact embedded-glyph outline painting; reject invalid opacity values (`src/xps.rs`; regression cases authored, not run).
- Apply solid-color XPS opacity masks to exact and Unicode-shaped glyph runs, resolving inherited FixedPage/Canvas mask brushes through the nearest resource scopes (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Render bounded variable-brush XPS opacity masks over grouped Unicode-shaped glyph layers, including inherited masks, resource brushes and image parts; cap distinct layers and cumulative mask pixel work (`src/xps.rs`, `docs/xps-reading.md`; gradient raster and resource-scope regressions authored, not run).
- Apply bounded XPS `Glyphs.Clip` and inherited Canvas/Path clips to Unicode-shaped text through shared, pixel-budgeted effect layers; exact glyph-outline painting falls back when a clip is present (`src/xps.rs`, `docs/xps-reading.md`; geometry raster and inherited-scope regressions authored, not run).
- Render bounded XPS `VisualBrush` Canvas/Path/Glyphs trees with absolute Viewbox/Viewport, Canvas transforms/opacity, None/Tile/FlipX/FlipY/FlipXY modes and validated SVG patterns; paint horizontal Glyphs from listed embedded-font outlines and exclude them from reading text extraction (`src/xps.rs`, `src/svg_image.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Translate Catalan reading-font and CSS typography controls (38 and 60 labels); preserve font names, paths, CSS and user text (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regressions authored, not run).
- Translate Catalan footer and status-bar configuration: all 51 titles, 40 status choices and 41 control/help labels, with user text and dynamic values left intact (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regressions authored, not run).
- Translate Catalan's six core bottom reading-setting panels, including 92 fixed labels and 11 numeric prefixes; preserve English menu-search aliases and values (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regressions authored, not run).
- Translate Catalan Text Style, fixed-page View/Layout and reflow Text/Layout controls while preserving English menu-search aliases and dynamic numeric values (`src/app/interface_language.rs`, `src/app/interface_language/catalan.rs`; regressions authored, not run).
- Preserve bounded XPS glyph font sizes and bold/italic style simulations, and group runs sharing a canvas baseline into reflow lines; malformed and out-of-range sizes are ignored (`src/xps.rs`, `docs/xps-reading.md`; regressions authored, not run).
- Order XPS runs left-to-right when every glyph run on a reflow line has a finite horizontal origin; preserve XML order when coordinates are incomplete (`src/xps.rs`, `docs/xps-reading.md`; regression authored, not run).
- Mirror the reading toolbars, action grids, configuration rows and selected controls for an RTL interface locale; keep document reading order independent and preserve hit targets (`src/app/reading_bars.rs`; geometry/action regression authored, not run).
- Mirror text-selection action grids for RTL locales; retain the selection-anchored popup position and Reader's existing Done target, and align prompt labels to the RTL edge (`src/app/selection_popup.rs`; geometry/action regression authored, not run).
- Add exact KOReader line-spacing dispatcher actions (50–200%) to gestures, ordered gesture/multiswipe actions and text profiles; applying a value preserves the current source anchor and leaves the reading panel open (`src/app/gestures.rs`, `src/app/gestures/multiswipes.rs`, `src/app/profile_panel.rs`, `src/app/line_spacing.rs`; regressions authored, not run).
- Add KOReader's absolute logical font-size dispatcher action (12–255) to gestures, ordered gesture/multiswipe actions and text profiles; decimals are entered in 0.1 increments, and anchored per-book reflow keeps the reading panel in place (`Binding::SetFontSize`, `src/app/logical_font.rs`, `src/app/gestures.rs`, `src/app/profile_panel.rs`; regressions authored, not run).
- Reduce bounded Japanese `Vたらいい` advice questions and `Vたらどうですか` suggestions, including common polite, aspect and negative forms, to dictionary-validated verb candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; [Japan Foundation](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00108/ja/render.do)).
- Reduce bounded Japanese te-form permission and prohibition clauses, including polite questions and common `ちゃ / じゃ` contractions, to dictionary-validated verb candidates; preserve the selected passage (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regression cases authored, not run; [Japan Foundation](https://www.kyozai.jpf.go.jp/kyozai/material/KML00052/ja/render.do)).
- Reduce bounded Japanese `Vばいい` / `Vばどうですか` suggestion and `Vばよかった` regret clauses, including polite, question, negative and composed aspect forms, to dictionary-validated verb candidates; keep the selected passage unchanged (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; [Japan Foundation](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00018/ja/render.do)).
- Match KOReader's DPI-scaled gesture distance and strict per-axis/time boundaries for repeat-tap filtering and double taps; add a boundary regression (authored, not run) (`src/app/gestures.rs`, `src/app/gestures/tests.rs`).
- Dispatch the assigned **Two-finger hold** gesture at the saved long-press threshold and route hold-pan, first-lift release, extra-contact cancellation, viewport turns and stale-generation rejection through the shared input lifecycle (`../doannt-kindle-tools/crates/primitive-input/src/{lib.rs,pan.rs,viewport.rs}`, `../doannt-kindle-tools/crates/primitive-app/src/{lib.rs,viewport/runtime.rs}`, `src/app/gestures.rs`, `src/app.rs`; regressions authored, not run).
- Translate the selection popup's **Add note** action in Arabic and Vietnamese; keep the label **Note** distinct and preserve English fallback (`src/app/interface_language.rs`; regression authored, not run).
- Add Arabic labels for 122 fixed Library, reading controls, navigation, profiles, CSS, export and annotation screen titles (`src/app/interface_language.rs`; regression authored, not run).
- Complete Arabic translations for all 359 current fixed screen-title catalog entries, including eight newly added headers (`src/app/interface_language.rs`; regression authored, not run).
- Add a partial Catalan interface locale with all 359 fixed Reader screen titles, 61 shared labels, 79 top controls, 14 Pages actions, all Navigation/Search/Library action titles, and reverse English search aliases; include locale modules in the static translation-catalog audit, with English fallback for remaining controls (`src/app/interface_language/catalan.rs`, `src/app/interface_language.rs`; regressions authored, not run).
- Add bounded Japanese dictionary candidates for sentence-final `かな`, `かなあ` and `かしら`, while guarding against na-adjective modifiers and requiring exact installed dictionary entries. Regression cases are authored but not run (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`).
- Unwrap bounded Japanese `みたい` inference and resemblance forms before existing dictionary-validated morphology. Regressions are authored but not run (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`).
- Unwrap bounded Japanese `ようだ` inference and comparison forms after the specific `ようになる` and `ようにする` patterns. Regressions are authored but not run (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`).
- Reduce bounded Japanese dictionary-form `Vべき` advice clauses through common positive, negative, past, polite, modifier and question endings, including the shortened `する` → `すべき` spelling; keep the dictionary as the final headword check. Regressions are authored but not run (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; [Japan Foundation grammar reference](https://www.kyozai.go.jp/kyozai/material/BMA00044/ja/render.do)).
- Reduce Japanese masu-stem ease/difficulty forms `Vやすい` and `Vにくい`, including adjective-inflected forms, to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; [Japan Foundation Irodori](https://www.irodori.jpf.go.jp/assets/data/Grammar_all.pdf#page=164)).
- Reduce positive Japanese `Vたほうがいい / Vた方がいい` advice clauses through common plain, polite, past, softening and question forms before the existing verb rules (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; [Japan Foundation grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00119/ja/render.do)).
- Reduce common Japanese compound verbs formed with masu-stem + `始める`, `出す`, `続ける` and `終わる`, including conjugated forms normalized by existing verb rules (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; [Japan Foundation grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00081/ja/render.do)).
- Reduce third-person Japanese desire `Vたがる` and inflected forms to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; [Japan Foundation Irodori](https://www.irodori.jpf.go.jp/assets/data/pre-intermediate/pdf/ZZ_L12.pdf#page=31)).
- Reduce Japanese method nouns `Vかた / V方` through the preceding masu-stem to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; [Japan Foundation Marugoto](https://a2.marugotoweb.jp/ja/grammar/description/009.html)).
- Reduce common Japanese tendency forms `Vがち` through the preceding masu-stem to bounded dictionary candidates (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`; regressions authored, not run; [Japan Foundation grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00068/ja/render.do)).
- Add bounded Japanese `っぽい` inference and resemblance candidates through common negative, past and connective forms. Regressions are authored but not run (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`).
- Reduce bounded Japanese `わけ` clauses across verb, adjective and noun connectors and common copula endings. Regressions are authored but not run (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`).
- Mirror the reflow top-header identity, status and battery layout, plus top and footer progress tracks, for RTL UI
  locales independently of document reading order and page-turn settings. Geometry and pixel-mirror regressions are
  authored but not run (`src/app/reading_footer/header.rs`, `src/app/reading_footer.rs`).
- Render bounded dictionary block margins from local CSS and inline styles on all four sides, including px, em and
  percentage lengths. Margin spacing participates in paging and leaves the added whitespace outside word hit targets
  (`src/dictionary/article.rs`, `src/app/dictionary_panel.rs`; regression authored, not run).
- Keep copied text selected for KOReader's 500 ms clear delay while closing the action popup and returning the next
  tap to normal reading input; cancel the delay when a new selection starts. Label the note action **Add note**
  (`src/app/selection_popup.rs`, `src/app.rs`; regression authored, not run).
- Let **Random page** start supported whole-book indexing itself, keep no-repeat pools per document and hidden flow,
  and jump when the background count is ready. Explain unavailable layouts and one-page documents in the page-actions
  grid (`src/app/reading_bars.rs`, `src/app/go_to_page.rs`; regression authored, not run).
- Let Go to page use bounded background indexing for multi-topic CHM as well as EPUB (`src/app/go_to_page.rs`;
  regression authored, not run).
- Add **Save reading data** to gesture, multiswipe and saved-profile actions. It commits the current reading location
  and marks immediately, keeps the book open and reuses the existing Tools save path (`Binding::SaveReadingData`;
  persistence regression authored, not run).
- Long-press **Replace pinned location** to confirm removing a saved page; Back cancels, while a normal tap still
  pins the current location (`src/app/reading_bars.rs`, `src/app/go_to_page.rs`; regression authored, not run).
- Explain when a gesture or dispatcher action is unavailable for the current reading view instead of silently
  ignoring fixed/reflow, vertical-text, and spread restrictions; localize the notice in Vietnamese. Regression
  expectations are updated but remain unrun during implementation (`src/app/gestures.rs`,
  `src/app/gestures/tests.rs`, `src/app/interface_language.rs`).
- Map all 213 non-empty fixed Reader screen titles into Vietnamese, and localize the personal book-rating/review
  editor's controls and validation messages while preserving user-entered review text (`src/app/interface_language.rs`,
  `src/app/book_review.rs`; regressions authored, not run).
- Match CRE's French and Spanish quote classes and attached long-dash line breaking with source-preserving soft-wrap
  suppression. Explicit `nowrap`, `break-all` and `anywhere` rules retain priority; focused regressions are authored
  but unrun, and corpus comparison remains open (`src/parley_layout/short_words.rs`, `docs/multilingual-hyphenation.md`).
- Duplicate eligible real hyphens at soft-wrap line starts for Polish, Portuguese and Serbian. The duplicate reserves
  width but adds no source range or selection geometry; points on it hit adjacent source text. Regressions are
  authored but unrun; mixed-language corpus comparison remains open (`vendor/parley/src/layout/line_break.rs`,
  `docs/multilingual-hyphenation.md`).
- Add a paginated, read-only book description view directly from Book details. Publication metadata loads in the
  background, imported KOReader description overrides take precedence, and Back returns to the same details page.
- Add an authored integration regression for description loading, opening and returning; it remains unrun while the
  implementation pass is active.

- Add KOReader's bookmark-search dispatcher action. Open saved-mark search scoped to the current book and include bookmarks, highlights and notes (`Binding::SearchBookmarks`; regression authored, not run).
- Reduce bounded Japanese `V-る / V-ない + つもり` intention clauses through common copula, negative, past and question forms; regressions are authored but not run, and full-corpus comparison remains open (`src/dictionary/word_forms/japanese.rs`, `docs/dictionary-word-forms.md`).
- Add KOReader's distinct handmade-TOC toggle as a per-book gesture, multiswipe and profile action. It keeps the current reading location open and refreshes Contents if that screen is active (`Binding::ToggleCustomContents`; regression authored, not run).
- Add KOReader's hanging-punctuation toggle for reflowable books as a gesture, multiswipe and profile action. Apply it through anchored per-book typography settings; fixed and vertical layouts no-op (`Binding::ToggleHangingPunctuation`; regression authored, not run).
- Add ordered multi-action sequences to assigned gestures with Run All, One-by-One and QuickMenu modes; configure
  QuickMenu placement and keep-open behavior, and edit action labels, separators, order and page jumps. Preserve
  existing binding-only sequence files. Focused regressions are authored but not run; pinned KOReader comparison
  remains open (`docs/gesture-reading-actions.md`, `docs/plan.md`, gap-register G-3).
- Preload the adjacent continuous-scroll reading frames after idle and reuse the exact-offset frame on stepped page turns; arbitrary drag positions stay on the live render path (`docs/scroll-preloading.md`; regression authored, not run).
- Refresh visible battery indicators every 30 seconds while Reader is awake; redraw only when the percentage or charging state changes, and suspend polling during sleep.
- Open any standalone Reader format selected from mixed-content ZIP and supported RAR4/RAR5 archives, including reflowable text, fixed pages, comics, and images. The archive-selection regression now exercises nested EPUB and PDF opening and checks that the source ZIP stays unchanged. Keep generic nested archives out of the picker, preserve legacy direct-open behavior for a single generic-text ZIP member, and stream selections into the bounded private cache outside Documents (`docs/archive-reading.md`; regressions remain unrun and runtime comparison remains open).
- Browse nested supported documents in ZIP and RAR archives through Library-style folders; show source archive identity, format and size, plus each readable member's format and size, without extracting folders or changing the source archive (`docs/archive-reading.md`; regression authored, not run).
- Keep ordinary preserved soft-wrap spaces rigid; allow bounded condensing only for the current line or a float-contour wrap explicitly admitted by the contour pass, without scaling those saved spaces. Preformatted spaces stay locked (`docs/word-spacing.md`; focused regression authored, not run).
- Limit CREngine's special em-dash, two-em-dash and three-em-dash wrapping rule to English-tagged text runs; leave other languages' normal break opportunities intact (`docs/multilingual-hyphenation.md`; regressions authored, not run).
- Open the Page Browser from any fixed Book Map slot by default, including grouped ranges; the existing tap setting still goes directly to that range's first page.
- Make fixed Book Map's Back control return to the reading page; use page buttons or swipes to move through page ranges.
- Open XPS and OpenXPS as bounded reflowable text, preserving fixed-page order, Contents navigation, supported links,
  and core metadata without extracting package contents to Documents.
- Preserve FB2 `<empty-line/>` as a layout-only source block, without adding searchable placeholder text.
- Join Legacy CR3 note-section run-in titles with the following paragraph while preserving title styling and source locations.
- Fixed Book Map now supports KOReader-style outer-edge vertical swipes for TOC depth, toggles nested/flat view when
  crossing depth zero outside overview mode, and persists the selected flat mode per book. Bottom-edge horizontal
  swipes adjust page-slot density from 10 to 72 with proportional resizing and per-book persistence. The Flat page
  view setting now edits the active book preference.
- Close fixed or reflow Book Map with a two-finger swipe and return to the current reading screen.

- Let fixed Book Map filter headings by separate per-book TOC depths for standard and overview maps, with distinct
  values for publisher and custom Contents.
- Show a pinned-location marker on fixed Book Map page ranges, separate from bookmarks.
- Add KOReader's **Last full-text search results** and **Go to search start page**
  actions to gesture, multiswipe and profile bindings. Reopen retained
  whole-book results for the current document, clear chapter-only filtering,
  and return to the captured search origin.
- Open bounded macro-free PPTX presentations as reflowable slide sections, preserving slide order, text, core metadata, and safe web or internal slide links. Original slide canvas rendering remains open; see `docs/pptx-reading.md`.
- Open bounded, macro-free XLSX workbooks as read-only reflowable text, preserving workbook sheet order, cell
  references, supported values, and safe internal or web links. Show cached formula results without calculation;
  workbook, cell, and output bounds are documented in `docs/xlsx-reading.md`.
- Add per-book opt-in PDF highlight write-back. Keep source PDFs unchanged by default, preserve foreign annotations,
  retain Library identity after updates, add the optional opening reminder and confirmed write/delete-all actions,
  and keep separate-copy export available.
- Keep Reader positions and annotations saved if automatic PDF write-back fails; display the error and retry later.
- Add direct loading of saved dictionary presets from gestures, multiswipes and reading profiles.
- Add direct set actions for all five page-overlap marker styles to gestures, multiswipes and reading profiles.
- Add set and toggle page-turn direction actions for gestures, multiswipes and profiles, saved per book.
- Add Reader actions to open the configured archive folder or the last source folder; preserve the latter across restarts.
- Add the KOReader chapter-progress-bar action to gesture, multiswipe and profile choices; it switches the progress track between chapter and whole-book scope.
- Add displayed-folder reading-profile triggers that apply compatible profiles to books opened from the selected folder, in saved order.
- Add a searchable, paginated translation picker backed by Google's 249-entry target-language catalog, with Auto source, custom codes in active lookups and same-language protection.
- Add all six KOReader DjVu render-mode choices with per-book settings and BG44/FG44, bounded BGjp/FGjp, and bounded FGbz layer rendering.
- Open bounded ICO and QOI images as standalone pages and comic archive entries.
- Open bounded lossless 16-bit RGBA Farbfeld images as standalone pages and comic archive entries.
- Render bounded JPEG XR, JPEG 2000, TGA, Farbfeld, ICO and QOI images inside EPUB reading pages using the existing
  Reader decoders.
- Add a per-book Auto, Parley or Blitz renderer choice for reflowable EPUBs.
- Let saved reading profiles apply on wake from the Kindle sleep screen while preserving the current reading location.
- Let saved reading profiles apply once to the Launcher-started document after its opening rules and viewport settle.
- Let reading profiles auto-apply for selected screen rotation modes after Reader accepts the new viewport.
- Add an ordered reading-profile action editor for fixed dispatcher actions and run saved actions after profile settings apply.
- Add a whole-book Book Map overview for fixed and reflow books, with a long-press entry and grouped reflow chapter ranges.
- Add KOReader's fixed-page **Change zoom factor** dispatcher action with a 0.1×–10×, tenth-step editor assignable to gestures, multiswipes and profiles.
- Add previous/next text-link selection for reflow pages, with a visible link highlight, non-wrapping boundaries, and a separate follow action.
- Add a profile QuickMenu over the reading page, with individual actions and an Apply profile action for the full saved profile.
- Add installed-font, book-shortcut, style-preset, highlight-outcome and status-bar-preset actions to reading profiles using stable IDs.
- Read unprotected raw, PalmDOC, and zlib-compressed eReader PDB text records with strict per-record and total
  expansion bounds.
- Import bounded DropBook eReader footnote and sidebar records with local reference/return links, plus title and
  author metadata; retain strict record and expanded-text caps.
- Resolve bounded Unicode and spaced PML local anchors while preserving existing ASCII fragments and rejecting
  ambiguous collisions.
- Preserve nested inline styles inside PML links that continue across physical lines, matching CRE's link-close behavior.
- Keep bounded eReader PDB PML images in flow when they appear inside a local link or supported text style.
- Route bounded HTTP(S) and `file:` links from PML eReader books through Reader's existing link handling.
- Follow unambiguous current or legacy KOReader EPUB XPointer positions in confirmed local-document links, retaining a return point and rejecting divergent versionless targets.
- Add a dedicated Page browser gesture binding that opens page thumbnails separately from Skim.
- Add gesture, multiswipe and saved-profile actions for first/last/random page navigation and pinned-location navigation.
- Add Book map as a capability-checked gesture, multiswipe, and saved-profile action.
- Add a Reading font gesture and multiswipe action that opens the existing per-book font chooser.
- Bind the device font or a specific installed font directly to gestures and multiswipe action chains using stable,
  collision-checked references.
- Add gesture and multiswipe actions to toggle all book style tweaks or an individual preset without leaving the reading page.
- Add a capability-checked gesture and multiswipe action for opening recognized fixed-page scans as reflowed text.
- Add a gesture and multiswipe action to cycle saved page-overlap marker styles.
- Add direct set and wraparound cycle actions for the nine saved highlight actions.
- Add KOReader-style bookmark flipping in the reading view, with swipe/page-key mark navigation and return to its starting location.
- Add a gesture and multiswipe action for following only the nearest internal link.
- Add gesture and multiswipe actions for alternative Contents and custom hidden-flow controls.
- Honor inherited CSS `direction: ltr/rtl` in StarDict dictionary blocks with selector specificity, inline priority and `!important`.
- Render inherited CSS italics, semantic `<i>/<em>` tags and inline normal resets with matching font faces in dictionary articles.
- Render bounded dictionary CSS underline, overline and line-through decorations without changing lookup text or selection offsets.
- Apply dictionary text decorations to inline styled and semantic spans while retaining normalized text ranges.
- Import bounded legacy KOReader EPUB bookmark and highlight tables from read-only sidecars, retaining supported notes, anchors, drawer styles, colors, and edited text.
- Add KOReader-style proportional swipe steps to Skim previews while preserving fixed-page zoom and cancel origin.
- Update Skim's progress preview during held touch movement; cancel a drag to restore its starting page and zoom.
- Add a confirmed clear-all action for saved vocabulary words, contexts and review schedules while keeping review settings.
- Add confirmed dictionary quick-delete, direct page-number navigation in long vocabulary lists, and persistent virtual vocabulary books.
- Import KOReader Vocabulary Builder databases through a preview and safe Documents picker, preserving review state and source-book filters without modifying the database.
- Add a no-repeat Random page action to the reading page-actions grid for fixed documents and indexed EPUBs.
- Pin, replace, restore and remove a per-book reading location from the Pages grid.
- Browse EPUB bookmarks and highlights in Skim, then return to the mode's entry location.
- Match fallback font x-heights and set a 30–150% scale for fixed-pitch reading fonts.
- Keep background page indexing and whole-book typography preparation aligned with Reader-wide font roles and sizing settings.
- Add a per-book TXT Auto-detect option with CREEngine-based paragraph grouping while preserving line breaks by default and keeping saved locations stable.
- Match CRE's two-row TXT opening title pages and single first-row Contents destination in Auto-detect mode.
- Preserve CRE's standalone paragraph boundary for explicit TXT chapter prefixes longer than the 48-character title-style limit without styling or listing them as Contents headings.
- Match CRE's two-step TXT indentation handling, including visible 1.2em indentation for one-column paragraph shifts without changing saved locations.
- Match CRE's 30-row TXT importer paragraph caps in both indentation and empty-line-delimited Auto-detect modes.
- Hide CRE-style end-of-line hyphens in TXT Auto-detect while preserving the Reader source text and saved locations.
- Match CRE's generic opening-title context after wrapped TXT prose in empty-line and indentation Auto-detect modes: count one imported paragraph across multiple physical rows so the following short title receives its style and Contents destination.
- Keep later isolated titles after wrapped opening rows in CRE's per-line TXT import, with working generated Contents navigation.
- Apply CRE-thresholded centered heading styles and chapter page starts in TXT Auto-detect while preserving text and reading positions.
- Import supported Palm Markup Language formatting and navigation from standalone `.txt` files instead of displaying control commands.
- Add independently authored legacy CHM, CR3, DOC, Dictionary, HTML, RTF and TXT stylesheet choices, including optional import from a verified KOReader sidecar.
- Scale margin tap and hold steps like KOReader and cap the fine editor at its screen-scaled 140-unit maximum.
- Add Low, Default and High render quality to OCR scan reflow, with per-book, document-default and profile persistence.
- Apply safe StarDict `text-align` CSS through class, ID, compound, descendant and direct-child selectors with browser-style specificity and `!important` precedence.
- Open bounded local dictionary images in an enlarged preview that returns to the same definition with Done or a page key.
- Resolve common Japanese i-adjective nominalizations such as 高さ and 優しさ to dictionary-only candidates 高い and 優しい.
- Resolve common Japanese adverbial i-adjective forms such as 高く and 早く to dictionary-validated headwords.
- Resolve common Japanese adjective nominalizations and approximations such as 深み and 大きめ through dictionary-validated candidates.
- Save per-directory text and page defaults for new books, with nearest-folder inheritance and explicit clearing.
- Show declared EPUB, FB2, FB3 and MOBI covers in Library details and mosaic views through a serial background decoder and bounded memory cache; unsupported covers keep their typed file tile.
- Show reading status and saved percentage in Library details and mosaic tiles during normal name sorting, while retaining dedicated Last read and Reading progress sort labels.
- Offer a temporary return to the original Library folder after moving a book to the archive folder.
- Show which text or page defaults are saved in the open folder; report when folder overrides remain after clearing a global template.
- Edit a book's title, authors, series, series index, language, keywords and description in Reader metadata without changing the source file or adjacent sidecar.
- Show saved reading status in every Library sort and bounded exact read/total page counts for tagged fixed-page visits; label reflow or unindexed counts unavailable.
- Export a book's KOReader rating and review as a separate bounded sidecar copy without changing the book or its existing sidecar.
- Import and export fingerprint-matched KOReader per-book font size, spacing, weight, kerning and hinting settings.
- Import and export KOReader per-book typography language, embedded language handling, hyphenation modes, hanging punctuation and scroll-page overlap cues.
- Honor bounded CSS first-line indentation in HTML dictionary definitions, including pixel, em and percentage values.
- Deinflect common godan causative and causative-passive Japanese forms through bounded auxiliary wrapping, using installed dictionary entries to confirm candidates.
- Load safe, bounded local stylesheets linked from StarDict HTML dictionary entries.
- Apply inherited StarDict CSS font sizes with bounded scaling, reflowed text, and matching scroll and hit-test row geometry.
- Honor bounded inherited StarDict CSS line-height values with the resulting line-box geometry used for wrapping, scrolling, and hit testing.
- Show generic XML as readable source text while preserving XHTML and FictionBook handling.
- Add bounded PML small-caps, superscript and subscript formatting to the eReader PDB navigation fallback.
- Match KOReader's 50% PML horizontal-rule rendering in the eReader PDB navigation fallback.
- Open JPEG XR (`.jxr`, `.wdp`, `.hdp`) standalone images and comic pages with bounded decoding and orientation handling.
- Open bounded TGA images as standalone pages and comic pages.

## 0.1.50

- Jump to an exact document page or a relative page. PDFs also accept hidden-flow page addresses.
- Keep DjVu scan pixels aligned with the selectable text when zoomed.

## 0.1.49

- Skim by chapter or saved mark, bookmark a page and open Go to from the preview.
- Choose which settings a reading profile applies, with support for DjVu and comics.
- Honor supported spacing and border geometry around empty publisher page breaks in the optional Parley layout.

## 0.1.48

- Save and manage named reading profiles for reflowable books and PDFs.
- Preserve publisher page breaks around empty elements in the optional Parley layout.

## 0.1.47

- Show optional images inside Wikipedia articles, with text wrapped around the image and tap-to-show captions.
- Add opt-in publisher layout support for collapsing adjacent margins and flowing text around floated images.

## 0.1.46

- Choose Top, Center or Bottom for the Skim preview and jump ten pages in either direction.
- Optionally remember the opening position of each book in Location history.

## 0.1.45

- Show optional reading guides with configurable thickness, margin, intensity, and movement.
- Inspect the original publisher markup for a verified selection within one EPUB chapter.

## 0.1.44

- Set per-book line spacing for PDF text and scan reflow.
- Choose a local annotation export folder and separate single-book and multi-book filenames.
- Reset one book’s recorded statistics for a selected day, week or month.
- Save portrait orientation per book or by document type with a compatible Launcher.

## 0.1.43

- Choose the margin around detected PDF crops for each document.
- Browse all eight reading time reports with matching week and date cutoffs.

## 0.1.42

- Adjust fixed-page scan contrast with numeric presets and fine steps.
- Move an open book to a local archive while preserving its reading data.
- Swipe left to the latest bookmark or annotation when no eligible link takes precedence.

## 0.1.41

- Apply per-page manual, automatic and semi-automatic crops while scrolling width-fit PDFs.
- Sort folder views by last read or reading progress.
- Reset reading statistics for the current book, another book or short visits.

## 0.1.40

- Hold a page thumbnail to add or remove its bookmark.
- Apply publisher maximum illustration dimensions in EPUB and other horizontal reflow documents.
- Keep isolated scan specks out of semi-automatic PDF crop bounds.

## 0.1.39

- Tap the status bar to cycle through enabled custom items.
- Choose the folder order used by the library and previous or next file actions.
- Set footnote preview text to a relative or fixed size.
- Add, rename or remove PDF chapters from thumbnails in Page browser.

## 0.1.38

- Put publisher chapter marks at their whole-book positions in the optional top header.
- Choose whether footnote previews use the book’s reading font.
- Open the previous or next unfinished file in the current folder and resume its saved position.
- Set semi-automatic crop regions for PDFs and reuse them on later pages.

## 0.1.37

- Open the current book’s folder from the reading controls and save your place.
- Hold Back to close nested dictionary definitions in one action.
- Zoom PDF and DjVu scans by a chosen number of columns or rows.
- Include Kindle’s clippings in History export and save clippings text from an open book or the library.

## 0.1.36

- Calculate the optional top header percentage from exact rendered pages when available.
- Show numbered senses, indented examples, paragraph direction, and local cross-references in supported StarDict HTML articles.
- Enable optional link swipes to follow a nearby link or return to the previous EPUB passage or PDF viewport.
- Compare time spent and screens read by book across local weeks and months.

## 0.1.35

- Count whole-book screen pages for supported EPUBs in the optional top status header.
- Save the dictionary popup size and text justification preferences.
- Choose when taps follow links and enlarge the tap area around local links in reflowable books.

## 0.1.34

- Show only matches in the current chapter, or return to all results. Paging, previews and result navigation use the selected scope as matches arrive.

## 0.1.33

- Show up to 1–10 lines per search result with measured row heights.
- Focus the results list near the current page or return to the location where the query began.
- Temporarily fit a fixed page when opening a match from the results list. Step between exact matches and restore the previous view when leaving the preview.

## 0.1.32

- Choose what Find does with selected text, how many search results appear per page, and how many context words each result shows.
- Optionally fit the whole fixed-layout page when stepping through search matches, then restore the previous view.
- Add bookmark separators, named grayscale highlight cues, and an explanation of the optional top header.

## 0.1.31

- Let bookmarks show more text with automatic font fitting or a saved maximum of 1–10 lines per bookmark.
- Let selected Contents levels set the footer chapter title and remaining chapter pages or time in fixed-page and single-section reflow books.
- Add a bounded font size picker and stable publisher or generated page labels to the alternate top status header.

## 0.1.30

- Choose which Contents levels to use for chapter jumps and progress marks. Fixed-page and single-section books support the filtered marks in the footer and Skim.
- Set the in-book bookmark list's row count and title font size.
- Turn the top status header on or off per book and set a default for new books. The header preserves the reading position and right-side Exit control.

## 0.1.29

- Choose how many entries appear on a Contents page and adjust their font size.
- Show right-aligned page labels, dot leaders, and optional lengths when Reader can resolve the chapter positions.
- Use Previous chapter and Next chapter in the Navigation menu to jump through the active outline. Return history brings you back to the original reading position.

## 0.1.28

- Expand and search nested Contents in reflow and fixed-page books. Opening Contents reveals headings on the current page.
- Confirm the local time and remaining delay when setting a reading alarm, including times shifted by daylight saving.

## 0.1.27

- Use the Kindle system time zone for reading clocks, alarms, saved marks, vocabulary review dates, and the reading calendar.

## 0.1.26

- Add the optional Google Translate romanization setting and show returned Latin text with the source and translation.
- Add KOReader-style physical page-button inversion and the matching custom-footer status item.
- Add KOReader's optional, saved footer separator line, off by default.
- Add named status bar presets with create, apply, update, rename and delete actions.
- Add editable footer text with reading, clock and battery tokens, repetition, and backup support.
- Match KOReader's footer container height and bottom margin controls, including the default reading layout.
- Choose a local TTF/OTF face for the reading footer, persist it, and restore it through named status-bar presets.
- Show `Chapter x of y - Page m of n` above the progress bar, including when custom reading flows are active.

## 0.1.25

- Keep the chapter/page footer caption hyphenated and add a saved bold-text option with matching progress-track width measurement.

## 0.1.24

- Add KOReader-style reflow controls for line spacing, kerning and built-in base stylesheets, with saved reading positions across repagination.
- Add continuous-page overlap and clearer bookmark/annotation browsing, including adjustable page order and note/excerpt display.
- Extend selection, dictionary and saved-note workflows across EPUB chapters and PDF pages while preserving the source passage.
- Add selectable reading-footer metrics and progress-track settings, including a local clock with optional minute-boundary refresh.

## 0.1.23

- Set automatic page turns to a custom interval from 1 second to 24 hours, and adjust signed scroll distance from −20.0 to +20.0 pages. Turning auto-turn off keeps its last interval. These preferences persist across Reader restarts; turns pause when Reader leaves the reading page or the Kindle sleeps.
- Pan fixed-page documents by KOReader's default 40% overlap before moving to the next row or page, including right-to-left books. Fractional page-turn distances now round away from zero in paged EPUB and fixed-page views.

## 0.1.22

- Open publisher contents in supported MOBI and AZW3 books, including nested entries that point inside a chapter.
- Choose what Reader does at the end of a book. Mark it as finished, restart, open the next readable file or return to Library.
- Set a read timer or an alarm for a local clock time from the reading tools.
- Preserve publisher table column widths and horizontal cell padding in EPUBs, including collapsed tables.

## 0.1.21

- Reuse parsed resources across neighboring PDF pages during text extraction and search.
- Adjust word expansion independently on justified lines in EPUB and supported Kindle books.
- Honor embedded MOBI alignment and legacy font sizes when Publisher CSS is enabled.
- Adjust horizontal CJK glyph width and honor supported publisher box padding in EPUBs.

## 0.1.20

- Honor publisher page breaks, keep related blocks together, and preserve the requested number of paragraph lines above and below a page break in horizontal reflow.
- Open supported unencrypted MOBI and KF8 books using HUFF/CDIC compression, including the supported editions of hybrid books.
- Suggest similar dictionary headwords after a spelling or word-form lookup misses. Close the popup at any time to return to reading.

## 0.1.19

- Look up inflected English words in installed dictionaries. Set a library default or change the preference for the current book.
- Read below the status bar in reflowable and fixed-page books, with compact controls to show reading status or exit.
- Recover inline images and internal links in DRM-free legacy MOBI books, while preserving earlier saved text locations. Supported unencrypted hybrid books retain their legacy edition and can use their secondary KF8 content if needed.
- Browse up to 5,000 PDF and DjVu search results, jump to the first or last page of results, and cancel a scan while it runs.

## 0.1.18

- Set left and right margins separately while reading, or link the top and bottom margins.
- Jump directly to the first earlier or last later search match in a PDF or DjVu book. Case-insensitive search recognizes compatible Unicode forms and highlights the original word.
- Read the publisher's underlines, overlines and strike-throughs in EPUBs. Links can keep their original appearance.

## 0.1.17

- Open oversampled CMYK print photographs faster at page fit. Detailed zoom uses the full decoder.
- Read raised footnote numbers and powers, and lowered subscripts in EPUBs. Links and bookmarks still point to the original text.
- Show the estimated time left in the current chapter or book using the pace recorded for that book.
- Use spaces at either end of a PDF search to match word boundaries. Saved searches remember those spaces.

## 0.1.16

- Generate stable pages for an EPUB from 500 to 3,000 characters per page. Jump to a stable number, show it in the margin or footer and set defaults for new books.
- In PDF and DjVu, find matching pages forward or backward from the page you are reading. Returning restores the starting page and viewport.
- Read supported publisher fonts in KF8 and in EPUBs that use standard IDPF font embedding.

## 0.1.15

- Find up to 5,000 occurrences in reflowable text. Move to the first or last page of results, open the passage and return to your reading position.
- Use the publisher’s embedded regular, italic, bold and bold-italic faces in supported EPUBs.

- Browse the publisher’s print page labels, jump to an exact label, and show print boundaries in the margin or footer of a reflowable EPUB. Each book remembers its choices.

## 0.1.14

- Read publisher GIF illustrations inline and open them at full size. The first frame is shown for animated GIFs.
- Find publisher apostrophes, typographic dashes and spaces using the ordinary search keyboard.

- Choose which offline dictionaries to use and their order. A book can keep its own preferred sources, including one disabled by default.
- Find text in reflowable books with regular expressions. Navigate matches from the current passage and recover the source text across authored soft hyphens.
- Set a word’s preferred line breaks from its selection. Rules follow the language across books and can be changed, disabled or removed.

## 0.1.13

- Tap a saved highlight to read its note on the page. Choose between overlapping marks, page through long notes and return to the same location.
- Find the next or previous occurrence from the current passage in a reflowable book, including matches beyond the first 100 results.
- Look up words using the StarDict dictionaries already installed with KOReader. Direct entries and synonyms can appear together. XDXF entries show the pronunciation in brackets. Reader also searches its own dictionary folder and remembers the preferred dictionary.

## 0.1.12

- Preview and import page bookmarks, exact highlights and their notes from KOReader metadata beside an EPUB. Repeating the import keeps one copy of each mark.
- Honor publisher first-line and hanging paragraph indents, including an explicit zero reset. Paragraph wrapping, selection and bookmarks follow the same source text. Chapter-opening paragraphs follow supported sibling and first-of-type stylesheet rules.
- Find a PDF phrase across a printed line break within a column. The search result highlights both lines and opens the passage in the current view.
- Tap a PDF link to preview the address, copy it into a note or search, or scan an offline QR code.

## 0.1.11

- Preview a KOReader reading position saved beside the open book. Select Apply to resume there and use Back to return.
- Extend a saved text highlight across chapters or a fixed-page highlight across pages. Cancel restores the original passage. Applying keeps the note with the extended selection.
- Browse publisher-provided chapter headings in bundled DjVu books through Contents and Book map.

## 0.1.10

- Open Book map to see a fixed document's pages, chapters, bookmarks and highlights. Browse a page group with the Oasis buttons or tap a page to read it. The map and footer follow your choice of publisher or custom chapters.
- Search bookmarks, highlighted passages and notes together. Filter by annotation type or match case. Open a matching passage from either reading bar.
- Keep the selected passage visible when opening a PDF search result or saved highlight at high zoom. Location history restores the earlier page and viewport.
- Respect publication language in supported Kindle books and British English in individual language-tagged passages. Search, selections and saved reading positions use the original book text.

## 0.1.9

- Open Contents at the section you are reading from either reading bar. Return to the same passage after checking your place in a long outline.
- Follow a PDF contents link to its specified position in a zoomed or continuously scrolling page. Back and Forward restore the previous view.
- Use automatic American English hyphenation in eligible text. Search, word selection and bookmarks retain their original positions when words wrap across lines.

## 0.1.8

- Read numbered and bulleted lists, including nested lists, reversed numbering and publisher-specified starting values.
- Keep table entries under their headings in supported EPUB and Kindle books, including tables with percentage column widths and merged cells. Select text and follow links in individual cells.
- Return directly to the last painted page of a chapter when extra line breaks or fractional line spacing follow its final text.
- Use installed Kindle font fallbacks for additional mathematical signs and symbols.

## 0.1.7

- Read long EPUB paragraphs whose embedded fonts previously prevented page breaks. Search the selected words directly from the reading page.
- Keep illustrations visible within the Kindle image-memory budget, and restore the exact page when a paragraph contains several full-page pictures.
- Preview an EPUB footnote over the page, look up a word inside it, or jump to the full note and return.
- Switch dictionaries and results, find text within a definition, and open nested lookups with the original selection and scroll position preserved.
- Reduce first-page drawing time and peak memory on print-color PDFs. The large original PDF's rendered cover matched the previous release pixel for pixel on the Oasis.
- Read JPEG 2000 images in Documents and inside comic archives, including tested grayscale, RGB and subsampled color examples.

## 0.1.6

- Open full-length MOBI and KindleGen AZW3 books with separate stylesheet and artwork flows. Keep links usable in large illustrated chapters.
- Improve compatibility with EPUB cover pages, XML declarations, ZIP packaging and filenames found in Kindle Documents.
- Preserve the publisher’s order in right-to-left spreads. Add custom contents entries, book and chapter progress, and configurable reading gestures.
- Add fine scan straightening and optional OCR over embedded text in PDF and DjVu. Include the offline English OCR engine and model in the Kindle package.
- Add Wikipedia and translation for selected text and explicit page lookups, with separate controls for online history and language.
- Remember the last reading panels separately for each book. Search can ignore accents while keeping the original word selected.
- Open an extracted EPUB as a book, or choose an individual chapter from Documents. Protected AZW and KFX entries identify the Kindle Library as their reader.

## 0.1.5

- The package declares firmware 5.18.2 (the firmware the Reader is tested on), so the Store lists it with the same range.

## 0.1.4

- The release workflow names the package (`reader`), so the Kindle binary is packaged. The 0.1.3 run failed on that step and published nothing.

## 0.1.3 (not published)

- Follows the system layer under Primitive Launcher: the theme is the system's, and the power listener survives the redraw signal (the app kit pin moves to 67db0b5).
- A dark icon for the library, staged as `# IconDark:`.
- The button that leaves the reader says Exit.
- The Kindle build is on by default, so the release package builds it.

## 0.1.2

- Released before this changelog.
- Improve fixed-page Dewatermark with bounded per-tile grayscale thresholds, neighboring-tile smoothing and a blended threshold field; keep the source page and selection geometry unchanged (`src/scan_dewatermark.rs`, `src/fixed_session.rs`, `docs/scan-controls.md`; regressions authored, not run; k2pdfopt and device comparison remain open).
