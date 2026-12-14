# Binary Word reading candidate

This is a **behaviorally unverified** clean-room Rust candidate for a very
narrow subset of binary Word documents. The local Reader and Files working
trees route `.doc` files to the candidate; Reader has had a Mac build-only
check, while the Files handoff has not yet been built. Neither has been
released. It does not include or invoke
KOReader's Antiword implementation. No claim of Word 97–2003 support or format
parity should be made until routing, meaningful fixture and real-document
validation, simulator checks, device checks and distribution review are done.

The candidate reads an in-memory MS-CFB v3/v4 file under 32 MiB. It bounds FAT,
DIFAT, directory and mini-FAT traversal; rejects cycles, shared sectors,
nested storages, orphan directory entries, duplicate names and unsupported
root streams; and caps accumulated stream bytes. Only `WordDocument`, the
Word table streams, and the two standard summary-information streams are in
its root allowlist. This restriction can reject otherwise valid Word files.
There is no filesystem extraction, external access or macro execution. The
format checks are not a guarantee about the provenance of bytes in a malicious
file. Peak allocations and malformed-file behavior remain unverified.

The Word analysis currently attempts only the original, nonextended Word 97
FIB. It rejects templates, glossary documents, encryption, declared pictures,
auxiliary stories, fields and complex-property CLX records. The main text is
limited to 4 million UTF-16 code units, with at most 8,192 non-overlapping
pieces; compressed characters use the MS-DOC FcCompressed byte-to-Unicode
mapping and uncompressed pieces require valid UTF-16. Unsupported controls are
rejected instead of guessed. The new non-ASCII compressed path has not been
compared with real documents, KOReader or Kindle.

Before text can be converted, a restrictive visibility gate requires complete
character and paragraph FKP coverage, nonoverlapping property pages and text,
no piece properties, Normal, fixed Heading 1–9, and bounded custom paragraph
styles, plus strictly parsed Normal and empty default-character styles. Custom
style inheritance is capped at 64 links and admits only the paragraph and
character properties listed below; unsupported custom styles remain unusable
when a paragraph or another style depends on them. Unused unsupported styles
do not prevent reading. The
MS-DOC fixed-index style identifiers are invariant across localized Word style
names; the converter uses the validated `istd` slot to retain Heading 1–9
outline semantics and stable XHTML anchors. Levels 7–9 use valid `<h6>` markup
with a bounded Reader-specific level attribute, preserving their deeper
Contents hierarchy without inventing nonstandard HTML heading tags. Normal,
built-in headings and supported custom paragraph styles inherit bounded
paragraph alignment, explicit page-break-before, keep-together and keep-with-next
hints, indents and before/after spacing through paragraph-style bases; direct
paragraph properties override inherited properties. Custom styles based on a
heading retain its Contents outline level. The reader also
inherits bounded bold, italic, strike, single underline and script position
through those chains. Character toggle operands retain their style-inherit and
invert meanings, and direct character properties apply over the resolved
heading appearance. Character font size from 1 to 72 points is rendered as a percentage of
Reader's base size so the user's font scale remains active. Character styles
and other unsupported character properties remain outside the subset.
Direct
paragraph properties are limited to left/center/right/justified alignment,
bounded keep-together and keep-with-next pagination hints, left/right and
first-line indents, positive before/after spacing, 1–3× multiplier line
spacing, exact line spacing through 72 points, and minimum line spacing through
72 points. Minimum spacing uses the larger of the stored floor and each line's
natural font metrics, including fallback-font metrics.
Indent magnitudes and spacing are capped at 72 points. The explicit
page-break-before flag is retained. The parser rejects deletion,
nonuniform, aligned, or leader-bearing tab-stop changes, border and other
unsupported paragraph properties. It admits only the bounded
top-level table subset described below. Direct
character runs may contain only bounded,
nonoverlapping MS-DOC bold, italic and strike toggle properties, normal single
underline, and basic superscript/subscript; all other character
properties, including hidden or deleted text flags, remain rejected. The default character style at index 10
must be present in this initial candidate; an empty, inherited or otherwise
unsupported default character style is rejected. These restrictions intentionally reject normal formatted, revised,
hidden, linked, image-bearing or otherwise more complex Word documents. They
are not a substitute for the full Word visibility algorithm; the proof and all
edge cases still need independent review and behavioral verification.

