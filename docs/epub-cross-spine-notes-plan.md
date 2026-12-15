# EPUB cross-spine in-page notes: integration plan

Status: the EPUB cross-spine band, foreign-note selection, source-relative
link hit testing, selection link actions and page-link navigation are
implemented. The Kindle-feature `cross_part` Mac simulator filter passes 43/43
tests (including 34/34 in `footnotes::cross_part::tests`); related table-width
tests pass 10/10, and the joined native-table caption/source-anchor regression
passes 1/1. Coverage includes manifest-only note XHTML, local-note composition
and collision fallback, nested lists and tables, configured float geometry,
bounded images and ruby, note selection and backlinks, and a nested native-table
caption rendered and source-mapped in a full-size Reader frame
(`docs/screenshots/reader-cross-spine-joined-caption.png`). The RTL package
regression verifies the foreign note band, source-relative backlink and physical
page turns (`docs/screenshots/reader-cross-spine-rtl.png`). A facing-spread
regression verifies half-width note layout, foreign-source text selection and
backlink hit testing through the full-width frame
(`docs/screenshots/reader-cross-spine-facing.png`).

A long-chapter simulator workflow scrolls past 72 narrative paragraphs before
the cross-spine reference, then verifies that the reference remains visible
and tappable and that detached note text never enters the scroll flow. Its
reviewed frame is [`reader-cross-spine-long-scroll.png`](docs/screenshots/reader-cross-spine-long-scroll.png).

