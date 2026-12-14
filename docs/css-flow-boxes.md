# CSS flow: native table and publisher box helpers

This slice implements geometry helpers for the shared computed flow masks.
The current unverified user-CSS candidate enables ordinary-element
`display:none`, bounded inline-to-block text flow, and computed visibility
without replacing canonical source cells.
The consumer work must construct one validated `table_layout::TableFlow` and
pass it to the new `*_with_flow` entry points. The older entry points retain an
identity table plan for existing callers; their box paint/spacing filters use
the supplied masks.

`TableFlow::new(source, styles)` borrows the original cell slice without copying
on ordinary chapters and visibility-only changes. A transformed native grid
retains a sparse canonical-cell lookup, removes suppressed rows/cells, repacks
surviving cells with the existing 64-column occupancy limit, and preserves
colspan, RTL and the Reader's existing bounded rowspan duration. The duration
counts retained rows, rather than subtracting removed DOM rows. Canonical
`Source.table_cells`, each block's cell, text, block keys and anchors stay intact.
This is native table suppression; arbitrary `display` box reclassification,
nested-table layout and CRE's broader malformed-table repairs remain separate.

The pinned CRE source supports these distinctions:

- `lvrend.cpp:381–384` omits invisible table nodes before creating rows/cells;
  `483–495` reads spans and `672–689` places cells in that retained grid.
  CRE supports cases beyond Reader's existing HTML group-clamped span metadata;
  this change does not invent missing original attributes.
- `lvrend.cpp:835–920` resolves collapsed edges into the owning cell style;
  `10253–10260` then suppresses a visibility-hidden owner's own border/background
  while allowing visible descendants to paint. Hidden paint therefore does not
  erase border width or alter conflict selection.
- `lvstsheet.cpp` accepts `word-break: break-word`. CRE's `textlang.cpp:665–667`
  documents that its default line breaking already behaves like
  `word-break: break-word; overflow-wrap: break-word`; Reader maps this accepted
  keyword to its equivalent `normal` word-break mode.

These references are the local engine at
`b32a88ffbbf505cf2ea5208c1a49002d70d3609f`, paired with the pinned KOReader
reference. No engine source or style dataset is copied into this implementation.

Existing per-cell column edge fractions do not retain the original distinction
between specified and automatic `<col>` widths. If CSS removal changes those
columns, reconstructing exact widths would require new publisher metadata.
`TableFlowError::HintReprojection` identifies only that bounded limitation;
`TableFlow::source_order(source)` supplies an explicit grid-free readable plan
for the consumer to use while reporting degraded table layout. Other errors,
including a projected grid exceeding 64 columns or a mismatched style vector,
propagate. A table that is wholly suppressed needs no hint reconstruction.
The consumer owns the narrow fallback and its visible limitation reporting.

The shared rendered-text projection supports `display:block` for inline
content, using bounded DOM boundary events and synthetic line breaks that keep
canonical source offsets intact. The horizontal renderer also composes bounded
runs of native block elements computed as `display:inline` across same-parent
siblings and plain inline wrapper ancestors. It retains source offsets and
actual collapsed whitespace across wrapper boundaries, while skipping wrappers
with box geometry the paragraph renderer cannot represent. This path
is capped at 64 blocks and 32 KiB. Ordinary horizontal inline wrappers with
supported padding, borders or horizontal margins keep their text in the host
paragraph and use one-sided start/end inline spacers around each source range.
The spacers reserve horizontal edge widths while text wraps naturally. The
source-mapped decoration range also retains wrapper-owned collapsed leading
whitespace. Line fragments paint the wrapper background and border edges
without changing host line height or canonical selection offsets. The CSS
inline-wrapper path remains active when the separate inline-block preference
is set to Ignore. RTL, nested geometric and joined demoted-block wrappers retain
ordinary text fallback. Computed backgrounds on shaped text runs,
including plain wrapper backgrounds on joined demoted blocks, are painted
behind their glyphs. Inline wrapper margins, padding, borders and general box
geometry beyond that bounded case, styled/mixed wrapper flow, lists, tables,
other render modes and visual parity remain open. A table in another part of the chapter no longer
disables this path; blocks inside tables keep the local fallback. The full box
model is incomplete, and unsupported
reclassification values still use the ordinary source-block path.

The shared block-wrapper path also recognizes the pinned HTML5 block containers
`main`, `aside`, `nav`, `header`, `footer`, `figure`, `figcaption`,
`blockquote`, `address`, `center`, `dialog`, `form`, `hgroup`, and `search`.
Their computed display, visibility, borders, padding, and sizing still pass
through the existing guards before margins or child geometry are applied.
Vertical margins also apply to a promoted inline element when it owns all visible
text in one canonical source block; mixed text and media retain the ordinary
source-block fallback.

