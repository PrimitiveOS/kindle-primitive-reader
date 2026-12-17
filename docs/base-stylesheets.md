# Base stylesheet choices

Reader's Text → Rendering panel provides per-book **Auto**, **None**,
**Traditional**, **HTML**, format-appropriate **FB2** or **FB3**, and a separate
**Obsolete** compatibility row for legacy books. The controls
follow KOReader's selectable base stylesheet workflow in the pinned
[Typeset module](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertypeset.lua#L185-L283).
The panel uses native Reader controls and keeps the current document visible.

For EPUB Auto/Traditional, Reader follows the pinned CREngine `epub.css`
heading scale and spacing. `h1`–`h6` use `margin-top: 0.7em` and
`margin-bottom: 0.5em`, while paragraphs have zero vertical margins. Nested
`h1` headings inside `article`, `aside`, `nav`, or `section` elements shrink
from 140% through 100% over five nesting levels. These rules affect chapter
appearance and pagination. Reader authors them in
`src/book_style/base_stylesheets.rs`; it does not bundle the GPL stylesheet.

Traditional/Auto use the pinned direction-aware margins for block quotes,
lists, definition lists and preformatted blocks. Reader keeps selected base
stylesheet margins active when publisher-authored margins are ignored, while
publisher declarations retain their normal cascade precedence.
Definition terms are bold and receive the pinned 0.3em top margin. Linked
anchors use the pinned dark navy text color; publisher colors keep their normal
cascade precedence and the separate Reader link-ink preference can still
color links. Margin collapse and pagination still need a fresh pinned visual
comparison.

| Choice | Reader behavior |
| --- | --- |
| Auto | Uses the Traditional subset for EPUB and other reflowable documents; uses the FictionBook subset for FB2, FB3 and plain text, following KOReader's document defaults. |
| None | Adds no selected Reader base stylesheet rules. CRE native tag defaults still apply, including block display, visible `<noscript>` fallback content, and preserved whitespace for `<pre>`, `<listing>`, `<plaintext>`, `<textarea>`, and `<xmp>`. Universal UA defaults, such as compact ruby annotations, also remain. Publisher and inline document styling remain available. |
| Traditional | Adds book-like paragraph indentation, justified prose, heading sizes with pinned vertical margins (headings follow the body's alignment: the pinned `epub.css` sets none; corrected 2026-12-18) and nested `h1` scaling, zero paragraph margins, quote spacing, direction-aware quote/list/definition insets, bold definition terms, dark navy links, 80% table text with nested-table reset and padded gray headers/captions, preformatted spacing, and a centered 1px solid gray horizontal rule. |
| HTML | Adds the pinned HTML heading sizes and weight, nested `<h1>` scaling, per-level vertical margins and keep-together/keep-with-next rules; paragraph, blockquote, figure and `dl` margins; one-em outer list margins with nested-list reset; and the physical 40px `dd` margin on the direction-appropriate side. Links with `href` use the pinned blue ink and underline. `<pre>`, `<listing>`, `<plaintext>` and `<xmp>` preserve fixed whitespace; `<textarea>` and `<pre wrap>` preserve whitespace while allowing line wrapping. Horizontal rules use the pinned 1px inset border with CRE's grayscale light/shade edges. |
| FB2 / FB3 | Available for the corresponding FictionBook format and, as FB2, for plain text. Adds FictionBook heading/page-break behavior and semantic styles for poem, stanza, verse, epigraph, citation, annotation and date classes. Bounded FB2 tables retain rows, cells, captions and valid spans; the FictionBook sheet applies stock table sizing, headers, borders and the `spacing` element's letter spacing. Both choices use the same FictionBook subset. |

Traditional EPUB table defaults apply with Auto/Traditional regardless of the
optional Publisher Render Mode: 80% text with a nested-table reset, 1px
separate-border spacing, 3px cell padding, and the pinned gray, bold, centered
header and gray caption styles. Selecting None removes those base rules. The
computed-style regression covers both default Reader mode and Book mode; table
page geometry still needs a fresh pinned comparison.

The **Obsolete** row provides independently authored compatibility styles for
books whose old KOReader settings refer to `chm.css`, `cr3.css`, `doc.css`,
`dict.css`, `htm.css`, `rtf.css` or `txt.css`:

| Choice | Reader-authored compatibility behavior |
| --- | --- |
| CHM | Shared classic layout: justified prose with 1.2em paragraph indents, six centered heading levels, page starts for h1/h2, italic h4–h6, monospace code, semantic book blocks with pinned horizontal insets, centered 80% dates, 80% note-body text, and centered 2px horizontal rules. |
| CR3 | Separate layout: left aligned body, justified 2em paragraph indents, a 150/140/130/120/110/100% heading scale, page starts for h1/h2, and inset semantic blocks. |
| DOC | Shared classic layout; h1/h2 start pages, and other headings stay with following text. |
| Dict | Compact 90% text, justified 1.2em paragraph indents with half-em top/bottom margins, a centered bold 120% entry title, generic headings at normal body size and weight, italic `emphasis`/`i`, and bold `strong`/`b`. |
| HTM | Shared classic layout, plus blockquote styling. |
| RTF | Shared classic layout. |
| TXT | Shared classic layout. |

These compatibility sheets capture broad reading intent and are not exact
recreations of historical files. Reader does not copy KOReader's GPL stylesheet
assets. The shared classic subset for CHM, DOC, HTM, RTF and TXT covers
justified indented prose; the pinned six-level heading scale and h1/h2 page
breaks; italic h4–h6; preformatted monospace code; and horizontal insets for
epigraphs, citations, stanzas, author lines and annotations. It also centers
dates at 80% size and reduces note-body text to 80%. These insets use Reader
padding so they remain active when publisher styling is disabled. CR3 has its
own left-aligned body and two-em indent. The legacy semantic tags `title`,
`subtitle`, `epigraph`, `cite`, `v`, `poem`, `stanza`, `text-author`, `date` and
`annotation` are independent source blocks, so their text no longer runs
together in imported HTML. The shared classic choices also preserve pinned
inline emphasis, strong text, underline, strike-through, small/big text and
nonbreaking `nobr` spans. Dictionary keeps its separate compact typography.
The reader also retains `<hr>` as an empty source-anchored block: Traditional
uses the pinned centered 1px solid gray border, HTML uses Reader's centered 1px
gray separator, FictionBook Auto uses its pinned 1px separator, and the classic
compatibility sheets use their pinned 2px separator. The Traditional rule now
matches the pinned border declarations; its updated layout comparison remains
pending. **None** keeps the element unstyled. A declared rule width is
centered and honored when Publisher block width is enabled. Computed-style
and layout regressions are authored but have not been run.
Unit checks cover the authored rules, and a desktop simulator capture shows
the HTM sheet in light and dark mode:
[`light`](screenshots/legacy-styles-light.png) ·
[`dark`](screenshots/legacy-styles-dark.png). The captures use the field-notes
EPUB to show the legacy stylesheet in the Reader view; publisher declarations
still take precedence. When importing a fingerprint-matched KOReader
reading position, a recognized `css` filename offers **Apply legacy
stylesheet** as a separate action. That changes only this book's Reader
stylesheet preference; it does not modify the original sidecar. Unknown custom
stylesheet names remain untouched. The pinned classic rules are in KOReader's
`chm.css`, `doc.css`, `htm.css`,
`rtf.css` and `txt.css`; `dict.css` supplies the separate dictionary behavior.

## Pinned runtime comparison

The shared fixture in [`legacy-styles-parity.html`](../tests/fixtures/legacy-styles-parity.html)
was opened in the pinned KOReader CRE runtime and the Reader simulator at
1264 × 1680 with Noto Sans. The pinned `chm.css` and `doc.css` are byte-identical;
`htm.css`, `rtf.css` and `txt.css` are byte-identical. The CR3 and Dictionary
sheets are distinct. Both captures for each applicable page are retained below.
The Dictionary Reader captures are the pre-fix baseline; refreshed screenshots
after the heading, paragraph-spacing, adjoining-margin-collapse and fallback-gap
corrections are pending.

| Choice | CRE page 1 | Reader page 1 | CRE page 2 | Reader page 2 |
| --- | --- | --- | --- | --- |
| CHM | [reference](screenshots/legacy-style-parity/koreader-legacy-style-chm.png) | [simulator](screenshots/legacy-style-parity/reader-chm.png) | [reference](screenshots/legacy-style-parity/koreader-legacy-style-chm-page-2.png) | [simulator](screenshots/legacy-style-parity/reader-chm-page-2.png) |
| CR3 | [reference](screenshots/legacy-style-parity/koreader-legacy-style-cr3.png) | [simulator](screenshots/legacy-style-parity/reader-cr3.png) | [reference](screenshots/legacy-style-parity/koreader-legacy-style-cr3-page-2.png) | [simulator](screenshots/legacy-style-parity/reader-cr3-page-2.png) |
| DOC | [reference](screenshots/legacy-style-parity/koreader-legacy-style-doc.png) | [simulator](screenshots/legacy-style-parity/reader-doc.png) | [reference](screenshots/legacy-style-parity/koreader-legacy-style-doc-page-2.png) | [simulator](screenshots/legacy-style-parity/reader-doc-page-2.png) |
| Dict | [reference](screenshots/legacy-style-parity/koreader-legacy-style-dict.png) | [simulator](screenshots/legacy-style-parity/reader-dictionary.png) | — (one page) | [simulator](screenshots/legacy-style-parity/reader-dictionary-page-2.png) |
| HTM | [reference](screenshots/legacy-style-parity/koreader-legacy-style-htm.png) | [simulator](screenshots/legacy-style-parity/reader-htm.png) | [reference](screenshots/legacy-style-parity/koreader-legacy-style-htm-page-2.png) | [simulator](screenshots/legacy-style-parity/reader-htm-page-2.png) |
| RTF | [reference](screenshots/legacy-style-parity/koreader-legacy-style-rtf.png) | [simulator](screenshots/legacy-style-parity/reader-rtf.png) | [reference](screenshots/legacy-style-parity/koreader-legacy-style-rtf-page-2.png) | [simulator](screenshots/legacy-style-parity/reader-rtf-page-2.png) |
| TXT | [reference](screenshots/legacy-style-parity/koreader-legacy-style-txt.png) | [simulator](screenshots/legacy-style-parity/reader-txt.png) | [reference](screenshots/legacy-style-parity/koreader-legacy-style-txt-page-2.png) | [simulator](screenshots/legacy-style-parity/reader-txt-page-2.png) |

The pinned runtime places CHM, CR3, DOC, HTM, RTF and TXT in two pages; the
Reader simulator also uses two pages for those choices. Their headings,
page-start rules, code, semantic block order, indentation and the CR3 inset are
visible in the paired captures. Line wrapping and vertical spacing still differ
between CRE and Reader. The pre-fix Dictionary fixture is the measured outlier:
CRE fits it on one page, while Reader places its final semantic blocks on page
2. KOReader's `dict.css` defines paragraph and `title` rules but no generic
heading rules; Reader's implicit 1.4× bold heading fallback caused avoidable
vertical growth. Reader now resets generic Dictionary headings to the body
size and normal weight, with a computed-style regression. Dictionary paragraphs
also use the pinned stylesheet's half-em top and bottom margins instead of the
earlier lower-edge padding approximation; adjoining block margins collapse to
the larger gap before pagination, and applied CSS margins replace Reader's
generic paragraph gap at that boundary. The updated simulator capture and
page-count comparison are still required to close Phase 1.3. The footer also reduces
Reader's usable content height relative to the reference. Reader keeps the
owner's requested persistent reading footer; the pinned capture has no
persistent footer. Compare the refreshed page placement at an equivalent
content height, retaining the selected reading text size and footer default.

Legacy CR3 also defines a run-in title for note bodies. Reader retains FB2
`<empty-line/>` spacers in source order as dedicated empty layout blocks with
one em of vertical space, without introducing searchable placeholder text.
With Legacy CR3 selected, Reader joins normalized FB2 note-section run-in
titles with the following sibling paragraph while preserving each text range's
source location and using the following paragraph for alignment and indentation.
Pinned-runtime visual and page-placement comparisons remain open.

The Reader-authored FictionBook sheet now preserves imported section titles as
distinct from HTML heading defaults: they use CRE's 110% size and keep the
forced section break at every depth, while titles inside note bodies do not
force a new page. `subtitle` remains distinct from regular section headings,
uses its stock size/spacing, and centers nested paragraphs. The sheet also
matches pinned CRE block spacing for epigraphs, citations, poems and
consecutive stanzas. Epigraph and citation paragraphs clear generic paragraph
indentation and align left, as CRE's `cite p, epigraph p` rule specifies.
Text-author and date rows also clear the generic paragraph indent. Horizontal
insets remain native Reader padding so they keep working with the default
setting that ignores publisher horizontal margins. These authored rules were
compared with pinned
[`fb2.css`](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/cr3gui/data/fb2.css);
Reader does not ship or copy that GPL stylesheet. The light and dark simulator
frames use [`fictionbook-styles.fb2`](../tests/fixtures/fictionbook-styles.fb2):
[`light`](screenshots/reader-fb2-styles-light.png) ·
[`dark`](screenshots/reader-fb2-styles-dark.png).

FB2 reading now retains bounded `<table>`, row, cell, group and caption markup,
including `rowspan` and `colspan` values from 1 to 64. The FictionBook sheet
uses the pinned 80% table size, full width, collapsed borders, padded cells,
gray table headers and captions, and the `spacing` element's 5 px letter
spacing. Import and computed-style regressions are authored but not run; a
fresh KOReader comparison remains part of the deferred pass.

FB2 `<colgroup>` and `<col>` definitions now survive import with percentage
widths in the supported range above 0 through 100 and spans from 1 to 64. Those
definitions feed Reader's existing table-track layout, while absolute,
malformed, oversized, and out-of-range widths are omitted. The FB2 import
regression covers valid and rejected values; it has not been run.

The FB2 importer also retains ordered/unordered lists, description lists, safe
ordered-list `start` and item `value` numbers, reversed lists, line breaks, and
the inline formatting tags used by CRE's stock sheet. The FictionBook defaults
apply decimal/disc markers and list indentation, bold description terms,
monospace code/pre text, superscript/subscript sizing, emphasis and
nonbreaking `nobr` text. Import, ordinal and computed-style regressions are
authored but not run; list pagination and full visual comparison remain open.

The import preview places the optional style beside the verified position and
edition summary. Light/dark simulator captures are
[`koreader-sidecar-style-preview.png`](screenshots/koreader-sidecar-style-preview.png)
and
[`koreader-sidecar-style-preview-dark.png`](screenshots/koreader-sidecar-style-preview-dark.png).

KOReader identifies an FB3 publication as `FictionBook (FB3)` and chooses
`fb2.css` for new FictionBook documents. Reader now applies its FictionBook
subset when FB3 is set to Auto and exposes the same subset as FB3 in the
Rendering bar. Existing explicit stylesheet preferences remain unchanged;
Auto now reflows the same converted FB3 source with the FictionBook subset.
Mac and Kindle verification of the live switch, saved anchor and reopened
preference remains pending.
[Format name](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvdocview.cpp#L4873-L4875) ·
[Automatic FictionBook stylesheet](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertypeset.lua#L98-L106)

The built-in sheets are independently authored native CSS subsets. They are
applied beneath publisher CSS, while inline declarations and publisher
`!important` rules keep their expected higher cascade priority. A base style
does not force unsupported properties into the layout engine. This work does
not bundle KOReader's GPL CSS assets.

Regardless of the selected sheet, Reader applies the native ruby UA defaults
`rt {font-size:42%;line-height:1.6;}`. These keep the annotation and inline
pronunciation text compact; publisher `rt` rules still override them. This
matches CREngine's [HTML ruby defaults](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/cr3gui/data/html5.css#L240-L255).

Traditional and HTML base styles request a monospace family for unstyled code
and preformatted elements (`code`, `kbd`, `samp`, `tt`, `pre`, `listing`,
`plaintext` and `xmp`). Traditional also aligns `pre` and `xmp` text to the
left and adds the pinned half-em vertical whitespace around each block. Reader
expresses that whitespace as padding so it remains visible when publisher
margins are ignored; this does not reproduce external-margin collapse.
Publisher and user styles can override these defaults. The native preserved-
whitespace behavior of CRE's preformatted tags also remains active with None;
the selected None and FictionBook sheets still add no monospace or HTML-specific
padding rules. The actual face depends on available fonts, and changed
metrics can repaginate a book without changing its source anchors.
This aligns with the pinned CREngine's [HTML defaults](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/cr3gui/data/html5.css#L153-L155)
and [inline-code defaults](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/cr3gui/data/html5.css#L200-L202),
plus the [Traditional preformatted alignment](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/cr3gui/data/epub.css#L106-L111).
This addition has not yet been behaviorally verified on the simulator or Kindle.

The choice is saved with each book's reading preferences. Hold a stylesheet
choice to confirm it as the default for newly opened books. FictionBook (FB2
and FB3) uses its own default, while the other reflowable formats share a
default; holding Auto restores the corresponding format's built-in default.
Existing books retain their saved preferences, and an explicitly saved new-book
profile takes precedence over the global default. The focused suite covers the choice
list, persistence across reopen, automatic selection, the None baseline,
publisher and inline overrides, and FictionBook semantic classes. The
simulator capture shows the controls in context:

![Reader base stylesheet choices in Text → Rendering](screenshots/base-stylesheet-options.png)

The obsolete compatibility row fits all seven choices at the simulator's
1264 × 1680 reading size. The choice persists when the same book is reopened.
The light and dark captures show the selected legacy TXT sheet:

![Obsolete compatibility styles in light mode](screenshots/base-stylesheet-options-obsolete.png)

![Obsolete compatibility styles in dark mode](screenshots/base-stylesheet-options-obsolete-dark.png)

The captured frame is 1264 × 1680 pixels. Desktop tests and the screenshot pass;
the Kindle visual comparison remains open. The styles only cover the properties
Reader can currently express. Exact CREngine `epub.css`, `html5.css` and
`fb2.css` fidelity remains open.
A book can now carry its own base stylesheet text (`BookTweaks.base_sheet`,
at most 64 KiB, checked with the lenient user-CSS rules). When set, it replaces
the built-in base sheet, including its table defaults, and its text joins the
layout digest. Choose it in **Style tweaks › Files**: each `.css` file in
`reader/data/style-tweaks` has a **Base sheet** row that stores it for the open
book, and **Use built-in base stylesheet** clears it. Choosing any built-in or
compatibility stylesheet in the reading bar also clears the book's own sheet,
so that choice takes effect. The new default workflow still needs desktop and
Kindle verification.

KOReader source reference: pinned release `v2026.07.1` at commit
`9192014d8bd82a91dc1012473be0f238dedfdb54`. Its format defaults are assigned
in [credocument.lua](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/document/credocument.lua#L160-L168).
