# Contents page labels and chapter lengths

Contents rows show publisher page labels or fixed document page numbers at the
right edge. In reflow documents without an enabled stable page map, Reader uses
`chapter:page` so the label follows the same notation as **Go to**. A destination
inside an unopened reflow section needs its layout before Reader can give it a
screen page. A publisher label with the exact destination can still appear.

**Settings › Navigation settings › Contents settings** offers **Show chapter length** (off by
default) and **Dot leaders** (on by default). Lengths use the complete outline,
including folded sections. Each section ends at the next entry of equal or
shallower depth, or at the end of the book. For supported reflow layouts,
opening Contents with chapter lengths enabled requests a bounded background
layout of the book; lengths appear when that layout has resolved the outline.
The Contents screen remains usable while this work runs. Stable page maps calculate
lengths from their reference labels, using source anchors for mapped endpoints.
Bounded whole-book counts are available for regular paged, vertical-text,
scroll, facing-page and custom hidden-flow EPUB layouts. Facing-page counts
measure rendered leaves rather than visible spread turns. The hidden-flow
index supplies exact flow page positions for the header, footer, Go to page and
Contents lengths. A section that crosses between separate flows keeps an
unknown length instead of combining unrelated page sequences; the pinned
KOReader comparison remains open.
Reader leaves unavailable page labels blank. With **Show chapter length** on,
an unavailable length uses KOReader's `(–)` placeholder. The length remains
unknown for unsupported layouts, suppressed headings, stale or unresolved
anchors, and headings adjacent to an unknown boundary. Custom entries at a spine start or at a saved anchor within a
chapter can use the whole-book index when the layout supports it. The background
index resolves each saved anchor against that chapter's rendered pages; it does
not assume that a bookmark is a heading.

KOReader appends the length beside the title, aligns the page label to the right,
and only draws leaders if at least three dots fit. Its reflow lengths can use
the full rendered document, including the rendered screen page at the top of a
reference range. Reader keeps its chapter layout and uses the source page
reference where available. [KOReader chapter length rules](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertoc.lua#L317-L377) · [KOReader row construction](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertoc.lua#L809-L878)

The Reader workflow tests open a PDF with nested outline entries and Roman and
decimal labels and an EPUB with publisher labels and unopened targets. They
check the displayed values, saved settings and exact jump destinations. An
authored but unrun workflow covers custom EPUB entries at heading starts and an
interior saved anchor across the whole-book page index. A 24-row integration
test enables lengths from Contents settings, checks stable labels and jumps
from the final visible row. The captures are from the desktop renderer.

[PDF Contents](screenshots/contents-numbered-pdf.png) · [EPUB Contents](screenshots/contents-numbered-epub.png) · [Dark mode](screenshots/contents-numbered-dark.png) · [24 rows with stable labels](screenshots/contents-numbered-dense.png)
