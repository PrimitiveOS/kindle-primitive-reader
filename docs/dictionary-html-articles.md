# HTML dictionary articles

StarDict HTML definitions show numbered senses, bullets, and indented examples
and translations. An example nested inside a sense uses a deeper indent. Decimal
lists can set a starting number or override an individual item's number. HTML
`<ol type>` supports decimal, lower/upper alphabetic and lower/upper Roman
markers; `<ul type>` supports disc, circle and square bullets. An individual
`<li type>` can override its parent's marker for that item without changing the
list's following marker style. Alphabetic labels roll over (`z`, `aa`); Roman
labels use conventional values through 3999 and decimal labels outside that
range. Reader
wraps long entries within the existing dictionary popup. The popup's base geometry
follows KOReader's dictionary stylesheet: 1.3 line-height, 1.7em list padding,
1em blockquote/definition indentation, and the user's justification choice.
CSS `list-style-type` and the marker portion of the `list-style` shorthand
follow the selector cascade and inline `!important` precedence. They support
decimal, decimal-leading-zero, lower/upper alpha or Latin, lower/upper Roman,
lower-greek, Armenian, Georgian, disc, circle, square and `none`; per-item
styles override the parent list, and `none` hides the marker while preserving
the list indentation. `list-style-position` supports inherited
`inside` and `outside` values from stylesheets, inline declarations and the
`list-style` shorthand. Inside markers occupy the first line's content gutter;
wrapped lines return to the item's content edge, including right-to-left rows.
Ordered CSS2 `decimal-leading-zero`, `lower-greek`, `armenian`, and `georgian`
markers use the same selector, shorthand, and per-item cascade. Greek markers use
the 24 lowercase letters for values 1–24; other values fall back to decimal
because CSS2.1 does not define alphabetic overflow behavior. Armenian uses its
traditional uppercase additive sequence for values 1–9,999, and Georgian uses its
traditional additive sequence for values 1–19,999; values outside those ranges
fall back to decimal. CSS `list-style-image` loads bounded local images from the dictionary's sibling `res/` folder through inherited, selector, inline and shorthand declarations; an available marker image replaces the text marker, while a missing or rejected image falls back to `list-style-type`. `none` clears an inherited marker image. Marker images share the same byte and pixel budgets as article images and do not enter the article as separate rows. External URLs, traversal and symlink escapes are rejected ([CSS 2.1 list styles](https://www.w3.org/TR/CSS2/generate.html#lists), [predefined counter styles](https://www.w3.org/TR/css-counter-styles-3/#simple-predefined-counter-styles)). KOReader's HTML dictionary popup lays
out definitions through its HTML widget with the dictionary stylesheet
([pinned handler](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/dictquicklookup.lua#L1142-L1208)).

Reader retains a block's language and writing direction. Explicit direction
applies to every wrapped line. With automatic direction, Reader checks the
paragraph's text. Declared language also supplies a direction for otherwise
neutral text when no direction is set. The shared Primitive UI renderer supplies
the definition font and its available script fallbacks.

Find and long-press lookup use the same definition text as before. Bullets and
numbers sit in the margin so they do not enter search results. Going back from a
nested lookup restores the result, its position, and any active Find highlight.
Reader extracts the supported formatting locally from the article text and drops
the formatting metadata if its bounds are exceeded. Local `<img>` references in
StarDict HTML now load from the dictionary's sibling `res/` folder and appear as
bounded grayscale thumbnail rows in the popup. Absolute paths, URLs, traversal,
symlink escapes, oversized files, and images beyond the lookup's byte/pixel
budgets are skipped. Tap a thumbnail to open a larger aspect-preserving preview;
tap Done or press either page key to return to the definition. The canonical
searchable definition remains unchanged.

Reader reads a same-basename `.css` file beside the dictionary `.ifo`, bounded
to 64 KiB, and local stylesheets referenced by HTML `<link rel="stylesheet">`
tags. Linked files must be relative `.css` paths inside the dictionary folder;
URLs, traversal, absolute paths, and symlinks are rejected. At most eight linked
files are considered, each is bounded to 64 KiB, and all stylesheets for one
definition share a 256 KiB read budget. Its safe layout subset accepts universal and
element selectors, class and ID selectors, compound selectors, and
descendant/direct-child combinators. It resolves specificity, source order,
inline declarations and `!important` without evaluating scripts or fetching
linked resources. Logical `start` and `end` alignment follows the paragraph's
detected or declared text direction, including RTL language runs.
`text-align-last` and the legacy `-epub-text-align-last` property support
`auto`, physical and logical alignment, justification, and CREngine's
`-cr-left/right/center/justify/start/end-if-not-first` values through inherited
stylesheet and inline cascades. CSS-wide `inherit`, `unset`, and `initial`
values are handled. The chosen value applies only to the final wrapped row;
`auto` follows the paragraph alignment and starts the last row when the
paragraph is justified. Focused Mac-simulator parser/cascade/layout tests pass
3/3; see [`dictionary-text-align-last.png`](screenshots/dictionary-text-align-last.png).
Pinned-KOReader visual comparison remains open. CSS
`direction: ltr` and `direction: rtl` inherit through block elements and use the
same selector specificity, source order, inline declaration and `!important`
rules. CSS direction overrides HTML `dir` presentational hints. `text-indent`
accepts bounded pixel, em and percentage values and affects only the first
visual line in its block; continuation rows and explicit line breaks use the
normal text edge. Block `margin-top/right/bottom/left` and all four edges of the
one-to-four-value `margin` shorthand accept bounded signed pixel, em and
percentage values from local stylesheets and inline styles. Negative margins can
pull a definition block toward adjacent content while remaining capped to four
line heights. Physical left/right margins are mapped correctly for RTL blocks.
The spacing follows the CSS selector and `!important` cascade, counts toward
definition pagination, and leaves added whitespace outside dictionary word hit
targets. Adjoining vertical margins between styled blocks collapse with CSS sign
rules: the larger positive margin wins, the more negative margin wins when both
are negative, and opposite signs add. The resulting spacing is applied before
pagination rather than adding both gaps.
Reader also treats the block-fix elements used by KOReader's dictionary HTML
renderer as block containers. This includes semantic containers such as
`figure`, `figcaption`, `details`, `summary`, `nav`, and `search`, along with
legacy and form/media containers such as `listing`, `multicol`, `textarea`,
`video`, and `xmp`. Their contents receive line boundaries, and supported
block margins and indentation apply to their own text runs.
Block and inline `text-decoration` supports `none`, underline,
overline, and line-through using the same selector and inline cascade. Semantic
`u`, `ins`, `s`, `del`, and `strike` tags are honored, and inline ranges follow
the normalized visible text while preserving search and hit-test offsets.
Decorations are painted over the measured text runs. Block `font-size` supports bounded pixel, em, rem and percentage
sizes plus standard size keywords, inherited through nested elements and resolved
with stylesheet specificity, inline declarations and `!important`. Text reflows
at its computed size, and row heights follow the scaled font so scrolling,
selection hit targets and link taps use the visible line geometry. Block
and inline `font-size` values are preserved as visible-text spans after HTML
normalization. Inline sizing participates in wrapping, visual-run placement,
row height, word boxes and selection/link hit geometry, including wrapped text
after a first-line indent. A smaller inline run can reclaim width across an
otherwise early base-size wrap. Semantic `<sup>` and `<sub>` use 70% of the
parent size and cumulative font-relative baseline shifts. CSS `vertical-align`
supports `baseline`, `super`, `sub`, `middle`, `top`, `bottom`,
`text-top`, and `text-bottom` through stylesheet selectors and inline
`!important` cascade. The added keywords align each run to the final wrapped
line or its parent text box using the renderer's glyph rectangles. Bounded signed
`px`, `em`, and percentage offsets use the element font size
and line height respectively; `rem` uses the default dictionary font. Bounded
`calc()` accepts `px`, `em`, `rem`, and percentage terms with CSS-required
whitespace around addition and subtraction. Multiplication and division are
limited to CSS-compatible number/length combinations; nested `calc()` and
parentheses are bounded by expression length, depth, and operation count.
Focused Mac-simulator parser, cascade, semantic `<sup>`/`<sub>`, and wrapped-line
geometry checks pass 10/10; see
[`dictionary-vertical-align.png`](screenshots/dictionary-vertical-align.png).
Pinned-KOReader comparison remains open.
Custom-property references are expanded for the supported declaration set
described below. Other CSS features remain bounded by the article renderer's
supported properties. Relative `%` and `em` sizes now accept bounded values up
to 600% and 6em before the rendered article scale is capped at 300%; `rem` and
`px` have unit-specific bounds. Simulator checks cover a 150% inline run, a
500% run clamped at the article limit, wrapping and row-height changes, and
scrolling through the popup body without painting into its footer. The 150%
run retains its article metadata during lookup. The broader CSS set still needs
pinned KOReader visual comparison.
`line-height` supports bounded `normal`, unitless multipliers, em, rem, pixel and
percentage values. Unitless multipliers inherit as multipliers; em and percentage
lengths resolve against the declaring element's computed font size. The resulting
line box is used for wrapping, scrolling and hit targets. These properties follow
selector specificity, source order, inline declarations and `!important`
precedence. Block `font-weight` inherits through the same cascade and accepts
`normal`, `bold`, `bolder`, `lighter`, and numeric weights from 100 through 900.
Because the Kindle renderer provides regular and bold faces, weights below 600 use
regular and weights of 600 or above use bold. Semantic `<b>`/`<strong>` tags and
inline weight overrides retain visible-text ranges; line fitting, placement,
selection hit boxes and drawing use the same selected faces. Italic `font-style`
supports inherited `normal`, `italic` and `oblique` values, semantic `<i>` and
`<em>` tags, and inline resets. Its ranges participate in line fitting,
placement, hit boxes and drawing through the matching italic face. Full
pinned-KOReader comparison remains open.
Dictionary CSS `text-transform` supports inherited `none`, `capitalize`,
`uppercase`, `lowercase`, and `full-width` values from stylesheets and inline declarations,
including `!important`. Unicode case expansions such as `ß` to `SS` remap the
article's links, image anchors, and style offsets before visible-text
normalization. `capitalize` uses Reader's shared Unicode word-range logic, and
scalar casing uses the article's inherited or element-level language tag
through ICU. Lowercase Greek capital sigma now uses Unicode's surrounding
cased/context-ignorable characters to choose final `ς` versus medial `σ`.
`full-width` is accepted as an inherited no-op, matching pinned CRE's current
implementation; it can override inherited case transforms without changing
source text or article offsets. The contextual rules for Greek final sigma,
Lithuanian lowercase and uppercase, and Turkish/Azerbaijani lowercase and
uppercase are covered by the Kindle-feature Mac simulator. The
`dictionary_html_` filter passes 20/20.
A Reader popup workflow also renders Turkish casing, taps its remapped
cross-reference, and opens the linked definition (1/1); see
[`dictionary-turkic-uppercase.png`](screenshots/dictionary-turkic-uppercase.png).
The implementation evaluates Lithuanian and Turkic contexts after hidden
content is removed and keeps following link ranges mapped to the visible
article. Broader language-corpus and pinned-CRE visual comparisons remain open.
Image `width` and `height` accept pixel or percentage values; HTML
width and height attributes supply the fallback, and displayed thumbnails preserve
aspect ratio inside their row. CSS text color supports all standard named
colors, short/long hex with alpha, legacy and modern `rgb()`/`rgba()` and
`hsl()`/`hsla()` functions, and `transparent`; alpha composites onto white
before grayscale conversion. It inherits through article blocks. Legacy font
color attributes are also honored. Inline color spans retain normalized
visible-text ranges for
search, selection and link hit testing. Preformatted HTML `<pre>` blocks preserve
repeated spaces and indentation. Local CSS `white-space: pre` and `pre-wrap`
can enable that behavior on other blocks; `normal` can reset it through the
existing selector/inline cascade. Tabs expand to eight-column stops, and the
Kindle layout wraps long preformatted lines to the viewport and lays empty
preformatted lines out as nonsearchable line-height spacer rows. The supported
subset does not implement horizontal `nowrap` scrolling or the full CSS
white-space model. Other CSS properties are ignored. Visual comparison with
KOReader remains open parity work.
Local dictionary CSS and inline declarations also support a bounded grayscale
subset of `background` and `background-color`; legacy `bgcolor` attributes are
recognized. Block backgrounds fill their paragraph row between its horizontal
insets. `padding` shorthand and physical top/right/bottom/left edges accept bounded
nonnegative pixel, em, and percentage values through stylesheet and inline
cascade, including `!important`. Padding on an outer container spans its nested
child blocks. Horizontal padding reduces the text measure and follows physical
sides in RTL paragraphs; vertical padding adds space to the first and last visual
rows, paints inside block backgrounds, and keeps adjoining margins from
collapsing through a padded edge. Source ranges follow text transformation and
whitespace normalization. Inline
backgrounds follow shaped visible text ranges, including normalized whitespace,
so search and selection offsets remain unchanged. Local image rows retain their
computed grayscale background. Block `border`, physical edge shorthands, and
the `border-width`, `border-style`, and `border-color` shorthand/side longhands
also cascade through stylesheet and inline `!important` declarations. They
support bounded grayscale solid, dotted, dashed, double, groove, ridge, inset,
and outset borders; relief styles use a two-tone grayscale approximation.
Container borders span nested paragraphs and are inset when nested. Block layout
retains otherwise-default child paragraphs covered by a padding or border scope,
so container ranges reach unstyled `<p>` content. The parser cascade and nested
Reader popup rendering pass 2/2 in the Kindle-feature Mac simulator; capture:
[nested block borders](screenshots/dictionary-nested-block-borders.png).
Pinned-KOReader visual comparison remains open. Border
widths accept nonnegative pixel and em values plus
thin/medium/thick. Colors accept all standard CSS named colors, `#rgb`,
`#rgba`, `#rrggbb`, `#rrggbbaa`, legacy and modern `rgb()`/`rgba()` and
`hsl()`/`hsla()` forms, and `transparent`; alpha is composited on white before
grayscale conversion. `currentColor` resolves from the computed text color. CSS
custom properties inherit from `:root`/`html` and matching ancestor declarations;
inline custom properties follow selector specificity and `!important`. Bounded
nested `var()` references and fallbacks resolve across the supported declaration
set: display, whitespace, text alignment, direction, list styles, colors and
backgrounds, font weight/style/size, text decoration/transform/indentation,
line height, vertical alignment, image dimensions, block margins/padding,
inline horizontal margins/padding, and block borders. This applies to stylesheet and inline
declarations, including `!important`; missing and cyclic references use valid
fallbacks or invalidate the declaration. Resolution is capped at 128 properties
and dynamic rules, 4 KiB per value, and 16 nested expansions. Inline element
borders and nonnegative padding follow the stylesheet/inline cascade and survive
visible-text normalization. Logical start/end edges follow each bidi run;
horizontal border widths, padding, and signed margins reserve space only at
the corresponding box boundaries when lines wrap; visual runs plus link/word hit
geometry include those insets. Justification spreads remaining line width after
box spacing.
Top/bottom borders and padding add to line geometry, including for nested inline
boxes, and matching inline background spans paint through their padding areas
before borders are drawn. The painter merges shaped word runs within each visual
line, keeping top/bottom strokes continuous through inter-word spaces. Start/end
edges follow their actual bidi boundary runs; `direction:auto` uses the paragraph's
resolved direction for line-width advances. A focused Mac-simulator regression
covers wrapped LTR and RTL spans, cascade precedence, edge reservation, vertical
extents, and pixel continuity; it passes 1/1. Capture:
`docs/screenshots/dictionary-inline-borders.png`. Background images, gradients,
other unsupported CSS properties, broader CSS box painting, and pinned-KOReader
visual comparison remain open. Padding and border source ranges retain their
offsets when a dictionary definition combines multiple HTML fields.

[KOReader HTML definition handling](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerdictionary.lua#L1041-L1084) · [KOReader list and example styling](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/dictquicklookup.lua#L1142-L1208)

The desktop test opens an authored bilingual dictionary from an EPUB selection.
It verifies two numbered senses, an indented Arabic translation that wraps,
Find, CSS-centered and inline-right-aligned paragraphs, expandable image
preview, a long press within that translation, and pixel-exact return to the
first lookup. Tests include
malformed nesting, oversized attribute values, inert script/style blocks, rejected
external resources, bounded `res/` image loading and grayscale image-row
background cascade, popup thumbnail layout, local
linked CSS while traversal and remote stylesheet references remain inert, and
bounded direction, color, font-size, line-height, font-weight, font-style,
white-space and inline-decoration inheritance/cascade with scaled row geometry.
The preformatted whitespace regressions cover repeated spaces, indentation,
blank-line spacer rows, tab expansion, CSS reset, and link offsets; they are
authored but unrun. Margin shorthand and inline
overrides retain one top/bottom spacing pair across explicit line breaks, and
blank margin areas are not word hit targets. Font-weight parser and popup
regressions are authored but remain unrun per the plan's deferred verification
phase. [Kindle-sized
desktop capture](screenshots/dictionary-structured-article.png) · [Expanded image
capture](screenshots/dictionary-structured-article-expanded.png) · [Image
preview](screenshots/dictionary-article-image-preview.png) · [Popup
tests](../src/app/dictionary_panel/tests.rs)

Inline font sizing and popup scrolling: [Initial view](screenshots/dictionary-inline-font-size.png) · [After scrolling](screenshots/dictionary-inline-font-size-scrolled.png). On 2026-12-15, the focused font-size simulator tests passed 2/2 and the full `dictionary_` filter passes 135 tests with one fixture-dependent test ignored. The layout keeps preformatted blank-line spacer rows aligned even when a zero-width prefix style shares the first text offset. Rem-based spacing resolves from the computed dictionary font, and links trim whitespace removed by HTML normalization so tap ranges match the visible headword text. This validates these bounded paths; complete CSS and pinned-KOReader visual parity remain open.

## Cross-references

Tap an underlined `bword://` reference or a plain, unqualified headword link to
look up its target in the dictionary that supplied the current definition.
Reader accepts case variants and indexed
synonyms through its exact lookup. Back restores the previous definition, its
scroll position and Find highlight. A missing target leaves the current
definition open. External links containing `://` remain plain text. Unqualified
headwords are treated literally, including percent characters. The added
unqualified-link behavior awaits integrated testing.
[KOReader reference handler](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerdictionary.lua#L863-L898)

An authored desktop workflow taps a reference that wraps across two lines,
distinguishes two dictionaries with the same display name, and verifies that
Back restores both the definition and the selected passage. [Cross-reference popup](screenshots/dictionary-cross-reference.png) · [Workflow test](../src/app/dictionary_panel/tests.rs)

Dictionary articles honor the HTML `hidden` attribute and cascaded stylesheet or inline `display:none`, including inherited state, selector ancestry, source order, specificity, and `!important`. Filtering occurs before whitespace normalization and Unicode casing, so hidden text and generated separators disappear while visible link and image offsets remain mapped. Parser coverage includes hidden images, nested links, and casing context; the Reader popup test confirms visible text and cross-reference navigation. The Kindle-feature Mac-simulator `dictionary_` filter passes 143 tests with 1 ignored. Capture: [`dictionary-hidden-content.png`](screenshots/dictionary-hidden-content.png). Pinned-KOReader comparison remains open.

Inline dictionary font-size spans retain their normalized source ranges through wrapping and RTL placement. The popup regression checks enlarged and reduced text, rows following a first-line indent, line height, visible cross-reference hit boxes, and opening the linked definition. A focused layout regression proves that a 50% run can reclaim words from the next base-size row while remaining within the line width. Capture: [`dictionary-inline-font-scales.png`](screenshots/dictionary-inline-font-scales.png).

Block padding from stylesheet and inline CSS follows the declaration cascade, narrows child text, and extends backgrounds through the padded box. A popup regression checks an outer container spanning LTR and RTL child paragraphs, physical edge insets, top/bottom padding placement, and the actual sampled grayscale pixel. Capture: [`dictionary-block-padding.png`](screenshots/dictionary-block-padding.png).
