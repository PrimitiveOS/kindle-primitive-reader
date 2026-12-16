# Word spacing percentages

This candidate implements the two independent values in the pinned KOReader
Word Spacing control. It replaces the lower Spacing panel's additive-pixel
presets with Small, Medium and Large and a two-field More editor.

![Word spacing presets and current pair](screenshots/word-spacing.png)

[Two-field picker with large controls in dark mode](screenshots/word-spacing-picker-dark.png)

| Preset | Scaling | Reduction: minimum remaining width |
| --- | --- | --- |
| Small | 75% | 50% |
| Medium | 95% | 75% |
| Large | 100% | 90% |

Scaling accepts whole percentages from 10 to 500; Reduction accepts 25 to 100.
Tap +/- changes the selected field by one; hold changes it by ten. A reduction
value of 100 prevents condensing. The default draft uses the explicitly saved
reflow default's pair, or Medium. Switching fields validates the current input;
neither switching, Default, sleep/wake nor Back applies a draft.

## Reference and rendering

The reference is local KOReader `9192014d8bd82a91dc1012473be0f238dedfdb54`
and CREngine `b32a88ffbbf505cf2ea5208c1a49002d70d3609f`.

| Pinned source | Relevant behavior |
| --- | --- |
| `defaults.lua:164–166` | Three exact percentage pairs. |
| `frontend/ui/data/creoptions.lua:457–496` | Separate scaling/reduction fields, bounds and steps. |
| `frontend/ui/widget/configdialog.lua:1171–1271` | Pair draft/current values and saved defaults. |
| `frontend/apps/reader/modules/readerfont.lua:245–250` | Update the pair and restore the reading position. |
| `frontend/document/credocument.lua:1306–1315` | Space scaling and minimum condensing are separate engine properties. |
| `crengine/include/textlang.h:36–164` | CRE's bounded CJK punctuation classes, including the distinction between opening and non-opening punctuation. |
| `crengine/src/lvtextfm.cpp:2632–2741, 4390–4465` | Opening brackets suppress their after-gap; other flexible punctuation suppresses its before-gap, while retaining the eligible opposite-side opportunity. |
| `crengine/src/lvtextfm.cpp:1460–1590, 1740–1750` | CRE ignores its bounded bidi/control ranges, collapses repeated ordinary spaces, and strips trailing ordinary spaces; NBSP is explicitly not collapsed. |
| `crengine/src/lvtextfm.cpp:2181–2235` | Scale measured spaces, preserve preformatted spaces and lock leading/dialogue gaps against condensing. |
| `crengine/src/lvtextfm.cpp:4887–4905,5311–5320` | Compute per-space reduction capacity and use it while fitting a line. |
| `crengine/src/lvfntman.cpp:1448–1469` | The FreeType path flags ordinary spaces and NBSP, while fixed-width Unicode spaces remain separate. |
| `crengine/src/lvtextfm.cpp:6022–6031` | Engine bounds agree with the UI. |

Reader scales each shaped ordinary space or NBSP using its selected font's
measured advance, including its existing letter and supported CSS word spacing. This follows the
reference's measurement order and keeps Reader's negative-tracking extension
within nonnegative gap bounds. It keeps the glyph outlines, source text, publication revisions and
anchor offsets. Permitted shrink enters the greedy line fitter, including its
saved normal/emergency break states. At line completion only the width actually
needed is spent; gaps outside the line's hanging suffix contribute no capacity.
The same effective gap is used by painting, carets, hit tests and selections.
Normal justification and optional word expansion follow this fitting step.
Intrinsic table measurements see the scaled natural width.

