# Reading profiles

Open a reflowable book, PDF, DjVu document, comic, fixed-layout EPUB, or image/GIF/TIFF and choose **Settings › Appearance › Reading profiles** from the top bar. The lower **Text** and **View › Layout** controls also lead to the same page. Set up the book as you like, then use **Save current settings** and give the profile a name.

Tap a profile to **Apply to this book**, **Show as QuickMenu**, **Replace with current settings**, **Included settings**, **Edit actions**, **Apply on book opening**, **Apply on Reader start**, **Apply on book closing**, **Apply on read timer expiry**, **Apply on wake**, **Apply on rotation**, **Rename**, **Duplicate**, or **Delete**. Replacing and deleting ask for confirmation. Reader lists all supported profiles together and enables each Apply or QuickMenu action only in the matching format. [Document defaults for new books](document-defaults.md) and [Status bar presets](status-bar-presets.md) are separate.

Open **Included settings** and use the switches to choose which settings the profile applies. **Clear all** helps you start with a small selection. An empty selection leaves captured settings unchanged; any actions selected under **Edit actions** still run. **Cancel** discards the draft. Applying a profile changes only its selected settings. **Replace with current settings** updates the selected settings in the saved profile. Excluded values stay stored in case you include them again. Earlier snapshots start with all settings included; a profile with no saved reflow column, word-gap, alignment or size value leaves the current book value unchanged.

| Format | Settings saved |
| --- | --- |
| Reflowable books | Font and size, line, word and letter spacing, CJK character width, margins, alignment, typography, publisher styles and fonts, image scaling and night images, single or facing pages, and scroll or page turns. Older text profiles keep their existing names and values. |
| PDF documents | Page fit and zoom, row or column tile count, PDF page rotation, scroll and spacing, scan contrast, OCR reflow column limit, word gap, alignment and text size, OCR LTR/RTL direction, embedded-text LTR/RTL/TBRTL direction, and pan overlap and order. Tile magnification is calculated using the target page geometry. Each PDF retains its own saved crop area, OCR policy and annotations. Crop margin settings can update an automatically calculated crop. A mode that would disable an active continuous crop is refused. |
| DjVu documents | Fit and tiled zoom, page rotation, pan overlap and order, adaptive contrast, white level, deskew, dithering, reflow line spacing, OCR reflow column limit, word gap, alignment and text size. |
| Comics | Fit and zoom, rotation, facing pages, reading direction, pan settings, scan contrast and dithering. A profile applies to CBZ, CBT or CBR through the same provider. |
| Fixed-layout EPUB | Page fit and zoom, tile zoom, page rotation, pan overlap and order, deskew, facing-page preference, and reading direction. |
| Images, GIF and TIFF | Page fit and zoom, tile zoom, page rotation, pan overlap and order, and deskew. GIF and TIFF profiles apply across pages in the same document; standalone images contain one page. |

Applying a profile preserves the current book's page or source anchor and annotations. A facing-page change that would switch the current page is refused. Applying a tile profile while facing pages remain enabled is also rejected, and the saved book state is preserved. PDF pan offsets stay within the limits of the new view. Reader prepares the new layout, checks the document edition and saves the settings before changing the visible page. Shared profiles live in `reader/data/reading-profiles.json` with up to 16 case-insensitively unique names. If the file is unreadable or has changed since opening Reader, the existing file is preserved. Reading-data backups use the same validation and accept the original reflow-only file. [Backup format](reading-data-backups.md)

## Comparison with KOReader

