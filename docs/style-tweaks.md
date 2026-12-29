# User style tweaks

Open **Settings › Appearance › Style tweaks** from the upper reading toolbar, or
**Text → Rendering → Style tweaks → Open** from the lower toolbar. These controls
apply to native reflowable books. Fixed-page PDF/image controls remain separate.

Each preset offers **Use default**, **On for this book**, and **Off for this
book**. **Use on all books** changes a live default: existing books inherit it
unless they have an explicit override. This differs from Document Defaults,
which saves typography for previously unseen books. Typography profiles also
remain independent of styles; applying a profile does not replace custom CSS.

**In-page EPUB footnotes** lays out eligible publisher-marked notes at the
bottom of the page. Find it and the independent footnote size settings under
**Style tweaks** while an EPUB is open.
[Footnote settings and layout comparison](in-page-footnotes.md)

On a fresh style-settings store, EPUB and FB2 in-page footnotes start on with
the legacy 80% note size, matching KOReader's new-install defaults. A saved
style-settings file keeps its existing defaults.

The master switch disables all tweaks for the current book while retaining its
choices and CSS. Conflicting choices, such as left and justified paragraph
alignment, are resolved when selected. Unknown preset IDs are preserved and
reported as unavailable rather than replaced with another choice.

![Reusable style tweak choices in light mode](screenshots/reader-reusable-style-tweak-menu-light.png)
![Reusable style tweak choices in dark mode](screenshots/reader-reusable-style-tweak-menu-dark.png)

![Per-book and live default choices](screenshots/style-preset.png)

## Supported presets

The shipped rules are authored for Reader's implemented properties. They are not
a copy of KOReader's stylesheet catalog. All 95 entries are checked against
their snapshot effect; CSS computed-property fixtures separately cover the
supported rule semantics. **Avoid a page break between spine items** now joins
the next EPUB item's first lines into unused space on the previous page in
standard horizontal pagination. Source-aware segments preserve chapter
ownership for selection, links and saved positions; unsupported modes keep the
existing chapter boundary. App-level Contents and page-count integration,
fallback coverage and a pinned KOReader comparison remain open. Focused
simulator frames: [shared spine page](screenshots/reader-spine-flow-boundary.png) ·
[following continuation page](screenshots/reader-spine-flow-next-page.png).

| Area | Controls |
| --- | --- |
| Paragraphs | No indentation, em indentation, flush first paragraph, left or justified alignment. |
| Headings | Center headings; start major headings on a new page. |
| Space and pagination | Remove horizontal or vertical padding; ignore authored forced breaks; protect widows and orphans; continue across an EPUB spine boundary when the supported page layout leaves room. |
| Links | Pairs for black or blue ink, bold or normal weight, italic or upright text, and underlines. [Link style options](link-style-presets.md) |
| Images | Full-width image lines, centered inline alignment, and aspect-preserving fit. [Image style options](image-style-tweaks.md) |
| Tables | Ignore HTML presentation, full or intrinsic widths, centered small tables, row backgrounds, and two border presets. [Table style options](table-style-tweaks.md) |
| Fonts | Inherit reading font sizes/family; preserve monospace code elements when inheriting the reading family. |
| Ruby | Keep pronunciation text in the paragraph flow instead of laying it out above the base. Reader retains the compact 42% annotation size, lets publisher `rt` styles win, and maps saved locations between both layouts. |

The `ruby_inline` output was compared with the pinned KOReader runtime. [KOReader annotated](screenshots/koreader-ruby-annotated.png) · [KOReader inline](screenshots/koreader-ruby-inline.png) · [Reader annotated](screenshots/reader-ruby-annotated.png) · [Reader inline](screenshots/reader-ruby-inline.png) · [Reader inline, night pages](screenshots/reader-ruby-inline-dark.png).

Explicit reader-wide alignment and font override still control the final text
renderer, and user line spacing adjusts the selected publisher line height.
Scoped CSS does not silently change those settings.

## Book-specific CSS