Parley retains floating-point geometry; CREngine uses integer pixel widths.
This implements the percentage and bounded-fit behavior rather than asserting
pixel identity between different shaping engines. Reader now has a bounded
post-break source-node word-collision pass for stable-source reflow. It splits
adjacent visual words at distinct DOM text-node boundaries, including when the
nodes meet without whitespace, and compares their complete ink masks across
Parley run boundaries. It corrects both regular and italic font boundaries and
honors kerning, protected-space and inline-box exclusions,
and uses unused line width before alignment. When needed, it spends each eligible
line space's remaining configured shrink allowance, then up to one tenth more
with a one-pixel minimum per space, following CRE's correction budget. The gap
is stored in shared cluster geometry, and space reductions in per-line geometry,
so painting, carets, selection and hit testing move together. Canonical source
text-node ranges select the exact adjacent-node boundary; projected text is
excluded from this pass. A cluster that cannot be assigned wholly to one source
node is skipped. The mask uses CRE's integer minimum distance, vertical spread,
and 0x40 coverage threshold. Faux-bold masks now use the same signed
font-weight strength and outline expansion as the Reader glyph painter.
The script guard follows CRE's cursive-script trigger across the entire visual
word: a glyph from one of the pinned scripts anywhere in either adjoining word
suppresses correction at that boundary. CRE also locks a paragraph's
first-line dialogue marker when a space follows it. Reader resolves this
prefix in logical source order for both LTR and RTL, and excludes the locked
separator from the line's collision-correction shrink budget. Leading
indentation remains protected by the same CRE prefix-space rule. Synthetic
run-in title gaps retain their exact joined-text
range and are excluded from word-space condensing, word-space justification,
CJK justification and Reader's additive word-spacing override. Script-set,
mixed-word, dialogue-prefix, run-in-range and transformed-text regressions are
authored but not run.
Collision outlines also follow Reader's configured hinting engine, x/y pixel placement, and line-specific CJK glyph scale. Each word mask is built at most once per line. Lines with a repeated soft hyphen now participate: LTR mask positions include the synthetic leading glyph advance, while RTL keeps the duplicate at the trailing edge. One-to-one CSS text transforms now participate when transformed and source UTF-8 boundaries match; the mask uses the transformed text, while source-node ranges stay canonical. Transform paths that may remap pseudo or generated text are not admitted by this extension; existing unchanged-source behavior is retained. Other synthesis and line-edge cases remain open. Existing collision regressions, including a focused uppercase transformed-source-node regression, are authored but unrun; the pinned-runtime comparison remains open. Reader has a bounded CJK punctuation reduction path described below. Complete JLReq/CLReq pair
behavior and pinned-runtime parity remain open.
Publisher and user CSS can additionally supply inherited, nonnegative
`word-spacing` in supported physical or font-relative lengths, or `normal`.
The native horizontal reflow path combines that addition with the legacy
additive control, or applies the percentage control to the resulting space.
Unsupported negative and percentage declarations fall back to no CSS addition
rather than revealing an earlier declaration. CSS math and variable functions
are ignored, so an earlier supported literal may remain effective; strict user
CSS rejects all of those unsupported values. Pseudo-element, fixed, Blitz and vertical renderers are
outside this bounded path. Pinned CRE's stylesheet parser does not implement
CSS `word-spacing`, so this is a CSS compatibility extension and not a claim
of pixel parity. Reader's separate raw-whitespace work covers a bounded set of
preformatted EPUB content; see [preformatted whitespace](preformatted-whitespace.md).
This CSS addition has not yet been behaviorally tested.

## Japanese punctuation fitting

