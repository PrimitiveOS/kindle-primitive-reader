# Library pages read

Library detail and mosaic rows show `read / total pages read` only when Reader
has a bounded fixed-page total and reading history contains page positions
explicitly recorded as physical pages. Visits in a two-page spread include
both visible adjacent pages. Repeat visits count once, and page values beyond
the known total are ignored. A page contributes after it reaches the saved
reading-time threshold, matching the history journal's visit rules.

The current fixed-page total is saved with the book's Reader state and is
limited to 10,000 pages, matching Reader's fixed-document bounds. Reading
history itself retains its existing 100,000-visit journal limit.

A reflow book has no physical pages, so no read count. Like KOReader's detailed
list ("31 % of 310 pages", from the page count it keeps in the sidecar), its row
shows the whole-book page total saved at the book's last save beside its
progress, for example `310 pages · 31% · In progress` (2026-12-19). The total
is saved once Reader's background page count is ready and follows the layout of
that save. Rows leave the count out when there is no known page total. Reader also leaves older and imported
visits uncounted if their journal entries do not identify them as physical
page positions. This avoids interpreting historical reflow page numbers or
source-anchor keys as fixed-page ordinals.

Saved reading status and percentage remain visible in the default name sort as
well as in the Last read and Reading progress sorts. The read count is an
additional detail and does not change ordering.

Regression cases are authored in `src/reading_stats/history/tests.rs`,
`src/library.rs`, and `src/app/library_view.rs`; they remain deferred with the
Phase 1–6 verification pass. KOReader's exact spread-count and unavailable
state behavior still needs comparison against the pinned Library.
