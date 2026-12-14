# MathML reading

Reader now has an initial presentation-MathML path for reflowable XHTML content. It parses a MathML `<math>` root,
uses OpenType MATH metrics from the configured Math font role when its selected face is accepted by the layout
engine, and otherwise uses bundled STIX Two Math. Glyphs are outlined into SVG, then handed to Reader's bounded
grayscale SVG renderer. Inherited MathML `mathcolor` and `mathbackground`, including a local ink override, are
preserved in the vector before grayscale conversion; a focused regression is authored but not run. Inline formulas stay anchored in paragraph flow; `display="block"` uses a
block inline box. The formula size follows the computed font size and participates in the illustration cache key. Image labels prefer `aria-label`, `alttext`, and plain-text/TeX annotations, then fall back to bounded structural notation for common fractions, scripts, roots, operators, matrix rows, and valid tensor `mmultiscripts` pre/post indices. Invalid multiscript pair structures retain the generic bounded fallback. Legacy `maction` markup is normalized to a styled `mrow` containing its first presentation child, matching the static child used by the formula label; alternate action children and interactive switching are omitted. `mphantom` contents are omitted from labels because they are invisible. Long labels are clipped at a UTF-8 character boundary to 128 bytes. Structural labels skip annotation payloads so TeX or XML metadata is not mistaken for the visible formula.

Selecting a rendered formula selects its bounded semantic label. Copy and saved highlights use that
label, and the visual selection covers the formula artwork. When a text range spans an inline formula, the copied
text inserts its label at the formula's source position and the highlight includes its rendered bounds. The formula
selection popup omits actions that require a text range, such as extending the selection or inspecting the source
HTML. Regressions for object selection, range copy, geometry, and popup actions are authored but not run.

The common legacy MathML 3 `<mfenced>` element is expanded before layout into MathML Core row/operator nodes. Reader preserves the delimiter strings and separator characters, removes only ASCII spaces from the separator list, repeats the last separator when there are more children than separator characters, and honors explicitly empty delimiters or separators. Namespace bindings and inherited attributes are retained. This follows the pinned CRE parser behavior, including its distinction between ASCII spaces and other Unicode separator characters; the normalizer avoids the broader trimming used by the layout crate's built-in desugaring.

For formula-wide and nested `<menclose>` elements, Reader draws the framing notations CRE's pinned stylesheet supports: `top`, `bottom`, `left`, `right`, `box`, `roundedbox`, `circle`, `actuarial`, `madruwb`, and `horizontalstrike`. Nested notations use their own layout bounds, including when they sit inside another enclosure or beside sibling terms. Mixed edges and horizontal strikes can be combined; nested frames inherit MathML ink color. Rounded boxes and circles use square borders, matching the stylesheet. Formula-wide borders receive `0.4em` horizontal and bounded `0.25em` vertical padding; nested enclosures use `0.4em` horizontal and `0.5ex` vertical padding. The pinned CRE stylesheet only paints `horizontalstrike`; Reader leaves vertical and diagonal strike notations unpainted to match that stock behavior. Runtime comparison with the pinned KOReader build is still open.

The initial implementation limits source markup to 64 KiB, 8,192 elements, 64 nested levels, 2,048 display items,
32,768 layout units, and 256 KiB of generated SVG. A selected Math-role font is read only when the chapter contains
MathML and is capped at 64 MiB; background pagination and eager typography use their verified font snapshots. There is
no formula-related network access.

## Remaining parity work

- Formula tokens are not painted as prose, which prevents duplicate text beside the formula image. Accessible labels
  are indexed by full-text and nearby search, and results navigate to the formula illustration. The label is copied
  when the formula is selected or included in a surrounding text range; it is not a full speech description.
- The configured Math font role and selected `.ttc` face now flow through foreground rendering, background page
  pagination, and eager typography. A font the MathML layout engine cannot load falls back to bundled STIX Two Math.
- Pinned KOReader defaults the `math` family to FreeSerif when unset. The bundled FreeSerif file has no OpenType `MATH` table, and `formulary::MathFont` requires one, so Reader keeps the math-enabled STIX Two Math fallback. Matching that default requires a renderer that can separate layout metrics from glyph selection or another supported math face; replacing the asset alone would break MathML.
  The snapshot face-selection regression is authored but not run; custom-font glyph coverage and visual parity remain
  unverified.
- Layout and rendering have not yet been compared with the pinned KOReader runtime. Error recovery, grayscale output
  for MathML colors, scripts, radicals, tables, RTL formulas, and real-book coverage remain to be checked.
- MathML is treated as a single no-wrap formula image, consistent with MathML Core's no-linebreak rule. The current
  e-ink path rasterizes that vector image at the requested display size.

Renderer, source-import, selection, and popup regressions have been authored but not run. Test execution, desktop
screenshots, and KOReader comparison remain deferred until the implementation pass across Phases 1–6 is complete.

## Third-party components

- MathML Core layout: [`formulary`](https://docs.rs/formulary/0.3.0/), MIT or Apache-2.0.
- Default math font: [STIX Two Math](https://github.com/google/fonts/tree/main/ofl/stixtwomath), SIL Open Font License
  1.1; its exact license is included at `docs/licenses/OFL-STIX-Two-Math.txt`.

