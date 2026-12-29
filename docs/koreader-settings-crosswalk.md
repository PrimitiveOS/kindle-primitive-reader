# KOReader reading-settings crosswalk
Written for: the Reader maintainers choosing and verifying parity work.

This maps every control in KOReader's two bottom-menu definitions to Reader: `frontend/ui/data/creoptions.lua` (reflowable books through CREngine, 24 controls) and `frontend/ui/data/koptoptions.lua` (PDF, DjVu, comics and scans, 34 controls), both at commit `9192014d8bd82a91dc1012473be0f238dedfdb54`. Together they are the 58 identifiers in the [coverage audit](koreader-coverage-audit.md) row "Reflow and fixed-page control definitions". Rows follow file order. The number after each name is the line of its `name =` in the pinned file. Defaults named `D...` come from the pinned `defaults.lua`. Reader paths are relative to the repository root, and a cited line is one that was read for this table. "Found in code" is not a runtime test; the gap ID says what verification is still open. The conventions follow the [dispatcher crosswalk](koreader-dispatcher-crosswalk.md).

Persistence. KOReader saves every control per book (`copt_*` and `kopt_*` in the book's settings) and, through "Save as default", as a global default. Reader saves reflow controls per book in `BookPreferences` (`src/library.rs:649`) and fixed-page controls per book in `FixedPreferences` (`src/library.rs:966`). Both have separate global and folder templates in `src/document_defaults.rs` ([document defaults](document-defaults.md)). A row says so only when Reader differs from this rule.

How to read the dispositions:

- `matched`: same values and default, found in code.
- `matched-values`: the control exists, but its values, default or shape differ. The row says how.
- `partial`: the control exists but misses a named part.
- `missing`: in scope, but no counterpart was found. The row says what was searched.
- `launcher`: owned by Primitive Launcher, the Kindle system layer (theme and night mode, front light, rotation lock, Wi-Fi).
- `excluded`: out of scope by the plan's direction reset, or hidden by KOReader itself on the Oasis 3 (`show = false`, or a device check that fails).
- `divergence`: a recorded intentional difference (I-1, I-2 or a plan decision).

## Summary

| Disposition | creoptions | koptoptions | Total |
| --- | --- | --- | --- |
| `matched` | 18 | 23 | 41 |
| `matched-values` | 1 | 5 | 6 |
| `partial` | 0 | 0 | 0 |
| `missing` | 0 | 0 | 0 |
| `launcher` | 0 | 1 | 1 |
| `excluded` | 0 | 4 | 4 |
| `divergence` | 5 | 1 | 6 |
| Total | 24 | 34 | 58 |

The open choices are the 13 `matched-values` rows, the two `partial` rows (page crop selector, OCR language) and one `missing` row (background cleanup). Most `matched-values` rows are default differences: page margins, render mode, fixed-page view mode, page gap, scan reflow alignment and scan reflow text size.

## creoptions.lua (reflowable books)

| KOReader control (name) | Values and default in KOReader | Reader counterpart (file:line) | Reader values and default | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- | --- |
| `rotation_mode` (55) | Four screen rotations. Default upright. Saved per book when rotation is not locked. | Screen orientation and Landscape rows (`src/app/bottom_config.rs:218`, `:229`), Keep orientation (`:245`). Enum at `src/reading_controls.rs:1678`. | Follow Launcher, Upright, Upside down; Landscape left and right only where the book has a landscape layout (`src/app/reading_orientation.rs:221`). Default Follow Launcher (`src/reading_controls.rs:1679`). | `matched-values` | Extra Follow Launcher choice is the default. Rotation lock itself is the Launcher's. Same row serves fixed pages. |
| `visible_pages` (103) | Two columns off or on (1, 2). Default 1. Enabled only in page mode. | Pages: One page, Two pages (`src/app/bottom_config.rs:440`), hidden in scroll and vertical text (`:433`). | One page or Two pages. Default one (`BookPreferences.facing_pages`, `src/library.rs:682`, derived default false). | `matched` | N-9. Label shows "single view here" when the screen cannot fit two pages. |
| `h_page_margins` (134) | Nine stops 5–140 logical units (`defaults.lua:107-115`). Default 10/10 (`:108`). Fine editor 0–140, step 1, hold 5. | L/R preset (`src/app/bottom_config.rs:596`), L/R margins steppers and editor (`:610`, `:1664`). Stops at `:1721`. Scaling at `src/app/character_page_settings.rs:23`. | Same nine stops, scaled by the short screen edge / 600. Default 54 px at each edge (`src/lib.rs:558`); Reset margins also gives 54 px (`docs/reflow-page-margins.md`). | `divergence` | Owner decision 2026-12-17: keep 54 px. |
| `sync_t_b_page_margins` (179) | Off or on. Default off. | Top and bottom: Independent, Linked (`src/app/bottom_config.rs:673`). | Same two states. Default unlinked (`src/lib.rs:562`). | `matched` | N-11. Linking sets both edges to their middle value. |
| `t_page_margin` (195) | Nine stops 5–140 (`defaults.lua:118-126`). Default 15 (`:120`). Dual top/bottom editor 0–140. | Top presets and Top row (`src/app/bottom_config.rs:611`, `:627`), edge editor (`:1688`). | Same nine stops, plus ±1 unit and ±12 px steps and a Set editor. Default 54 px (`src/lib.rs:558`). | `divergence` | Owner decision 2026-12-17: keep 54 px. |
| `b_page_margin` (248) | Nine stops 5–140 (`defaults.lua:129-137`). Default 15 (`:131`). | Bottom presets and Bottom row (`src/app/bottom_config.rs:642`, `:658`). | Same as top. Default 54 px (`src/lib.rs:558`). | `divergence` | Owner decision 2026-12-17: keep 54 px. |
| `view_mode` (305) | Page or continuous. Default page (`DCREREADER_VIEW_MODE`, `defaults.lua:33`). | Reading mode: Page turns, Scroll (`src/app/bottom_config.rs:390`, `:1645`). | Page turns or Scroll. Default page turns (`BookPreferences.scroll`, `src/library.rs:681`, derived default false). | `matched` | Hidden for vertical text. |
| `block_rendering_mode` (317) | Legacy, flat, book, web. Default book (2). Every CREngine format. | Render mode and New-book mode (`src/app/bottom_config.rs:411`, `:421`). Enum at `src/publisher_render_mode.rs:17`. | Reader, Legacy, Flat, Book, Web. Default Reader, Reader's own layout (`src/publisher_render_mode.rs:19`). EPUB only (`src/app/bottom_config.rs:406`). | `divergence` | Owner decision 2026-12-17: keep Reader mode as the default. |
| `render_dpi` (332) | Off, 48, 96, 167, 212, 300. Default 96. Fine editor. | Zoom (dpi) and Custom zoom (`src/app/bottom_config.rs:902`, `:919`). Presets at `src/lib.rs:235`. | Same six presets, custom 0–300 (`src/lib.rs:238`). Default 96 (`src/lib.rs:557`). | `matched` | No gap row. |
| `line_spacing` (361) | 13 presets 70–130% (`defaults.lua:140-152`). Default 100%. Fine 50–200%, step 1, hold 5. | Line spacing rows and Fine row (`src/app/bottom_config.rs:483`, `:520`). Presets at `src/lib.rs:243`. | Same 13 presets, 50–200% editor. New-book default 100% (`src/library.rs:740`, `src/lib.rs:245`). | `matched` | N-12, G-14. |
| `font_size` (416) | 11 sizes 12–44 (`defaults.lua:102`). Default 22 (`:103`). | **Text › Type › Font size**. Tap the [segmented bar](../src/app/font_meter.rs) for a preset or hold a segment to make it the default for new books. | [Same eleven sizes](../src/logical_font.rs) 12, 16, 20, 22, 24, 26, 28, 30, 34, 38 and 44. Default 22. Tap the number to enter a value from 12 to 255. | `matched` | No gap row. |
| `font_fine_tune` (428) | Decrease or increase by 0.5. | Tap − or + on the same bar or in the [decimal editor](../src/app/logical_font.rs). Hold either button for a larger step. | ±0.5 per tap, ±4 per hold. Swiping the bar adjusts the size in half steps. | `matched` | G-15. |
| `word_spacing` (457) | Small {75,50}, medium {95,75}, large {100,90} (`defaults.lua:164-166`). Default medium. Fine: scaling 10–500, reduction 25–100. | Word spacing row and More (`src/app/bottom_config.rs:700`, `:720`). Values at `src/word_spacing.rs:15`. | Same three pairs; editor 10–500 and 25–100 (`src/word_spacing.rs:29`). New-book default medium (`src/library.rs:741`). | `matched` | F-9. Hidden for vertical text. |
| `word_expansion` (500) | None 0, some 5, more 15 (`defaults.lua:171-173`). Default 0. Fine 0–20. | Word expansion and Fine tune (`src/app/bottom_config.rs:746`, `:761`). | Same three, fine ±1 to 20. Default 0 (`src/lib.rs:587`). | `matched` | No gap row. |
| `cjk_width_scaling` (544) | Hidden option, reached from the word-expansion editor. 100–150%. Default 100. | CJK width row (`src/app/bottom_config.rs:783`). | 100–150% by ±1 and ±5, reset to 100. Default 100 (`src/lib.rs:589`). | `matched` | Reader shows it as its own row. |
| `font_gamma` (571) | Eight presets {10,15,25,30,36,43,49,56} (0.8 to 15.0). Default 15 (gamma 1.0). Fine index 0–56. | Font contrast and Fine tune (`src/app/bottom_config.rs:1069`, `:1083`). Presets at `src/font_render.rs:11`. | Same eight presets, fine index 0–56. Default 15 (`src/font_render.rs:4`, `src/lib.rs:594`). | `matched` | No gap row. |
| `font_base_weight` (596) | -1, -½, 0, +½, +1, +1½, +3. Default 0. Fine -3 to +5.5, step 0.25. | Font weight and Fine tune (`src/app/bottom_config.rs:1031`, `:1045`). | Same seven, fine ±0.25 and ±1, clamped to -3..5.5. Default 0 (`src/lib.rs:595`). | `matched` | No gap row. |
| `font_hinting` (630) | Off, native, auto. Default auto (2). | Font hinting (`src/app/bottom_config.rs:961`). | Off, Native, Auto. Default Off (`src/lib.rs:611`). | `divergence` | I-2 and F-6, owner decision 3. I-2 cites `src/lib.rs:554`; the default is now at line 611. |
| `font_kerning` (645) | Off, fast, good, best. Default best (3). | Font kerning (`src/app/bottom_config.rs:939`). | Off, Fast, Good, Best. Default Best (`src/lib.rs:231`, `:609-610`). | `matched` | No gap row. |
| `status_line` (668) | Alt status bar off or on. Default off. | Top status header and Default for new books (`src/app/bottom_config.rs:299`, `:313`). | Off or On per book, with a new-book default. Default off (`src/reading_controls.rs:660`, `:684`). | `matched` | Drawn in page mode only; the label says so in scroll mode. |
| `embedded_css` (681) | Off or on. Default on. | Publisher CSS (`src/app/bottom_config.rs:867`). | Off or On. Default on (`src/lib.rs:607`). | `matched` | No gap row. |
| `embedded_fonts` (693) | Off or on. Default on. Enabled only with embedded style on and fonts in the book. | Embedded fonts (`src/app/bottom_config.rs:880-901`). | Off or On; unavailable with Publisher CSS off or no embedded fonts, as KOReader. Default on (`src/lib.rs:599`). | `matched` | No gap row. |
| `smooth_scaling` (720) | Fast or best. Default fast. | Image scaling (`src/app/bottom_config.rs:998`). | Fast or Best. Default fast (`src/lib.rs:614`). | `matched` | No gap row. |
| `nightmode_images` (732) | Off or on. Default on. Shown only in night mode. | Night images (`src/app/bottom_config.rs:1011`). | Original or Inverted, shown only when pages are dark, including the Launcher's dark theme (`src/app.rs:9687`). Default inverted (`src/lib.rs:615`). | `matched` | No gap row. |

## koptoptions.lua (fixed pages)

| KOReader control (name) | Values and default in KOReader | Reader counterpart (file:line) | Reader values and default | Disposition | Gap ID or note |
| --- | --- | --- | --- | --- | --- |
| `rotation_mode` (45) | Four screen rotations. Default upright. | Same Screen orientation rows as reflow (`src/app/bottom_config.rs:215-253`). | Same as the reflow row: Follow Launcher default, landscape where available. | `matched-values` | Extra Follow Launcher default. Reader also has page-content Rotation 0°–270° (`src/app/bottom_config.rs:1325`), which is not this control. |
| `trim_page` (99) | Page crop: none, auto, semi-auto, manual. Default auto (`DKOPTREADER_CONFIG_TRIM_PAGE`, `defaults.lua:80`). | Crop and Semi-auto crop tools (`src/app/top_config.rs:768`, `:772`); Zoom to Content trims automatically (`src/app/bottom_config.rs:1215`). | Manual crop, semi-auto crop and automatic trim exist as separate tools. Crop stays with the book and is left out of templates (`docs/document-defaults.md`). | `matched-values` | Decided 2026-12-17: same effect, separate tools. `koptinterface.lua:193-203` uses trim only for the page bounds of content zoom modes; at KOReader's default page-width zoom auto trim changes nothing, matching Reader's default view. Auto = Zoom to Content, semi-auto = Semi-auto crop, manual = Crop. No single selector and no explicit "none". |
| `page_margin` (123) | 0.05, 0.10, 0.25, 0.40, 0.55, 0.70, 0.85, 1.00. Default 0.10 (`defaults.lua:83`). Fine 0–1.50. | Margin row with Custom (`src/app/bottom_config.rs:1582-1597`). | Same eight presets, custom up to 1.50 (`src/library.rs:68`). Default 0.10 (`src/library.rs:67`). | `matched` | Shown only where crop margins apply. |
| `auto_straighten` (140) | 0°, 5°, 10°, 15°, 25°. Default 0 (`defaults.lua:86`). | Auto straighten and Limit rows (`src/app/bottom_config.rs:1537`, `:1580`). | Same five, plus ±1° up to 25 (`src/library.rs:59`). Default 0 (`src/document_defaults.rs:131`). | `matched` | C-3: the estimator is an approximation. |
| `zoom_overlap_h` (161) | Stops 0–84 by 12 plus an editor. Option default 36; the zoom module's real default is 40 (`readerzooming.lua:71`). Shown for columns, rows and manual zoom. | Horizontal overlap in the Auto-turn pan screen (`src/app.rs:5098`). | Number editor 0–90%. Default 40 (`src/library.rs:1276`). | `matched-values` | No preset stops; the editor lives outside the bottom bar. |
| `zoom_overlap_v` (182) | As horizontal. Real default 40 (`readerzooming.lua:72`). | Vertical overlap (`src/app.rs:5105`). | Number editor 0–90%. Default 40 (`src/library.rs:1280`). | `matched-values` | As horizontal. |
| `zoom_mode_type` (203) | Fit: full, width, height. Default width. Shown for page and content zoom. | Fit row (`src/app/bottom_config.rs:1256`). | Full, Width, Height; shown when not manual or tiled. Default width (`src/document_defaults.rs:124`). | `matched` | G-10. |
| `zoom_range_number` (221) | Rows or columns 1–8. Default 2. Editor 0.1–8. | Columns or Rows count row with Custom (`src/app/bottom_config.rs:1305-1322`). | 1–8 plus a custom count. Default 2 (`src/fixed_session.rs:4101`). | `matched` | No gap row. |
| `zoom_factor` (252) | 0.7, 1, 1.5, 2, 3, 5, 10, 20. Default 1.5. Editor 0.1–20. | Zoom factor and Fine rows (`src/app/bottom_config.rs:1278`, `:1283`). Presets at `:35`. | Same eight, ±0.1 and Custom. Default 1.5 (`src/fixed_session.rs:4728`). | `matched` | No gap row. |
| `zoom_mode_genus` (280) | Zoom to page, content, columns, rows, manual. The option table says page (4), but a first open falls back to content (3, "autocrop is default", `readerzooming.lua` `onReadSettings`); the pinned runtime reports `contentwidth`. | Zoom to row (`src/app/bottom_config.rs:1202`). | Same five. A first open of a PDF, DjVu, comic or image uses content with width fit (`FixedDefaults::for_format`, `src/document_defaults.rs`); fixed-layout EPUB keeps page width (CREngine shows it whole). | `matched` | Corrected 2026-12-22: the earlier row read the option table, not the fallback. Owner decision 2026-12-22: follow `contentwidth`. |
| `zoom_direction` (302) | Eight pan orders as one control. Default 7 (left to right, top to bottom, horizontal first). Enabled for columns, rows, manual. | Pan order and Vertical direction (`src/app.rs:5110`, `:5119`); reading direction in View (`src/app/bottom_config.rs:1408`). | Three toggles that give the same eight orders. Default left to right, top to bottom, horizontal first (`src/library.rs:1284-1290`). | `matched-values` | Same orders, split into three settings on two screens. |
| `page_scroll` (343) | Page or continuous. Default continuous (1). | Reading mode (`src/app/bottom_config.rs:1355`). | Page turns or Scroll. Default page turns (`src/document_defaults.rs:126`). | `divergence` | Owner decision 2026-12-17: PDFs open in page turns. |
| `page_gap_height` (355) | 0, 2, 4, 8, 16, 32, 64 (scaled by screen size). Default 8. Editor 0–256. Enabled in continuous mode. | Page gap (`src/app/bottom_config.rs:1359`). | 0, 12, 24, 48 px, maximum 128 (`src/library.rs:58`). Default 0 (`src/document_defaults.rs:134`). | `matched` | Changed 2026-12-17 to KOReader's seven unit values, scaled, default 8 units (17 px on the Oasis 3). |
| `line_spacing` (377) | Reflow line spacing 1.0, 1.2, 1.4. Default 1.2 (`defaults.lua:84`). | Reflow Layout panel spacing (`src/text_flow.rs:124`). Ratios at `src/library.rs:1254`. | Small, Medium, Large at 100:120:140. Default Medium (`src/library.rs:1089`). Both reflow views. | `matched` | No gap row. |
| `justification` (391) | Auto, left, center, right, justify. Default justify (3, `defaults.lua:87`). | Alignment in the reflow Layout panel (`src/text_flow.rs:69`, `:1153`). | Same five. Default Auto (`src/library.rs:1138`). Scanned pages only; hidden for TBRTL. Default now full justification, as KOReader (`FixedReflowAlignment::Justify`, `src/library.rs`; changed 2026-12-17). | `matched` | Default differs. Embedded-text reflow has no alignment choice. |
| `font_size` (424) | Reflow scale 0.2–2.0, twelve presets. Default 1.0 (`defaults.lua:78`). | Scan reflow - and + buttons (`src/text_flow.rs:1214-1219`). | 0.20–2.00 in 0.05 steps, no preset row. Default 1.00, as KOReader (`DEFAULT_SCAN_REFLOW_TEXT_SCALE`, `src/library.rs`; changed 2026-12-17 from 1.05, which assumed the fine-tune step is added at open: `readerkoptlistener.lua:70` adds it only on a tap). | `matched` |  No preset row; scans only. |
| `font_fine_tune` (438) | Decrease or increase by 0.05. | Scan reflow - and + (`src/text_flow.rs:192-193`). | ±0.05 (`src/library.rs:66`). | `matched` | No gap row. |
| `word_spacing` (460) | Word gap small 0.05, auto -0.2, large 0.375 (`defaults.lua:94-95`). Default auto. | Word gap in the reflow Layout panel (`src/text_flow.rs:158`). Ratios at `src/library.rs:1124`. | Small 0.05, Auto, Large 0.375. Default Auto (`src/library.rs:1119`). | `matched` | Scanned pages only. |
| `text_wrap` (472) | Reflow off or on. Default off (`defaults.lua:79`). Controls the reflow and zoom dependencies. | Toggle reflow, Read text, Reflow scan (`src/app/top_config.rs:780-782`). | Off or on, saved per book (`src/library.rs:1071`). Default off. | `matched` | Reader reflows embedded text and OCR word images natively, not through k2pdfopt. |
| `contrast` (489) | 0.8, 1.0, 1.5, 2.0, 4.0, 6.0, 10.0, 50.0. Default 1.0. Editor 0.8–50. | Contrast and Fine rows (`src/app/bottom_config.rs:1455`, `:1469`). | Same eight; fine ±0.1 and ±1.0, 0.8–50 (`src/library.rs:61-62`). Default 1.0 (`src/library.rs:60`). Extra Adaptive choice. | `matched` | Formats without gamma get Normal or Higher contrast (`src/app/bottom_config.rs:1494`). |
| `saturation` (510) | 0.2–2.0. Default 1.0. Shown only on a colour screen. | None. | None. | `excluded` | KOReader hides it on the grayscale Oasis. C-2. |
| `white_threshold` (534) | 255, 224, 192, 160, 128, 96, 64, 32. Default 255. Editor 0–255. | Scan white level with Fine tune (`src/app/bottom_config.rs:1516`). | Same eight plus an editor. Default 255 (`:1508`). | `matched` | No gap row. |
| `page_opt` (552) | Dewatermark off or on. Default off. Enabled only at white threshold 255. | Dewatermark (`src/app/bottom_config.rs:1524-1535`). | Off or On; shown only with no white level set. Default off (`src/document_defaults.rs:136`). | `matched` | C-1: rendered-page comparison open. |
| `background_cleanup` (565) | Off or on. Default off. PDF only. | Clean background Off/On row in the PDF Scan panel (`src/app/bottom_config.rs`, `Action::BackgroundCleanup`), saved per book (`FixedPreferences::background_cleanup`, `src/library.rs`). | Off or on, default off, PDF only. On pages whose resources hold an image with `SMask` or `Mask` (`page_has_transparency_mask`, `src/fixed.rs`), each raster image draws as its mask in black and unmasked raster images are dropped (vendored `hayro-interpret` `mask_only_images`, `x_object/image.rs`); other pages render unchanged. | `matched` | Implemented 2026-12-17 from koreader-base `wrap-mupdf.c` (`transparency_mask_fill_image`, `page_has_transparency_mask`). Tested on an authored masked image (`fixed::tests::background_cleanup_draws_only_the_image_mask_on_masked_pages`). |
| `hw_dithering` (579) | Off or on. Default off. Shown only with `canHWDither()`. | None. | None. | `excluded` | Hidden on Kindle (see the dispatcher crosswalk). C-2. |
| `sw_dithering` (592) | Off or on. Default off. Shown on 8-bit screens without hardware dithering. | Image dithering (`src/app/bottom_config.rs:1443`). | Off or On. Default off (`src/document_defaults.rs:133`). | `matched` | No gap row. |
| `quality` (605) | Render quality 0.5, 1.0, 1.5. Default 1.0 (`defaults.lua:85`). | Quality in the reflow Layout panel (`src/text_flow.rs:175`). | Low, Default, High. Default Default (`src/library.rs:1161`). | `matched` | C-1: native scales calibrated to 0.83/1.19/1.49 (`src/library.rs:1176`). Scans only. |
| `doc_language` (623) | OCR language from installed packs. Default `eng` (`defaults.lua:98`). Saved per book. | OCR language list (`src/app.rs:5697`), shown by `start_ocr` when several packs exist (`src/app.rs:11266`). | The book's recognition language is saved with the book and used without asking once chosen; until then the language picker asks (only when more than one language pack is installed). A Recognition language row in the scan tools changes it (`start_ocr`, `src/app.rs`; `scan_items`, `src/app/top_config.rs`; changed 2026-12-17). Default: the installed pack's default, English when installed. | `matched` | No gap row. |
| `forced_ocr` (637) | Off or on. Default off. | Text selection: Embedded first, Force OCR (`src/app/bottom_config.rs:1553`). | Same two. Default off (`src/document_defaults.rs:132`). Shown only with OCR assets. | `matched` | No gap row. |
| `writing_direction` (648) | LTR, RTL, TBRTL. Default LTR. Enabled with reflow on. | Direction in the reflow Layout panel (`src/text_flow.rs:84-118`). | LTR, RTL, TBRTL for scans and for embedded text, saved separately (`src/library.rs:1148`, `:1207`). Default LTR. | `matched` | No gap row. |
| `defect_size` (667) | Small 1.0, medium 3.0, large 5.0. Default 1.0. `show = false`. | Stock speckle removal before OCR (C-1). | None as a setting. | `excluded` | KOReader hides it. C-1. |
| `detect_indent` (681) | Off or on. Default on. `show = false` ("does not work"). | None. | None. | `excluded` | KOReader hides it. C-1. |
| `nightmode_document` (693) | Invert document off or on in night mode. Default off. | Page colors, shown only outside the Launcher (`src/app/bottom_config.rs:277`). | Original or Inverted, Reader-wide. | `launcher` | Decided 2026-12-17 with `night_mode`: under the Launcher the theme is the system's. |
| `max_columns` (703) | 1, 2, 3. Default 2 (`defaults.lua:88`). | Columns in the reflow Layout panel (`src/text_flow.rs:141`). | 1, 2, 3. Default 2 (`src/library.rs:1099`). | `matched` | Scanned pages only. |

## Owner decisions (2026-12-17)

These defaults differ from KOReader and change what every new book looks like, so they were the owner's
choice:

- Page margins: keep Reader's 54 px at every edge (KOReader: 10 units left/right and 15 top/bottom, about
  22 px and 32 px on the Oasis 3). Recorded divergence.
