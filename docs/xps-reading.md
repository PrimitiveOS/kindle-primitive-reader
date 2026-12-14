# XPS and OpenXPS reading

Reader opens `.xps` and `.oxps` packages in the fixed-page reading view. It follows the fixed-document sequence and
each document's declared page order, retains each required finite `FixedPage` width and height (bounded
to 1,000,000 drawing units per side) as page metadata, exposes one Contents entry per page, and extracts XPS `Glyphs`
`UnicodeString` text. For pages where every run has finite `OriginX` and `OriginY`, Reader applies explicit
six-number `RenderTransform` matrices and bounded transform groups from the glyph and its parent elements (a maximum
64-element chain), sorts the runs
top-to-bottom and left-to-right in transformed page coordinates, and groups baselines within 0.5 drawing units.
This also combines a visual line drawn across separate canvases when their transformed baselines match. If any run
lacks a coordinate or uses a transform Reader cannot resolve, source order is retained; adjacent runs with usable
transformed baselines can still be grouped. Safe page-local/package-local and external navigation remains attached to
its run. Glyph runs map finite `FontRenderingEmSize` values from 2 through 128 XPS drawing units to relative em sizes, and preserve
XPS bold/italic style simulations in reflowed text; the relative size keeps the user's Reader font scale active.
Core title, author, description, and language metadata are imported when present.

