# Reading style presets

Open **Settings › Appearance › Style tweaks** to apply a change to the open book or
set a default for other books. A book can override the default, and turning
off style tweaks preserves the saved choices.

**Tailor widths and text-indent for CJK** centers a whole-cell line width
and rounds the first-line indent to the same cell size. The cell size
tracks **CJK character width**. A 557px text area at 40px type uses 520px
at 100% and 550px at 125%. A 1.2em indent becomes 80px or 100px,
respectively. Reader preserves the source text and saved position as it
wraps. Float contours, inline illustrations, and columns narrower than
one cell retain their ordinary layout. Vertical text uses its own
layout path.
[Reader setting](screenshots/reader-style-grid-controls.png) ·
[Pinned style definition](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L527-L533) ·
[Native width calculation](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L8911-L8925)

**No indentation on following paragraphs** applies only to a paragraph
immediately following another paragraph in the same container. The first
paragraph and a paragraph after a heading keep their existing indentation.
[Pinned indentation controls](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L537-L565)

## Text size and line height

Publisher `font-size` keywords from `xx-small` through `xxx-large` have an
unverified implementation candidate using the pinned CREngine's 1/256
factors against the reader's default font size. They pass through the existing size cascade, including
supported pseudo-elements and Reader's font-size bounds. Previously supported
numeric values are unchanged. The relative keywords `smaller` and `larger`
now use CREngine's 80% and 125% of the parent size, respectively; this can
repaginate books that use them, while source anchors remain unchanged. This does not alter
source text or saved positions. [CREngine keyword factors](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L665-L716) · [CREngine default-font resolution](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L2557-L2559)

Publisher `font-size` values in `ex` and `ch` use half the parent font size,
as in the pinned CREngine approximation. The existing font-size bounds and
pseudo-element cascade apply; Reader's floating-point scaling can differ
from CREngine's fixed-point rounding. This candidate remains unverified.
[CREngine font-size inheritance](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L11059-L11066)

Publisher `font-size` in `rem` now uses the reader's default font rather than
the styled outer HTML element, matching pinned CREngine. Books with a styled
root and `rem` font sizes may repaginate; source anchors remain unchanged.
Other uses of `rem` retain their existing behavior. This candidate is unverified.
[CREngine rem resolution](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L2557-L2559)

**Normal line height** offers KOReader's 0.90–1.50 choices in 0.05 steps.
The choices are mutually exclusive and can be saved for one book or as a
default. They override only computed `line-height: normal`; an explicit
publisher numeric line height remains in force. The reading line-spacing
control still scales the chosen value. Reader may increase spacing in its
existing emergency fallback when font metrics would otherwise make a page
unreadable. Horizontal Parley layout supports this setting; vertical and
Blitz rendering remain outside this subset. Saved source anchors do not
change. This addition has not yet been built or behaviorally tested.
[Pinned KOReader choices](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L486-L505)

**Enforce steady line heights** provides a bounded subset of KOReader's
strut-confined setting. On ordinary horizontal paragraphs, simple directly
shifted text such as a subscript or superscript does not enlarge the existing
line box, while its real ink bounds remain available for painting and page
layout. Complex mixed-style atoms, deeper style subtrees, first-line styling,
initial letters, generated content, ruby and images retain ordinary sizing.
Tightly spaced text can overlap neighboring lines; the existing emergency
layout fallback remains in effect for unreadable page-height overlaps. This
is an opt-in presentation setting and does not alter source text or saved
anchors. Simulator, Kindle and KOReader comparisons have not yet been run.
[Pinned KOReader setting](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L466-L476)

**Document direction RTL** and **Document direction LTR** are mutually
exclusive overrides on the document body. They are intended for books with
missing or incorrect base direction, while supported block descendants with
explicit `dir` attributes and CSS can still establish their own direction. The horizontal
Parley reader uses the computed direction for paragraph shaping, supported
text-box geometry and native HTML table column ordering. Table direction is
projected onto the visual grid; automatic direction or ambiguous table
ownership retains the original grid. Nested native tables still use the
existing source-order fallback. Advanced inline bidi, vertical text and Blitz
rendering do not yet fully follow this CSS setting. Document text, revisions
and saved source anchors remain unchanged; the visual result has not yet
been tested. [Pinned KOReader controls](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L312-L340)