Only after this gate does the candidate construct escaped XHTML, capped at 512
KiB and 32,000 layout elements for a single section. Generated paragraphs use
Reader's bounded `white-space:pre-wrap` layout so repeated, leading and trailing
spaces, tabs, blank paragraphs and manual line breaks are retained in the
visible reading text. Tabs use the default eight-space interval unless the
paragraph has a supported uniform custom interval, which maps Word twips to a
CSS length `tab-size`. Supported paragraph alignment, page-break-before,
keep-together/keep-with-next, indents, before/after spacing, multiplier and
bounded exact line spacing, and uniform custom tabs are retained in generated CSS. Other
unimplemented paragraph properties remain excluded by the visibility proof.
Original document bytes are never modified. The local `.doc` route has a
distinct original-file identity; future changes must preserve or explicitly
migrate any anchors when this strict subset expands. The new whitespace path
and malformed-input behavior remain unverified; this candidate has not been
packaged or released.

## Bounded paragraph layout continuation — 2026-12-03

The clean-room visibility proof now reads bounded `PapxInFkp` groups for the
current Normal and built-in heading subset and retains direct `sprmPJc80` / `sprmPJc`
alignment, `sprmPFPageBreakBefore`, `sprmPDxaLeft` / `sprmPDxaRight` /
`sprmPDxaLeft1` indentation and `sprmPDyaBefore` / `sprmPDyaAfter` spacing.
Indent magnitudes and before/after spacing are capped at 1,440 twips (72 points).
Generated paragraphs use point-valued CSS. Duplicate modifiers follow source
order; unsupported page-break controls and every unrecognized property remain
rejected. Regression cases cover alignment, spacing, hanging indents,
page-break operands, last-property-wins behavior, over-limit values and
inherited styles. The cases are authored but not run.

Primary references: [MS-CFB header](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-cfb/05060311-bfce-4b12-874d-71fd4ce63aea),
[MS-CFB mini FAT](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-cfb/c5d235f7-b73c-4ec5-bf8d-5c08306cd023),
[Word FIB](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/26fb6c06-4e5c-4778-ab4e-edbf26a545bb),
[text retrieval](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/01d5d8c4-cf9c-4ef9-80fd-439e763cfe01),
[compressed characters](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/aa2e55a2-f4f2-4795-bab5-6d9d7a0ed249),
[character formatting](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/be58bf9c-d1d3-40cc-91ee-36452d7939b2),
[default character style](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/7022285b-9621-42e9-ad4d-4e02c115ef18),
[character FKP](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/f5f10f04-d4cc-4ebd-86df-0de6d227675c)
and [style inheritance](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/9258b41c-ff0a-4c96-a3a9-610664dabbeb). The paragraph extension follows
[PAPX records](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/580510b8-df7a-467e-a51c-0d71eb15c7cd),
[direct paragraph formatting](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/61b635c3-2c44-4155-bf17-fec281b30c71),
and the [Microsoft paragraph SPRM table](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/fdd9ab7e-a3cb-4014-ab9b-b507ddfd23d2).

## Semantic heading continuation — 2026-12-03