The pinned stock **Profiles** entry appears in Tools on frame 006 of the SDL reference. **New with current book settings** captures different action lists for rolling and fixed documents. The stock editor can change or remove individual saved actions, and Execute dispatches supported actions for the open format in order. Reader covers current-book capture, on-demand and book-opening apply, Reader-start, sleep-screen wake and read-timer expiry triggers, and selected rotation modes after Reader accepts the new viewport, promptly applying settings on book close, field selection and profile management for reflowable books, PDFs, DjVu, comics, fixed-layout EPUBs and images. Profiles apply in saved order, retain the current reading location and default new triggers to off for older profile files. The saved-value editor can directly set a reflowable profile's font, font size, content zoom, line spacing, word spacing and expansion, letter spacing, CJK width, page margins, font weight and contrast, and zoom overlap. Fixed-page profile values include page rotation, zoom mode and fit axis, manual zoom factor, tile counts (including non-spread comic profiles), zoom overlap, crop margin, embedded-text reflow for PDF/DjVu, and supported scan controls. The **Change zoom factor** dispatcher action opens the KOReader-compatible 0.1×–10×, tenth-step editor on a fixed-page book. These editors save values without applying them to the open book. Reader's own continuous PDF layout also permits editing the saved page gap; page gap is a Reader extension, not KOReader parity. Other values can be copied from the current book with Replace. Reader offers an ordered editor for all 235 Reader dispatcher choices, including horizontal and vertical fixed-page zoom-overlap presets with whole-percentage action editing from 0% to 84%; users can add or remove them, move them earlier or later, and profiles run the saved action list after applying their selected settings. The **Menu search** action opens the existing menu-search screen directly from a profile. **Show as QuickMenu** opens those actions over the reading page: choosing one dispatches only that action, and **Apply profile** applies the saved settings and runs the full action list. **Set one page** and **Set two columns** choose the visible-column layout for reflow profiles; fixed-page profiles omit both actions. **Edit book-specific style tweak** opens the current reflowable book's CSS editor; fixed-page profiles omit that action. The nine KOReader stops for L/R, top and bottom margins, plus linked/independent vertical edges, are direct profile actions; fixed-page profiles omit them. Publisher CSS and embedded-font On/Off choices, the six content-DPI presets, Fast/Best image scaling, and Original/Inverted night-image choices reuse the saved per-book Text settings and are excluded from fixed-page profiles. Paged/Continuous view mode, top-status-header On/Off, and all four Legacy/Flat/Book/Web render modes are also available as actions; fixed-page profiles omit reflow-only choices. PDF/DjVu profiles also include Force OCR, prefer embedded text, and 0°/5°/10°/15°/25° scan auto-straightening; fixed-page profiles include KOReader’s 0%/12%/24%/36%/48%/60%/72%/84% horizontal and vertical zoom-overlap actions, which can be edited to any whole percentage from 0% to 84% with 1% tap and 5% hold steps; all other profile formats omit fixed-only actions. Their regressions are authored but unrun. Regression coverage is authored but remains unrun, and the pinned-runtime comparison remains open. The editor also adds installed fonts, saved book shortcuts, style-tweak presets, status-bar presets, highlight outcomes, all five page-overlap styles, and named dictionary presets as direct set actions with collision-checked IDs and human-readable labels. KOReader's seven font-weight, eight font-contrast, three font-hinting and four font-kerning action presets are available to reflow profiles; fixed-page profiles omit those controls. Small, Medium and Large word-spacing actions also apply through anchored reflow from reflow profiles; their scaling and minimum-width arguments can be edited on an action without changing the profile’s direct saved word-spacing preference. Reader start and displayed-folder path matching are implemented. A matching folder selects defaults for compatible books opened there; settings remain attached to each book, and browsing a folder does not change any book settings. The KOReader behavior comparison remains open. [Stock factory and commands](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L98) · [Stock format settings](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L346) · [Stock action editor](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L1054) · [Stock apply and format gating](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L1372)

The current unverified profile editor candidate accepts an empty included-setting list, changes the saved font in a reflowable profile, and lets fixed-page profiles include the zoom target, manual magnification, column count, and row count independently. It also edits fit axis, rotation, PDF page gap, letter spacing, CJK width, and scan white threshold where supported. Older saved profiles with the combined fit-and-zoom selection are migrated to the four granular zoom fields when read. These editors validate and save the profile without changing the open book; the values take effect only when the profile is applied. These changes have not been built or exercised yet.

The executable fixture runs stock snapshot creation, the font size, content zoom, line spacing, word spacing and expansion, page margins, font rendering, and overlap editors with their shipped defaults, action removal, duplicate, rename and confirmed deletion, and batched application with format gating. Run with LuaJIT and the pinned source directory as the sole argument. Desktop Reader tests use the production lists, keyboard submit, confirmation and rendering paths with an authored EPUB and two PDFs of different page sizes. They cover stored-profile compatibility, source and position guards, protected crop geometry, retry after failed saves, typed backup validation, draft cancellation and preservation of excluded fields. The DjVu and CBZ tests use the production providers. [Stock fixture](../scripts/koreader-reading-profiles-check.lua) · [Desktop workflows](../src/app/profile_panel/tests.rs)