- Fixed-page view mode: keep page turns when a PDF first opens (KOReader's `page_scroll` default is
  continuous). Recorded divergence.
- Render mode: keep Reader's own mode as the EPUB default (KOReader: book). Recorded divergence.
- Fixed-page page gap: follow KOReader. The choices are now KOReader's 0, 2, 4, 8, 16, 32 and 64 units,
  scaled like margins (short edge / 600; 0 to 135 px on the Oasis 3), and new books default to 8 units
  (17 px, `DEFAULT_CONTINUOUS_GAP`). The limit is now 256 px. Books opened before keep their saved gap.

Owner decision 2026-12-22: a newly opened PDF, DjVu, comic or image follows KOReader's `contentwidth` (trimmed to
its content, fitted to the width). Books opened before keep their saved view.

Changed to KOReader's value on 2026-12-17 (scans only): scan reflow alignment (now full justification) and
text size (now 1.00).

## Runtime check against pinned KOReader (2026-12-17)

The pinned KOReader emulator (`9192014d`, rebuilt with the archived QA harness inside a space-free disk image
on the SanDisk) opened Reader's `tests/fixtures/scan-reflow/vector.pdf` and reported its live settings
(`scripts/defaults-oracle.py`, run `defaults-oracle-20261217T163704Z`, archived under the harness `runs/`; no
frames written):

| Setting | KOReader live value | Reader |
| --- | --- | --- |
| `justification` | 3 (full) | Justify (changed 2026-12-17) |
| `font_size`, `font_fine_tune` | 1.0, 0.05 | 1.00, 0.05 steps (changed 2026-12-17) |
| `page_gap_height` | 8 units, 29 px at a 2102 px short edge | 8 units; the same rounding up of units × short edge / 600 gives 17 px on the Oasis 3 |
| `page_scroll` | 1 (continuous) | page turns (owner decision) |
| `trim_page` | 1 (auto) | automatic content trim through the `contentwidth` first open (owner decision 2026-12-22) |
| `background_cleanup` | 0 (off) | off |

The emulator window reported 2528 × 2102 rather than the requested 1264 × 1680 (Mac Retina scaling); settings
values do not depend on it, but frame comparisons would.