For ordinary horizontal paragraphs, Reader supplies virtual directional
isolates for inline HTML `dir` and `bdi`, and directional overrides for
`bdo`, following KOReader's control-character approach. The controls exist
only during bidi analysis: document text, selection offsets, copied text and
saved anchors never contain the synthetic characters. Nested hints and hard
line breaks use bounded, validated metadata; if ownership, nesting or limits
cannot be verified, Reader falls back to its previous shaping behavior.
Inline images, joined or boxed/generated text, CSS `unicode-bidi`, vertical
and Blitz layout are not covered. This implementation has not yet been built,
compared with KOReader or exercised in the simulator or on Kindle.

Four additional per-book and default choices use the supported native CSS
cascade:

- **Ignore publisher line heights** inherits line height across elements so
  the reading line-spacing setting has more influence.
- **Larger spacing between ruby lines** applies a line height of 2 to
  paragraphs and list items, including paragraphs without ruby so their
  spacing remains more consistent.
- **Reset main text font size** applies the root reading size to the body,
  paragraphs, list items, divisions and block quotations. It is mutually
  exclusive with **Ignore publisher font sizes**.
- **Smaller sub- and superscript** applies 50% font size and the matching
  subscript or superscript alignment.

The choices change presentation without rewriting the source document or its
saved anchors. They use Reader's existing CSS and layout subset; exact
KOReader typography, simulator behavior and Kindle appearance have not yet
been verified. [Pinned KOReader definitions](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L402-L483)

**Disable common ligatures** uses KOReader's non-important user rule, so a
supported explicit publisher declaration can override it. The `font-variant`
shorthand accepts compatible combinations of supported variant keywords, or
`normal` or `none` alone. The
`font-variant-ligatures` longhand and its WebKit alias also accept compatible
combinations of common, contextual, discretionary and historical ligature
choices and their `no-` forms; repeated or conflicting choices are rejected.
Horizontal text and ruby request corresponding OpenType features without
disabling required ligatures. Existing Fast and Good kerning policies remain
in force, including their disabled common and contextual features. Fonts
without the requested optional features use their ordinary glyphs.
Vertical and Blitz rendering are not covered by this implementation. The
source text and saved anchors are unchanged. This behavior has not yet been
built or tested. [Pinned KOReader tweak](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L364-L371)

Horizontal text and ruby accept CSS `font-variant-caps` and the corresponding
`font-variant` shorthand choices for small caps, all small caps, petite
caps, all petite caps, unicase and titling caps. Normal inheritance, cascade
and reset rules apply. Reader requests the matching OpenType features while
retaining the selected kerning and common-ligature policy. A font without the
requested feature uses its ordinary glyphs; Reader does not synthesize small
caps. List markers, vertical text and Blitz rendering remain outside
this subset. The original text, copying, selection and saved anchors are not
rewritten. This behavior has not yet been built or tested.
[Pinned CRE variant parsing](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L3957-L4015)

CSS `font-variant-numeric` can request lining or oldstyle figures,
proportional or tabular figures, slashed zero, ordinals, and diagonal or
stacked fractions. Compatible choices can be combined in this longhand;
conflicting or repeated choices are rejected. The
`font-variant` shorthand also accepts these numeric choices. Horizontal text
and ruby request the corresponding OpenType features while preserving caps,
kerning and ligature settings. Fast and Good kerning modes continue to disable
the `frac` feature, so diagonal fractions do not override those modes. Missing
font features are not synthesized. List markers, vertical text and Blitz remain
unsupported. Source text and saved anchors remain unchanged; this behavior
has not yet been built or tested. [Pinned CRE numeric variants](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L4005-L4015)

