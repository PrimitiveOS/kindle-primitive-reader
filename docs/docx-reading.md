# Reading Word documents

The Word reader keeps local bookmark destinations, internal hyperlinks and
bounded external HTTP, HTTPS and mailto hyperlinks in paragraphs, including
links commonly used by a document's table of contents. External targets over
2,048 bytes, containing control or whitespace characters, or using another
scheme remain plain text. Attribute characters are escaped in the generated
XHTML. It also loads embedded PNG and JPEG images referenced from DrawingML,
including illustrations inside tables. Image-only documents can open.
Bookmarks use encoded identifiers so their names cannot alter the generated
XHTML; duplicate destinations retain the first occurrence.

Reader loads only local image relationships, within limits of 128 images,
4 MiB per image and 16 MiB total. Existing restrictions on scripts, embedded
objects and external package resources remain. Unknown image formats and
legacy VML drawings are not rendered. Positioning, cropping and other drawing
effects are not yet reproduced; images appear in the reflow text order.
Complex fields, notes and broader WordprocessingML features remain incomplete.

If the normal conversion finds no readable text or supported images, Reader
now retries previously rejected image-only DOCX/DOCM files with local BMP and
first-frame GIF drawings. The same package, relationship, image-size and
aggregate limits apply, and DOCM content types and blocked targets are still
checked. The normal successful conversion remains unchanged, so BMP/GIF
drawings in documents that already opened are not added by this fallback.
Exact KOReader BMP/GIF behavior, real-document rendering, simulation and
Kindle verification remain open.

If both earlier conversions find no readable content, an additional candidate
fallback can load local PNG, JPEG, BMP or first-frame GIF images referenced by
legacy `w:pict` and `v:imagedata` relationship IDs. It uses the same validated
package relationships, blocked-target and resource limits as other Word
images. External targets, embedded objects and VML effects are not rendered.
Previously successful text and image-only conversions retain their XHTML and
anchors. KOReader VML parity and this fallback's real-document, simulator and
Kindle behavior are unverified.

If all earlier conversions find no readable content, a final bounded recovery
can read an OOXML `mc:AlternateContent` element's unique `mc:Fallback` branch
in supported paragraphs, runs and tables. It validates branch order, requires
at least one Choice and exactly one Fallback, and does not render both branches.
The same document-wide script/object checks, local image relationships and
resource limits apply. Alternate content in documents that already opened is
unchanged, and unsupported fallback structures may still fail. This subset is
not a claim of KOReader parity and has not yet been tested with real Word
files, in the simulator or on Kindle.

Reader projects bounded Word numbering into its existing list-marker layout
without inserting list wrappers or marker text into generated XHTML. This
keeps canonical source bytes, source revisions, saved positions and highlight
anchors stable. It reads numbering relationships, abstract levels, numbering
instances, start overrides, paragraph-level numbering and paragraph-style
inheritance. Supported marker formats match the pinned CRE importer: decimal,
lower/upper letters, lower/upper Roman numerals, bullets (including its square
bullet glyph), legal numbering, and markerless formats. Nested levels inherit
their parent inset even when the nested paragraph uses another numbering
instance, and a nested level starts a new marker group after its parent level
resumes. Unknown Word numbering formats remain markerless rather than being
mislabeled as decimal. The importer reads `lvlText` only to identify the stock
square bullet glyph; pinned CRE does not apply arbitrary numbered level-text
templates, so those templates are outside this parity target. Locale-specific number formats and arbitrary numbered level-text templates are not applied by pinned CRE. Its importer also stores but does not use `lvlRestart` or `lvlJc`; `openList` chooses only the mapped list marker, and the level `pPr` is not projected onto the generated list item. Reader does not add these behaviors, keeping the numbering subset aligned with the pinned importer. Projection indexes list paragraph
blocks once, avoiding a scan of the whole chapter for each list item. The
parser and source-projection regressions are authored but have not been run;
the first KOReader render comparison is recorded under "Notes and run formatting" below.

Reader also carries a bounded set of Word paragraph properties out of band:
left, center, right, justified and logical alignment; explicit
`pageBreakBefore` and `keepNext`; and `suppressAutoHyphens`. Direct `pPr`
values override inherited paragraph-style values; explicit `w:val="0"` on
`suppressAutoHyphens` restores automatic hyphenation. These declarations are
projected onto parsed source elements without adding `style` attributes to the
generated XHTML, so byte revisions and saved anchors remain stable. Reader
emits a nonbreaking space for Word `w:tab`, matching the pinned importer.

