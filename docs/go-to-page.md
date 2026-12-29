# Go to page

Choose **Go to** on the bottom bar, **Settings → Navigation → Go to page**, or the shortcut in Skim. Each opens the same single-line bar above the document.

- Type a destination and tap **Go**. The keyboard closes and the page changes. Tap the field to enter another destination.
- Tap **ⓘ** for the current page range and examples. Invalid entries leave the document in place and show a message below the field.
- Tap the up or down arrow, or press a physical page button, to step one page from the displayed position. An unfinished entry is never applied by a page button.
- Tap **×** or the document to dismiss the bar without applying a draft. Use **Settings → Navigation → Previous location** to return after a successful jump.

[Enter a destination](screenshots/reader-goto-inline.png) · [After jumping](screenshots/reader-goto-result.png) · [PDF](screenshots/reader-goto-pdf.png) · [Landscape](screenshots/reader-goto-landscape-rtl-dark.png)

Choose **Random page** from the page-actions grid to jump to a page without
repeating random destinations until the current document or selected hidden
flow's page pool is used.
Fixed-page documents work immediately. If a reflowable book needs a verified
whole-book screen-page index, **Random page** starts the supported background
count and jumps when it is ready. The page-actions tile explains when counting
is needed or the current layout cannot be indexed. Changing documents or the
indexed page count starts a new pool.

The Pages grid also keeps one **pinned location** for each book. Pin or replace
the current location, jump back to it, or remove it. EPUB source anchors and
fixed-document physical pages are stored in the library state, so the pin
survives closing and reopening Reader. Returning to a pin adds the previous
location to Reader history. Fixed-page pins also save view preferences,
viewport size and the visible source point. Reader restores the saved view when
the viewport, reading mode and crop settings still match. If those settings
changed, it keeps the current view and re-anchors to the saved document point
when available. Formats without a source point still open the saved physical
page. If a per-page crop seed changed, Reader keeps the active crop and clamps
the saved point into its visible rectangle. Returning from a fixed-page jump
after a viewport change also preserves the earlier source point under the
current view. Exact KOReader behavior remains under comparison.

The desktop simulator shows the available actions
[before pinning](screenshots/pinned-location-actions.png) and
[after pinning](screenshots/pinned-location-saved-actions.png).

| Input | Reflowable EPUB | Fixed-page PDF |
| --- | --- | --- |
| `25` | Document screen page 25 in the current supported layout | Physical page 25 |
| `+3` or `-3` | Move three screen pages from the current page | Move three physical pages, following the current reading flow |
| `3:2` | Chapter 3, screen page 2 of that chapter | Use a physical number or printed label |
| `50%` | The existing whole-book progress position | The existing physical-page percentage |
| `label 12` | A matching printed or stable page label | A unique printed label. Non-numeric labels such as `iv` also work without `label`. |
| `[4]` or `[2]1` | Page 4 of the main flow or page 2 of hidden flow 1 when hidden flows are enabled | Page 4 of the main flow or page 2 of hidden flow 1 when custom hidden flows are enabled |

Relative jumps stop at the first or last page. In a PDF, the counter shows the physical page and total. While an EPUB is being indexed, a counter such as `3:2 / 10` means chapter 3, page 2 of 10 in that chapter. A bare number always addresses the document or the active flow. Once the index is ready, the counter shows the current page and total for the document or flow. The EPUB footer keeps its chapter and page format.

## Exact reflow page indexing

Reader uses the active font stack, dimensions, styles, hyphenation and viewport to calculate the screen-page index. A signed jump within an already laid-out regular chapter can resolve immediately. If the whole-document count is needed, Go to page or **Random page** starts the existing bounded background worker when the book is eligible. The editor stays responsive, and Random page keeps the current reading screen visible while counting. The worker reproduces the active chapter and checks that the book and fonts still match before publishing the index. Reader validates the destination against the same count before navigating. The source scan happens away from the interface and short storage leases cover file reads.

Editing the destination, closing the bar, sleeping, changing the layout or returning from USB discards a pending page jump. Leaving the reading screen or sleeping cancels a pending Random page count. Unavailable counts leave Go to page open with alternatives. The EPUB index supports regular single-page horizontal, vertical-text, scroll, facing-page and custom hidden-flow layouts. Bounded multi-topic CHM books also support background counts in eligible layouts. Hidden-flow numbering uses each chapter's resolved flow map, and absolute or relative jumps in an active EPUB flow wait for the verified index when needed. `[page]` selects the main flow and `[page]N` selects hidden flow N. Regression coverage for vertical, scroll, facing-page, hidden-flow and multi-topic CHM indexing is authored but deferred. Special package layouts and books beyond the worker limits can still use `chapter:page`, percentage or labels where supported. Ordinary reading retains its existing pagination policy until a whole-document jump or the optional header requests a count. [Cache and worker](../src/session/screen_pages.rs) · [Background verification](../src/session/screen_pages/background.rs)

When a signed jump crosses a spine boundary and the full page index is not
available, an eligible verified packaged EPUB can instead count just the
intervening chapters on a cancellable worker. The candidate accepts at most
64 crossed chapters and a 100,000-page offset. It stops at the book's ends.
It requires unique linear spine paths, a regular single-page layout, exact
source/font and quote-prefix verification, and excludes raw or in-page notes.
The editor and reading location stay in place until the prepared destination
and original view are rechecked; a successful jump adds one return-history
entry. Unsupported layouts retain the earlier counting or unavailable path.
One chapter's shaping is not interruptible, and this implementation has not
yet had behavioral, simulator or Kindle verification.

If an indexed destination still needs quote-depth preparation, Reader verifies
its source and opens the closest available page with an approximate-page
notice. It preserves the current passage when exact preparation completes.
Because it does not re-resolve the requested document ordinal, a final notice
still marks the opened page as approximate until the next navigation. If
preparation is unavailable, the notice says the page may differ. Relative
jumps within the current chapter remain available while its layout is
provisional. Whole-document numbers remain unavailable until that layout is
exact. [Quote preparation limits](quote-marks.md)

[Approximate page notice](screenshots/quote-repair-completed-narrow.png) ·
[Unavailable preparation notice](screenshots/quote-repair-unavailable-narrow.png)

## Stock comparison

Pinned KOReader dispatches plain numbers to absolute page jumps, signed values to relative jumps, and percentage through its own button. The rolling engine adds a signed amount to the current rendered page. The paging engine walks the next or previous pages and stops at the boundary. KOReader's published-page mode sends the entered text to its page-label lookup. Its `[x]y` form selects an ordinal in flow `y`, with flow 0 as the main flow. Reader preserves its existing `label ` prefix and direct PDF label lookup, and uses its original percentage formulas. KOReader floors fixed percentages against physical page count. Reader rounds a fractional distance between the first and last physical page. [Pinned ReaderGoto](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readergoto.lua#L139) · [Fixed paging](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerpaging.lua#L1166) · [Rolling pagination](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerrolling.lua#L749)

The stock harness executes those handlers with eight authored pages, two hidden fragments and a published-label map. The Mac app tests use the production editor and keyboard, a multi-section EPUB, and a PDF with the same hidden-flow layout. They verify the exact destination, return history, range rejection, cancellation, and fallback to chapter addressing in scroll mode. [Stock fixture](../scripts/koreader-go-to-page-check.lua) · [Jump tests](../src/app/go_to_page/tests.rs) · [Inline bar tests](../src/app/inline_goto/tests.rs)

[EPUB counting in the editor](screenshots/go-to-page-index.png) · [PDF hidden flows in dark mode](screenshots/go-to-page-pdf-flows-dark.png)
