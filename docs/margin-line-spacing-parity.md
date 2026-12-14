# Margin and line-spacing control parity

This note records the control contract implemented for Phase 1.9. KOReader is the
behavior reference; Reader keeps its inline bottom-panel layout and its physical
pixel exact-value fields.

## KOReader contract

The pinned KOReader `creoptions.lua` defines left/right and top/bottom margin
spinners from 0 to 140 logical units, with a tap step of 1 and a hold step of 5.
`readertypeset.lua` passes those values through `Screen:scaleBySize` before
applying the page margins. With no explicit screen-DPI override, the pinned
`framebuffer.lua` scale is `ceil(units × min(width,height) / 600)`. Its line
spacing editor accepts 50–200%, steps by 1% on tap and 5% on hold, and exposes
13 preset values from 70% through 130%.

## Reader behavior

Reader now applies that short-edge scaling to all four margin steppers and caps
their interactive maximum at the scaled equivalent of 140 logical units. At the
Oasis simulator size (1264 × 1680), one tap adds 3 px, a hold adds 11 px, and the
maximum is 295 px. Portrait and landscape settings use the same short-side
scale; small viewports also retain the existing quarter-edge geometry limit.
Exact-value fields remain in physical pixels, and the accepted maximum is the
same scaled cap. Existing persisted margins are still loaded, including values
above the current interactive limit. A downward step reduces an older oversized
value gradually; upward steps stop at the current maximum until the saved value
returns within range.

Line spacing uses the same 50–200% range, 1% tap, 5% hold and 13 KOReader preset
stops. Applying a value rebuilds the page around the current source anchor.

The portrait and landscape comparison uses the pinned formula
`ceil(units × min(width,height) / 600)` against Reader's computed pixel steps.
`margin_editor_uses_koreader_logical_scaling_and_control_limits_in_both_orientations`
asserts identical 1-, 5- and 140-unit results with the Oasis dimensions in both
orientations. Line-spacing tests compare every pinned preset and the same 1% / 5%
editor increments; physical hold-repeat timing is device-specific and remains
in Phase 7.

The editor differs in presentation: KOReader opens a spinner popup, while Reader
keeps the four edges and presets visible in its inline reading panel. Its
additional ±12 px quick controls are Reader-only convenience actions. Physical
device hold-repeat timing remains in Phase 7 acceptance.

## Simulator captures

Margin panel and page, with saved 66/42 px side margins and linked 74 px vertical
margins:

| Light | Dark |
| --- | --- |
| ![Margin panel, light](screenshots/margin-panel.png) | ![Margin panel, dark](screenshots/margin-panel-dark.png) |
| ![Reading page, light](screenshots/margin-page.png) | ![Reading page, dark](screenshots/margin-page-dark.png) |

Line-spacing preset panel and custom editor (106% after a 1% tap and 5% hold):

| Light | Dark |
| --- | --- |
| ![Line-spacing panel, light](screenshots/line-spacing-panel.png) | ![Line-spacing panel, dark](screenshots/line-spacing-panel-dark.png) |
| ![Line-spacing editor, light](screenshots/line-spacing-editor.png) | ![Line-spacing editor, dark](screenshots/line-spacing-editor-dark.png) |

## Evidence

- KOReader source: `build/parity-review/koreader-macos-reference/sources/koreader/frontend/ui/data/creoptions.lua`
  (margin controls at lines 132–300; line spacing at 361–405).
- KOReader handlers: `frontend/apps/reader/modules/readertypeset.lua` and
  `frontend/apps/reader/modules/readerfont.lua`.
- KOReader scale: `build/parity-review/koreader-macos-reference/sources/koreader/base/ffi/framebuffer.lua:414-428`.
- Reader implementation: `src/app/character_page_settings.rs`, `src/app/bottom_config.rs`,
  `src/app/line_spacing.rs`.
- Simulator regressions: `src/app/reflow_margin_tests.rs` and `src/app/line_spacing/tests.rs`.

```sh
READER_MARGIN_PANEL_IMAGE="$PWD/docs/screenshots/margin-panel.png" \
READER_MARGIN_PANEL_DARK_IMAGE="$PWD/docs/screenshots/margin-panel-dark.png" \
READER_MARGIN_PAGE_IMAGE="$PWD/docs/screenshots/margin-page.png" \
READER_MARGIN_PAGE_DARK_IMAGE="$PWD/docs/screenshots/margin-page-dark.png" \
cargo test --offline --locked --lib reading_bars::margin_tests::adjusts_each_edge_from_the_page_and_restores_the_same_source_after_reopen

READER_LINE_SPACING_SCREENSHOT="$PWD/docs/screenshots/line-spacing-panel.png" \
READER_LINE_SPACING_DARK_SCREENSHOT="$PWD/docs/screenshots/line-spacing-panel-dark.png" \
READER_LINE_SPACING_EDITOR_SCREENSHOT="$PWD/docs/screenshots/line-spacing-editor.png" \
READER_LINE_SPACING_EDITOR_DARK_SCREENSHOT="$PWD/docs/screenshots/line-spacing-editor-dark.png" \
cargo test --offline --locked --lib line_spacing::tests
```