CSS `font-variant-east-asian` can request the JIS 1978, 1983 or 2004 glyph
forms, simplified or traditional forms, full or proportional widths, and ruby
glyphs. Compatible choices can be combined in this longhand; conflicting and
repeated choices are rejected. The `font-variant` shorthand
also accepts these choices. Horizontal text and ruby request the corresponding
OpenType features alongside existing caps, numeric, kerning and ligature
settings. Missing font features are not synthesized. JIS 1990, list markers, vertical
text and Blitz remain unsupported. Source text and saved anchors remain
unchanged; this behavior has not yet been built or tested. [Pinned CRE East Asian variants](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L4015-L4021)

CSS `font-variant-position` can request superscript or subscript glyphs, and
`font-variant-alternates` can request historical forms. The
`font-variant` shorthand also accepts these choices. Horizontal text and ruby
request the corresponding OpenType features alongside existing shaping
settings. Fonts without these features do not receive synthesized position or
historical glyphs. Other alternates, list markers, vertical text and Blitz remain
unsupported. This does not rewrite source text or saved anchors; behavior has
not yet been built or tested. [Pinned CRE variants](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L3988-L4004)

Horizontal `::first-letter`, `::first-line`, `::before` and `::after` styles
can set the supported font-variant properties, including shorthand and
inherited, initial or unset values. First-line descendants retain their own
explicitly declared variants. Generated text remains subject to the existing
content budgets and supported-layout fallbacks. This affects shaping only,
leaving source text and saved anchors unchanged. List markers, vertical layout
and Blitz remain outside this subset. This behavior has not yet been built or
tested.

Publisher and user CSS `font-optical-sizing: auto|none` controls automatic
variable-font optical sizing, with inheritance and standard resets. Like the
pinned CRE engine, Reader requests the `opsz` axis at the effective font size
in points only when render DPI is at least 100; `none` leaves the axis at the
font's default. Horizontal text, inline styled runs, ruby and text list markers
use this setting, while other font selection and variation axes are retained.
Horizontal first-letter, first-line and generated pseudo-elements may override
the setting, and first-line descendants retain their explicit overrides. Fonts
without an optical-size axis ignore the request. Vertical layout and Blitz
remain unsupported. The setting does not modify source text or saved anchors
and has not yet been built or tested.
[Pinned CRE optical sizing](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L2433-L2439)

The horizontal reader also accepts publisher and user CSS `letter-spacing`
on ordinary styled runs. It supports `normal`, signed CSS lengths, inheritance
and KOReader's percentage-of-declaring-font extension. The reader's own letter
spacing control adds its tracking to the computed CSS value. To keep malformed
or extreme styles bounded, the publisher contribution is limited to
−1–128 pixels and combined negative tracking to −1 pixel; non-finite values
fall back to zero. `::first-letter` and `::first-line` may specify their own
spacing, including inherited first-line descendants; generated before/after
content and deferred quotes can also declare spacing. Inherit, initial and
unset resets are supported for these pseudo styles, and absolute units follow
the reading DPI for both immediate and deferred content. Relative
pseudo-element lengths use Reader's existing pseudo font scale, which may
differ from KOReader's logical-font metrics. Text and source
anchors remain unchanged. Ruby annotations use the same computed spacing and
tracking as ordinary runs. Relative letter spacing declared directly on ruby
without an explicit ruby font size can differ from the fallback visual font
scale. Vertical text and Blitz rendering do not yet have equivalent support.
Precise Ruby letter-spacing interactions remain open for KOReader comparison.
[CRE inherited value](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L11524-L11526) · [CRE text layout](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L4568-L4574)