Japanese, Simplified Chinese, Traditional Chinese, and Korean language runs use
bounded punctuation classes for opening/closing brackets, ambiguous quotes,
dividing marks, middle marks, full stops, commas, and fullwidth spaces. For
pair context only, Unicode opening/closing punctuation maps to the matching
bracket class and other non-CJK punctuation maps to the comma class; ASCII
punctuation is still not a width-adjustment target. The
classified characters now follow CRE's `getCJKCharType` ranges: CJK punctuation,
the specified fullwidth forms, and curly opening/closing quotes. ASCII punctuation
and other unlisted marks do not enter the CJK adjustment path. This includes
the directional prime quotation marks U+301D–U+301F as opening/closing brackets.
Curly quotes use opening/closing bracket context; fullwidth straight quote and
apostrophe marks remain ambiguous. Opening brackets are paired with the preceding non-space
character; other marks use the following non-space character. Japanese and
Chinese language tags select their own pair-width tables, while Korean uses the
bounded default CJK table. Explicit `zh-Hant` selects Traditional Chinese;
explicit `zh-Hans` takes priority over a TW/HK/MO region, and those regions
select Traditional Chinese only when no script is explicit. Literary Chinese
(`lzh`) uses the Traditional Chinese table regardless of subtags, as CRE does;
other and untagged language runs use the Simplified Chinese table for embedded
CJK text.
Table entries can retain full width, allow a 50% or 75% minimum width, or defer
their reduction budget. Reader preserves the sign of CRE's table values:
positive targets narrow the punctuation glyph before fitting, while negative
targets remain optional. For line admission, ordinary-space capacity is
available immediately; optional CJK capacity stays in CRE's separate pool until
a later CJK candidate needs width, and that pool must cover CRE's edge-then-inline
width estimate for the candidate. After a line is selected, CRE applies a
Japanese terminal flexible glyph's full line-end minimum first when the line
overflows, then proportionally distributes the remaining reduction across
eligible spaces and optional punctuation using CRE's whole-pixel running
remainder. Fit overflow also uses the integer available width when CRE pixel
advances are enabled. Other schemes use the same integer distribution in CRE
pixel-advance mode, without that terminal exception.

