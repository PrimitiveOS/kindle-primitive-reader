# Reading font size adjustments

Reader saves these Reader-wide controls in `reader/data/font-defaults.json` and applies them while shaping each
reading run. Changing either value reflows the open book.

## Adjust fallback font sizes

This option is on by default, including when Reader loads an older settings file without the option. When a selected
fallback face differs from the first face for the text style, Reader scales the run so its x-height matches the primary
face. Reader measures the lowercase `x` outline first, then uses `OS/2.sxHeight`, then falls back to half an em when
neither source has a positive value. This follows CREngine's x-height fallback order. The scale is bounded to
10–1,000% to keep malformed font metrics from producing unbounded layout geometry.

## Monospace font scaling

The default is 100%. The allowed range is 30–150%, matching KOReader's control. Reader recognizes fixed-pitch faces
from their OpenType metadata and applies the scale to the shaped font size, advances, and metrics. This keeps code and
other fixed-pitch runs measured at the same size at which they are painted.

## Verification status

The setting persistence and shaping regressions are in `src/app/font_defaults_tests.rs`,
`src/lib.rs` and `vendor/parley_engine/src/shape/shaped_text.rs`. Parley tests cover the outline, OS/2 and half-em
fallback cases. The pinned KOReader algorithm was checked at
`build/parity-review/font-render-reference/crengine/src/lvfntman.cpp`. A 1264 × 1680 light mixed Latin/Arabic simulator
capture records current Reader output at `docs/screenshots/reader-font-role-simulator-light.png`; it is a rendering
smoke capture, not the required KOReader comparison. Dark-mode and same-page reading-render comparisons for fallback
and monospace sizing remain open.