[Profile list](screenshots/reading-profiles.png) · [PDF profile options in dark mode](screenshots/reading-profile-pdf-dark.png) · [Delete confirmation](screenshots/reading-profile-delete.png)

[Text setting selection](screenshots/reading-profile-settings.png) · [DjVu setting selection in dark mode](screenshots/reading-profile-settings-djvu-dark.png)

## Apply a profile on Reader start

Enable **Apply on Reader start** to run a profile once when Reader launches a document from Launcher. Reader waits for
the launched book's normal opening rules and viewport negotiation to settle, then applies enabled profiles in the
saved profile order. Reflowable and fixed-page profiles only run for a matching open document. The trigger defaults
to off, including for older profile files; duplicating a profile clears it.

## Apply a profile on book opening

Open **Apply on book opening** in a profile. **Always apply** uses its
included settings for every matching book format. With Always off, add
one or more opening orientations, metadata or path phrases, or collections.
A book matches if any configured condition matches. Separate alternative
phrases with commas. Matching is case-insensitive. **Only for new books** also
requires a book with no saved reading position. Choosing Always clears
the conditions, as in KOReader.

Use **Folder path contains** to select a folder trigger. Open the profile rule
while browsing the target folder and tap **Current folder** to save its path.
The trigger applies the profile to compatible books opened from a matching
displayed folder, in saved profile order. Reader keeps settings with each book;
when no book is open, browsing the folder only selects which profile defaults
will apply to the next compatible book. No unrelated book settings are changed.

When Launcher offers a verified viewport, the four screen orientations use
the turn accepted for the opening frame. **Follow Launcher** still matches
the book's saved policy. Older Launcher versions and the desktop API lack a
verified turn, so that path continues to use the book's preferred orientation.
A saved reference to an unavailable collection can be removed from the collections list.
Choose **Current book** in the path editor to insert its path under Documents,
including characters the Kindle keyboard cannot type.

The path editor's **Shortcuts** guide and **Preview** show the folders
used at opening. Use `%H%` for Documents, `%D%` for the last folder browsed
in this Reader session, `%S%` for the `screenshots` folder in Reader data,
and `%W%` for `Wikipedia` under Documents. `%D%` starts at Documents.
These are path references. The editor saves the typed template, so the
same rule can work after moving a Documents library. Reader creates no
folders for a rule.

As in KOReader, known tokens expand in one pass before comma alternatives
are split. Quotes and unknown tokens are literal. A comma inside an
expanded folder name also separates alternatives. For such a folder,
use a distinctive comma-free phrase as the rule. Reader limits the saved
template to 160 characters and ignores an expanded rule beyond 64 KiB.
On desktop, an opening path can match either its resolved Documents root
or the root originally supplied to Reader.

[Folder shortcut guide](screenshots/landscape-profile-folder-shortcuts.png)

**Book metadata contains** offers Title, Authors, Series, Series index,
Language, Keywords, and Description. Any phrase in any configured field
can match. Reader searches for literal substrings with Unicode lowercase
matching. Accents and punctuation remain significant. Save a blank field
to remove its rule. **Current book** fills the editor with the first
searchable phrase for the selected field. The button is available when the
open book provides a usable value. Saving conditions changes the profile
for future opens and keeps the current reading position and settings.

Reflow books use the title, authors and available publisher metadata.
EPUB also exposes structured series positions and OPF subjects. PDFs
can supply a title, author, description from Subject, keywords and catalog
language. DjVu uses recognized document metadata. Comic archives use the
filename stem as their title. A missing title falls back to the filename
where the provider supplies no title, and other missing fields do not match.

If a KOReader `custom_metadata.lua` sits in the book's adjacent `.sdr`
folder, Reader uses its custom values for opening rules and the metadata
editor's **Current book** shortcut. For `Novels/Atlas.epub` the source is
`Novels/Atlas.sdr/custom_metadata.lua`. A book named `Atlas.pdf` in the
same location uses that same sidecar, as in KOReader. The rule uses fresh
publisher values for fields absent from `custom_props`. Library titles,
publisher metadata and book files keep their original values.

For a `documents` library with a sibling `koreader` folder on the same
mounted device, Reader also checks centralized metadata. It reads
`document_metadata_folder` from `koreader/settings.reader.lua`, with the
stock `.old` fallback. The first matching table supplies the custom fields.