The bounded Word stylesheet proof now recognizes the fixed `istd` slots for
Heading 1–9, verifies the invariant style identifier and paragraph-style kind
for populated records, and carries the level through the paragraph FKP map.
Generated XHTML uses `<h1>`–`<h6>` with stable `reader-word-heading-N`
anchors; the `.doc` route builds depth-aware Reader Contents entries from only
those generated anchors. Heading inheritance and visual style properties are
bounded to the supported layout and character properties, and non-heading
custom styles still fail closed. Regression
cases cover all nine fixed heading levels, unsupported/custom-style rejection,
semantic markup, stable anchors and Contents destinations. For Word levels
7–9, Reader uses the h6 visual style while keeping the original outline depth.
They are authored but not run; real Word corpus, layout and KOReader comparisons
remain open.

The identity mapping follows Microsoft's [STSH fixed-index table](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/c8ee0f39-02c3-4caa-b27a-6a97600130fe)
and the invariant `sti` definition in [StdfBase](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/df0f4654-071d-442f-8563-752d7e0285ef).

## Bounded heading paragraph-style continuation — 2026-12-03

The style reader resolves paragraph and character UPX for fixed Heading 1–9
styles over Normal or another fixed heading base. It preserves only the bounded
alignment, page-break-before, indentation and before/after spacing properties,
plus bounded emphasis, script-position and font-size properties. Direct PAPX values
override inherited paragraph properties; direct CHPX toggle operands apply on
top of inherited character appearance. Empty fixed heading records remain
valid defaults. Cycles, custom-style bases, malformed UPX, and unsupported
character modifiers fail closed. Regressions cover inheritance, direct
overrides, toggle semantics, cycles and unsupported bases; they have not been
run. Real `.doc` validation and KOReader comparison remain open.

The ordering follows Microsoft's [style-property algorithm](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/9258b41c-ff0a-4c96-a3a9-610664dabbeb),
[StdfBase inheritance fields](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/df0f4654-071d-442f-8563-752d7e0285ef),
[paragraph UPX](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/659f448a-473a-44c6-8b69-a25984af3645),
[character UPX](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/0188ecda-b590-4cb4-bb95-e76a47a9a2e2),
and Microsoft's ToggleOperand definitions.

## Bounded custom paragraph-style continuation — 2026-12-06

The stylesheet proof now resolves user-defined paragraph styles in addition
to Normal, Heading 1–9 and the supported fixed Normal Table/No List styles.
It accepts the MS-DOC user-defined style identifier (`sti = 0x0FFE`), requires
paragraph-style UPX, follows `istdBase` through at most 64 styles, rejects
cycles, missing or non-paragraph bases, and applies only the existing bounded
paragraph and character property decoders. Custom styles based on a heading
retain that outline level for Reader Contents. Unsupported properties make a
referenced style unusable, while an unused unsupported custom style does not
block reading. Reserved stylesheet slots 13 and 14 must remain empty. The
implementation and checklist entry are present; the regression suite and real
`.doc` comparison remain deferred.

The user-defined identifier, fixed slots, inheritance indices and UPX counts
follow Microsoft's [StdfBase](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/df0f4654-071d-442f-8563-752d7e0285ef),
[STSH](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/c8ee0f39-02c3-4caa-b27a-6a97600130fe),
and [style-property algorithm](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/9258b41c-ff0a-4c96-a3a9-610664dabbeb).

## Dependency, licence and input-safety review — 2026-12-02

The Word candidate is a Reader-authored parser with no parser-specific crate
dependency. The source does not include or invoke KOReader or Antiword code;
the implementation is based on the cited Microsoft format specifications and
remains under this repository's existing source licence. The conversion path
reads the caller-provided byte slice only: it does not open files, access the
network, or execute macros. Its 32 MiB input, bounded sector chains, 24 MiB
aggregate streams, four-million UTF-16-unit text, 8,192-piece, 512 KiB XHTML
and 32,000-element limits were confirmed in the current source. This is a
static scope review, not a security certification: allocation peaks, malformed
corpus behavior, full Word visibility semantics, and real-document behavior
remain unverified and the strict parser may reject valid documents.