**Edit book CSS** opens a multiline editor with the shared alphabet and symbol
keyboards. Braces, colon, semicolon, ID/class symbols, combinators, percentages
and exclamation are available. **New line** inserts a line break; physical page
buttons scroll the editor. Cancel leaves the saved CSS unchanged.

Alternatively, copy UTF-8 `.css` files to `reader/data/style-tweaks` and select
**Import book CSS**. The importer lists regular files in that directory and its
subfolders, up to 64 CSS files and eight folder levels. It saves a book-specific
copy; the original file is unchanged. Symlinks and macOS `._` resource-fork files
are ignored.

Choose **Import reusable CSS tweak** to add a file as a named, reusable entry.
Its name includes its subfolder path, so files with the same basename stay
distinct. New entries start off. Open one to choose its all-books default or set
an **On for this book** or **Off for this book** override; **Use default** restores
inheritance. Re-importing a file with the same relative path updates its saved
CSS while retaining those choices. The stored CSS uses Reader's supported CSS
subset and the same 32 KiB per-file limit.

![Reader page with a reusable style tweak, light mode](screenshots/reader-reusable-style-tweak-reading-light.png)
![Reader page with a reusable style tweak, dark mode](screenshots/reader-reusable-style-tweak-reading-dark.png)

**Review** shows the CSS and the number of matching elements in the current
chapter. Zero matches are reported explicitly. This is a code review, not a
rendered-page preview. **Apply to this book** first prepares the replacement
layout/frame at the current source anchor, saves the configuration atomically,
and then shows the page. A new nonempty snippet becomes enabled. Editing a
disabled snippet retains its disabled state. Emptying it removes only that
snippet; **Clear book CSS** also has an explicit confirmation.

Unsupported syntax, properties, selectors and values produce a line/column
diagnostic before saving. A rejected change leaves the current page and saved
configuration intact. The editor/review draft remains available after a failed
layout or write.

![Multiline CSS editor](screenshots/style-css-editor.png)

[Review CSS in dark mode](screenshots/style-css-review-dark.png)

### Landscape layout

**Text → Rendering** keeps the base stylesheet and Publisher CSS controls
within the screen with large controls and Night pages enabled. The style
list, preset, review, and clear screens follow the reading viewport.
Rotating a list keeps the span containing its first visible item.