| KOReader setting | Search order |
| --- | --- |
| `doc` or default | Adjacent, centralized path, sampled fingerprint |
| `dir` | Centralized path, adjacent, sampled fingerprint |
| `hash` | Sampled fingerprint, adjacent, centralized path |

The centralized path mirrors the book's canonical absolute path under
`koreader/docsettings`. A desktop copy of a Kindle mount can also use
the original `/mnt/us/documents` path. If both centralized paths exist,
Reader treats the source as ambiguous. The fingerprint location is
`koreader/hashdocsettings/<first two hex digits>/<fingerprint>.sdr`.
It samples sections of the file using KOReader's algorithm, so a rename
can retain the same fingerprint.

Reader validates the settings and sidecar as bounded literal data. It
rejects links and changed files during lookup. Missing locations fall
through in the order above. An ambiguous, invalid or oversized selected
table leaves publisher values in use. Each custom table is limited to
256 KiB, with 16 KiB per text field. The lookup leaves the mounted KOReader
data intact.

[Custom title in the Mac simulator](screenshots/landscape-profile-koreader-custom-title.png)

Reader combines matching profiles in the
alphabetical order shown in the profile list. If two profiles include the
same setting, the later profile supplies that value. Renaming a profile
carries its switch with it. A duplicate starts with the switch off.

Reader prepares the combined settings before showing the book. It resolves
older page-only positions to a source anchor. When a physical orientation
condition is eligible, Reader composes every matching profile from the same
original preferences. The candidate frame and its settings commit together.
A rejected turn discards that candidate and retries with the last verified
turn or the inherited Launcher turn at startup. Page turns during that retry
keep the pending rules and supply the latest reading position. Leaving the
page for a menu or selection keeps the readable fallback. Opening rules run
once per book opening. A newly selected missing
font or an incompatible view falls back to the book's saved settings and
shows a notice. The EPUB tests check a saved
passage after restart. The PDF test checks the exact physical page,
tiled zoom and overlap after combining two profiles.

The pinned comparison exercises Always, orientation, path, collection,
all seven metadata fields, and the separate new-book gate. The native
custom metadata tests run KOReader's sidecar writer and effective-property
lookup, then verify the resulting title and publisher fallback through
the Profiles callbacks. On the same authored
PDF the pinned MuPDF interface leaves catalog language unavailable.
On a numeric series index its matching utility raises a Lua error. Reader
matches a published index as text and rejects empty comma alternatives.
The existing native provider comparison uses authored reflowable EPUB, PDF,
DjVu and CBZ documents. An unverified Rust candidate extends saved profiles
to fixed-layout EPUB and image/GIF/TIFF documents with provider-specific
settings. Arbitrary stock dispatcher action values are still not directly
editable in a saved profile. The Mac transaction tests check mixed metadata
and screen-turn rules, byte-identical staged and accepted frames, and a PDF's
position through a rejected turn. The legacy display path still uses the
preferred orientation. The native comparison exercises the stock shortcut guide,
preview, path expansion and reader-ready matching against Reader's own
folder locations. Importing KOReader's custom folder settings remains open.
[Landscape simulator capture](screenshots/landscape-profile-apply-on-opening.png) ·
[Opening conditions in the legacy display path](screenshots/landscape-profile-opening-conditions.png) ·
[Current book path shortcut](screenshots/landscape-profile-current-book-path.png) ·
[Opening metadata fields](screenshots/landscape-profile-opening-metadata.png) ·
[Current book metadata shortcut](screenshots/landscape-profile-current-book-metadata.png) ·
[Pinned opening menu](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L879-L928) ·
[Pinned ReaderReady callback](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L1217-L1287) ·
[Executable stock comparison](../scripts/koreader-reading-profiles-check.lua) ·
[Native provider comparison](../scripts/koreader-profile-metadata-providers.lua)

Run `koreader-custom-metadata-check.lua` from the same pinned runtime with
an empty absolute scratch directory. It produces an authored `custom_metadata.lua`
and `effective-props.lua`. Pass the latter as the third argument to the native
profile harness to compare the subsequent reader-ready matching and shortcut.
For the centralized comparison, set `KO_HOME` to `scratch/koreader` and
pass `scratch central <authored EPUB> <authored PDF>` to the same script.
This runs KOReader's real DataStorage and LuaSettings, including backup
fallback, the canonical path mirror and partitioned hashes. The Mac Reader
tests use the same authored stock hashes and check EPUB and PDF profile
application at their saved positions.
[Native custom metadata comparison](../scripts/koreader-custom-metadata-check.lua)