The bold/italic candidate maps FKP byte ranges through the original pieces to
UTF-16 character positions, rejects style boundaries that split code units or
surrogate pairs, and renders the supported emphasis as XHTML. Existing
all-default character runs retain their previous XHTML and anchors. Repeated,
unknown or malformed modifiers are rejected, and the existing visibility,
whitespace, size and auxiliary-content restrictions remain. This extension has
not been behaviorally verified or compared with KOReader, real Word files,
the simulator or Kindle. [Microsoft character properties](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/7022285b-9621-42e9-ad4d-4e02c115ef18) · [Toggle semantics](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/bc4ca98b-68ca-49dc-a091-1460e42d781e)

The separate single-underline candidate accepts direct `sprmCKul` values for no
underline or normal single underline, including alongside the existing bold
and italic properties. Other underline variants, duplicate modifiers and all
unrecognized or visibility-affecting properties are rejected. Existing
documents without an underline modifier keep their previous XHTML. This change
has not been behaviorally tested or compared with KOReader, real Word files,
the simulator or Kindle. [Microsoft Kul values](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/f6d2ad93-87cf-4e46-a992-a38ccf2ef295)

The direct `sprmCFStrike` and `sprmCIss` candidate admits the documented
strikethrough toggle and normal/superscript/subscript values while retaining the
existing visibility proof and rejecting duplicates or unsupported properties.
It emits semantic `<s>`, `<sup>` and `<sub>` elements; Reader's size and
baseline choices are approximations and have not been compared to Word or
KOReader. Previously accepted documents retain their generated XHTML, and this
addition remains behaviorally unverified. [Microsoft character properties](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/7022285b-9621-42e9-ad4d-4e02c115ef18)

## Bounded top-level table continuation — 2026-12-04

The candidate now maps top-level Word table cell and row marks to XHTML table
structure. It retains the row's `rgdxaCenter` proportions as two-decimal
percentage widths in a bounded `<colgroup>`; when the edge positions have no
positive total span, it uses equal columns. This preserves relative column
emphasis without claiming Word's absolute page geometry. It requires
`sprmPFInTable`, table depth one from `sprmPItap`, a
`sprmPFTtp` row mark immediately after the last cell mark, and an explicit
`sprmTDefTable` cell definition whose count matches the row. Column counts are
limited to 1–63; edge positions must be non-decreasing; each row must provide
one `TC80` descriptor per column; each descriptor's bounded horizontal merge
flags are validated as complete contiguous groups, and vertical restart and
continuation flags are preserved as semantic row spans. Rotated text remains
unsupported. An initial contiguous run of rows flagged by
`sprmTTableHeader` renders cells as `<th scope="col">`; later header flags are
ignored after the first unflagged row. Empty cells retain their column position.
Text and supported inline emphasis remain inside their source cells, with
paragraph breaks kept within each cell.

Nested tables, `sprmPDtap`, table-property indirection through `sprmPTableProps`,
`sprmTInsert`/`sprmTDelete`, rotated cells, and malformed or
inconsistent row boundaries remain fail-closed. Cell borders, exact widths,
shading and table-style behavior are not reproduced. The bounded `TC80.vertAlign`
values top, center and bottom are retained per column and emitted as cell
`vertical-align` CSS; the reserved value and unsupported cell sizing flags fail
closed. This remains semantic text/cell preservation rather than Word layout
parity. Parser and XHTML-projection regressions are authored but not run;
real-document behavior and KOReader comparison remain open. The mapping follows
Microsoft's [TC80 structure](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/9dd62a79-8c0b-4b11-99ee-05742ae7cf6d)
and [table definition operand](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/de06ec41-a0ac-4046-9096-cdfaa0091ad9). The restrictions follow Microsoft's [table-header
property](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/b39a6648-501c-4361-8366-4f042f579469), [table boundary
rules](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/5b45f0e7-7760-4fdb-af88-0146de2feb4c),
[paragraph properties](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/484822ee-a9d9-4af4-8423-29fda67a6a58),
[TDefTable operand](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/de06ec41-a0ac-4046-9096-cdfaa0091ad9),
and [TCGRF merge/text-flow flags](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/11bf5b1c-943f-421d-bbf3-39088cd1b8dd).