The CSS editor keeps its draft, caret, and first visible line when the
viewport changes. It fits ten lines in portrait and four in landscape above
the shared keyboard. Review and Cancel use the same bounds for drawing and
touch. Applying a change reopens the same source passage with the new layout.
Pinned KOReader similarly sizes its multiline input above the keyboard and
updates the reading position after applying base, embedded, or user CSS.
[Stock input sizing](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/inputdialog.lua#L305-L328) · [Stock CSS apply](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertypeset.lua#L352-L365) · [Stock book CSS editor](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerstyletweak.lua#L1165-L1215)

Run `cargo test --locked --lib styles_viewport` for the Mac simulation.
The tests use authored material to check a staged rollback, real keyboard
entry, review return, the visible result of Apply, Cancel, and reopening.
[Rendering controls](screenshots/landscape-publisher-styles.png) · [Book CSS editor](screenshots/landscape-book-css-editor.png)

## Cascade and limits

User normal rules precede author normal rules. User `!important` declarations
outrank author `!important`, including inline author rules. Within an origin and
importance level, inline author priority, selector specificity and source order
are retained. An inherited important value does not protect a child from its own
declarations. Presets are ordered deterministically by priority and identifier;
book CSS comes last, without bypassing specificity.

The user layer remains enabled independently of **Publisher CSS**. Supported
properties have computed `inherit`, `initial` and `unset` behavior where exposed
by the parser. This also makes formerly ignored author font reset declarations
effective. `revert`/`revert-layer` are rejected in strict user input until origin
rollback is implemented.

Publisher CSS also accepts a bounded [font shorthand](publisher-font-shorthand.md);
the strict user layer continues to require individual font declarations.

| Input | Bound or support |
| --- | --- |
| Book snippet/imported file | 32 KiB UTF-8. |
| Effective combined user CSS | 64 KiB, 128 rules, 32 source declarations per rule. |
| Selectors | Type, universal, class, ID, descendant, child, adjacent sibling, `[href]`, link/any-link, first-child, first-of-type, `:not()`, `:is()` and `:where()` (nested to depth 4; `:not()`/`:is()` add specificity from their most specific argument), and terminal `::before`, `::after`, `::first-letter` or `::first-line`. 128 bytes/selector, 8 steps, 24 selectors/rule. |
| Supported properties | Existing reflow typography, opaque text colors in horizontal Parley layout, padding and indentation, breaks, widows and orphans, table borders, spacing and caption side, supported image/table dimensions, vertical `margin-top`/`margin-bottom` through the configured reflow margin-collapse model; the four-side `margin` shorthand expands to those vertical sides plus horizontal sides for simple `<body>` and supported pinned HTML5 block containers (positive margins only) plus eligible plain-text `<p>` blocks (positive or signed margins), and physical `margin-left`/`margin-right` longhands use the same bounded horizontal box planner (user-origin CSS is independent of the publisher-margin preference), and bounded `float`/`clear` sides through the existing float and clearance planner. Ordinary elements support `display:none`, bounded inline-to-block text flow via `display:block`, bounded block-to-inline runs via `display:inline`, bounded adjacent-sibling joining via `display:run-in`, text-only `display:inline-block`, `display:list-item` on supported direct list children, and bounded CSS table roles (`table`, `inline-table`, rows, groups, columns, cells and captions) with source-order fallback when a grid cannot be built; computed `visibility` (`visible`, `hidden`, `collapse`), using the shared rendered-text projection for layout, selection anchors and search. Promoted inline content receives layout-only line boundaries; canonical source text and saved offsets remain unchanged. This does not yet provide general block margin-box geometry. Empty projected blocks retain nested box edges and support solid, double, dotted and dashed border paint with grayscale alpha blending in the horizontal Parley candidate; empty native `td`/`th` hosts use the validated table grid and native cell painter. CSS-reclassified cells and source-order table fallback do not claim grid fidelity. Exact engine parity remains pending. Before/after rules can set content, typography, visibility and inline display. First-letter rules can use numeric `initial-letter`, a trailing margin or a left float in supported layouts. First-line rules can set typography and text decoration. `display: none` on first-letter or first-line restores ordinary text styling. [Text color](publisher-text-color.md) · [Generated text](generated-reading-content.md) · [Publisher initials](first-letter.md) · [Publisher first lines](first-line.md) |
| Unsupported | Styled or mixed-direction block-to-inline geometry beyond the bounded `display:inline` path, `display:list-item` outside supported list children, nested CSS table shapes beyond the bounded grid builder, and other general display box geometry, general margin-box behavior outside the supported ordinary text-block shapes, floats and clearance outside the bounded float candidate guards, general positioned/block layout, other pseudo-elements, vendor hints and unsupported at-rules. |

Unsupported user CSS is rejected as a complete proposed change, rather than
silently applying a partial sheet. Publisher parsing remains forgiving. The
separate user budget does not evict publisher rules. CSS cannot fetch remote
assets or add fonts; named families refer to available reading fonts.

The font-independent immutable session snapshot carries a content digest through
chapter navigation, facing pages and exports. The extracted footnote popup has
an independent stylesheet context, following the pinned reader's popup behavior.
No tweak rewrites book files, source text, anchors, fragments or mark selections.

The pinned KOReader book-tweak editor does not declare an 8 KiB entry ceiling.
Reader allows 32 KiB per book snippet or imported tweak: half of the 64 KiB
effective user-CSS budget, leaving room to combine tweaks while keeping the
saved `style-tweaks.json` file bounded to 4 MiB.

## Persistence and source comparison

The non-secret `reader/data/style-tweaks.json` store uses version 1, with global
preset IDs, reusable file-tweak names and CSS, and per-edition
overrides/master/custom text in one atomic file.
It has a 4 MiB total limit, 1024 saved book entries and 128 IDs per selection map.
Unreadable, symlinked, oversized or unknown-version files are preserved read-only.
Reading-data backups include this file as a separately validated component and
reload it after restore. Imported reusable CSS stays in this store; the source
files in the import directory are not separately embedded in backups.

Reference behavior was checked against KOReader
`9192014d8bd82a91dc1012473be0f238dedfdb54`, base
`6e4bc81af4e04f78d81677a323a780a71b29702a` and CREngine
`b32a88ffbbf505cf2ea5208c1a49002d70d3609f`:

- `readerstyletweak.lua:258–291,394–470,735–824,1185–1222`: ordering, live
  defaults, tri-state book choices, master switch and book CSS editing lifecycle.
- `readerstyletweak.lua:644–693`: recursive discovery of named CSS files from
  `koreader/styletweaks/`, grouped by folders. Reader's pinned runtime harness
  checked file discovery, per-book enablement, a global default, explicit
  per-book disablement, inheritance, anchor preservation, and page pixels.
  The 150% paragraph rule changed 57,060 KOReader page pixels while preserving
  the exact text XPointer.
  KOReader before/after: [off](screenshots/koreader-reusable-style-tweak-off.png) ·
  [on](screenshots/koreader-reusable-style-tweak-on.png). Reader light/dark
  pages: [light](screenshots/reader-reusable-style-tweak-reading-light.png) ·
  [dark](screenshots/reader-reusable-style-tweak-reading-dark.png).
- `readerstyletweak.lua:3668–3709`: book-specific CSS explicitly demonstrates
  hiding annoying content with `display:none !important`.
- `readertypeset.lua:352–355`, base `cre.cpp:1760–1777`: rebuild stylesheet and
  restore position.
- CRE `lvtinydom.cpp:19187–19200`, `lvstsheet.cpp:7504–7511`,
  `lvstyles.h:298–311` and `include/lvtinydom.h:1488–1505`: origin order and
  important declarations overriding author inline important rules.

This is a supported subset, not full CRE CSS compatibility. The ordinary
element hide/show path is a new implementation candidate and remains unverified.
Source tests, input workflows, real-file checks and screenshot receipts are
retained under the private `build/parity-review/style-tweak-evidence` folder.
Native compilation and
Kindle acceptance follow the integrated candidate; this slice makes no physical
display or release claim.


## Desktop verification

The exact corrected source passed **739 library + 14 package + 4 layout tests**;
60 opt-in cases were ignored. Fifteen focused cases cover origin/importance,
computed resets, property-effect assertions for 18 CSS presets, strict input
diagnostics/caps, live inheritance, failed layout/save rollback, real keyboard
input and lifecycle, profiles/defaults independence, import and backup restore.
A new exhaustive test checks all 95 preset-to-snapshot mappings. Six UI frames
were reviewed for the controls and editor.

Three unchanged owner editions—EPUB, AZW3 and MOBI—each changed visible text ink,
retained the same selected source quote, reopened the same passage, and restored
the byte-identical baseline frame after styles were disabled. These are focused
reading workflows, not a full-corpus/all-page raster comparison.

The original EPUB test found a missing metadata checkpoint after accepting a
prepared style layout. The normal position checkpoint now runs after the
successful store/frame commit, matching typography changes. All three original
workflows and the complete suite were rerun after that correction. Earlier
receipts remain separately identified as preceding the correction.

The subsequent default-style replay at `4649b6ca` passes all 48 cached original
reflow editions: 1,509 sections, 28,075 painted frames, 28,065 exact page anchors
and all 33,405 fragment destinations. All 26,592,055 tested non-whitespace source
characters map to layout, with original hashes unchanged. Every recorded spine
result matches the earlier `b8ab53a6` baseline. The same 134 undeclared private-use
glyphs, damaged-book recovery, missing-source-image placeholders and empty
sections remain documented limitations. This replay begins with an empty user
style store; the separate focused workflows above actually apply styles.

<img src="screenshots/style-preset.png" width="390" alt="A style preset with per-book choices and the live all-books default">
<img src="screenshots/style-css-editor.png" width="390" alt="The shared multiline keyboard editing supported book CSS">
<img src="screenshots/style-css-review-dark.png" width="390" alt="Reviewing CSS and matched elements before applying it in dark mode">
