# Fixed-page regional zoom

KOReader's `ReaderZooming:onToggleFreeZoom` switches between the active zoom and
a free zoom centered on the tapped page block. Reader exposes **Toggle regional
zoom** as a configurable reading gesture for fixed-page documents.

An unassigned double tap enters or exits regional zoom in both ordinary and
**Page flipping** fixed-page views, matching KOReader's `ToggleFreeZoom`
gesture. Explicit corner or legacy double-tap actions take precedence. The
Reader's opt-in ten-page jump remains available outside Page flipping mode.

Reader renders the complete source page into a bounded grayscale raster, scales
logical PDF/XPS pages to the reading display width, and caches split text-block
rectangles for the eight most recently used pages. Its bounded Rust segmentation
uses threshold 128 and rank-1 2× reduction, rank-4 halftone seed reduction and
restricted fill, Leptonica's vertical-whitespace masks, 30×1 text-gap closing,
3×3 noise opening, 1×10 text-block joining, 4×1 horizontal opening,
per-component 30×30 block closing, 3×3 dilation, 25×5 and 60×60 component
filters, and full-resolution mask expansion. It ports the `pixSplitIntoBoxa`
four-direction greedy sweep with KOReader's `5, 10, 20, 80, 10, 0` parameters,
then combines overlapping boxes. The zoom rectangle takes its horizontal span
from the box intersecting the tap's scanline and its vertical span from the
overlap-combined parent, matching KOReader's clipped-box/full-block flow. Safe
closing uses Leptonica's OFF-pixel border rounded up to 32-bit words from the
largest brick half-span, then crops the result back to page bounds.
Scanline selection applies the two-pixel clip and expands each clipped box by
one pixel on its left and top edges, matching KOReader's
`boxAdjustSides(-1, 0, -1, 0)` call. Segmentation and final bounds still need
comparison against the pinned runtime.
This follows KOReader's raster-based
`getPageBlock` path even when the document also has selectable text. If that
raster has no usable block at the touch, Reader uses KOReader's 2× page-width
fallback centered at the touched location.
The source-page transform carries
the target through user rotation, active page crops and scan straightening. In
the current session, the second gesture exits through KOReader's Page zoom mode, keeps
rotation, crop, continuous-scroll and spread context, and drops the temporary
regional scale. After reopening a saved regional scale, the gesture returns to
page fit so the reader can exit the zoom.

This implementation can enter from paged reading or continuous fixed-page scrolling.
In continuous mode it opens the touched visible page as a single-page zoom and
stores the original page and scroll offset for the exit gesture. Facing-page
spreads select the tapped page through its inverse page transform, open that
page alone for zoom, and restore the original pair when the gesture exits.
The same hit test routes fixed-page word selection, cross-page selection
extension and PDF links to the touched leaf in a facing spread.
Entering regional zoom temporarily shows the full source page so the selected
block can be placed accurately; leaving it retains the prior crop and returns
to Page fit in the saved page/scroll context. KOReader scales block detection to the display width and runs its 300-DPI
Leptonica region pipeline; Reader caps the full-page raster at 1536 pixels. The
remaining comparison covers safe-border morphology, exact scanline clipping,
block edges, rotation, crop, straightening and page modes against the pinned
runtime. Content width/height fit-axis controls already exist separately and
preserve their fit axis when the Page/Content target changes.

Regression cases cover the configurable gesture, text-block fitting, column
exclusion, image fallback, same-session restoration, saved-zoom exit after
reopen, rotated and cropped pages, entering/exiting from continuous PDF
scrolling, selecting/restoring a page in a facing spread, morphological text-line component extraction
without an embedded text layer, and full-page block detection when the current
view is cropped. The transformed and multi-page cases are authored but have not
been run.
Captures show the [original two-column page](screenshots/regional-zoom-before.png)
and the [zoomed paragraph](screenshots/regional-zoom-after.png).