## Bounded horizontal table merges — 2026-12-05

The candidate now maps contiguous `TC80.horzMerge` groups and bounded
`sprmTMerge` / `sprmTSplit` row ranges into XHTML `colspan` cells. The primary
cell supplies the rendered content; continuation-cell text and formatting are
omitted, while the underlying cell marks still determine row boundaries.
Ranges must stay within the explicit row definition, and incomplete or
overlapping groups fail closed. Rotated text, merged-cell borders and exact
Word table layout remain unsupported. Parser and rendered
XHTML regressions are authored but not run; real `.doc` files and pinned
KOReader comparisons remain open. This follows Microsoft's [TCGRF
horizontal-merge flags](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/11bf5b1c-943f-421d-bbf3-39088cd1b8dd),
[table merge/split properties](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/b39a6648-501c-4361-8366-4f042f579469),
and [table row rules](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/5b45f0e7-7760-4fdb-af88-0146de2feb4c).

## Bounded vertical table merges — 2026-12-05

The candidate preserves Word's vertical-merge clear, restart and continuation
states from `TC80` and the bounded `sprmTVertMerge` operand. Restart cells emit
XHTML `rowspan`; matching horizontal groups across those rows emit one
rectangular `colspan`/`rowspan` cell. Continuation-cell content is suppressed
while physical cell marks remain in row validation. Orphan continuations,
reserved states, out-of-row operands, inconsistent flags and changing spans
fail closed. Parser and XHTML regressions are authored but unrun; representative
Word files and KOReader table-layout comparisons remain open. This follows Microsoft's
[TCGRF mapping](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/11bf5b1c-943f-421d-bbf3-39088cd1b8dd),
[vertical-merge operand](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/cf7489ac-7eee-404d-8844-8ebbd279b77d),
and [vertical-merge states](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/1af35534-516e-4b58-986e-f2084bd6d56f).

## Table-row pagination — 2026-12-05

The candidate retains the Word 97 `sprmTFCantSplit90` and later
`sprmTFCantSplit` Boolean row properties, with source-order overrides, and
maps a true value to `page-break-inside:avoid` on the generated XHTML row.
It also maps `sprmTFKeepFollow` to `page-break-after:avoid`, keeping the row
with the following row when pagination permits.
Malformed values and properties that are not attached to a validated row
fail closed. Parser and XHTML regressions are authored but unrun; actual
Word/KOReader pagination remains unverified. The property meanings follow
Microsoft's [table properties](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/b39a6648-501c-4361-8366-4f042f579469).

## Paragraph pagination continuation — 2026-12-05

The visibility proof now accepts the bounded `sprmPFKeep` and
`sprmPFKeepFollow` Boolean paragraph modifiers. Their values inherit through
the already-supported fixed Heading 1–9 style chain; later direct modifiers
override earlier values, including an explicit false. Generated XHTML maps
them to Reader's existing `page-break-inside:avoid` and
`page-break-after:avoid` pagination hints. Invalid Boolean operands remain
fail-closed. Parser, order, inheritance, and generated-style regressions are
authored but not run; representative real-document and pinned-KOReader
comparisons remain open. The mapping follows Microsoft's [paragraph
properties](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/484822ee-a9d9-4af4-8423-29fda67a6a58).

## Word 97 line-spacing continuation — 2026-12-09

