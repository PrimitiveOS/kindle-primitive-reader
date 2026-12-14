# Avoid blank pages between EPUB spine items

## Behavior compared

This closes gap S-2, `docfragment_page-break-before_avoid`, against pinned KOReader v2026.07.1 and Reader's desktop simulator. The comparison uses the same Reader-authored EPUB fixture in both engines; no KOReader code or assets are copied into Reader.

The fixture has a short first chapter, a second chapter with a heading, a link, and 36 continuation paragraphs, and a linked target chapter. Both engines use a 1264 × 1606 page, Noto Sans at 28 px, 54 px page margins, 96 DPI, and 135% line spacing. Raster shape and pagination can still differ because Reader uses Parley and KOReader uses CREngine.

**Current implementation note:** the Reader screenshot and test results below are
the pre-heading-spacing baseline. Reader now applies CREngine's EPUB heading
margins (`0.7em` above and `0.5em` below); the session regression targets the
KOReader continuation at paragraph 23. The change and regression have not been
run, so the historical screenshots cannot verify the updated page placement.

The seam planner now also admits adjacent EPUB chapters when both declare RTL
spine progression. It keeps segments and anchors in source order; Reader's
existing RTL page-turn mapping determines the physical forward direction.
This extension has not been built, exercised, or compared with KOReader.

## Result

| State | KOReader v2026.07.1 | Reader |
| --- | --- | --- |
| Preset off | The first chapter is on page 1; the second chapter heading starts page 2 at y=83. The fixture lays out to 4 pages. | Chapter-by-chapter pagination keeps the boundary on the next turn. |
| Preset on, recorded baseline | The first chapter remains visible. The second chapter heading moves to page 1 at y=231; the fixture lays out to 2 pages. Page 2 begins at continuation paragraph 23. | Before the heading-margin correction, the second chapter started in the unused tail of the first chapter's final page. The shared page contained continuation paragraph 25; the next page resumed at paragraph 26. Current page count and continuation are unverified. |

The engines agree on the user-facing behavior: removing the forced spine break uses the available page space, and a page turn continues inside the following chapter at a saved source position. Their first continuation paragraph differs because their line metrics and pagination differ. Reader keeps each displayed segment tied to its own XHTML source so links, selections, notes, search, Contents, bookmarks and restored locations still resolve correctly.

## Evidence

- Reader session regression: `session::tests::avoid_spine_break_composes_and_routes_a_two_chapter_page`. It checks the boundary and next-page continuation, enabled/disabled behavior, saved-location restoration, selection, link target, search boundary, and forward/back turns.
- Reader app regression: `app::link_taps::tests::shared_spine_page_lists_and_follows_links_from_the_following_item`. It exercises relative-link ownership, link list/tap-through, Contents navigation, bookmark add/remove, chapter/footer progress and background whole-book page indexing across the seam.
- Guarded fallbacks: facing pages and scroll stay chapter-by-chapter; vertical text, custom page flow and in-page footnote bands retain the prior behavior.
- Simulator frames: [shared boundary](screenshots/reader-spine-flow-boundary.png) and [next page](screenshots/reader-spine-flow-next-page.png).
- Pinned KOReader frames: [preset off](screenshots/koreader-spine-flow-break-default.png), [preset on](screenshots/koreader-spine-flow-break-avoided.png), and [continuation page](screenshots/koreader-spine-flow-continuation.png).
- Reproducible reference harness: `scripts/koreader-spine-flow-check.lua`; captured output and KO_HOME profile are under `build/parity-review/koreader-macos-reference/runs/spine-flow-avoid-20261130/`.

Focused Rust verification passed: `cargo test --lib --features kindle spine -- --nocapture` (38 passed) and `cargo test --lib --features kindle avoid_spine_break_composes_and_routes_a_two_chapter_page -- --nocapture` (1 passed). The full Reader suite and remaining phases are still open.
