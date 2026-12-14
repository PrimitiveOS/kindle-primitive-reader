# PPTX reading subset

Reader opens bounded, macro-free `.pptx` presentations as fixed-page slide
sequences. The slide order and canvas size come from PresentationML. Supported
positioned text, basic shapes and bounded nested groups, safe links, common raster and bounded SVG
images, and solid slide backgrounds are converted in memory to Reader's fixed-page source model. Slides
therefore use the existing page navigation, zoom, search, text selection,
bookmarks, and saved-position flows instead of reflowing slide text as prose.
Slide-title placeholders are exposed in the Contents outline; absent titles use
`Slide n`.

The initial drawing subset preserves text-box and picture placement, shape
rotation and reflection, rectangular/elliptical/line geometry, text alignment,
common insets, vertical anchoring, run size/color/bold/italic/underline/strike,
bounded superscript/subscript baseline offsets, safe web and internal slide
hyperlinks, and PNG/JPEG/GIF picture crops. Embedded Office SVG pictures are preferred when
present and rasterized through Reader's bounded static SVG renderer; invalid or
over-budget SVG falls back to the related raster blip. Text
width and line wrapping use bounded approximate advances so text remains
selectable and searchable through the fixed-page text layer. Core title,
author, description, and keyword metadata is retained.

### Bounded SmartArt reading

For a slide `graphicFrame` with DrawingML diagram data, Reader follows the
internal `diagramData` relationship and reads text-bearing points from the
related `dataModel` in document order. For an unambiguous branching `parOf`
tree with at most 16 leaf rows and eight levels, Reader lays out bounded node
cards in columns, centers parents over their children, draws elbow connectors,
and gives root cards a light-gray fill. The complete bounded labels remain in
the searchable and selectable fixed-page text layer. Linear, cyclic,
ambiguous, disconnected-cycle, crowded, and otherwise unsupported graphs keep
the text-list fallback; that path indents only unambiguous parent chains up to
eight levels. Per-slide diagram count, per-diagram point and connection counts,
and per-point text length are capped. Reader does not evaluate layout-specific
algorithms, diagram styles, color schemes, or quick styles, so this is a
structural hierarchy view rather than full SmartArt fidelity. Representative
presentation and pinned-KOReader comparisons remain open.