The resource resolver covers the OpenXPS `ResourceDictionary` entry types used by reading: solid, image, linear and radial
gradient, and visual brushes; `MatrixTransform`; `PathGeometry`; and `Path`, `Glyphs` and `Canvas` visuals within a
`VisualBrush`. The same bounded brush types can supply page, Canvas, Path and Glyphs opacity masks. Source-backed
dictionaries, nested visual paints and masks, embedded-font outlines and package images retain the limits described
below. `CombinedGeometry` is not in the OpenXPS geometry vocabulary and is rejected as invalid input. These resource
types follow [ECMA-388 §14.2.3](https://ecma-international.org/wp-content/uploads/ECMA-388_1st_edition_june_2009.pdf#page=179);
pinned KOReader comparison of representative resource combinations remains open.

The fixed-page route reuses Reader's page navigation, zoom, rotation, thumbnail, profile, bookmark, and saved-position
pipeline. Optional facing-page view keeps the cover and final unpaired page solo, pairs the remaining pages in order,
offers the fixed-page reading-direction control, reverses their physical placement for right-to-left reading, and
retains each visible page's own hit-test transform.
When a fixed document has a related `DocumentStructure` part, Reader preserves its outline entry order and levels,
resolves package-local targets to pages, and recognizes names declared either on page elements or through the
fixed-document `PageContent.LinkTargets` property. Named FixedPage, Canvas, Path, and Glyphs elements carry their
transformed origin into outline and hyperlink destinations. Their render and path-geometry transforms resolve from
inline entries and package-local Source-backed `ResourceDictionary` entries before destinations are assembled; a
declared `LinkTarget` without a matching page element falls back to the page top as ECMA-388 requires. An unknown
fragment on a valid page link is ignored, and a named destination may resolve through its FixedDocument part. Outline
entries without an in-document page destination are omitted so the Contents view does not show inert rows. Where
`Indices`, `FontUri`, and embedded font metrics are
available, hyperlink rectangles follow the transformed glyph bounds for horizontal and sideways text; incomplete or
unsupported glyph mappings retain the bounded advance-based hit area. KOReader comparison remains queued.
It paints positioned `UnicodeString` glyph runs with in-memory registered package fonts (including the
specified GUID XOR de-obfuscation for obfuscated font parts) and bold/italic simulations. It composes the full
Canvas/Glyph transform into each rendered run, rotates `IsSideways` runs, and applies the even/odd `BidiLevel` text
direction. Reader parses bounded semicolon-delimited `Indices` entries, cluster code-unit/glyph counts, 16-bit glyph
IDs, advances, offsets, and UTF-16 `CaretStops`; it removes the escaped leading-brace marker from display and search
text. Bounded sRGB/ARGB/scRGB `Fill` attributes are converted to grayscale using channel weights 0.2126/0.7152/0.0722;
fill alpha and glyph opacity are applied to exact outline painting, and `Glyphs.Opacity` is also applied to the
Unicode-shaped fallback. Exact glyph-ID painting uses embedded font outlines for horizontal and sideways runs when
their affine transform is bounded. It honors the specified hundredths-of-an-em
advance and offsets, using the font's horizontal metrics when an advance is omitted. Horizontal RTL runs advance
leftward from the right-side origin and reverse positive `uOffset`; Unicode text and `CaretStops` retain logical order.
Bold simulation expands the glyph outline in font coordinates before the full affine transform, including non-uniform
scale, shear and rotation.
Supported variable-brush opacity masks and clip chains retain exact embedded glyph IDs as well as Unicode-shaped
runs. Reader groups runs with the same mask/clip chain, paints exact outlines into a bounded grayscale layer, applies
the transformed page-space mask and clip fields, then composites the ink. Exact layers and every generated field count
against the per-page pixel-work budget. If a run's outline mapping or paint mode is unsupported, it still uses the
Unicode-shaped fallback.
This follows the [OpenXPS glyph-index and placement
rules](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.6.pdf#page=120). Sideways runs rotate
glyph shapes counter-clockwise, place the top-center origin using bounded `VORG`, `vhea`/`vmtx`, `OS/2` or `hhea`
metrics, and keep horizontal advances and offsets aligned with the run. These direction and vertical-origin rules
follow [OpenXPS §12.1.6.1–2](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.6.pdf#page=120).
Italic-simulated sideways paint and malformed or unavailable vertical metrics use Unicode fallback shaping. Search,
selection and link hit rectangles include
the run transform; complete explicit advances size line, word, and fallback link regions, and word-region edges expand to
valid `CaretStops`. Horizontal character and ligature selection regions use bounded advances and only legal UTF-16
caret positions, without splitting Unicode scalar values. Multi-code-unit cluster advances are distributed across
their code units for word geometry. Sideways selection uses each embedded glyph's font bounds, offsets, vertical
origin and run/page transforms, then groups glyphs at valid caret and cluster boundaries. It applies the XPS 20-degree
italic shear before sideways rotation, so character and link regions follow the simulated glyph geometry. Unavailable
or malformed glyph metrics keep the safe word-selection fallback. The
`sideways_italic_glyphs_keep_precise_per_cluster_selection_regions` regression is authored but unrun. Remaining
painting modes and comparison with real XPS/OXPS files remain open.

The vector renderer handles abbreviated `Path` geometry compatible with the SVG path subset and verbose `PathGeometry`
figures made from line, polyline, cubic Bezier, quadratic Bezier and elliptical-arc segments. It maps the OpenXPS
`EvenOdd`/`NonZero` fill rules, closes figures, and preserves the explicit arc size, rotation, large-arc and sweep
flags. Bounded `PathGeometry.Transform` and `Path.GeometryTransform` transforms compose in document coordinates.
Attribute matrices and `MatrixTransform`, `TranslateTransform`, `ScaleTransform`, `RotateTransform`, `SkewTransform`,
`CompositeTransform`, and `TransformGroup` forms are accepted with a maximum 64 transform nodes and 8 nested groups;
group children apply in document order. Composite transforms use one shared center and apply scale, skew, rotation,
then translation, matching Microsoft's [CompositeTransform order](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.media.compositetransform?view=winrt-28000).
Transform parameters and composed matrices have finite, one-million-unit caps. Canvas, Path, and
FixedPage render transforms use the same bounded transform parser, and path-level render transforms remain composed
outside the geometry transform. The matrix coordinate model follows the [OpenXPS affine transform
rules](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.5.pdf#page=274); group ordering
follows Microsoft's [TransformGroup model](https://learn.microsoft.com/en-us/dotnet/desktop/wpf/graphics-multimedia/transforms-overview).
`IsFilled=false` figures contribute only
to the stroke. Open `IsStroked=false` segments become bounded gaps; the dash phase restarts at the next stroked segment,
and a dash truncated by a gap receives `StrokeDashCap` at its exposed end. `StrokeStartLineCap` and
`StrokeEndLineCap` apply only at the actual open-figure endpoints, and only when those endpoint segments are stroked.
Mixed stroked/unstroked segments on a closed figure are rejected when a stroke is requested because the current path
model cannot preserve the closure join exactly. Fill-only rendering of that same geometry remains available. It also
handles solid-color fill/stroke brushes, Canvas, Path, and FixedPage `RenderTransform` matrices or transform groups,
and Canvas/Path opacity.
FixedPage `Opacity` and `OpacityMask` are applied around the page's vector children, after the page's resource scopes
are available and inside its render transform. The synthetic white viewport stays opaque while page content receives
the page-level alpha effect; mask geometry is bounded to the visible page region.
Plain opacity groups are rendered through an intermediate layer whose viewport work is charged against the SVG pixel
budget. Stroke rendering maps XPS miter/bevel/round joins, miter limits, even dash arrays, and scaled dash offsets.
Patterned strokes support independent Flat/Square/Round/Triangle start/end line caps and dash caps, including bounded
custom cap geometry on curves. A line cap is drawn only when the open-figure endpoint lies within or touches a dash;
no endpoint cap is added when that endpoint lies in a dash gap. Undashed open paths support independent Flat, Square,
Round and Triangle endpoint caps; bounded path tangents orient the generated shapes, and closed paths receive no added
line-end caps. Triangle dash caps are composed at bounded arc-length dash boundaries on line and Bézier subpaths.
Zero-length dashes render as bounded diamonds; each triangle extends half a stroke width from the dash end. For
`IsStroked=false` gaps, each following stroked run restarts the dash phase and truncated dashes receive the configured
dash cap. Independent endpoint and dash caps remain supported across those gaps. Custom dash-cap geometry is capped
at 512 shapes per path. These rules follow OpenXPS §18.6.4–§18.6.6 and §18.6.10
([ECMA-388](https://ecma-international.org/wp-content/uploads/ECMA-388_1st_edition_june_2009.pdf)).
Dash values and offsets scale by
`StrokeThickness`; defaults preserve the XPS flat cap, miter join and 10:1 miter limit. Invalid or oversized dash values
also fail closed. Absolute `LinearGradientBrush` instances
with sRGB interpolation, ordered bounded stops, brush opacity, pad/reflect/repeat spread and one bounded affine transform
are converted to the matching static SVG gradient subset. OpenXPS fixes gradient `MappingMode` to `Absolute`, so
relative mapping is invalid and rejected ([ECMA-388 linear and radial gradient rules](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.6.pdf#page=156),
[gradient blending](https://www.ecma-international.org/wp-content/uploads/XPS-Standard.pdf#page=291)). Absolute `RadialGradientBrush` instances map a positive
ellipse and offset gradient origin through a bounded affine transform; they support sRGB and scRGB-linear interpolation,
hexadecimal or scRGB stops, brush opacity and the same spread modes. `sc#` literals are supported for solid vector brushes, gradient stops, VisualBrush paints and
embedded Glyphs fills. The parser accepts three linear RGB components or alpha plus RGB, caps the complete literal at
128 bytes and each decimal component at 32 bytes, clamps alpha to 0–1 as required by OpenXPS, rejects exponent and
non-finite values, and bounds channels to Reader's implementation-selected
scRGB working range of −0.5 to 7.5 before conversion to sRGB or grayscale. `ScRgbLinearInterpolation` converts
hexadecimal sRGB stops to linear channels and uses scRGB stops as linear values, then emits bounded adaptive sRGB
stops with alpha left linear. Sampling keeps premultiplied encoded-channel error within half an 8-bit level at quarter,
midpoint and three-quarter probes; generated stops are capped at 3,072 and SVG output remains capped at 256 KiB. This
lets the pinned rasterizer approximate OpenXPS linear-light interpolation for linear and radial gradients while
retaining its normal grayscale conversion
([ECMA-388 color syntax and alpha rules](https://www.ecma-international.org/wp-content/uploads/ECMA-388_1st_edition_june_2009.pdf#page=211)). Zero-radius brushes, other non-brush resources and
gradient modes outside these subsets remain unsupported. Inline and bounded package-local Source-backed FixedPage
and Canvas dictionaries resolve solid, linear, radial and ImageBrush entries for brush properties, bounded
`PathGeometry` entries for `Path.Data` in attribute form or `{StaticResource key}` property-element text, and bounded
PathGeometry, GeometryGroup, RectangleGeometry and EllipseGeometry resources for clips written as either a `Clip`
attribute or `{StaticResource key}` property-element text. Both forms
share nearest-scope lookup and type validation. Dictionaries also resolve bounded matrix/transform-group resources for Canvas/Path render transforms,
PathGeometry transforms and brush transforms using `{StaticResource key}` references. Brush transform keys also apply to linear/radial gradients
and ImageBrush pattern mapping. Canvas scopes override the nearest matching FixedPage entry. Remote ImageBrush resources resolve relative to their
dictionary part and are checked against the same indexed-part and size limits. Unresolved keys, duplicate keys within
one dictionary, missing parts and external dictionary URIs fail closed. Nested remote `ResourceDictionary Source`
references are rejected because ECMA-388 §14.2.3.1 prohibits a remote dictionary from referencing another remote
dictionary ([ECMA-388 §14.2.3.1](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.6.pdf#page=179)).
The resource-key namespaces and innermost-to-outermost lookup follow [ECMA-388 §14.2.3 and §14.2.5](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.6.pdf#page=177).
Nested brush and geometry definitions resolve references at their definition site, so a consuming Canvas cannot
change a resource's fill, transform, or clip by shadowing a key. Each definition sees only entries before it in its
dictionary, while ancestor scopes remain available as permitted for inline dictionaries; Source-backed dictionaries
resolve earlier local entries in their own part ([ECMA-388 §14.2.5](https://www.ecma-international.org/wp-content/uploads/ECMA-388_1st_edition_june_2009.pdf#page=183)).
The brush rules follow the [OpenXPS gradient specification](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.5.pdf#page=143)
and [radial-gradient definition](https://www.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.5.pdf#page=169).
A bounded package-local `ImageBrush` subset also renders PNG, JPEG, TIFF, JPEG XR, GIF, BMP and PNM parts through the
shared static SVG image path: it requires a listed page resource, a required absolute `Viewbox` and `Viewport`,
`ViewboxUnits="Absolute"`, `ViewportUnits="Absolute"`, and `TileMode="None"`, `Tile`, `FlipX`, `FlipY` or
`FlipXY`. `Stretch` is not an OpenXPS ImageBrush or VisualBrush attribute; Reader tolerates the legacy
`Stretch="Fill"` extension without changing the mapping and rejects other values. Viewbox coordinates use the
image's physical dimensions in 1/96-inch units. Reader reads bounded resolution metadata from PNG, JPEG/JFIF/EXIF,
TIFF, JPEG XR and BMP headers,
defaults missing resolution to 96 DPI, and maps the physical source rectangle to the viewport. Each generated tile is
clipped to that viewport, so source areas beyond image bounds remain transparent and mirrored tiles do not bleed into
neighbors. TIFF and JPEG XR use Reader's bounded orientation/alpha-aware decoder and convert to grayscale PNG for the
Kindle renderer; other accepted formats retain their existing static image path. The renderer caps distinct image
resources at eight and their combined encoded size at 8 MiB; parts are read in place and are never extracted. Remote
dictionaries can supply this supported ImageBrush subset. Its attributes and pixel-to-physical Viewbox mapping follow
[ECMA-388 §13.2 and §13.4.1](https://www.ecma-international.org/wp-content/uploads/ECMA-388_1st_edition_june_2009.pdf#page=142).
Representative KOReader comparison remains open.
`VisualBrush` supports an absolute `Viewbox`/`Viewport`, None/Tile/FlipX/FlipY/FlipXY tiling, and
one inline or static-resource Canvas/Path/Glyphs tree bounded to 128 visual elements and 64 drawable entries.
Resource references resolve from the definition's inline or package-local Source-backed FixedPage/Canvas dictionary
scopes, including earlier entries and definition-site shadowing.
Paths use the bounded geometry, solid/gradient/package-image paint, stroke, transform and clip subset; Canvases can add transforms, opacity,
clips, and alpha masks using solid, gradient or package-local ImageBrush paints. Glyphs visuals paint embedded-font outlines for horizontal and sideways runs,
including explicit glyph IDs/advances/offsets or HarfRust-shaped Unicode, bidi direction, bold simulation, supported
clips and solid, linear/radial-gradient, package-local ImageBrush, and bounded nested VisualBrush opacity masks.
`Glyphs.Fill` accepts solid, linear/radial-gradient, package-local ImageBrush, and nested VisualBrush fills. Inline
brushes and `{StaticResource key}` references work in both the `Fill` attribute and `Glyphs.Fill` property element;
brush geometry follows the existing absolute mapping, resource-scope, image-count and VisualBrush-depth limits.
Sideways glyphs use bounded vertical-origin/advance metrics from VORG,
`vhea`/`vmtx`, `OS/2` or `hhea`; bold and italic simulations are supported on horizontal and sideways glyphs.
They require a listed
package-local font resource and bounded Unicode text. An inline
VisualBrush Canvas can load its own package-local `ResourceDictionary Source` from the page's bounded resource index.
If the Canvas visual itself was loaded from a remote dictionary, its nested `Source` references are rejected as
invalid under ECMA-388 §14.2.3.1. Visual Path fill and stroke values resolve
StaticResource solid, gradient, package-local ImageBrush and VisualBrush entries from active Canvas, FixedPage and
Source-backed dictionaries, whether written as attributes or as `{StaticResource key}` text in property elements.
Opacity-mask property elements accept the same text reference form. Nested VisualBrush paints and opacity masks may be inline or resource-backed and share
an eight-level depth limit to bound resource cycles. The reader
rejects missing or non-`Absolute` VisualBrush unit attributes as invalid OpenXPS input, as required by §13.3
([ECMA-388 §13.3](https://www.ecma-international.org/wp-content/uploads/ECMA-388_1st_edition_june_2009.pdf#page=118)).
Visual Glyphs are excluded from page text, links and search extraction. Tile repeats the viewport; the Flip modes mirror it on the
requested axes; None places one visual in the visible page region. The output uses validated local SVG patterns and
the same page path and generated-pixel limits
([ECMA-388 §13.3 and
§14.2.3](https://www.ecma-international.org/wp-content/uploads/ECMA-388_1st_edition_june_2009.pdf#page=133)). Canvas and Path clips support bounded abbreviated geometry, filled `PathGeometry` figures, plain and
rounded rectangles, and ellipses. Rectangle radii follow XPS absolute-value and half-side clamping rules, with both
radii required to be non-zero for rounded corners. Bounded affine transforms, including supported transform groups,
apply to each supported clip geometry. Nested Canvas/Path clips remain nested in SVG, preserving their intersection. The same
supported clip geometry now attenuates Unicode-shaped `Glyphs` text for `Glyphs.Clip` and inherited Canvas/Path clips;
identical effect chains share a bounded text layer, and each clip field is charged against the page pixel-work budget.
Exact embedded glyph-ID painting falls back to Unicode shaping when a clip is present. Clip paths preserve the
geometry fill rule and ignore stroke-only flags. The generated SVG renderer accepts only local non-recursive clip paths. Unsupported clip
geometry is reported rather than being extracted or fetched
from outside the package. OpenXPS forbids combining a `PathGeometry.Figures` attribute with child figures; Reader
rejects that malformed combination and unsupported segment stroke modes rather than changing the result ([ECMA OpenXPS
geometry rules](https://dev.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.6.pdf#page=87)).

Clips also support bounded `GeometryGroup`s containing up to 64 direct `PathGeometry`, `RectangleGeometry`, or
`EllipseGeometry` children, up to 256 flattened paths total, and nested groups up to depth 16. The outermost group's
fill rule governs all descendant figures, including figures inside nested groups. Group and per-geometry transforms
compose in document order; a shared final transform stays on the SVG path, while differing transforms are applied
to each path before the figures are combined. Other compound geometry types remain unsupported. Clip attributes can
resolve inline or package-local Source-backed `PathGeometry`,
`GeometryGroup`, `RectangleGeometry` and `EllipseGeometry` resources from the active FixedPage/Canvas dictionaries.

`CombinedGeometry` is not an OpenXPS geometry element, even though WPF exposes a class with that name. Reader does
not treat WPF Boolean geometry modes as an XPS parity requirement; the supported OpenXPS geometry vocabulary is
defined by [ECMA-388](https://ecma-international.org/publications-and-standards/standards/ecma-388/).

Canvas and Path opacity masks resolve through the same bounded solid, linear/radial gradient and package-local
ImageBrush path as fills. They follow OpenXPS alpha-mask semantics: brush color is ignored, brush alpha controls the mask,
and the mask is multiplied with element opacity. Generated masks cover only the visible page rectangle, use local
references, and charge content plus mask layers against the renderer's pixel-work budget. The static SVG validator
admits only one local rectangle in an alpha mask, with no recursive or external resources. Solid-color opacity masks
also attenuate glyph text, including masks inherited from FixedPage and Canvas resources; bounded static brush keys are
resolved in the matching scope. Variable-brush opacity masks now paint Unicode-shaped text layers, including masks
inherited from FixedPage, Canvas, Path, or Glyphs and bounded static-resource brushes. Identical mask chains share one
text layer; each mask surface and text layer is charged against a 16-page-surface work limit, with at most eight
distinct text layers per page. When a variable mask or clip is present, embedded glyph-ID outline painting falls back to the
Unicode-shaped renderer so the same effect can be applied to the text layer. Mask and clip results remain subject to the
document's transform and brush subset limits; pinned-KOReader and representative-document comparisons remain open.
VisualBrush modes outside the documented Canvas/Path subset and compound geometry types outside the documented clip
subset remain unsupported
([ECMA-388 §13.8 and §14.5](https://dev.ecma-international.org/wp-content/uploads/XPS-Standard-WD-1.6.pdf#page=168)).

KOReader routes XPS through its fixed-page provider. Reader renders the documented subset in that same reading mode
and imports fixed-document outlines. Remaining unsupported modes are listed above and in the Phase 5 checklist;
representative rendering, navigation and performance comparisons remain open before claiming feature parity.
Microsoft documents `FontRenderingEmSize` as the Glyphs
rendering size and `StyleSimulations` as bold/italic rendering flags ([Glyphs class](https://learn.microsoft.com/en-us/dotnet/api/system.windows.documents.glyphs?view=windowsdesktop-11.0),
[GlyphRun and Glyphs](https://learn.microsoft.com/en-us/dotnet/desktop/wpf/advanced/introduction-to-the-glyphrun-object-and-glyphs-element)).

The package is read in place and never extracted to Documents. Reader bounds the input to 32 MiB, package entries to
2,048, expanded contents to 128 MiB, XML parts to 4 MiB, pages to 2,048, text runs and named anchors to 10,000 each,
and generated content to 8 MiB. The run and anchor caps also keep normalized XHTML inside Reader's parser node limit.
Reader rejects duplicate paths, encrypted entries, symlinks, unsupported ZIP compression, package traversal,
encoded path separators/delimiters, and external schemes other than HTTP(S) and mailto. Safe percent-encoded UTF-8
part names are decoded before package lookup. It adds no dependency.

Implementation: `src/xps.rs`, `src/fixed_session.rs`, `src/fixed.rs`, `src/svg_image.rs`, `src/reading_profiles.rs`,
`src/loose.rs`, `src/library.rs`, and `src/app/link_taps.rs`. Parser, vector, text, font, classification, limits and navigation
regressions are authored in source but have not been run. KOReader comparisons and screenshot evidence remain in the
later verification pass.
