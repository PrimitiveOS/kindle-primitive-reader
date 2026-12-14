# Reading format engine boundaries

This note records which engines KOReader uses for reading, which independent
Rust paths PrimitiveOS Reader uses, and what the current backend or license
choices do and do not mean for feature parity. A different renderer is not an
accepted reason to omit a reading feature. Any remaining behavior belongs in
the feature gap register until it is implemented or confirmed as unsupported
by the pinned KOReader build.

## Backend map

| Reading path | KOReader v2026.07.1 reference | PrimitiveOS Reader implementation | Current limits and parity record |
| --- | --- | --- | --- |
| EPUB, HTML, TXT/PML, FB2/FB3, CHM, MOBI/PDB, RTF/TCR and related reflow formats | CREngine through `credocument` and its format importers | Rust importers feed Parley or Blitz; Reader owns pagination, CSS, source mapping, navigation and saved state | This is an independently implemented layout engine, so CRE-specific line fitting and CSS behavior must be matched in Reader code. Remaining layout and lookup cases are tracked by F-1–F-14, S-12–S-19 and L-2/L-4 in the [gap register](koreader-gap-register.md). Unsupported CRE import details are recorded with their owning format rather than treated as a blanket engine limitation. |
| PDF | MuPDF through `pdfdocument` | Hayro renders pages and extracts text; `lopdf` supports PDF annotation updates | The selected renderer is not MuPDF. Rendering, text extraction, links, annotations and scanned-page behavior remain separate parity obligations. See H-5 and the fixed-page rows in the [gap register](koreader-gap-register.md), plus [PDF annotation write-back](pdf-annotation-writeback.md) and [protected PDF handling](protected-pdf.md). |
| DjVu | MuPDF through `pdfdocument` | `djvu-rs` and the Reader DjVu adapter | Reader exposes six DjVu render modes. Indexed-mask rendering fails closed above its configured work bound. Format and mode behavior, including rotated and compound pages, remains in X-6 until its comparisons are recorded; see [DjVu render modes](djvu-render-modes.md). |
| XPS/OXPS | MuPDF through `pdfdocument` | Reader's bounded OpenXPS package, glyph, vector, brush and text implementation | This is a format subset, not a drop-in MuPDF port. Unsupported OpenXPS resource and geometry cases are identified in [XPS reading](xps-reading.md) and X-1; keep each supported reading path moving toward parity. |
| DOC/DOCX/ODT, XLSX and PPTX | CREngine and MuPDF providers, depending on format and document type | Reader's bounded Rust importers and fixed-page presentation renderer | These views do not reproduce the full Office application layout or execute macros/formulas. Only differences also present in pinned KOReader are outside the parity target; Reader-specific unsupported cases remain in [DOCX](docx-reading.md), [XLSX](xlsx-reading.md), [PPTX](pptx-reading.md), and X-1/X-7–X-9. |
| Comics, image sequences and standalone images | MuPDF and registered image providers | Reader archive ordering and bounded raster decoders, including the listed JPEG XR/JPEG 2000 paths | Codec and archive limits are documented per format. Unsupported codecs remain format gaps when KOReader accepts them; see X-2/X-3 and the codec notes in the [gap register](koreader-gap-register.md). |

## License boundary

The pinned KOReader application source is AGPL-3.0. This Reader is licensed
under PolyForm Noncommercial 1.0.0. The current implementation uses the pinned
source as behavioral evidence and does not copy KOReader or CREngine source
into the Reader. Reader-owned Rust implementations and third-party crates use
their own recorded licenses; see `LICENSE` and `docs/licenses/`.

This boundary constrains copying upstream implementation code. It does not
make a stock reading behavior impossible to reproduce, and it does not waive
any item in the parity plan. If a future feature depends on a backend that
cannot be independently implemented or used under its license, record that
specific dependency and its exact missing behavior here before treating it as
a limitation. No such blanket backend exclusion is currently accepted for the
in-scope reading goal.

## Parity rule

Use the pinned engine's observed behavior as the target where KOReader supports
the input. Compare against Reader's independent implementation after the
implementation phase. Keep intentional product-scope exclusions (for example
the plug-in runtime, terminal and content acquisition) in the scope statement;
do not present those as document-engine limitations.