Run the stock profile harness from the pinned native runtime with
`./luajit <checkout>/scripts/koreader-reading-profiles-check.lua <stock-source> native`
to use stock Unicode matching. Run the Reader `opening_metadata` tests with
`READER_METADATA_STOCK_FIXTURES` set to a scratch directory to produce the
five authored documents. Pass that scratch directory, the path to the
fixture Noto Sans Regular font, and an empty cache directory to
`koreader-profile-metadata-providers.lua` from the same pinned runtime.

### Limit opening profiles by time

Choose **Only within time window** to set a start or end time. Reader
uses the device's local clock when it matches a book opening. Both
endpoints are included. A window such as **22:00–06:30** crosses
midnight, and matching endpoints cover the whole day. The first value
sets both endpoints until the second is edited.

The clock editor moves either field by one on tap. Hold an hour or minute
button to move by four hours or ten minutes. **Set time** saves
the endpoint, and **Cancel** discards the draft. Tap either number to type
a whole hour or minute value. **Clear time window**
restores unrestricted time. The time gate works with **Always apply**
or with matching opening conditions. **Apply to this book** remains
available outside the window.

The pinned stock fixture exercises the editor callbacks and all 1,440
minutes for daytime, overnight and equal-endpoint windows. The Mac
tests use the same bounds, validate stored windows and show that retries
of a display turn keep the rules matched for that opening event.
[Time window](screenshots/landscape-profile-opening-time-window.png) ·
[Start time editor](screenshots/landscape-profile-opening-start-time.png) ·
[Typed minute](screenshots/landscape-profile-opening-minute-entry.png) ·
[Pinned editor](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L645-L696) ·
[Pinned clock gate](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L1237-L1252)

### Confirm or delay an opening profile

Turn on **Ask to execute** to review the matched profile over the current
page. **Apply** accepts that profile. **Cancel**, Back, or a tap outside
skips it for the current opening. Choose **Execution delay** to set its timing.

- **Prompt** applies during opening or immediately after confirmation.
- **Default** applies on the next app tick after opening or confirmation.
- **Custom** applies 1.0–10.0 seconds later. A new draft starts at 3.0 seconds.
  Tap the step buttons to move by one second or hold to move by a tenth.
  **Set delay** saves the draft.

Existing profiles without a saved timing choice use **At opening**. Manual
**Apply to this book** runs immediately. Reader checks the accepted opening
turn and local time once. It queues one confirmation at a time, runs due
profiles by scheduled time and then profile name, and applies their settings
at the currently selected passage or page. Sleep pauses execution until
wake. Reopening, closing, or returning from USB discards old requests.

The pinned stock tests verify the three dispatch paths and that the custom
delay starts at confirmation, even when the time window has since closed.
The Mac tests exercise the controls and the opening transaction on EPUB and
PDF, including rejected turns, cancellation, due-time ordering, and resume.
[Portrait confirmation](screenshots/profile-opening-ask-portrait.png) ·
[Landscape confirmation](screenshots/profile-opening-ask-landscape.png) ·
[Portrait delay editor](screenshots/profile-opening-delay-portrait.png) ·
[Landscape delay editor](screenshots/profile-opening-delay-landscape.png) ·
[Pinned execution controls](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L545-L642) ·
[Pinned dispatch](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L1252-L1284)

## Apply a profile on book closing

Open a profile and choose **Apply on book closing**. **Off** is the default.
**Always apply** saves the included settings to the outgoing book when it
closes. After adding conditions or a time window, this choice becomes
**Apply when matched**. **Ask to execute** shows the matched profile over
the current page. **Apply** approves it. **Cancel**, the physical back
button, or a tap outside skips that profile and continues closing the book.
Turning the profile Off keeps its configured conditions available.

**Closing conditions** offers screen orientation, book metadata, file
path and collection membership. Any one match qualifies the book, and
several matches run the same profile once. Reader checks the outgoing
book's accepted screen orientation. On a legacy display it uses the
effective saved orientation and treats Follow Launcher as upright.
The metadata and path editors use the same sources, folder shortcuts,
case-insensitive substring matching and comma-separated phrases as the
opening editors. **Current book** inserts an available value. Close
conditions apply to new and resumed books. **Clear conditions** removes
all four kinds of book criteria.