The visibility proof admits `sprmPDyaLine` multiplier values from 1× through
3×, maps negative `dyaLine` encodings to bounded exact twips, and carries
positive values through 72 points as a natural-height floor. Exact spacing is
emitted as a CSS point-length `line-height`; minimum spacing uses a bounded
Reader-internal declaration that reaches Parley as
`max(natural font metrics, stored twips)`, including fallback-font metrics.
Both forms inherit through the supported Heading 1–9 style chain, and a direct
PAPX value replaces the inherited form. The multiplier and exact forms are
implemented; minimum spacing is now represented end to end in source, but no
tests, build, or rendering comparison has run. Real-file layout remains open.
The field mapping follows Microsoft's [LSPD definition](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/fcdd2b79-9d47-4e0c-b1fd-705aeab88e41)
and [paragraph SPRM table](https://www.loc.gov/preservation/digital/formats/digformatspecs/Word97-2007BinaryFileFormat%28doc%29Specification.pdf#page=52).

## Uniform tab-stop continuation — 2026-12-05

The nonextended Word 97 FIB must contain the 500-byte `Dop97`; Reader reads
`DopBase.dxaTab` and uses that document-level default interval for automatic
tabs. A zero interval is rejected when the text contains tabs. Bounded
`sprmPChgTabsPapx` additions are accepted only when all stops are positive, at
most 1,440 twips, evenly spaced from the paragraph origin, left-aligned,
leader-free, and exactly continue the DOP default interval. Custom tabs in
paragraphs with left or first-line indents are rejected because the current
layout cannot prove their Word-relative origin. This lets CSS `tab-size`
represent both the explicit stops and the automatic stops beyond them. Stop
deletions, nonuniform spacing, center/right/decimal/bar alignment, leaders, and
the alternate `sprmPChgTabs` operand remain fail-closed. The general CSS reader
also accepts bounded nonnegative `tab-size` lengths alongside numeric space
counts; the layout applies a fixed interval only where its source-to-glyph
mapping is unambiguous. Parser, CSS, XHTML-projection and layout regressions
are authored but not run. Real Word documents and pinned-runtime comparisons
remain open. The field mapping follows Microsoft's [Dop97](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/2feeb178-f901-4151-bf5c-8496d5a0700b), [DopBase](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/f885b87a-15b3-460e-aecc-213bd17f960e), and [FibRgFcLcb97](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/0c9df81f-98d0-454e-ad84-b612cd05b1a4) specifications.
The operand mapping follows Microsoft's [PChgTabsPapxOperand](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/6ff24fa9-40d8-4b54-93ab-d66a88e9ba5b), [PChgTabsAdd](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/691c20a1-915b-4403-9813-1f0c96ed6f8b), and [TBD](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/d61a8147-7c7e-42f8-8bdd-226e6a82ec4e) specifications.

## Nested lists and initial numbering — 2026-12-06

The candidate now reads the Word 97 `PlfLst`/`PlfLfo` tables and the
`sprmPIlfo`/`sprmPIlvl` paragraph properties, then emits semantic nested
`<ul>/<li>` or `<ol>/<li>` markup for ten bounded common Unicode bullets
(`•`, `◦`, `▪`, `■`, `–`, `‣`, `●`, `○`, `◆`, `□`), conventional
hierarchical decimal markers, upper/lower Roman or letter-numbered formats, Word `decimalZero` numbers with a minimum two-digit width, and MSONFC `decimalFullWidth` digits.
English ordinal markers (`1st`, `2nd`, `3rd`, including the 11–13 exception)
and MSONFC `decimalHalfWidth` ASCII digits are also retained. Other locale-
specific or ideographic number formats remain unsupported; this is not broad
Word list-format parity.
For those number formats, Reader parses up to nine ascending `rgbxchNums`
placeholder offsets and retains literal Unicode prefix/suffix text. The rendered
marker substitutes the current and most recent parent-level numbers, so forms
such as `1.1)` and `Chapter 2-A` keep their template instead of relying on the
browser's default `<ol>` marker. Bounded initial values, alternate list number
formats, and template punctuation are rendered in that marker text.
Linked list paragraph styles, unsupported number formats, malformed placeholder
arrays, skipped nesting levels, structural list/table overrides, and nested
resumes without their parent remain fail-closed. Reader tracks
number sequences by the shared LSTF definition and level, so nonconsecutive
paragraphs and alternate LFO instances continue the same sequence. A bounded
LFO `fStartAt` value restarts that level on its first use; under the supported
default restart rule, a new more-significant level item resets deeper level
sequences. When LVLF `fNoRestart` is set, its `ilvlRestartLim` threshold is
used instead; only thresholds at or above zero and no greater than the current
level are accepted. The implementation follows Microsoft’s [level-numbering
algorithm](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/361e48e1-ae56-4b62-a950-01664b2cc006). Bounded initial
values from an LVL or LFO override become the displayed list number.
All supported bullets render as inert inline markers with native list markers
suppressed. Each LVLF `ixchFollow` value emits the specified tab, space, or no
following character; reserved values fail closed. Markup-like and control
characters are not accepted. Parser and marker-projection regressions are
authored but not run.
For numbered levels using the supported decimal, Roman, or letter formats,
LVLF `fLegal` converts every referenced level number in that marker template
to Arabic decimal. A `decimalZero` level retains its two-digit minimum when
its value is rendered as an inherited placeholder. The numbering-format code
comes from Microsoft’s [MSONFC table](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-oshared/57c8f7d4-1426-44e0-b58d-6fa1a5a81659). `fIndentSav`, `fConverted`, and the reserved LVLF flag are ignored as specified;
tentative hybrid levels, non-left list justification, and number formats outside
decimal, decimalZero, decimalFullWidth, decimalHalfWidth, ordinal, Roman, and
letter remain unsupported. MSONFC `decimalFullWidth2` (`0x13`) is rejected
because the LVLF specification prohibits that nfc value. Dedicated `fLegal`
and `fNoRestart` regressions have not yet been added; test execution remains deferred.
Automatic list paragraphs are also supported inside bounded top-level table
cells when the LVL paragraph properties leave the already-proved table and
cell structure unchanged. The list container closes at each cell boundary,
while numbering continues under the same list definition. LVL properties that
change table structure remain fail-closed. The importer applies bounded marker
character properties in
`LVL.grpprlChpx`: bold, italic, normal/single underline, strike, normal/superscript/subscript,
and a 2–144 half-point marker size. It also applies bounded alignment, spacing,
line height, keep/page-break hints, indents and tab stops from `LVL.grpprlPapx`
to the whole list paragraph after its direct paragraph properties, as required
by the list-formatting algorithm. LVL properties that change proved table
structure and linked `LSTF.rgistdPara` paragraph styles remain fail-closed. Unsupported character
modifiers and malformed property groups are rejected. The parser and renderer regressions are
authored but not run. The primary references are Microsoft's
[list-formatting algorithm](https://learn.microsoft.com/en-us/openspecs/office_file_formats/MS-DOC/1a0bc623-211f-44f6-828b-51993f16e586),
[level-numbering algorithm](https://learn.microsoft.com/en-us/openspecs/office_file_formats/MS-DOC/361e48e1-ae56-4b62-a950-01664b2cc006),
and [LVLF definition](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/500d1b05-cd15-46af-bc8f-03bc290d1bdd). The Microsoft
list-formatting algorithm treats paragraph membership and marker definitions
as separate structures; the implementation follows its bounded conventional
case ([list formatting](https://learn.microsoft.com/en-us/openspecs/office_file_formats/MS-DOC/1a0bc623-211f-44f6-828b-51993f16e586),
[LVL](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/da06b036-d4e8-4dcf-8759-f157b26c5aaf),
[PlfLst](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/97b1d1e7-fe25-4fbd-a2ce-4f548bfa1736),
[PlfLfo](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/292faaa5-b6f9-4143-86ac-7cdbb2d38b28)).
The numbering implementation has not been built or exercised against authored
or real Word files. Dedicated checks for marker character properties, `fLegal`,
and `fNoRestart`, broader number formats, list paragraph formatting, and
pinned-KOReader behavior remain open.
