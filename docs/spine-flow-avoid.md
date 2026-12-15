# Avoid blank pages between EPUB spine items

## Behavior compared

This documents the implemented horizontal paged EPUB behavior for gap S-2, `docfragment_page-break-before_avoid`, compared with pinned KOReader v2026.07.1 and Reader's desktop simulator. The comparison uses the same Reader-authored EPUB fixture in both engines; no KOReader code or assets are copied into Reader.

The fixture has a short first chapter, a second chapter with a heading, a link, and 36 continuation paragraphs, and a linked target chapter. Both engines use a 1264 × 1606 page, Noto Sans at 28 px, 54 px page margins, 96 DPI, and 135% line spacing. Raster shape and pagination can still differ because Reader uses Parley and KOReader uses CREngine.

Reader applies CREngine's EPUB heading margins (`0.7em` above and `0.5em` below). The refreshed simulator capture places continuation paragraphs 0–24 on the shared page and starts the next page at paragraph 25. Pinned KOReader's capture shows paragraphs 0–22 on the shared page and starts at paragraph 23; this is a line-fit difference, while both flows continue without a blank spine page, repeat or skip.

The seam planner admits adjacent EPUB chapters when both declare RTL spine progression. The simulator regression confirms the shared page stays owned by the previous chapter, the following chapter continues on the next page, and backward turns restore the boundary and preceding page. RTL captures now use the fixture's Noto Sans Arabic fallback font.

## Result

| State | KOReader v2026.07.1 | Reader |
| --- | --- | --- |
| Preset off | The first chapter is on page 1; the second chapter heading starts page 2 at y=83. The fixture lays out to 4 pages. | Chapter-by-chapter pagination keeps the boundary on the next turn. |
| Preset on | The first chapter remains visible. The second chapter heading moves to page 1 at y=231. The shared page contains continuation paragraphs 0–22; the next page begins at paragraph 23. | The following chapter heading and paragraphs 0–24 use the remaining page space. The next page begins at paragraph 25, with no repeated or skipped paragraph. |

The engines agree on the user-facing behavior: removing the forced spine break uses the available page space, and a page turn continues inside the following chapter at a saved source position. Their first continuation paragraph differs because their line metrics and pagination differ. Reader keeps each displayed segment tied to its own XHTML source so links, selections, notes, search, Contents, bookmarks and restored locations still resolve correctly.

## Evidence

- Reader session regression: `session::tests::avoid_spine_break_composes_and_routes_a_two_chapter_page`. It checks the boundary and next-page continuation, enabled/disabled behavior, saved-location restoration, selection, link target, search boundary, and forward/back turns.
- RTL seam regression: `session::tests::docfragment_avoid_break_composes_and_turns_matching_rtl_spine_items`. It checks source ownership and forward/back page turns across an RTL spine boundary.
- Reader app regression: `app::link_taps::tests::shared_spine_page_lists_and_follows_links_from_the_following_item`. It exercises relative-link ownership, link list/tap-through, Contents navigation, bookmark add/remove, chapter/footer progress and background whole-book page indexing across the seam.
- Guarded fallbacks: facing pages and scroll stay chapter-by-chapter; vertical text, custom page flow and in-page footnote bands retain the prior behavior.
- Simulator frames: [LTR shared boundary](screenshots/reader-spine-flow-boundary.png), [LTR next page](screenshots/reader-spine-flow-next-page.png), [RTL shared boundary](screenshots/reader-spine-flow-rtl-boundary.png), and [RTL next page](screenshots/reader-spine-flow-rtl-next-page.png).
- Pinned KOReader frames: [preset off](screenshots/koreader-spine-flow-break-default.png), [preset on](screenshots/koreader-spine-flow-break-avoided.png), and [continuation page](screenshots/koreader-spine-flow-continuation.png).
- Reproducible reference harness: `scripts/koreader-spine-flow-check.lua`; captured output and KO_HOME profile are under `build/parity-review/koreader-macos-reference/runs/spine-flow-avoid-20261130/`.

Current Kindle-feature simulator checks pass: the broad `spine` filter passes 49/49, including the LTR seam, RTL continuation, link/Contents/bookmark/progress workflow, vertical-spine indexing and hidden-flow pagination. `docfragment_avoid_break_keeps_unsupported_layout_fallbacks` passes 1/1 separately. The full Reader suite and remaining parity phases are still open.