**Ignore publisher line-break restrictions** applies KOReader's non-important
`line-break: -cr-loose` rule. The horizontal reader implements a conservative
subset: Reader analyzes a temporary copy in which eligible non-breaking spaces
become spaces and non-breaking hyphens become ordinary hyphens. Validated
styled language and line-break ranges are projected into that copy; ICU's
resulting breaks after those characters are mapped back to source grapheme
boundaries, including supported punctuation contexts. Paragraphs over 512 KiB
or with over 4096 styled line-break ranges retain the earlier word-to-word
subset. Explicit
publisher line-break declarations can override the rule, and nowrap runs and
mandatory breaks retain their existing behavior. Generated text and vertical
or Blitz rendering remain unsupported. If a paragraph exceeds 4096 eligible
boundaries, Reader keeps its ordinary line rules. Characters, copying,
selections and saved positions remain unchanged. The visual result has not yet
been built or tested. [KOReader setting](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L354-L363) · [CRE character treatment](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/textlang.cpp#L799-L805)

The horizontal reader also suppresses ordinary soft wraps after certain
one-letter Polish, Czech, Slovak and Russian words, following a conservative
subset of KOReader's language-specific line rules. It applies when one
ordinary space separates the word from a following letter and their language
matches, without changing the text or source positions. Explicit anywhere and
break-all rules, preserved spaces and mandatory breaks retain precedence.
Transformed text, multi-space cases, other renderers and more than 4096
boundaries keep their ordinary line rules. Real-book behavior, simulation and
Kindle comparison remain unverified. [Pinned CRE rules](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/textlang.cpp#L552-L635)

**Sans-serif font for ruby** requests Noto Sans CJK SC, falling back to a
sans-serif family when unavailable, and applies regular weight. **Larger ruby
text size** sets ruby annotations to 50% of their parent size. Reader's native
base rules use CREngine's 42% annotation size and 1.6 line height for both the
annotation layout and `ruby_inline`; publisher `rt` rules still override these
defaults. The inline tweak disables annotation geometry while keeping
pronunciation text in paragraph flow, and its source revision maps saved
positions between both layouts. A pinned KOReader simulator run preserves the
same text XPointer and matches the compact inline annotation treatment; Reader's
light and night-page screenshots are recorded in `style-tweaks.md`. Reader's
font override and bold-text settings still apply. Complex ruby and Kindle
behavior remain unverified. [Pinned ruby defaults](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/cr3gui/data/html5.css#L240-L255) · [Pinned ruby tweaks](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L384-L416)

An annotation wider than its base may extend into the neighboring annotation
space when it fits inside the reading column. Reader avoids overlapping two
painted ruby annotations on the same line; when their centered positions
collide, it looks for the nearest free position whose center remains over its
own base. An annotation with no such position, one wider than the column, or
one without sufficient vertical clearance is omitted. This bounded layout does
not widen or reflow the base to fit the
annotation. Complex ruby arrangements remain outside the supported subset.
These changes have not yet been built or behaviorally tested.

Publisher and user CSS can set `ruby-position: over`, `under` or `alternate`
on the supported single-row horizontal ruby annotations. `alternate` starts
over the base, as in CRE. Reader reserves line space on both sides, checks
base clearance and annotation collisions, and skips an annotation when it
cannot be placed safely. Multiple annotation rows, more complex ruby markup,
vertical layout and Blitz remain outside this subset. Source text and saved
anchors are unchanged; this behavior has not yet been built or tested.
[Pinned CRE ruby ordering](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvrend.cpp#L2319-L2333)
[CREngine ruby boxing](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvtinydom.cpp#L8236-L8268)

**Allow hyphenation on all text** overrides publisher hyphenation restrictions
and excludes heading elements, using KOReader's selectors. Automatic
hyphenation still depends on the reading setting and an available language
dictionary or algorithm. **Left align all elements** and **Justify all
elements** apply their alignment across the document. These two choices are
exclusive with the existing paragraph-alignment choices; an explicit reading
alignment setting can still override publisher-style alignment. The original
document and saved anchors do not change. These additions have not yet been
built or behaviorally tested. [Pinned alignment choices](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L263-L295) · [Pinned hyphenation choice](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L347-L353)

Legacy EPUB CSS aliases `hyphenate`, `-epub-hyphens`, `-webkit-hyphens`,
`adobe-hyphenate` and `adobe-text-layout` share the inherited hyphenation
setting and its cascade and reset behavior. For Adobe layout values,
`optimizeSpeed` means none and `optimizeQuality` means automatic. In line with
the pinned CRE parser, `adobe-hyphenate: explicit` maps to automatic, although
CRE's source notes that manual hyphenation may be closer to Adobe's intended
meaning. The `-epub-text-decoration` alias uses the existing decoration
implementation. These aliases do not alter source text or saved anchors and
have not yet been built or tested. [Pinned CRE aliases](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L2855-L2887)

## Heading page breaks

Six independent **New page on H1** through **New page on H6** choices use
the corresponding KOReader rules. A chosen heading starts a page unless it
immediately follows a higher-level heading, in which case the rule avoids a
break between the two. The previous combined H1/H2 choice remains available
for existing settings. These are layout rules: source text, revisions and
saved anchors stay unchanged. Horizontal Parley pagination supports these
rules; other rendering modes and the interaction of multiple settings need
simulator and Kindle verification. [Pinned KOReader rules](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L130-L175)

## Spine item page breaks

**Avoid a page break between spine items** continues the next EPUB item's first
lines in unused space at the bottom of the previous page in standard horizontal
pagination. Each displayed segment retains its chapter source for selection,
links and saved locations. Turning forward continues from the borrowed offset;
turning back restores the shared page and then the original previous page.

The feature currently falls back to the ordinary chapter break in facing-page,
scroll, vertical-text, custom-page-flow and in-page-note layouts. App-level
Contents jumps, whole-book page-count/progress caches and the same-fixture
KOReader comparison remain open. The simulator frame captures are linked from
the [style-tweaks guide](style-tweaks.md#supported-presets).

## Widows and orphans

**Avoid widows and orphans** requests two lines at both ends of a paragraph.
**Avoid widows but allow orphans** requests two lines at the top of the next
page but allows one line at the bottom of the previous page. These choices
are mutually exclusive with the earlier **Protect widows and orphans**
setting. **Ignore publisher orphan and widow rules** is independent and can
be combined with either choice. Reader applies the selected defaults to each
chapter body when both options are active; KOReader uses a `DocFragment`
element for that role in its EPUB tree. The earlier Protect setting retains
its stronger all-element behavior when combined with the publisher override.

The choices affect pagination without changing document text or saved source
anchors. Horizontal Parley pagination supports the relevant line-keeping
rules; other rendering modes and actual Kindle appearance remain unverified.
[Pinned KOReader controls](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L199-L241)

## Paragraph spacing and browser defaults

Horizontal Parley layout recognizes inherited publisher and user CSS
`white-space` values `normal`, `nowrap`, `pre`, `pre-wrap`, `pre-line` and
`break-spaces`. The modes control wrapping of text and line breaks already
retained by Reader; `break-spaces` also permits wrapping at retained spaces and
tabs. Existing explicit ODT whitespace runs retain their established behavior.
This is a partial implementation: EPUB/XHTML whitespace previously collapsed
during source extraction cannot be restored, and retained explicit ODT spaces
are not recollapsed for `pre-line` or `normal`. Vertical and Blitz rendering
remain unsupported. Source text, copying and saved anchors do not change;
this addition has not yet been built or tested.
[Pinned CRE white-space values](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L2800-L2809)

In horizontal Parley text, publisher and user CSS can set `text-align-last`
or its EPUB alias to `auto`, `start`, `end`, `left`, `right`, `center` or
`justify`. The setting inherits and accepts standard initial, inherit and
unset resets. It affects the final line and lines ending in an explicit break;
the reader's explicit alignment setting takes precedence. Vertical layout and
Blitz do not yet support this property. Source text and saved anchors are
unchanged. This addition has not yet been built or behaviorally tested.
[Pinned CRE parser](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L3657-L3670)

Publisher and user CSS `text-transform` support `none`, `uppercase`,
`lowercase` and `capitalize` on ordinary horizontal paragraphs, including
inline styles and inherited resets. A uniformly styled, single-language
paragraph can use ICU's language-aware uppercase or lowercase mapping,
including contextual rules. Reader accepts that display copy only if every
UTF-8 scalar and grapheme boundary matches the original; otherwise it falls
back to the source text. It uses the book's language where available and ICU's
root language otherwise. Mixed-style and capitalization cases retain the
bounded ASCII, Latin-1, Latin Extended A/B and Cyrillic implementation, with
conservative fallbacks for combining marks and context-sensitive languages.
First-letter and first-line overrides use the bounded ASCII path and the
existing first-line measurement and replay. Generated before/after text and
its surrounding paragraph use that path only when their projected runs have
validated, unambiguous ownership; generated-content budgets still apply.
Other projected text, ruby, images, non-ASCII pseudo-element or generated
paragraphs, vertical layout and Blitz fall back to the original text. Search,
selection and hyphenation use the original text, and saved anchors are
unchanged. This bounded implementation has not yet been built or tested.
[Pinned CRE parser](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvstsheet.cpp#L3674-L3677)

**Spacing between paragraphs** contains three mutually exclusive choices.
Full and half spacing add 1em or 0.5em before a paragraph that directly
follows another paragraph. No spacing clears the two vertical margins
of paragraphs. Each choice can apply to the open book or become a default.
**Generic web browser paragraph style** starts with start-aligned paragraphs,
zero first-line indent, and 1em top and bottom margins. Explicit publisher
styles can override those defaults. The spacing choices can override them.
[Reader menu](screenshots/reader-paragraph-spacing-controls.png) ·
[Pinned paragraph styles](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L510-L596)

The native replay invokes each stock style callback and measures consecutive
line origins, the paragraph after a heading, and an authored 2em margin and
indent. The stock full and half choices add 40px and 20px at a 40px type size.
Browser style retains the authored 80px gap and indent. Reader tests measure
the same paragraph gaps directly between line boxes, then reopen a saved
per-book override at the original location. The geometry covers ordinary
horizontal Parley blocks. The vertical layout and the remaining publisher
box modes have separate comparisons.
[Stock replay](../scripts/koreader-paragraph-spacing-check.lua) ·
[Shared specimen](../tests/fixtures/reading-paragraph-spacing.xhtml)

Run the stock replay inside the pinned native runtime with absolute paths
to the XHTML specimen, an empty CRE cache directory, the Noto Sans Regular
fixture font, and an output directory. Run the two Reader checks with
`cargo test --locked --features kindle --lib reading_style_paragraph`.

| Mode | Reader | KOReader |
| --- | --- | --- |
| No spacing | [Page](screenshots/reader-paragraph-spacing-none.png) | [Page](screenshots/stock-paragraph-spacing-none.png) |
| Half spacing | [Page](screenshots/reader-paragraph-spacing-half.png) | [Page](screenshots/stock-paragraph-spacing-half.png) |
| Full spacing | [Page](screenshots/reader-paragraph-spacing-full.png) | [Page](screenshots/stock-paragraph-spacing-full.png) |
| Browser paragraph style | [Page](screenshots/reader-paragraph-spacing-web.png) | [Page](screenshots/stock-paragraph-spacing-web.png) |

## Monochrome

**Pure black and white** clears publisher background fills and uses black
for the supported borders, including fitted text boxes and table cells.
Reader's regular text ink, inline images, and annotations keep their
own paint behavior.
[Pinned black-and-white style](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/css_tweaks.lua#L836-L847)

## Simulator comparison

The pinned KOReader replay uses the real style callbacks and CRE renderer.
It measures the cell width, starting positions, source location, and line
endpoints at 100% and 125%. The color specimen checks the border and
background pixels before and after the preset. Reader tests use the same
specimens and exercise the saved menu choice, the reading anchor,
selection, and search. The Reader color test uses its Web EPUB render
mode so the specimen's fitted border is painted. Each engine retains its
own pagination and glyph rasterization.
[Stock replay](../scripts/koreader-reading-style-grid-check.lua) ·
[Reader layout tests](../src/parley_layout/style_presets_tests.rs)

| Mode | Reader | KOReader |
| --- | --- | --- |
| CJK grid at 100% | [Page](screenshots/reader-style-grid-100.png) | [Page](screenshots/stock-reading-cjk-grid-100-on.png) |
| CJK grid at 125% | [Page](screenshots/reader-style-grid-125.png) | [Page](screenshots/stock-reading-cjk-grid-125-on.png) |
| Publisher fills and borders | [Page](screenshots/reader-style-monochrome-off.png) | [Page](screenshots/stock-reading-monochrome-off.png) |
| Pure black and white | [Page](screenshots/reader-style-monochrome-on.png) | [Page](screenshots/stock-reading-monochrome-on.png) |
