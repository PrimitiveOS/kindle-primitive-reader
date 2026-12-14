# XLSX reading subset

Reader opens macro-free `.xlsx` workbooks as read-only, reflowable text. It follows workbook sheet order and exposes
each worksheet in Contents. Non-empty rows appear as cell references and values. Shared and inline rich strings,
booleans, stored text/error/date values, cached formula results, and bounded internal or HTTP(S) hyperlinks are
supported. Formula expressions are shown as text when present; Reader never calculates formulas or changes the
workbook.

The importer reads workbook, worksheet, style and shared-string relationships instead of assuming fixed package
paths. Cell styles resolve the `cellXfs` entry through its `xfId` base in `cellStyleXfs`; the bounded number-format
reader honors `applyNumberFormat`. It formats these common built-in IDs: 1–4, 9–10, 14–22, 37–40, 45–46 and 49.
Bounded custom format codes cover fixed decimal values, digit grouping, percentages, common year/month/day and
hour/minute/second formats, elapsed `[h]` values, AM/PM times, and parenthesized negative sections. Dates are shown
as ISO calendar dates; times use a stable numeric clock representation. The workbook's 1900 or 1904 date system is
respected, including Excel's compatibility serial for 1900-02-29. A merged range is identified on its top-left
reading cell (for example, `B4:C4:`); the importer does not reproduce the range's visual geometry.

This is a reading view, not an Excel layout engine. It renders supported embedded PNG, JPEG and GIF pictures from
one-cell and two-cell worksheet drawing anchors at their starting row. Picture alternative text uses the bounded
`cNvPr/@descr` description, falling back to `@title`, with a 1,024-character limit; unnamed pictures use a generic
label. Picture width, height, crop, exact column position and overlap are not reproduced. Local chart relationships
are read as searchable text rows near their anchor row: Reader shows a chart title and type, series names, category
labels, and cached values for supported 2D chart groups. Numeric chart caches use their bounded `formatCode` and the
workbook's 1900/1904 date system when the code matches Reader's supported number-format subset; unsupported codes
leave cached numbers in their stored form. It does not draw chart geometry or recalculate formulas;
charts without cached values show an explanatory message. The chart reader is bounded to 128 charts per workbook,
32 series per chart, 512 points per series, 8,192 value points per workbook, and 256 characters per chart label.
Text-bearing SpreadsheetDrawing shapes retain bounded DrawingML paragraph/run text and any nonempty description or
title at their starting row and column, as a separate reflowable text row. Shape geometry, fills, borders, transforms,
and overlap are not rendered. Each extracted shape label is limited to 2,048 characters and shares the 2,048-anchor
workbook cap. For SmartArt graphic frames, Reader follows the internal `diagramData` relationship and extracts up to
128 text-bearing points in data order per diagram; each point is limited to 512 characters and appears at the diagram's
starting row and column. Bounded `parOf` connections indent the point labels by their parent depth, capped at eight
levels; ambiguous or cyclic parent chains stay unindented. Native SmartArt layout, connector geometry, colors, and
styles are not reproduced.
The importer does not reproduce locale-specific separators, currency symbols, number-format colors or quoted literal
text, scientific/fraction formats, column-width overflow, conditional formatting or full spreadsheet cell styling.
Unsupported formats fall back to the stored numeric value. Vector-shape geometry, native SmartArt layout/style,
audio/video, pivot tables,
macros, external workbooks and print layout are not rendered. It does not evaluate formulas. These behaviors and the
supported subset still need comparison with pinned KOReader on representative workbooks; authored regression
coverage has not yet been run.

The importer's package and work bounds are:

- 32 MiB compressed input, 64 MiB declared expansion and 1,024 ZIP entries.
- 4 MiB per XML part (8 MiB for shared strings), 256 worksheets, 200,000 cells, 100,000 non-empty rows and 1,024
  merged ranges per worksheet.
- 16,384 cell/base styles, 1,024 custom number formats, 255 bytes per custom format code, 64 KiB per cell and 8 MiB
  rendered XHTML.
- 64 drawing relationships per worksheet, 2,048 picture/chart/text-shape anchors, 128 SmartArt diagrams per workbook,
  128 points per diagram, 512 characters per point, 128 unique raster images, 2 MiB per image and
  8 MiB combined image data.
- 128 charts per workbook, 32 series per chart, 512 points per series, 8,192 cached value points per workbook, and
  256 characters per chart label.

Workbook relationships identify worksheet, style, drawing and chart parts; chart series are read from cached
`strCache`/`numCache` values, never from formula evaluation. Numeric cache `formatCode` values are interpreted by the
same bounded formatter used for worksheet cells. See Microsoft's
[SpreadsheetML document structure](https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/structure-of-a-spreadsheetml-document?tabs=cs),
[chart number-cache structure](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.charts.numberingcache?view=openxml-3.0.1),
[chart number format codes](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.charts.formatcode?view=openxml-3.0.1),
[inserting a chart into a spreadsheet](https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/how-to-insert-a-chart-into-a-spreadsheet),
[cell-format inheritance and `xfId` / `applyNumberFormat`](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.cellformat),
and [number-format IDs and codes](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/17d11129-219b-4e2c-88db-45844d21e528). The
[ECMA-376 Office Open XML standard](https://dev.ecma-international.org/publications-and-standards/standards/ecma-376/)
defines the package formats; diagram hierarchy follows the published [connection types](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.diagrams.connectionvalues?view=openxml-3.0.1)
and Microsoft's [single-parent constraint for diagram nodes](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/7eaf0521-721d-405f-8e0b-133f4e81fc43).