The pinned importer does not apply Word paragraph spacing, line spacing, or
indents to the rendered paragraph: its paragraph CSS projection emits only
alignment and page-break declarations, and its `w:ind` handler is a TODO.
Those properties are therefore outside this parity target. It converts
`w:tab` to a nonbreaking space. Its `suppressAutoHyphens` value is stored but
not emitted by the paragraph CSS projection; Reader keeps its existing
hyphenation behavior as an additional supported declaration. Exact page-break
behavior, regressions, real Word files, and pinned-runtime rendering remain
open. The importer handlers are in
[`docxfmt.cpp`](../build/parity-review/koreader-macos-reference/sources/koreader/base/thirdparty/kpvcrlib/crengine/crengine/src/docxfmt.cpp#L1012-L1025)
and the paragraph CSS projection is in
[`odxutil.cpp`](../build/parity-review/koreader-macos-reference/sources/koreader/base/thirdparty/kpvcrlib/crengine/crengine/src/odxutil.cpp#L261-L299).

The pinned CRE importer reads `numbering.xml`, opens/closes nested list levels,
and maps only decimal, lower/upper letters, lower/upper Roman, and bullet
formats to list markers; `isLgl` forces decimal, while unsupported formats
produce no marker. Its bullet mapping uses a square marker for U+F0A7 and a disc
for other bullet glyphs. Reader follows that marker subset through its
device-aware list layout. CRE emits list CSS for marker type only: although its
parser stores `lvlRestart`, `lvlJc`, level start, and level paragraph properties,
list construction does not use those values. The `w:ind` paragraph handler is
also a TODO in the pinned importer. [Pinned numbering parser and list conversion](../build/parity-review/koreader-macos-reference/sources/koreader/base/thirdparty/kpvcrlib/crengine/crengine/src/docxfmt.cpp#L769-L788) · [Pinned list nesting](../build/parity-review/koreader-macos-reference/sources/koreader/base/thirdparty/kpvcrlib/crengine/crengine/src/docxfmt.cpp#L1228-L1244)

Macro-enabled Word documents (`.docm`) use the same bounded reflow subset.
The DOCM importer reads only the main document, its local styles, metadata,
and supported embedded images. It retains only bounded HTTP, HTTPS and mailto
hyperlinks; other external targets and unrelated package relationships are
ignored. It skips known VBA, control and embedded-object paths,
and rejects loaded content that aliases a known active relationship target.
Content type declarations can be misleading, so this is not a guarantee about
the provenance of all bytes in a malicious package. The importer never executes
macros or Word fields. Inline scripts and embedded objects are currently
rejected rather than displayed. Alternate content is ordinarily ignored,
with the limited no-readable-content fallback above. A DOCM file
may therefore lose unsupported content or fail to open; this is not complete
Word fidelity. DOCX retains its existing rejection of active package content.
Direct DOCM handoff from the separate Files application is implemented in its
working tree but has not yet been built, published or verified on Kindle.

KOReader registers DOCX with both CREngine and MuPDF and DOCM with CREngine.
Its pinned CREngine DOCX importer emits local bookmark targets, resolves hyperlink anchors and
uses embedded drawing relationships for images. Reader independently converts
the supported subset to its existing reflowable document pipeline. [Provider](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/document/credocument.lua#L1588-L1591) · [Bookmark targets](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/docxfmt.cpp#L1273-L1281) · [Hyperlinks and drawings](https://github.com/koreader/crengine/blob/b32a88ffbbf505cf2ea5208c1a49002d70d3609f/crengine/src/docxfmt.cpp#L1870-L1930)

This implementation has not yet been compared with KOReader or exercised in
the simulator or on Kindle. DOCM behavior has not yet been tested. Full Word
format parity is not claimed.

After all earlier Word conversions report no readable content, a further
image-only fallback can attempt local TIFF and simple still WebP drawings. It
uses the same package relationship, blocked-target and DOCM content-type
checks, 4 MiB per-image and 16 MiB total resource limits. TIFF and WebP
payloads are preflighted with Reader's existing bounded decoders, while the
original image bytes and resource keys remain in the in-memory document.
Unsupported/malformed TIFF, extended or animated WebP, and other variants
remain unavailable. A Word document that previously opened successfully keeps
its prior XHTML and anchors; images in such mixed documents are not added by
this fallback. Decoder and PNG-conversion peak memory, exact KOReader behavior,
and real-document, simulator and Kindle results remain unverified.

## Notes and run formatting (2026-12-22)

Compared beside the pinned runtime with a pandoc-made document (`perf/compare/office2docx.docx`: headings, a block
quote, nested bullets, a numbered list, a table, strikethrough, sub- and superscript, inline code and a footnote).
Reader now follows CREngine's Word import (`docxfmt.cpp`, `odx_styleTagsHandler`):

- Run properties `w:u` (unless `none`), `w:strike` and `w:vertAlign` (`subscript`, `superscript`) become `u`, `s`,
  `sub` and `sup`, opened after `strong` and `em` in CREngine's order.
- `w:footnoteReference` and `w:endnoteReference` become CREngine's note links
  (`<a href="#n_ID" type="note" role="doc-noteref"><sup>N</sup></a>`; endnotes `#c_ID`, `type="comment"`, not
  raised). The referenced notes from the footnotes and endnotes parts follow the text, each kind in a block that
  starts a page, one `section` (`doc-footnote`, `doc-rearnote`) per note, its `footnoteRef` mark as `<sup>N</sup>`.
  Pictures and links inside notes are left out (their relationship IDs belong to the notes part).
- In-page notes apply to Word and OpenDocument imports as to EPUB, so the note is also drawn at the foot of the page
  that cites it, as in the runtime.

Decision: the note number is the note's place in reading order (1, 2, …), as Word shows it. CREngine prints the
internal `w:id`, which for pandoc's files starts at 9; for Word's own files (IDs from 1) both agree.

Kept differences: the runtime draws pandoc's headings as plain paragraphs and its numbered list with bullets; Reader
keeps the heading styles and the numbers. macOS `textutil` writes DOCX without a styles part, tables or standard
indent attributes; the runtime refuses to open it, Reader opens it.