The pinned KOReader draws the note band on the referencing page (see
`docs/screenshots/in-page-cross-spine-koreader-page00.png`); the existing Reader
page comparison is `docs/screenshots/in-page-cross-spine-reader-band.png`.
Continuous-scroll behavior is source-verified against the pinned KOReader
engine: `LVDocView::Draw` uses its direct `DrawDocument` path in scroll mode,
while the paged `drawPageTo` path paints `page.footnotes` and the separator.
Thus the in-page band is a paged-view feature. Reader keeps the cross-spine
reference as an ordinary tappable EPUB link in continuous mode, with no
detached band; the regression also checks that note text from the other XHTML
part is not injected into the host scroll frame. The [Reader scroll frame]
(`docs/screenshots/reader-cross-spine-scroll.png`) and test are recorded below.
The exact pinned engine sources are
[`lvdocview.cpp` at the KOReader engine revision](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvdocview.cpp#L2136-L2227)
for paged note painting and
[`Draw`'s scroll branch](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvdocview.cpp#L2520-L2564).
Pinned-runtime screenshot comparison, broader RTL books, vertical layouts,
nested cases outside the bounded renderer, and longer representative real
books remain open, so S-15 stays partial.
## What exists for FictionBook 3

- `src/footnotes/cross_part.rs` `prepare_for_settings`: scans the host
  chapter's explicit links, resolves each to another part, and accepts it only
  when `book.complete_fb3_notes()` maps the note id to that part. It is bounded
  (`MAX_REFERENCES`, `MAX_NOTE_TARGETS`, `MAX_CHAPTER_BYTES`).
- `Layout` builder: lays out the foreign note with
  `Targets::detached_fb3` (`src/footnotes/in_page.rs`, requires an `aside`
  root and FB2 note scale), `BookStyle::load_with_base`, and
  `compute_deferred_quotes`. It refuses publisher signed margins, web fit
  content, hanging punctuation, and mismatched language or hyphenation.
- Session side: `foreign_band`, `foreign_band_at`, `foreign_note_bands`
  (`src/lib.rs`), with hit testing restricted to text columns.

## Current EPUB behavior and limits

- Cross-spine targets resolve to an eligible note element in another
  reading-order document or a unique manifest-only XHTML/HTML resource from
  the same EPUB. Manifest-only targets enter the page-build's temporary Book
  as nonlinear chapters and are not written into the EPUB spine. One manifest
  scan validates all candidate paths, with at most eight unique targets laid
  out. The detached layout uses
  the EPUB note target and the saved footnote-size choice. Root classification
  follows KOReader's `type` tokens (`note`, `endnote`, `footnote`, `rearnote`)
  and `role` tokens (`doc-note`, `doc-endnote`, `doc-footnote`,
  `doc-rearnote`) rather than requiring an `aside` tag. Supported `section`,
  `div`, and list-item roots can contain nested styled inline/block wrappers
  when their computed styles remain in the supported flow. Ruby overlays use
  the normal source-mapped renderer and are bounded to 32 annotations/2 KiB
  of annotation text per note; if the source parser omits an oversized
  annotation, the detached note falls back intact to its original link. Up to
  four raster or self-contained static SVG image boxes are retained when their
  aggregate asset bytes stay within 512 KiB. Bounded nested lists, complete
  native/repaired CSS tables and configured float layouts use the shared
  renderer with retained anchors. SVGs with nested image resources, incomplete
  table mappings and unsupported descendants fall back to the link
  (`src/footnotes/cross_part.rs`, `src/footnotes/in_page.rs`).
- A foreign note band uses the same source-preserving selection, highlight,
  link-hit and note-reference routes as the FB3 band
  (`src/selection.rs`, `src/session.rs`). Selected links resolve from the
  note's own chapter; visible note links also join next/previous page-link
  navigation.
- Placement remains bounded and refuses to cover host text. Supported
  horizontal paged layouts include single-page views and facing spreads: each
  leaf is laid out at half viewport width, and a regression verifies band
  placement, foreign-note selection, and backlink navigation in the spread
  frame. A small fixture break leaves a safe note region on the referencing
  leaf; a dense page still retains its original link. Continuous scrolling
  retains the ordinary source link without a detached band, matching KOReader's
  direct scroll draw; vertical writing retains its existing fallback behavior.
  RTL spine progression now uses the same source-ordered index and source-relative
  note hit testing; the Reader's physical page-turn mapping remains RTL. A
  simulator fixture with `page-progression-direction="rtl"` now verifies
  source-ordered notes and the RTL page-turn path. Visual comparison with pinned
  KOReader and longer RTL books remain open.
- A chapter that also uses the local in-page footnote compositor can still prepare
  its cross-spine note bands. Placement captures the already-composed local-note
  page and accepts a foreign band only if its full region is blank; a collision
  drops that band for the page and retains the original source link. The simulator
  regression verifies a later-page local note with a visible foreign band and a
  same-page collision with the original link preserved. Continuous scroll
  remains band-free, matching the pinned KOReader draw paths; vertical mode
  remains gated.

## Focused simulator regressions

- `an_epub_cross_spine_note_gets_a_band_only_with_the_in_page_epub_preset`
  and `a_tap_in_an_epub_cross_spine_band_selects_the_note_source` cover band
  gating and selection from `notes.xhtml`.
- `an_epub_manifest_note_outside_the_spine_can_supply_an_in_page_band` removes
  the note itemref while retaining its manifest resource, checks the temporary
  nonlinear chapter and note source, then constructs a `Reading` and requires
  the actual page-band renderer to expose `notes.xhtml`.
- The EPUB cross-spine selection regression covers a visible backlink to
  `chapter.xhtml#r1`, source-relative link context and inclusion in
  next/previous page-link navigation.
- `cross_part_reading_routes_foreign_selection_links_and_preserves_host_progress`
  covers foreign selection, link following, and unchanged host progress for
  FB3; the same-chapter composer regressions remain in `footnotes/in_page.rs`.
- `an_epub_cross_spine_note_keeps_its_band_and_backlink_in_rtl_progression`
  rewrites the fixture spine to RTL and verifies the note chapter, note text,
  backlink context, page-link selection and forward/back page turns. The reviewed
  simulator frame is `docs/screenshots/reader-cross-spine-rtl.png`.
- Continuous-scroll assertions in
  `an_epub_cross_spine_note_gets_a_band_only_with_the_in_page_epub_preset`
  verify there is no detached cross-spine band, the reference selection remains
  visible and tappable, and the host screen does not include note text from the
  other XHTML part. Its reviewed frame is
  `docs/screenshots/reader-cross-spine-scroll.png`.
- `a_cross_spine_reference_stays_navigable_after_scrolling_a_long_epub_chapter`
  scrolls through the generated 72-paragraph host chapter, checks the
  cross-spine target after several screen drags, and captures
  `docs/screenshots/reader-cross-spine-long-scroll.png`.
- The Mac simulator command
  `cargo test --offline --features kindle --lib cross_part` passes 43/43, and
  `footnotes::cross_part::tests` passes 34/34; the joined-table caption/source-anchor integration case passes
  1/1, `table_widths::tests` passes 10/10, and
  `nested_inline_table_captions_keep_visual_order_and_source_mapping` passes 1/1. Successful placement uses a temporary page-break variant of the
  narrative fixture; the unchanged dense fixture verifies collision fallback.
- `epub_cross_spine_bands_compose_with_local_notes_and_keep_collision_fallbacks`
  covers a local note on another page (foreign band remains visible) and a
  same-page collision (local note stays composed and the original foreign
  source link stays available).
- `cross_part_candidate_keeps_small_bounded_data_images` covers data-image
  admission and the four-box limit; `cross_part_candidate_preflights_package_images_and_rejects_nested_svg_assets`
  covers package raster/static SVG admission and nested SVG fallback. The
  bounded admission regressions pass; rendered EPUB image coverage and a
  pinned-runtime comparison remain open.

## Verification still open

The focused simulator suite builds and passes with the `kindle` feature. The
cross-spine temporary fixture now uses an atomic process-local suffix after a
parallel run exposed a filename collision; the current `cross_part` filter
passes 43/43 and `footnotes::cross_part::tests` passes 34/34. RTL package
progression, continuous-scroll link fallback, and a generated 72-paragraph
scroll workflow are verified. The source-level comparison uses the KOReader
engine revision pinned by KOReader v2026.07.1; pinned-runtime screenshots,
broader real books, and vertical layouts remain open, so no full S-15 parity
claim is made.

When the pinned KOReader runtime is available, run
`scripts/koreader-scroll-inpage-footnotes-check.lua` and record that scroll
frames do not paint the paged note band. Compare link visibility and ordinary
document flow, not band placement, in `docs/koreader-gap-register.md` under
S-15.

## First implementation (what changed)

- `src/user_styles.rs`: `has_foreign_note_bands` allows the in-page EPUB
  preset as well as FictionBook notes.
- `src/footnotes/cross_part.rs`: EPUB targets are other spine documents
  (`complete_fb3_notes` is None for EPUB); `Layout` picks the detached note
  layout by book type.
- `src/footnotes/in_page.rs`: `Targets::detached_epub` uses the user's EPUB
  footnote size.

## Known defects (visible in `docs/screenshots/in-page-cross-spine-reader-band.png`)

- The separator is close to the last body line. It does not overlap host
  text: `Band::page_blank` checks the host capture below the separator, and
  the check passes. The gap is `font_size / 3` (about 14 px), which lib.rs
  shares with the FictionBook 3 band. Changing it changes that layout too,
  so it needs a deliberate spacing decision with measurements for both
  formats.
- Measured on the saved frames (`image` crate, 1264 px wide): Reader's band
  text lines are 33 px high with a 45 px pitch; KOReader's band lines are
  42 px high, the same as its body text. At full size, Reader's band does not
  fit above its bottom margin and is dropped, so Reader keeps the Legacy
  (80%) scale. The two engines use different bottom margins in these frames,
  so the fit question needs a margin-matched comparison before any change.
- The note text looks smaller than KOReader's band text. The default EPUB
  note size is Legacy (root scale 0.8, `user_styles.rs` `FootnoteSize::scale`),
  which is also KOReader's default. The visual difference needs a pixel
  measurement of both engines before any change.
- Selection and link hit-testing regressions are now authored for EPUB and
  FB3; they remain unrun, and EPUB interaction has not yet been compared with
  pinned KOReader. Nested-note runtime comparison, facing-page behavior and
  longer continuous-scroll coverage remain open.

## Decisions on the two band checks

- Separator spacing: keep the current gap (`font_size / 3`). It is shared
  with the FictionBook 3 band, which is verified, and the separator does not
  overlap host text. A tighter or looser gap would change that verified layout,
  so it is not changed for EPUB alone.
- Note size: keep the Legacy (80%) scale for cross-spine bands. It is Reader's
  documented default for in-chapter notes, and KOReader's default for the same
  note type. The full-size band does not fit Reader's bottom margin. The
  full-size measurement from the KOReader frame is recorded above, and a
  margin-matched KOReader run is the only evidence that could reverse this
  decision.