For a selected CJK punctuation reduction, Reader contracts the glyph outline
horizontally and reduces its after-side advance by the same amount. This lets a
terminal punctuation glyph use its own width reduction to fit, while ordinary
trailing spacing remains unavailable if no following content can use it.
Canonical source bytes remain unchanged and preformatted ranges are excluded.
Deferred CJK punctuation capacity stays pending across non-CJK text. When a CJK
glyph overflows, the fitter admits it only if the pending pool covers the
candidate's CRE edge-then-inline width estimate, then releases only the amount
needed and leaves the rest available for a later CJK glyph. This follows the
inter-character spacing model in [JLReq §3.8](https://www.w3.org/TR/jlreq/) and
the punctuation adjustment model in
[CLReq §6.3.2.1](https://www.w3.org/TR/clreq/#punctuation-adjustment-space).

Pair-context scans follow CRE's character flags more narrowly than Unicode
whitespace classification: repeated and trailing ordinary U+0020 spaces are
skipped when they would be collapsed, along with CRE's ignored bidi/control
ranges. The first ordinary space remains context, as do NBSP, ideographic
space, soft hyphen, and word joiner. Preformatted spaces are never treated as
collapsed by this scan. This matches source-side context classification. The
separate line-start and line-end lookups are handled below; exact table and
runtime parity remain open.

Pair context also follows CRE's CJK flag before Unicode punctuation category:
a CJK code point outside CRE's flexible-width target set is `Other`, even when
Unicode labels it an opening/closing mark. Reader now applies that rule to
unrecognized CJK punctuation, including vertical presentation forms. The
computer-simulator `cjk_width_tests` group passes 21 tests with 2 corpus cases ignored, including non-target
punctuation context and language-specific table cases. Original-book and
pinned-runtime comparisons remain open.

Justification candidates use the same `lStr_isCJK` membership ranges as CRE.
U+FE10–U+FE1F vertical forms and U+FE50–U+FE6F small forms do not create their
own inter-character opportunities; U+FE30–U+FE4F remains CJK, and curly quotes
are included only when CRE's four-fifths-em shaping check succeeds. The CJK candidate-range and shaped-quote cases pass in `cjk_width_tests`; broader original-book rendering remains open.

CREEngine itself uses bounded approximations of JLReq/CLReq rather than
implementing every standards-defined character pair; that limitation is explicit
in the pinned `textlang.cpp` table comments. Reader's parity target is CRE's
three bounded tables and fitting behavior, not the full typography standards.
Remaining work is exact parity for CRE's contextual and line-edge lookups,
table-specific line admission, contour behavior and mixed-language cases.
Punctuation shrink targets follow CREEngine's exact `getCJKCharType` ranges; unrecognized
halfwidth and vertical presentation punctuation is not shrunk. Reader adds inter-character
opportunities around horizontal CJK glyphs in all language
runs. Its punctuation-width tables use Japanese, Simplified or Traditional
Chinese, and Korean-specific behavior where available; Literary Chinese uses
CRE's Traditional Chinese table, and other and untagged runs use its Simplified
Chinese default. At a legal mixed-script line boundary, a
gap may follow the last grapheme of a preceding non-CJK word or a CJK glyph
before following text. Gaps attach to complete shaped clusters and are omitted
after opening brackets, before flexible non-opening punctuation, across
whitespace, and after the final visible glyph. CRE-classified curly CJK quotes
outside the core CJK Unicode blocks follow the same pair rules only when the
paragraph contains CJK text and the selected font's shaped advance is at least
80% of its em. The measured source ranges drive both punctuation shrink and
inter-character justification; narrow forms remain Unicode opening/closing
context but do not themselves receive CJK shrink or justification. CRE's
kerning switch gates all flexible CJK punctuation width reductions and the
associated before/after gap restrictions. With kerning off, wide measured
quotes remain CJK glyphs, while flexible punctuation does not shrink or suppress
ordinary spacing opportunities. Japanese combining dakuten and ideographic
variation selectors stay attached to their base glyph.
Preformatted and vertical runs and their adjacent boundaries are excluded.
The computer-simulator `cjk_width_tests` group passes 21 tests with 2 corpus cases ignored, covering bounded tables, source classification, language ranges, signed width modes, pair context, line-edge limit recomputation, inter-character opportunities, attached marks and mixed-script layouts. Original-publication, corpus and pinned-runtime comparisons remain open.

## Persistence and apply

`percent_word_spacing` is an optional, strictly validated pair. A missing field
keeps the legacy `word_spacing` additive-pixel value and applies CRE's default
50% condensing budget to eligible spaces only when a line needs it. It does not
inherit a newly saved percentage default. Explicit 100%/100% disables both
scaling and condensing. None is omitted when serializing. The old pixel value
remains stored when a percentage pair is selected, but it is inactive in
percentage mode.

The application explicitly chooses Medium for an unseen book without an
existing reflow template. `Settings::default` and legacy deserialization remain
unchanged. Resetting to absent document defaults uses that same explicit
application policy. Saving current defaults or a profile captures the actual
mode; typed v2 backups validate and retain it.

Both fields apply together. Reader checks the active edition and actual file
identity, builds an anchored candidate without mutating the current page, checks
the source again, and atomically saves the new preference/position. Only then
does it replace the page. A failed layout or save keeps the frame, location,
other preferences and both draft fields. Presets use the same transaction.

## Verification status

Authored source includes percentage bounds/schema, natural-width scaling,
100%/100% raster identity, conditional shrink/minimum limits, NBSP/preformatted
locks, multiline word/link hits and copy, real two-field keyboard input,
steps/default/cancel/lifecycle, stale/replaced editions, layout/save rollback,
legacy/profile/default/backup round trips, and eight desktop capture targets.
An opt-in workflow uses original EPUB, AZW3 or MOBI files and preserves their
bytes while checking anchors, selections and reopening.

The exact-source `3d60149` desktop checkpoint passed:

| Check | Result |
| --- | --- |
| Mac native reflow suites | 850 library, 14 package and 4 layout tests passed; 64 opt-in cases excluded. |
| [GitHub CI](https://github.com/PrimitiveOS/kindle-primitive-reader/actions/runs/45014514352) | Passed at the same source. |
| Focused workflows | All 15 new ordinary cases passed, including 100%/100% raster identity on the authored publication, actual two-field keyboard input, conditional condensing and atomic failure behavior. |
| Original files | Authorized EPUB, AZW3 and MOBI each passed five percentage pairs, canonical selections, saved mode and reopening, with file SHA unchanged. This checks a text-bearing chapter of each original, not every original page. |
| Desktop UI | Eight raw compact/large light/dark frames generated and visually inspected; 12/12 preset labels, 12/12 numeric field/default labels and all four complete help blocks recognized independently. All four minus glyphs passed pixel-bound checks. |

The screenshots use an authored fixture. Detailed source/binary hashes, private
original-file results, logs and OCR crops are retained in
`build/parity-review/word-spacing-evidence`. Combined-candidate integration,
native Kindle and physical e-ink acceptance remain separate gates; no release
or Store acceptance is implied by this checkpoint.

**Legacy saved-pixel workflow (2026-12-16; computer simulator):** the legacy
`word_spacing` value remains active when an older book has no
`percent_word_spacing` pair. A focused regression checks that `alpha beta`
keeps both words on one natural line, that a stored +3 px value moves `beta`
exactly 3 px, and that an explicit percentage pair makes the legacy value
inactive. The previous ignored probe used a 200 px viewport, where `beta`
wrapped to another line and its local x coordinate reset; that failure was a
test setup error, not a renderer bug. The corrected test captures the
[legacy pixel result](screenshots/word-spacing-legacy-additive.png) and
[percentage-mode result](screenshots/word-spacing-percentage-mode.png).
`word_spacing_cases` passes 14/14 (3 retired CRE pixel-geometry tests remain
ignored), and `app::word_spacing::tests` passes 6/6 (the owner-supplied original
file workflow remains opt-in). The app-level saved-settings test needs an
expanded test-thread stack; CI already sets `RUST_MIN_STACK=67108864`.
This closes legacy additive persistence and mode precedence only; broad CJK,
contour, source-collision, corpus, and pinned-runtime cases remain open.

**CJK width and justification workflow (2026-12-16; computer simulator):** the
Kindle-feature `cjk_width_tests` filter passes 21 tests with 2 corpus cases ignored, including the live width
control, source-mapped reflow, punctuation classes and context, line-edge
limit recomputation, attached marks, mixed-script justification and quarter-em
gaps. Two opt-in original-publication/corpus tests remain excluded. Reviewed
frames: [normal width](screenshots/cjk-width-normal-2026-12-16.png) and
[150% width](screenshots/cjk-width-150-percent-2026-12-16.png). This verifies
the bounded Reader implementation on the authored CJK fixture; original-book
and pinned-runtime parity remain open.

## Whole-pixel space scaling

Reader scales a font space the way CREngine does: the natural width rounds to
whole pixels and the scaled width truncates (`floor(round(space) * percent / 100)`,
`vendor/parley/src/layout/word_spacing.rs`). On the pinned KOReader runtime,
`scripts/koreader-word-spacing-check.lua` measures a 10-word line at 42 px and
finds each space changes by exactly -1 px at 95% and -3 px at 75%. The Rust test
`space_deltas_match_the_koreader_oracle_at_42_px` pins the same widths.

Reader applies percentage spacing before its first line-fit and first-line-measure
passes, matching CRE's ordering of space scaling and word admission. Preformatted
spaces remain protected. The Parley preserved-space/preformatted helper regression
also passes: a saved contour gap can contract by only the one pixel needed to fit the
next word, while preformatted gaps remain protected; that isolated helper test does
not establish the production float path.

This ordering is confirmed in the pinned CRE source: it adjusts measured space widths
before line fitting, then derives each eligible space's shrink capacity from that
effective width ([measurement](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvtextfm.cpp#L2179-L2205), [shrink budget](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvtextfm.cpp#L4887-L4900), [line fit](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/lvtextfm.cpp#L5309-L5320)).

The real publisher-height float EPUB opens in the Mac simulator with its nonzero
default paragraph indent. At 1264 px width, 95% keeps fully justified line positions
stable except for the ragged paragraph-final line; start-aligned gaps reflect the
scaling. At 930 px width, `stkr` moves from below the 300×200 px float into its right
contour at 95%. Stable 220×120 px and 360×280 px variants keep words outside the
float and resume at the leading edge below it at both 100% and 95%. Reviewed frames:
[300×200 at 100%](screenshots/word-spacing-float-930-100.png),
[300×200 at 95%](screenshots/word-spacing-float-930-95.png),
[220×120 at 100%](screenshots/word-spacing-float-220x120-100.png),
[220×120 at 95%](screenshots/word-spacing-float-220x120-95.png),
[360×280 at 100%](screenshots/word-spacing-float-360x280-100.png), and
[360×280 at 95%](screenshots/word-spacing-float-360x280-95.png).

A production `pre-wrap` EPUB variant keeps every measured word at the same page and
coordinates at 100% and 95%; its [capture](screenshots/word-spacing-float-preformatted-95.png)
shows that block beginning below the float. This verifies the space lock through
Reader's EPUB layout, not preformatted text flowing beside the float. Prefix and
preformatted helper regressions also pass. The focused `word_spacing_cases` group
passes 17 tests with one retired CRE pixel-geometry test ignored. A live pinned-runtime
comparison and representative-publication corpus runs remain open because the local
KOReader checkout's `koreader-base` submodule is not initialized.

CRE checks whether a separator fits using the capacity from earlier spaces before it
adds that separator's own shrink allowance. Reader now follows the same order: an
overflowing separator cannot spend its own allowance to admit the following word.
The regression `overflowing_separator_cannot_spend_its_own_shrink_capacity_on_the_next_word`
captures this boundary even when the glyph-fit tolerance is set to 1.25 px; it passes as part of the Parley `soft_hyphen` integration target (25/25). The assertion checks that the trailing separator hangs and the next word starts on the following line. Separator admission uses the exact integer-width comparison because the tolerance is only for fractional glyph advances.

`scripts/koreader-word-spacing-lines-check.lua`
shows the plain behavior in drawn pixels (`tests/fixtures/word-spacing-wrapped.epub`).
See the F-9 row in `docs/koreader-gap-register.md`.

Ordinary reflow uses CRE's whole-pixel glyph advances for both line admission and
positioned glyphs. This keeps the advances used for fitting, painting, carets,
hit testing and selection aligned. It replaces the earlier 0.03-em tolerance,
so the 14-word boundary is decided by rounded glyph metrics instead of a
font-size allowance. The mode is used during natural, percentage-spaced and
first-line passes; exact breaks, preformatted runs and explicit `nowrap`,
`word-break: break-all` and `line-break: anywhere` styles keep their existing
rules. End-of-line condensing uses the same integer fit advance, including
glyph-rounded hanging whitespace, then applies the selected per-cluster
reductions to the painted gaps. The Reader regression uses zero paragraph indent
and 96 DPI to isolate the 1156 px boundary: 14 words fit on the first line at
both 100/100 and 95/75, those shared words stay aligned, and the last word moves
left by more than 5 px. The [100/100 frame](screenshots/word-spacing-24-word-100.png)
and [95/75 frame](screenshots/word-spacing-24-word-95.png) are captured from the
computer simulator. A second regression keeps positioned glyph advances within
half a pixel of the column in left-aligned and justified prose; this measures
advance bounds, not raster ink. Float-contour behavior, fractional condensing
cases and the pinned-runtime corpus comparison remain open.

Float handling is line-scoped: Reader reads the first break's actual inline bounds
and only grants saved-space condensing to soft-wrap lines whose available interval
is narrowed by the float. Lines in the same paragraph after the float ends use the
ordinary full-width fit. A regression covers left, right and unconstrained line
bounds; seed-21/seed-33 behavior and pinned-runtime comparisons remain open.


## CJK punctuation at line edges

CRE selects opening-bracket adjustment from the previous character and other punctuation adjustment from the next character. At a physical line edge, those lookups use Start-of-line or End-of-line instead of paragraph-wide context. Reader carries both paragraph and edge limits per shaped candidate, selects Start-of-line context for a leading opening bracket and End-of-line context for terminal punctuation, and preserves each context's signed immediate/optional mode. If a terminal CJK glyph overflows, line fitting retries that candidate with its End-of-line target; the temporary budget applies only to that glyph and cannot pull later text onto the line. During final fitting, an overflowing Japanese line applies the terminal flexible glyph's full End-of-line minimum before reducing other candidates. Edge-limit recomputation and signed-mode checks pass in `cjk_width_tests`; the Japanese terminal-bracket admission case now passes through the shaped line-break path, verifying that the bracket fits at 50% width and does not lend width to the following glyph. The focused Parley integration verifies deferred-pool admission (Latin non-borrowing, sufficient-pool release after intervening Latin, and saved-wrap precedence; 3/3). Proportional multi-candidate integration, broader JLReq/CLReq pairs, and pinned-runtime parity remain open.


## Deferred CJK punctuation width

CRE keeps optional width reductions from flexible CJK punctuation in a separate `cjkReduceWidth` pool. It spends that pool when a following CJK character would overflow; ordinary Latin text does not consume it. Reader now carries CRE-classified CJK membership per shaped cluster, keeps the deferred budget pending across non-CJK atoms, and releases it when CJK content needs the width. The focused Parley `deferred_punctuation` filter passes 3/3: Latin does not borrow, a CJK candidate spends a sufficient pool after an intervening Latin atom, and a saved space wrap takes precedence. The fixture asserts the pending pool covers the candidate-width estimate. Other CJK line-admission and contour behavior remain open.

CRE does not borrow that pool or trial a line-end punctuation width when a
normal wrap is already available directly before the overflowing CJK character
(`lastNormalWrap < i - 1`). Reader now leaves deferred punctuation capacity
pending and skips the temporary line-end width trial at that boundary, allowing
the existing wrap to take precedence. The Parley deferred-punctuation harness
passes 3/3, including saved-space-wrap precedence. The Kindle-feature Mac
simulator `layout_probe` target passes 7/7, including a Reader-level EPUB
regression for Japanese terminal `」`. The unspaced strict-mode control applies
50% End-of-line shrink; the saved-space control uses `line-break:anywhere` to
make the boundary before `」` legal and verifies natural-width placement; a hard
break supplies the geometry control. Reviewed frames: [terminal shrink](screenshots/japanese-terminal-shrink.png), [saved-space wrap](screenshots/japanese-saved-space-wrap.png), and [hard break](screenshots/japanese-hard-break.png). Exact contextual lookup, contour cases and pinned-runtime comparison remain open.


## CJK and non-CJK-script boundaries

Pinned CRE adds one quarter of the CJK glyph's font size where a non-flexible CJK
character meets non-CJK text. The gap is added only when the other side is
not whitespace, punctuation, or an inline object, and kerning is enabled
(`lvtextfm.cpp:4484-4518, 5130-5160`). Reader now assigns these gaps to the
adjacent CJK shaped cluster, independently of paragraph justification. The gaps
participate in line fitting and painting, retain original source offsets, and are
suppressed at protected preformatted/vertical boundaries and inline-object edges
(`src/parley_layout/cjk_width.rs`, `src/parley_layout.rs`,
`vendor/parley/src/builder.rs`).

The quarter-em amount follows CRE's integer font-size calculation. Focused
regressions cover both boundary directions, the integer amount, punctuation,
protected source ranges and inline objects; they are authored but have not been
run. Pinned-runtime visual and pagination comparison remains open.