The separate bounded text-only `inline-block` path now carries signed margins,
reserves computed border widths alongside padding, shifts its content baseline
and hit area inside the border, and paints grayscale solid, double, dotted and
dashed edges. An atomic text child can contain up to 16 KiB; all atomic children
in one paragraph share a 64 KiB text budget, replacing the earlier 1 KiB
per-child fallback. Larger candidates retain the ordinary text fallback. The
planner applies `min-width`/`max-width` within the containing width and adjusts
border-box constraints for padding and border. Non-percentage `min-height`
extends the content box, also honoring border-box edges. Fixed `height` and
`max-height` constrain the box when the child layout still fits. Percentage
height constraints and cases requiring content overflow/clipping retain
fallback. Long-box, width-constraint and height regressions are authored but
unrun. A simple full-line raster
image inside an atomic child shares its layout when the image width fits the
child content box; wider or outer full-line media keep fallback. Bounded
horizontal float owners also reserve their own padding,
border and bounded signed margins in the outer contour; auto margins resolve
to zero. Text and owned images use the content box, and backgrounds and border
strokes paint inside the margin box. Negative-margin border boxes may extend
past the viewport edge and are clipped there. Wide text and image floats can
use the containing-block width; line fitting moves below when the remaining
contour is too narrow. Measured and publisher-specified float heights use the
chapter-height bound rather than a half-viewport cutoff. Nested floats, joined
inline-wrapper borders, media boxes and other composed box paths remain open.
Regressions are authored but have not been run.

Computed non-block `display:table` and `display:inline-table` roots with
supported direct table-role children now enter the bounded CSS grid builder.
Unsupported shapes retain standalone table-block placement, which keeps their
cells and source anchors readable. Native `<table>` elements and reconstructed
CSS roots computed as `display:inline-table` share a bounded source-mapped
inline paragraph path for 1–16 row by 1–16 column grids, including single-cell,
sparse, and structural empty-cell cases. Bounded row and column spans are
supported; uncovered grid slots retain their track coordinates. Cell text
wraps to shared tracks, and consecutive plain-text blocks in one cell join
with layout-only line breaks. Resolved explicit track widths, separate cell
borders, and bounded border spacing enter inline co-flow. Separate-border
root padding contributes to track insets; bounded signed margins affect auto
track width, advance, paint offset, and baseline. Collapsed borders resolve per
segment. Simple block and bounded inline CSS table roots nested in table cells
retain both grids and contribute their intrinsic width to the parent cell;
separate-border padding and positive percentage margins resolve against that
cell, while collapsed-border table padding is ignored. Inline mixed content,
complex nested borders and broader nested geometry remain open. Row baselines,
supported top/middle/bottom alignment, adjacent sibling
text, source anchors, and selection mapping are represented. Native and
reconstructed CSS regressions cover these cases; they are authored but
uncompiled and unrun. Anchor, selection, border-donor, track-width, and
pinned-runtime comparisons remain open and tracked in `docs/plan.md`.
Reconstructed inline-table rows also honor supported bounded dimensions and
include source-mapped ruby annotation widths when sizing inline-block cells.
Ruby overlays remain inside constrained cells when the shared layout places
them; unplaced annotations and unsupported border geometry retain fallback.
Vertical writing also composes bounded same-parent sibling blocks when each
computes to `display:inline`, including plain inline wrappers. The shared
joined-source map keeps column taps, selection geometry and pagination lines
attached to canonical block offsets. Projected hard breaks from inline content
promoted to blocks start a new vertical column without adding source text.
Computed `display:run-in` blocks also join their following sibling in vertical
writing through the same source mapper.
Simple wrapper backgrounds paint behind
vertical glyphs; wrapper borders, padding, generated content and media use the
per-block fallback. Exact renderer parity remains open.

Source segmentation and native display defaults now include CRE's text-bearing
block tag registrations from `fb2def.h`, including the semantic, obsolete,
form-control and FictionBook metadata tags. `<noscript>` fallback content is
retained. Native `pre`, `listing`, `plaintext`, `textarea` and `xmp` blocks
retain raw whitespace through the source map; HTML's selected stylesheet
switches `textarea` to CRE's `pre-wrap` behavior, while None keeps the native
fixed whitespace. The authored regressions remain unrun, and this baseline
does not close arbitrary display reclassification or box geometry.

`Borders::read_with_flow` and `publisher_padding::layout_with_flow` share the same
projected cell identities. Removed cells cannot affect intrinsic column demands,
border spacing or cell padding. The measurement callback must shape projected
text; this helper does not copy/rewrite source blocks. Visibility-hidden cells
keep border widths, cell positions and spacing, but the final cell's strokes
and background do not paint. A hidden table's separate outer frame also stays
unpainted while visible descendants retain their own paint.

`vertical_padding::layout_with_flow` uses retained cells for grid-boundary
classification, including the explicit source-order fallback. Suppressed blocks
cannot claim a wrapper's first/last padding or background extent. Hidden
visibility keeps padding geometry and propagates that extent to ancestors;
only the owner's own background is suppressed. Publisher forced/avoid/keep
rules and widow/orphan protection omit suppressed blocks, including an empty
separator's following-block fallback. `BoxArea::paragraph_bounds_for_text`
resolves auto direction from projected text, so a removed leading directional
run cannot select the wrong side for a negative indent.

Thirteen ordinary regressions are authored for identity allocation, retained-row
spans/colspans, one-column RTL, whole-table removal, typed hint fallback,
overflow refusal, removed-cell measurement, projected auto direction,
collapsed geometry versus paint, retained empty-row edge donation, wrapper padding/fills and page-break rules.
Only source formatting/parsing and diff checks were performed locally during
the KOReader build resource reservation. CI execution, assembled renderer
screenshots, original-file workflows, native compilation and Kindle acceptance
are separate gates and must be recorded from their actual receipts.

Computed `display:run-in` text joins only a following supported block or list
item sibling. If the next sibling computes to inline display, Reader keeps the
run-in as its own block, matching CRE's adjacent block-box requirement. Other
block-level roles without a supported paragraph-join path retain normal flow.