**Only within time window** further gates a close even if a book condition
matches. Both clock endpoints are included. A later start than end crosses
midnight, and equal endpoints cover the whole day. The window uses the
device's local time. Reader checks these facts once when closing starts.
An accepted prompt for a matched profile keeps that decision while the
next PDF waits for its password. Closing and opening have separate saved
windows, so enabling a closing rule keeps existing opening preferences.

Closing through the reading Library controls, switching to another title
and tapping **Exit** use this policy. Reader applies accepted profiles in
name order and preserves the outgoing book's reading passage or page. An
unusable profile leaves the saved passage and settings available and allows
the requested close. When switching books, Reader waits until the next book
is ready, then applies the profile to the outgoing book. Canceling the next
PDF's password returns to the current book with its preferences and place intact.
Reopening a book loads its newly saved settings.
Renaming retains the policy. A duplicate starts Off. Archiving and
deleting use their own file transactions.

The pinned KOReader Profiles callback runs before its ReaderUI closes the
document. Its opening and closing menus share the four book conditions.
The new-book row belongs to opening. The native reference replay checks
each close condition, duplicate matches, the EPUB and PDF action gates
and both endpoints of an overnight window. KOReader shares its profile
window across opening and closing. In **Prompt** mode it dispatches book
settings while ReaderUI is active. **Default** and **Custom** run after
ReaderUI has closed, when the replay confirms document actions are
unavailable. Reader keeps the outgoing book open until approval is resolved,
then applies its reading settings while the source is active.
[Stock condition menu](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L880-L1149) ·
[Stock condition matching](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L1287-L1336) ·
[Stock close lifecycle](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/readerui.lua#L874-L902) ·
[Stock profile dispatch](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L1224-L1284) ·
[Stock format gates](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L1372-L1385) ·
[Native callback replay](../scripts/koreader-reading-profiles-check.lua) ·
[Mac close workflows](../src/app/profile_panel/on_close/tests.rs) ·
[Closing settings](screenshots/profile-book-closing-settings-portrait.png) ·
[Closing conditions](screenshots/profile-closing-conditions-portrait.png) ·
[Closing orientations](screenshots/profile-closing-orientation-landscape.png) ·
[Closing time window](screenshots/profile-closing-time-landscape.png) ·
[Portrait confirmation](screenshots/profile-book-closing-ask-portrait.png) ·
[Landscape confirmation](screenshots/profile-book-closing-ask-landscape.png)

## Editing saved values

Open a profile and tap **Edit values**. Reflowable profiles have **Font
size**, **Content zoom**, **Line spacing**, **Word spacing**, **Word
expansion**, **Page margins**, and **Font rendering**. **Book rendering**
groups page-turn or scrolling mode, one or facing pages, alignment, publisher
styles, publisher fonts, image scaling, and night images. These values edit the
saved profile without changing the current document. Their Included settings
switches remain independent, and the usual checks still apply when a profile
is applied. These newly added choices await integrated and device testing.
**Book rendering** also edits the saved base stylesheet and publisher render
mode. New profiles capture the current mode; older profiles that have no saved
mode leave the book's mode unchanged. These additions await integrated and
device testing. [KOReader profile capture](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L346-L409) · [KOReader render-mode action](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L261)
Fixed-page profiles have **Horizontal overlap**, **Vertical overlap**, and
scan controls for supported formats. Tap a numeric value to type it or use
its step buttons.
**Set** saves the value in the profile.
**Back** discards the draft.
The open book keeps its settings until **Apply to this book** is used.
Edit values keeps the existing Included settings selection, including
the single **Zoom pan overlap** switch that governs both axes.

PDF and DjVu profiles also expose **Auto straighten**, editable from 0°
(off) through 25° in one-degree steps, or five degrees on a hold. It uses
the profile's existing **Auto straighten** inclusion switch; changing the
saved value does not change the open document until the profile is applied.
KOReader's dispatcher likewise exposes auto-straightening as a numeric
profile action. This newly added editor awaits integrated testing. [Pinned
dispatcher](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L314) · [Pinned scan controls](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/koptoptions.lua#L139-L155)

The pinned KOReader profile editor offers font sizes 12–44, with a 22
default and steps of 0.5 on tap and 5 on hold. Its Content zoom choices
are 0, 48, 96, 167, 212, and 300 dpi. Reader keeps its regular font size
range of 12–255 and accepts any whole Content zoom value from 0 to 300
dpi, with a 96 dpi default. A pixel-only font preset shows its older size
in the list and starts the editor at the nearest logical half-unit.
Set stores the logical value while preserving the old pixel fallback.
[Landscape font editor](screenshots/landscape-profile-font-size.png)

**Word spacing** edits the scaling and minimum remaining width together.
**Set** saves the pair in one transaction. A legacy additive-pixel value
stays in the profile and is used until a percentage pair is saved.
**Word expansion** is a separate percentage and Included settings switch.
Profile editing keeps the source file, current position and visible book
frame. The selected settings take effect after Apply.

The KOReader profile dispatcher offers spacing pairs 75/50, 95/75 and
100/90, and expansion presets 0%, 5% and 15%. The pinned Mac runtime's
exact reading control also accepted a 123/67 spacing draft and expansion
of 7%. Reader's saved editors support the same exact reading bounds.
Scaling accepts 10–500%, reduction accepts 25–100%, and expansion accepts
0–20%. Hold steps are 10 percentage points for either spacing value and
4 for expansion.
[Stock reading options](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/creoptions.lua#L457)
· [Landscape saved word spacing](screenshots/landscape-profile-word-spacing.png)

**Page margins** edits the four stored edges in pixels. Older profiles
use their existing all-edge or side fallback wherever an edge has no
saved override. Linking top and bottom initializes both to their rounded
average. Editing either linked edge then updates both. The profile's
**Margins** switch still controls whether the values apply to a book.
Values use the profile storage range of 0 to 1024 px. Apply checks margins
against the target book's current viewport, as it does for other saved
margin settings.
[Landscape linked-margin editor](screenshots/landscape-profile-bottom-margin.png)

KOReader's profile dispatcher offers nine left/right pairs from 5 to 140,
with separate top and bottom spinners from 0 to 140, a default of 15 and
a held step of 5. Its link flag is a separate action. KOReader scales
these logical values to the screen when using them. Reader stores exact
pixels for each edge.
[Stock margin options](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/creoptions.lua#L134)
· [Stock margin application](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertypeset.lua#L476)

**Font rendering** edits the saved **Font weight** and **Font contrast**
independently. Weight is an adjustment from −3 to +5.5, with a 0.25 step
and a held step of 1. Contrast uses Reader's 57 gamma levels from 0.30 to
15.00. The buttons step through the table, and an exact table value
can also be typed. A saved legacy Bold or High contrast flag remains in
use until Set commits a new value for that field. Included settings
controls which of the two values Apply uses.

The stock profile callbacks verified seven weight presets and eight
contrast presets. The pinned Mac runtime's exact reading controls
verified weight 0.75 and gamma 1.25, including one-level and five-level
contrast stepping and the stored index of 21 for gamma 1.25.
[Stock font rendering options](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/creoptions.lua#L571)
· [Landscape saved contrast](screenshots/landscape-profile-font-contrast.png)

**Font rendering** also offers Off, Native and Auto for hinting and Off,
Fast, Good and Best for kerning. **Book rendering** lets you choose whether
Publisher styles and Publisher fonts can be enabled independently, image
scaling is Fast or Best, and images can stay Original or be Inverted in dark
mode.
Tap a choice to save it in the profile. Use **Apply to this book** to
activate the included settings. A copied profile can set a night-image
preference from either reading theme.

The pinned profile dispatcher selects and saves all six options and
dispatches them when the profile is executed on a reflowable book. The
Mac workflow checks legacy on/off kerning, inherited defaults, cancelled
selection, a conflicting file write, the included-setting mask and the
saved reading position in landscape.
[Landscape font choices](screenshots/landscape-profile-rendering-choices.png) ·
[Landscape book choices](screenshots/landscape-profile-book-rendering.png) ·
[Pinned text options](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/creoptions.lua#L629-L745) ·
[Executable comparison](../scripts/koreader-reading-profiles-check.lua)

For PDF profiles, **Crop margin** accepts 0.00–1.50 inches, with a 0.10
default. Tap to step by 0.01 or hold to step by 0.10. Apply updates the
padding around detected bounds in Auto or Semi-auto crop and keeps the
book's own crop mode and seeds. Reader reprojects the current source
position into the new bounds. Page edges can limit the resulting position.

For PDF and comic profiles, **Scan contrast** accepts gamma 0.8–50.0,
with a 1.0 default. Tap to step by 0.1 or hold to step by 1.0. A profile
with saved **Adaptive** contrast keeps that setting until you commit a
numeric value with Set. DjVu continues to save its Normal or Higher
contrast through Save current settings or Replace. Crop margin and Scan
contrast each have their own Included settings switch.

The stock profile dispatcher offered eight presets for both actions and
applied the stored values only on execution. The pinned Mac runtime's
PDF spinners used the same exact bounds and steps and applied a margin
of 0.19 and gamma of 1.9. Reader offers direct entry at that precision in
saved profiles as well. [Stock crop margin](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/koptoptions.lua#L123)
· [Stock scan contrast](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/koptoptions.lua#L489)
· [Landscape saved crop margin](screenshots/landscape-profile-scan-margin.png)

The pinned callbacks also tested line spacing from 50% to 200% with a
100% default and independent overlap values from 0% to 84% with a 36% default.
Both apps step by one percentage point on a tap and five on a hold.
Reader accepts overlap up to 90% to retain previously valid profiles,
and uses 36% as the default in these profile editors. Reader keeps
excluded values for later use. KOReader enables an action when its saved
value is edited and can remove each overlap action separately.
[Stock value editor](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L902)
· [Stock overlap defaults](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/data/koptoptions.lua#L161)

The host tests cover legacy percentages, typed values, invalid input,
cancellation, conflicts with changes on disk, and an unaccepted landscape
frame. Saved values take effect through the existing profile application
path, which preserves the EPUB source anchor and PDF page.
[Landscape overlap editor](screenshots/landscape-profile-overlap.png)

## Using profiles in landscape

The list, profile details, Included settings, name editor, and confirmations
follow the active reading orientation. Profile lists retain the first
visible entry through rotation. Included settings keeps Save and Cancel
beside the heading. Name editing uses the shared keyboard at the active
width. Replace and Delete stay centered at the same physical scale.

The pinned KOReader Mac runtime at 1680 × 1264 kept a book open through
the native name keyboard's Cancel and Save actions and confirmed deletion.
The source XPointer remained identical. Reader retains its existing
Save current settings, Included settings and Back behavior in both turns.
[Stock name editor](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/profiles.koplugin/main.lua#L313)

Run `cargo test --locked --lib app::profile_panel` to exercise the host
workflows. The tests cover saving selected EPUB settings, rejecting an
empty selection, discarding an uncommitted draft, renaming, duplicating,
replacing and deleting PDF profiles, and returning to the book location.
A viewport round trip restores the same visible profile list in portrait.

Applying a text profile prepares the book at its accepted viewport size.
The chapter caption and Exit remain visible after applying 122% line
spacing in a landscape EPUB. The host checks also keep the same book
anchor through a text-default reset, and retain the visible footer when
toggling document overlap in an EPUB or PDF.
[Reading page after Apply](screenshots/landscape-profile-applied.png)

Set `READER_LANDSCAPE_TOOLS_CAPTURES` to save the desktop render.
[Included settings in landscape](screenshots/landscape-reading-profile-fields.png)


### Oasis profile Apply retest

The first ARM build saved the new EPUB line spacing independently of the
active book, then revealed a portrait-sized document frame after Apply in
Landscape Left. The landscape footer caption and Exit disappeared. The
corrected build `9369dca` uses the accepted document dimensions when it rebuilds
the page. It saved a 124% value and preserved the profile's included field
and the open book data until Apply. Apply changed the reading pixels and
kept the exact source anchor. Framebuffer inspection confirmed ink in the
landscape-only region and both footer controls. A tap on the far-right Exit
returned to Launcher.

The same integrated source passed 1,293 Mac library tests, one Kindle entry
test, 14 EPUB package tests and four layout checks. The reflow-default and
EPUB/PDF footer-overlap regressions check the whole frame and the Exit target.
[Oasis frame after Apply](screenshots/oasis-landscape-profile-applied.png)


## Apply a profile on rotation

Open **Apply on rotation** and select one or more of the four stock screen modes: counterclockwise 90°, upright 0°, clockwise 90°, or upside down 180°. Reader runs matching profiles only after the launcher and Reader have accepted a changed viewport. It applies profiles in saved order, keeps the current reading location, and ignores modes that do not match the current document provider. Older profile files have no rotation modes selected. Duplicating a profile clears its rotation triggers so the copy does not start running automatically.
