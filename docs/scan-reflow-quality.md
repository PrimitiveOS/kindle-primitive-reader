# OCR scan reflow quality

## KOReader behavior

KOReader v2026.07.1 exposes **Render Quality** when fixed-document text wrap is
enabled. The choices are Low, Default and High with numeric values 0.5, 1.0
and 1.5. The option configures the k2pdfopt reflow context and affects the
resolution of extracted text and image output. It defaults to 1.0.

[Pinned option table](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/koptoptions.lua#L605-L615) ·
[Pinned `reflowPage` setup](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/document/koptinterface.lua#L145-L162) ·
[Pinned output scale calculation](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/document/koptinterface.lua#L300-L315)

The retained same-scan measurements show that Low changes reflow output on the
speckled and gradient scan fixtures. The `detect_indent` and background-cleanup
options did not change output on the indented, speckled or gradient fixtures;
they remain absent from Reader's scan panel until an input demonstrates an
observable stock behavior worth matching. See C-1 in the
[KOReader gap register](koreader-gap-register.md).

2026-12-22: a page built so that indentation is the only paragraph signal (six
paragraphs of five Helvetica lines, first lines indented 35 pt, no extra space
between paragraphs, rasterised at 162 dpi like the other fixtures) was run
through `scripts/koreader-reflow-check.lua` at zoom 1.0 and 2.0. KOReader's
reflow scales each source line to the output width without rewrapping, and the
`indent-off` and `background-on` outputs are byte-identical to `base` at both
zooms. No stock effect exists to match, so indent detection and background
cleanup stay out of Reader's panel by decision. The scratch page was deleted
after the run.

## Reader behavior

Reader offers the same three labels and stores a per-book `FixedReflowQuality`
value. The selected calibrated native multiplier scales target OCR word-image
height before the reflow layout wraps words: 0.83 for Low, 1.19 for Default,
and 1.49 for High. The middle value compensates for the native renderer's
different word placement and line grouping; these are not KOReader's engine
parameters. The value is persisted in book preferences, fixed-document
defaults and reading profiles. Older saved books and profiles without the
field retain the default and are not overwritten when a profile omits the
setting. Tests cover all three values, a stable source word when changing
quality, profile override/omission, and applying then reopening the book.

Reader's reflow engine positions OCR word-image crops directly. It does not use
k2pdfopt, so the scale reproduces the option range and visible purpose rather
than the same extraction algorithm or pixels. Quality and the separate OCR
text-size control both affect output size; the latter remains available for
fine user adjustment.

The same raster scan was measured in both engines at Reader's 200% OCR text
scale and KOReader's 2.0 reflow zoom. These controls are analogous but not
identical. After tuning Reader's native scale curve against this raster, the
total extents are:

| Quality | Reader total extent | KOReader total extent | Reader vs KOReader |
| --- | ---: | ---: | ---: |
| Low (0.5) | 2,519 px | 2,528 px | −0.4% |
| Default (1.0) | 5,276 px | 5,056 px | +4.4% |
| High (1.5) | 7,281 px | 7,584 px | −4.0% |

The largest extent difference on this one scan is 4.4%. The source-word anchor
remains stable while changing quality. This is a bounded same-scan calibration,
not proof of cross-document parity: word-image OCR, line grouping and pagination
still depend on scan content and Reader's native renderer. Additional speckled,
gradient and multilingual scans, plus orientation/cancellation/device-refresh
behavior, remain open. Exact pixel output remains engine-specific.

The KOReader measurement is reproducible with
`scripts/koreader-reflow-check.lua <output-dir> tests/fixtures/scan-reflow/raster.pdf 2.0`
from the pinned runtime directory. Reader prints `READER_SCAN_QUALITY_METRICS`
from `text_flow::tests::scan_render_quality_changes_output_and_keeps_the_same_source_word`.
The reference PNGs and runtime profile are kept under
`build/reading/scan-reflow-quality/`.

Simulator evidence: [quality panel](screenshots/scan-reflow-quality-panel.png),
[dark panel](screenshots/scan-reflow-quality-panel-dark.png),
[reflow page](screenshots/scan-reflow-quality-page.png) and
[dark page](screenshots/scan-reflow-quality-page-dark.png).

## Acceptance checklist

- [x] Unit test Low/Default/High values, layout changes and word-anchor stability.
- [x] Test legacy book data, fixed-document defaults, reading-profile apply and
  profile omission behavior.
- [x] Compare all three quality values on the same raster scan in pinned
  KOReader and Reader; record total extent and source-word anchor. The largest
  same-scan extent difference is 4.4%; cross-document comparisons remain open.
- [x] Capture the quality selector and page in light and dark simulator renders.
- [x] Verify per-book quality survives apply and reopen. Orientation, cancel,
  and device-refresh checks remain open.
- [x] Calibrate Reader's Low/Default/High native output-scale curve against the
  pinned measurements and repeat the same-scan extent comparison; the maximum
  measured difference is 4.4% and the source-word anchor remains stable.
- [ ] Compare quality on additional speckled and gradient scans, including OCR
  output and first/last source word.
- [ ] Compare the same settings after orientation change, cancellation and
  device refresh.