Common preset shapes include rounded rectangles, triangles, diamonds, parallelograms, trapezoids, pentagons, hexagons, octagons, four/five/six/eight-point stars, hearts, lightning bolts, plus signs, chevrons, directional arrows, and the common flowchart alternate-process, decision, display, document, extract, input/output, magnetic-disk, magnetic-drum, magnetic-tape, manual-operation, multidocument, merge, offline-storage, off-page-connector, online-storage, punched-card, punched-tape, preparation, sort, terminator, manual-input, collate, delay, connector, predefined-process, internal-storage, summing-junction, and OR nodes. The flowchart nodes use their corresponding bounded geometries: alternate-process uses a rounded rectangle and terminator uses its bounded capsule geometry; decision and sort use diamonds, with sort divided by a horizontal stroke; display has a sloped left edge and curved right cap; document uses a wavy lower edge; magnetic-disk and magnetic-drum use horizontal and vertical cylinder profiles; magnetic-tape uses a bounded reel mark; manual-operation narrows toward the bottom; multidocument exposes two offset back sheets behind a wavy-front page; offline-storage uses a trapezoid; online-storage has a rounded left side; punched-card clips its upper-left corner; punched-tape uses bounded upper and lower waves; input/output uses a parallelogram; preparation uses a six-sided outline with 20% top/bottom insets; extract/merge use opposite triangle directions; off-page connector uses a downward-pointing pentagon; manual input uses a sloped-top quadrilateral; collate uses an hourglass; delay uses a D-shaped path; and connector uses an ellipse; predefined-process adds paired internal bars; internal-storage adds its divided grid; summing-junction draws a diagonal cross inside an ellipse; and OR draws a vertical/horizontal cross inside an ellipse. Flowchart process remains the standard rectangle. Default frames follow the published [ECMA-376 preset geometry definitions](https://dev.ecma-international.org/publications-and-standards/standards/ecma-376/). Supported presets preserve solid fills, bounded linear and path gradients, the bounded 54-preset pattern fills, preset/custom dash arrays and round-dot caps on shape outlines, and bevel/round/miter joins with bounded miter limits. Selected presets apply bounded direct `a:gd fmla="val N"` adjustments for rounded corners, insets, star radii and arrow proportions; formula-based preset guides remain unsupported. Custom shapes support up to 32 bounded paths per shape, each with move, line, cubic/quadratic Bezier, elliptical-arc and close commands, plus a bounded subset of `avLst`/`gdLst` guide formulas evaluated in that path’s coordinate space. Elliptical arcs convert to at most four cubic segments, and `<a:rect>` guide coordinates adjust text insets using the first path’s coordinate space. Each path keeps its own fill and stroke flags. Custom path fills support `norm`, `none`, `lighten`, `lightenLess`, `darken`, and `darkenLess`; shade modes use bounded translucent white/black overlays on the resolved shape fill, so their exact Office shade values remain unverified. Unsupported commands, formulas and malformed paths are omitted with the whole custom geometry instead of becoming rectangles. Aggregate path commands, points and encoded data are capped at 512, 512 and 32 KiB, respectively; the path count is capped at 32, and coordinates remain inside the shape box. Gradients, patterns, and strokes retain the shape path and inherit the group transform. Rectangular path gradients use up to 128 bounded color bands between a clipped focus rectangle and the containing cell; signed outsets are clipped before band generation, and smoothness remains unverified. Compound shape outlines use bounded parallel paths for line, rectangle, and ellipse presets. Line shapes render bounded DrawingML head/tail markers for triangle, stealth, diamond, oval and open-arrow types, with small/medium/large sizing and inherited group transforms. Marker dimensions are capped at 48 logical pixels; joins and marker geometry await visual comparison. Full preset formula evaluation and less common preset families remain unsupported.
PPTX shape outlines map DrawingML `bevel`, `round` and `miter` joins to the
corresponding XPS path joins. Explicit `a:miter/@lim` values use DrawingML's
thousandths-of-a-percent units and become XPS miter-to-half-stroke ratios,
clamped to 1–128; absent or invalid limits retain the XPS renderer default.
This cap bounds acute-corner expansion. Microsoft documents the [DrawingML
miter limit](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/7bd817fb-79cf-4789-b733-4a29f032f5b7),
[XPS join styles](https://learn.microsoft.com/en-us/windows/win32/api/xpsobjectmodel/ne-xpsobjectmodel-xps_line_join),
and [XPS miter-limit ratio](https://learn.microsoft.com/en-us/windows/win32/api/xpsobjectmodel/nf-xpsobjectmodel-ixpsompath-getstrokemiterlimit).
Pixel comparison remains open.

Microsoft documents the Office picture relationship extension [here](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-odrawxml/7e1f1524-1569-4aa2-a6c9-aab2d855bd48): an `asvg:svgBlip` may reference an embedded SVG while the main `a:blip` carries a PNG compatibility image. Reader reads only local embedded relationships, prefers the SVG, and retains the raster fallback. SVG input is capped at 256 KiB, each raster is limited by Reader's 2,048-side/2,097,152-pixel renderer bounds, the presentation-wide SVG raster budget is 8,388,608 pixels, and the generated image is limited to 2 MiB.

Direct DrawingML `schemeClr` references use the presentation theme's standard
dark/light, accent, hyperlink, and followed-hyperlink palette slots, including
the semantic `tx1`/`bg1` and `tx2`/`bg2` aliases. This applies to slide
backgrounds, shape fills/strokes, and text runs. The related slide master's
`clrMap` resolves all twelve theme aliases, and a slide's `clrMapOvr` can
override that mapping. Microsoft's [master color-map definition](https://learn.microsoft.com/en-us/office/open-xml/presentation/working-with-handout-master-slides#colormap-class)
describes this theme-slot remapping. Common RGB channel, tint/shade,
grayscale/inversion, alpha, and HSL hue/saturation/luminance transforms are
applied in source order,
with a 64-operation cap per color. HSL absolute values, signed offsets, and
modulation are supported; modulation is bounded and permits values above 100%.
Hue uses DrawingML's 1/60,000-degree units. See Microsoft's [hue transform
definition](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.hue?view=openxml-3.0.1)
and [color modulation examples](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-docx/10a451b3-6054-4e0a-b1b2-b68fe9316533).
Nested groups apply bounded child-coordinate translation, nonuniform scale,
rotation, and reflection to contained shapes, text, pictures, and tables. A
bounded `a:effectLst/a:alphaModFix` value applies one opacity to the composited
group. The same bounded effect on a slide shape's `p:spPr` applies one opacity
to a shape's composited fill, outline, and text, or to a picture and its accessible description. Percentages must be finite
and within 0–100%; malformed and out-of-range values are ignored. Group nesting
is limited to 16 levels, 1,024 groups per slide, and scale factors from 1/256×
through 256×. Groups with missing or out-of-range transforms are skipped.
Direct DrawingML `outerShdw` effects on filled slide shapes are drawn beneath
their preset or custom path, preserving bounded color transforms, alpha,
direction and distance. Blur uses a capped translucent outline approximation.
Shape-style `effectRef` values also resolve bounded theme outer-shadow styles
and their placeholder color. Direct and theme-referenced `glow` effects draw a
rounded outline around bounded preset/custom paths, with radius, color and
alpha caps. This is an e-ink vector approximation. Reflection, soft-edge,
inner-shadow, group shadows and other visual effects remain unsupported. Theme
font resolution and other inherited styles are described below.

Slide shapes also resolve bounded `p:style` `fillRef`, `lnRef`, `effectRef`,
and `fontRef` values through theme fill, background-fill, line, effect, and font
styles. Reference colors override theme fill/line colors and placeholder colors
in supported gradient and pattern fills. `fontRef` supplies the major/minor
Latin family and shape text color beneath direct run, paragraph, and list
formatting. Direct shape fill and line properties take precedence; explicit
`noFill`, `blipFill`, and `grpFill` suppress fill-reference fallback. Index
zero clears a fill, and missing or malformed references are omitted. Shape-
style visual parity and unsupported fill variants remain open. Microsoft
documents the shape-style references in [`ShapeStyle`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.presentation.shapestyle?view=openxml-3.0.1),
and the fill and line index rules in [`FillReference`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.fillreference?view=openxml-3.0.1)
and [`LineReference`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.linereference?view=openxml-3.0.1).

Standalone PresentationML connector shapes (`p:cxnSp`) use the same bounded
geometry and outline renderer as ordinary shapes. Straight `line`, `lineInv`,
and `straightConnector1` presets support horizontal/vertical zero extents.
Bent and curved routes cover `bentConnector2` through `bentConnector5` and
`curvedConnector2` through `curvedConnector5`. Their bounded `adj` values
position the bends, and preset endpoint markers follow the route's terminal
segment. Custom paths derive their endpoint marker directions from the first
and last usable line, Bezier, or arc tangents. Preset and custom connector
geometry retain direct or theme-referenced line styles and inherited group
transforms. Unknown connector presets remain unsupported and are omitted
instead of being shown as rectangles, while any connector text remains
readable. Microsoft lists the connector presets in
[`ShapeTypeValues`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.shapetypevalues?view=openxml-3.0.1).
The stored route is drawn; this fixed-page reader does not re-anchor connectors
when connected shapes move.

Simple DrawingML tables with a grid and cell text are placed at their slide
frame coordinates. Text remains searchable and selectable. `gridSpan` and
`rowSpan` expand cell geometry across the declared columns and rows; hidden
`hMerge` and `vMerge` continuation cells are consumed without drawing duplicate
content. Cell paragraphs preserve each text run's size, color, typeface,
bold/italic style, baseline shift, underline/strike decoration, and link while
wrapping mixed-style text across the cell. Cell-level vertical anchoring,
paragraph alignment and indent, paragraph before/after spacing, explicit
point/percent line spacing, direct solid fills, and solid, supported preset-
dash, bounded custom dash-stop, and compound-line border edges are preserved.
Reader loads bounded table-style definitions through the presentation
relationship and applies the selected style's whole-table, enabled horizontal
and vertical bands, first/last rows and columns, and corner regions. Supported
style properties include table-wide solid, bounded linear-gradient, and pattern backgrounds from direct table properties or `tblBg/fill` style entries; a direct background replaces the table-style background and explicit `noFill` clears it. `tblBg/fillRef` resolves `fillStyleLst` indexes 1–999 and every present `bgFillStyleLst` entry at indexes 1001 and above; 0 and 1000 mean no fill. Unsupported theme fill entries retain their index so later supported entries resolve correctly. The theme part remains bounded by Reader's 2 MiB XML and 200,000-node limits. A reference color overrides solid fills and substitutes `phClr` placeholders in gradient/pattern styles; explicit non-placeholder colors retain the theme style values. Microsoft defines this background as a shape spanning the whole table and specifies the reference index ranges ([table background](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.tablebackground?view=openxml-3.0.1), [fill reference](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.fillreference?view=openxml-3.0.1), [table style](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.tablestyle?view=openxml-3.0.1)). Whole-table and conditional cell styles support solid, bounded linear-gradient, and all 54 DrawingML pattern fills, solid borders, and the DrawingML preset
dash values `solid`, `dot`, `sysDot`, `dash`, `sysDash`, `dashDot`,
`sysDashDot`, `sysDashDotDot`, `lgDash`, `lgDashDot`, and `lgDashDotDot`.
Direct and themed line borders also support DrawingML compound values `sng`,
`dbl`, `thickThin`, `thinThick`, and `tri`. The bounded renderer draws centered
parallel strokes whose combined extent stays within the declared line width;
unsupported values use the single-line default. This is a portable line-
geometry approximation, and compound-line pixel parity remains open.
Preset patterns map to bounded XPS dash/gap arrays relative to stroke thickness;
dot presets use round dash caps. This is a portable approximation of DrawingML
appearance, and exact pattern parity remains open. Unknown dash presets omit
that border edge. Linear gradients preserve ordered, alpha-aware stops (up to 32),
DrawingML direction, and the scaled/unscaled angle behavior. Circular `a:path`
gradients use a centered elliptical XPS radial brush with the same bounded
stops, with signed 32-bit DrawingML `fillToRect` center-shade rectangles painted
in the first stop color and clipped to the cell before emission. Rectangular and table-
cell shape paths use up to 128 bounded vector bands with interpolated alpha-aware
colors. Signed focus outsets are clipped to the cell before the bands are built;
rectangular bands are emitted as non-overlapping edge strips, avoiding compound-
path winding ambiguity. This remains a portable approximation of the path shade.
Malformed or inverted focus rectangles (where opposing offsets exceed 100%)
retain the first-stop fallback. Larger valid signed offsets remain supported and
are clipped to cell bounds before they reach the fixed-page renderer. DrawingML
focus offsets use signed `ST_Percentage` values ([fill-to-rectangle semantics](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.filltorectangle?view=openxml-3.0.1),
[32-bit percentage value](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.percentagetype.val?view=openxml-3.0.1)).
Smooth-gradient and pixel parity remain open. Direct cell fills override
table-style fills. Pattern fills preserve foreground and
background alpha colors in bounded repeating vector tiles; the 54 preset names
are recognized, with percentage, line, grid, check, diagonal, diamond and
decorative families mapped to fixed-size geometry. Complex decorative tile
art and pixel-level parity remain approximations. DrawingML allows gradient
fills in table styles, measures the color-change angle clockwise, and scales
the direction by the cell dimensions when requested ([table-fill properties](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.fillproperties?view=openxml-3.0.1), [path-gradient focus rectangle and signed outset semantics](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.filltorectangle?view=openxml-3.0.1),
[linear-gradient angle](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.lineargradientfill.angle?view=openxml-3.0.1),
[pattern presets](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.presetpatternvalues?view=openxml-3.0.1)). Supported
table-style text properties include colors, Latin major/minor theme-font
references, and bold/italic defaults. Conditional regions apply in DrawingML
precedence order: whole table, row bands, column bands, last then first column,
last row, bottom-right then bottom-left, first row, top-right then top-left.
Corner styles apply only when both corresponding row and column toggles are
enabled. Direct `tcPr` fill/border values override the table style. This order
and corner gating follow Microsoft's [DrawingML table-style precedence](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/90de4085-5fbf-47a7-bc37-d59509481d0a)
and [TableStyle definition](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.tablestyle?view=openxml-3.0.1). An explicit DrawingML `noFill` border clears a less-specific region or
internal border, and direct cell `noFill` clears the inherited table-style edge.
Direct `lnTlToBr`/`lnBlToTr` cell properties and table-style
`tl2br`/`tr2bl` properties draw the corresponding diagonal cell borders with
the same bounded line color, width, and dash support. Table-style `insideH`
and `insideV` rules draw only on internal edges within the active whole-table,
row-band, column-band, first/last-row, or first/last-column region; direct cell
edges retain precedence. Table-style `lnRef` borders resolve a bounded theme
line style (up to 64 entries), including its width and supported dash preset;
the reference's DrawingML color overrides the theme line color. Index zero,
missing entries, and malformed references omit the edge. Table-style background `fillRef` indexes resolve against the bounded theme fill lists, with solid-fill color override. Table-style and direct table `effectLst`/`effectDag` paths render a bounded `outerShdw`: shadow color transforms and alpha are retained, direction/distance are converted to a capped offset, and blur is approximated with a capped translucent outline. This is a rendering approximation; blur softness and pixel parity remain open. Table-background `effectRef` resolves bounded theme outer-shadow styles; other `effectRef` cases, table effect kinds, and non-placeholder gradient/pattern color changes remain unsupported, as do style-specific advanced typography, row/column resizing, and exact table layout. Microsoft describes table background effect references in [`tblBg`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.tablebackground?view=openxml-3.0.1), effects in [`effect`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.effectpropertiestype?view=openxml-2.16.0), and direct table effect lists on [`tblPr`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.tableproperties?view=openxml-3.0.1). Reader emits each shared grid edge once; where both adjacent cells provide a visible border, the greater stroke width wins and equal widths prefer the later cell in reading order (right or lower). If only one side has a visible border, that border is emitted. The deterministic width/tie policy remains an approximation until compared with PowerPoint and pinned KOReader. Direct and themed lines
also accept bounded DrawingML custom dash stop lists: up to 32 dash/gap pairs,
each at most 256 stroke-width units. Values are converted from DrawingML's
thousandth-percent lengths into XPS stroke-relative dash arrays; empty, zero,
malformed, or oversized lists omit that edge. See
Microsoft's [DrawingML preset line dash values](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.presetlinedashvalues?view=openxml-3.0.1)
and [XPS dash-array thickness units](https://learn.microsoft.com/en-us/dotnet/api/system.windows.shapes.shape.strokedasharray)
plus [dash-cap behavior](https://learn.microsoft.com/en-us/dotnet/api/system.windows.shapes.shape.strokedashcap),
[DrawingML table-cell properties](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.tablecellproperties?view=openxml-3.0.1),
and [table-style cell borders](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.tablecellborders?view=openxml-3.0.1),
[LineReference documentation](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.linereference?view=openxml-3.0.1),
[DrawingML compound line values](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.compoundlinevalues?view=openxml-3.0.1),
and Microsoft's [DashStop documentation](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.dashstop?view=openxml-3.0.1).

Chart frames support cached-data 2D clustered column and bar charts plus
standard and stacked/percent-stacked line, area, pie, doughnut, and XY scatter charts. The converter follows the slide's internal chart
relationship and draws bounded bars or line segments, grid lines, series-color
swatches, chart title, category and series labels, and value labels when the
chart has room. Line charts preserve missing-value gaps and optional circular
markers. Stacked and percent-stacked line charts accumulate positive and negative
boundaries independently for each category, normalize each sign to 100% in
percent mode, and break only the affected series path at missing values. Area charts use translucent series fills and split filled regions at
missing values; their outlines and labels remain visible. Pie charts draw
positive cached values as slices, honor `varyColors`, use explicit data-point
colors when supplied and theme colors otherwise, and label categories with
percentages when the chart has space. Doughnut charts use cached values and
labels, honor a bounded 10–90% hole size, and draw multiple data series as
concentric rings. Missing or nonpositive pie/doughnut values do not create
slices. XY scatter charts map cached numeric x/y pairs to numeric axes and support marker, straight-line, and straight-line-with-marker styles; a missing coordinate breaks the connecting line. Text labels remain searchable and selectable. Charts are capped at 32 frames per slide, 16 series per chart, and 128 points per series.
Stacked and percent-stacked column/bar charts accumulate positive and negative
series separately; percent stacks normalize each sign to its own 100% range per
category. Stacked and percent-stacked area charts use the same per-category
positive/negative accumulation and percent normalization. Missing cached values
split each series' filled regions. A bounded 2D standard or stacked/percent-stacked
column plus standard, stacked, or percent-stacked line combo is rendered when the groups share the same
categories; stacked columns preserve positive/negative accumulation and
per-category percent normalization. Standard or stacked/percent-stacked
area groups render with standard, stacked, or percent-stacked line groups when both
groups share a category axis; their value axes may be shared or separate, with a bounded right-side scale
for a separate line axis. Standard or stacked/percent-stacked columns can also be combined with standard,
stacked, or percent-stacked areas when the groups share a category axis. Column
stacks retain positive/negative accumulation and per-category normalization; each
group uses its shared or secondary bounded value scale, including right-side
labels when the area axis is on the right. Two area groups render together when
they share a category axis; they can share a value axis or use separate bounded
scales with right-side labels for the right axis. Stacked boundaries, area fills,
line markers and missing-value gaps are retained. Shared-axis charts use one numeric range.
Explicit finite axis minima and maxima are honored. Missing line
values break the line. Mixed chart combinations are limited to supported column/line, column/area, area/area, and area/line subsets, plus one column group with up to seven standard-line groups when categories, axis IDs and marker mode match; other three-or-more-group combinations, smoothed scatter, 3D charts,
uncached or external workbook data, calculated formulas, and advanced axis
formatting are not implemented; unsupported chart kinds fall back to the first
supported group.

Text shapes honor direct paragraph spacing before and after and explicit line
spacing expressed in points or percent. Per-run DrawingML `baseline` values
shift glyphs relative to their font size; direct run properties take precedence
over paragraph default-run properties, and offsets are clamped to ±100%. Search
and selection continue to use the unshifted text. Spacing is bounded before
positioning glyphs. Direct and per-shape list-style bullet markers and ordered
lists use the declared paragraph level. Marker definitions, font/color,
alignment, left and right margins, first-line indent, before/after spacing, line spacing,
and hanging-indent metrics can fall back through matching layout/master
placeholders and the master `titleStyle`, `bodyStyle`, or `otherStyle` list
levels. List-level defaults include text size, bold/italic/underline/strike,
color and typeface alongside the marker. More local slide and shape styles take
precedence, and direct `buNone` suppresses inherited markers. Bounded Arabic,
alphabetic and Roman numbering is supported. Numbering is capped at 1,000,000;
Roman numerals are limited to 1–3,999. Bullet size follows text or uses bounded points/percentage values, with paragraph and level overrides ahead of master defaults. The accepted percentage range is 25–400% and points are capped to 1–400 pt before the renderer limit. See Microsoft’s [percentage](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.bulletsizepercentage?view=openxml-2.8.1) and [points](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.bulletsizepoints?view=openxml-3.0.1) definitions. Other inherited paragraph/run styling remains incomplete.

DrawingML `marR` paragraph margins reduce the available wrap and alignment width
for slide text and table-cell paragraphs. Direct paragraph values override the
matching list-level value, which overrides the inherited master default; values
are bounded to the slide coordinate range.

When a slide shape has a placeholder but no local transform, Reader uses the
matching placeholder geometry from that slide's layout. If the layout omits
that placeholder, bounded geometry and basic text defaults fall back to the
related master placeholder; explicit layout values override the master. Layout
and master paragraph defaults for font size, bold/italic/underline/strike, and
direct theme color are inherited as fallbacks. List-level text defaults from
layout/master placeholders and master `txStyles` are inherited for list
paragraphs. Reader also resolves the
presentation theme's major/minor Latin, East Asian and complex-script font
families for text runs, table cells and layout/master placeholder defaults,
including `+mj-*` and `+mn-*` references. Named families are passed through to
the Reader font resolver; a missing device font falls back through the configured
font stack. Bounded script-specific theme font entries (`a:font/@script`) are
resolved from the run's `lang` tag for Japanese, Simplified/Traditional Chinese,
Korean, Arabic, Hebrew, Indic scripts, Thai, and other listed script families;
unknown languages retain the generic theme family. Each major/minor font scheme
reads at most 64 script entries. Supported master `txStyles` `<a:defPPr>`
paragraph and run defaults apply to ordinary paragraphs and underlay each of the
nine `<a:lvlNpPr>` levels; paragraph and level values retain precedence. Other
master paragraph attributes and inherited styles outside this supported subset
remain unresolved.

The conversion intentionally does not execute or extract package contents to
Documents. It does not yet resolve remaining master or layout styles, group
opacity/effects and
unsupported group interactions, complex DrawingML effects, advanced typography, remaining table fill/border effects, other chart kinds, and native SmartArt layout/rendering,
speaker notes, audio/video, transitions, animations, macros, or embedded
objects. Exact typography, line wrapping, crop and shape fidelity, accessibility
text for images, representative real-presentations, and the pinned KOReader
comparison remain open. For supported slide pictures, bounded
`p:cNvPr/@descr` (falling back to `@title`) is included as zero-opacity,
positioned text at the image origin. This makes descriptions available to the
fixed-page text layer for search and selection/copy without changing slide
pixels. Each description is limited to 1,024 Unicode characters and counts
against positioned-run and page-output caps; broader accessibility parity
remains unverified. Unsupported optional raster pictures are skipped while
readable slide content remains available. A malformed or out-of-bounds package
is rejected.

The fixed-page adapter reuses Reader's existing ZIP, XML, image, and XPS
dependencies; it adds no third-party package or license notice. The generated
fixed-page package exists only in memory.

Limits: 16 MiB input, 64 MiB declared package expansion, 1,024 ZIP entries, 512
slides, 2 MiB per XML part, 1,024 layout placeholders, 512 table rows, 128
table columns, 4,096 table cells, 32 MiB generated fixed-page output, 2 MiB generated
content per slide, 10,000 text paragraphs, 10,000 positioned text runs per
slide, 128 unique raster images at 2 MiB each and 8 MiB total, and 100,000 text
characters per paragraph. Duplicate paths, unsafe paths, encrypted entries,
unsupported compression, out-of-package relationships, and unsupported
relationship schemes are rejected or ignored.

Regression coverage for fixed canvas size, positioned text, slide-title
contents, safe links, theme colors/transforms (including HSL hue, saturation,
and luminance), major/minor theme-font resolution and safe family bounds,
direct and inherited list markers, list-level text defaults, numbering formats
and hanging marker placement,
master-map relationship loading and override precedence, language-specific theme
font selection, grouped shape coordinate
transforms, layout placeholders, table-style relationship parsing, theme defaults,
band/row/corner region precedence, doughnut hole/ring geometry, merged-cell
geometry/anchoring, and paragraph spacing has been authored
but not run. Real-presentation
inspection, malformed-input and performance checks, desktop simulation, and
pinned KOReader rendering comparisons remain queued for the planned verification
pass.
