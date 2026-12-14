# TXT opening-title length boundary

CRE joins an imported title's physical rows and collapses whitespace before
applying its 48-character generic-title limit. Reader previously counted each
row plus its line ending, so a 45-character row followed by `II` was measured
as 49 characters and lost its title style. Reader now counts the normalized
joined text while leaving source bytes and anchors unchanged.

The regression fixture has a 45-character first row and a two-character second
row. Reader styles both rows as a title and lays them on pages 1 and 2, matching
the pinned CRE runtime's page placement. Reader's TXT title and centered-heading
rules also disable automatic hyphenation, as CRE's `txt.css` does.

Validation:

- `cargo test --offline --locked --jobs 2 --lib txt_layout::tests::` — 26 passed.
- `app::tests::auto_detect_txt_matches_cre_at_the_normalized_48_character_title_boundary` — passed.
- `scripts/koreader-txt-title-length-boundary-check.lua` — CRE reports title on
  page 1, continuation on page 2, and 2 total pages.

Captures: [CRE title](screenshots/koreader-txt-wrapped-title-length-boundary.png),
[Reader title](screenshots/txt-wrapped-title-length-boundary.png),
[CRE continuation](screenshots/koreader-txt-wrapped-title-length-boundary-continuation.png),
[Reader continuation](screenshots/txt-wrapped-title-length-boundary-continuation.png),
[Reader dark mode](screenshots/txt-wrapped-title-length-boundary-dark.png).

The source and page positions match. A visual line-fit delta remains: at the
current simulator font size, CRE keeps the first title row on one visual line,
while Reader wraps it at the space before `Volume`. This is tracked with the
remaining line-fitting comparisons in Phase 1.6.
