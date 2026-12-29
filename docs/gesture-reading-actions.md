# Reader gesture actions

In **Reading controls → Reading gestures**, assign **Increase font size**,
**Decrease font size**, or **Toggle pages and scrolling** to an available
corner, edge, diagonal or multiswipe gesture. Font actions use the same
half-step, pending-size handling, saved per-book preference and anchored reflow
as the normal typography panel. The mode action switches between pages and
continuous scroll using the existing per-book setting. These actions leave
fixed-page PDFs and other non-reflowable documents unchanged. A vertical-text
book also ignores the mode switch, as in the current typography controls.

**Previous bookmark** and **Next bookmark** are also assignable gesture
actions. They use Reader's source-verified asynchronous search to move to the
adjacent saved page bookmark, without including text highlights in the search.
**Two-finger hold** can be assigned separately from the four two-finger corner
taps. Reader dispatches the stationary hold binding as soon as the saved
long-press threshold is reached. It streams same-direction hold-pan after both
fingers cross the movement threshold and releases on the first lift. Completed
multi-touch events retain their release-time fallback. Device timing and runtime
behavior still need comparison with KOReader.
**Add location to history** saves the current position once without moving it;
**Clear location history** empties both stacks while keeping the current book
and page. Previous/next location actions remain available for browsing the stacks.
The dispatcher also exposes tap-link toggling, status-bar cycling, publisher
page-label toggles, annotation export, vocabulary, Wikipedia lookup, current-page
translation and automatic-turn settings. These bindings reuse the same screens and
confirmation flows as their menu actions; they do not bypass required input.
The **Page browser** binding opens the Pages thumbnail screen, separately from
the **Skim** preview binding.
**Search bookmarks, highlights and notes** opens the saved-mark search directly
for the current book, rather than requiring a trip through the mark list first.
KOReader exposes the same gesture action as **Bookmark search**
([pinned dispatcher entry](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L208)).
**Book map** opens Reader's existing chapter-and-page map and is available as a
gesture, multiswipe action and saved-profile action while a document is open.
**First page**, **Last page**, and **Random page** reuse Reader's existing whole-document navigation. **Pin current page** saves a return location, and **Go to pinned page** returns to it; all five are assignable to gestures, multiswipes, and saved profiles.
**Follow nearest internal link** searches only internal destinations, even when
the nearest link on the page is external. **Follow nearest link** continues to
respect the saved external-link preference.
Reflow books also expose **Select previous text link**, **Select next text
link**, and **Follow selected text link**. Selection follows document order,
highlights the current link in the reading view, clears at either end instead
of wrapping, and is discarded when the visible page changes. The Links panel
offers the same actions; choosing a text link there returns to the reading page.
**Toggle alternative contents** opens the existing confirmation before switching
between publisher contents and document headings. **Toggle custom hidden flows**
uses the current book's saved hidden-flow setting.
**Toggle custom contents** directly enables or disables KOReader's handmade-TOC
equivalent for the current book. It keeps the reading page and location open;
opening Contents afterward uses the selected source. This action is separate from
the publisher-versus-generated **Toggle alternative contents** confirmation.
**Toggle hanging punctuation** applies to the current reflowable book through
the saved typography settings and preserves the current passage. Fixed-layout
and vertical-writing books ignore the action.
**Toggle bookmark flipping** keeps the reading page open, routes horizontal
swipes and physical page keys to saved page bookmarks, and consumes drag
previews while active. A tappable bookmark icon marks the mode and exits it;
either way, Reader restores the location where it started. This is separate from proportional page
flipping and Skim.
Each gesture can also use **Turn pages by…** to save a signed relative jump
from −100 to −1 or 1 to 100. Reader routes it through its existing whole-book
page map and rejects zero or out-of-range counts. Multiswipe bindings expose
the same argument, and action sequences can add a page jump or change a saved
page-jump value without recreating the sequence.

It also opens highlight styles, typography, style tweaks, and status-bar
presets, cycles the current book's default highlight style, and toggles saved
custom hyphenation rules. **Set highlight action** assigns one of the nine
saved highlight outcomes directly; **Cycle highlight action** advances through
the same choices and wraps at the end. **Cycle page overlap marker** advances through the
five saved overlap styles for reflow books, and for fixed pages only when the
current view supports overlap. Each style can also be set directly from a gesture, multiswipe or profile action; setting a fixed-page style preserves whether overlap is enabled. **Toggle style tweaks** switches the per-book master
setting without opening the settings screen. Each built-in style preset is
available as a separate **Toggle: …** action; it preserves global defaults and
mutually exclusive preset groups while keeping the current reading anchor.
Both actions can be assigned to corner, edge or multiswipe gestures. **Toggle
panel zoom** switches the saved setting for
the current PDF, DjVu, or comic book when assigned to a gesture. Reader
also offers **Toggle regional zoom** for fixed PDF/DjVu pages. It fits the tapped
text block or a 2× image region and can return to the prior view. An unassigned
double tap uses regional zoom on fixed pages; configured double-tap bindings
and the optional ten-page jump take precedence according to the current mode;
see the
[regional zoom behavior](regional-free-zoom.md). Five read-timer actions now
match KOReader's set-alarm, set-interval, start, start-if-idle and stop
dispatcher flows. **Toggle chapter progress bar** switches the track between
chapter and whole-book progress; status-bar visibility remains a separate
setting. Reader currently offers 230 fixed binding choices, including eight horizontal and vertical fixed-page zoom-overlap presets with exact whole-percentage editing from 0% to 84%, using 1% taps and 5% holds, the PDF/DjVu embedded-text reflow toggle and
KOReader’s **Menu search** as **Find a setting** and **Set visible pages** action as **Set one page** and **Set two columns**. It uses the saved per-book
facing-page layout and preserves the reading anchor. **Set two columns** requires horizontal paged reflow and a
chapter wide enough for two columns; **Set one page** clears the facing-page preference. Fixed-page views report both
actions as unavailable. PDF and DjVu scans also offer **Force OCR**, **Prefer embedded text before OCR**, and auto-straightening stops at 0°, 5°, 10°, 15° or 25°. These appear in PDF/DjVu profiles and are unavailable in reflow and other fixed-page profiles. The two choices also appear in multiswipes and reflow-profile actions. **Edit book-specific
style tweak** opens the current reflowable book's CSS editor directly and is also available in multiswipes and text
profiles. **Set L/R margins**, **Set top margin**, and **Set bottom margin** expose KOReader's nine size-scaled stops
for each edge, and **Set top/bottom margin sync** applies the linked or independent state. These actions update the
current book, keep linked vertical edges synchronized, and are available in gestures, multiswipes, and reflow profiles. Publisher CSS and embedded-font On/Off actions, all six content-DPI presets, Fast/Best image scaling, and Original/Inverted night images also use the saved per-book Text settings and anchored reflow; these choices are available in gestures, multiswipes, and reflow profiles. Paged/Continuous view mode, top-status-header On/Off, and Legacy/Flat/Book/Web render modes are now assignable on the same surfaces. The page-mode action rejects vertical flow; fixed-page profiles omit reflow-only choices. Regressions are authored but unrun.
Reader also offers
saved left-to-right/right-to-left page-turn direction actions, numeric relative page jumps, direct dictionary-preset loading, open-preset and toggle-preset bindings, saved
status-bar presets, book shortcuts and installed-font arguments. **Save reading
data** binds KOReader's manual flush action to the existing immediate save and
leaves the open book at its current position. **Change zoom
factor** opens KOReader's 0.1×–10× editor for fixed-page documents; Reader's
separate Manual zoom Custom control retains its wider range. The **Reading
font** action opens the current book's font chooser and preserves its return
screen. **Use device fonts** and each installed font can also be assigned
directly; removed or ambiguous font references safely no-op. This is
partial KOReader dispatcher coverage:
see G-4 in the [gap register](koreader-gap-register.md) for the remaining
action families.

**Show bottom menu** opens the bottom reading controls without opening the top
menu. This mirrors KOReader's `ShowConfigMenu` dispatcher action and remains
separate from **Reading controls**, which opens the broader settings screen.
When the combined status is enabled, **Toggle status bar** follows
KOReader's footer toggle behavior and alternates between hidden and the
page/progress display; other status modes keep their normal cycle.

Each of KOReader's 53 typography language choices is also available as a direct
gesture, multiswipe and text-profile action. Applying one uses the saved,
anchored per-book typography reflow; an unknown saved language id safely no-ops,
and fixed-page books report that the action is unavailable.

**Set line spacing…** applies KOReader's exact 50–200% line-spacing dispatcher
value through Reader's anchored per-book reflow. It can be assigned to a single
gesture, an ordered gesture action, a multiswipe binding or action, and a text
profile. The value can be edited after assignment; dispatching it leaves the
reading view and Layout panel in place.

**Set font size…** applies an absolute logical font size from 12 to 255 at 0.1
increments through the same anchored reflow path. It is available for a gesture,
ordered gesture or multiswipe actions, and text profiles; changing it preserves
the reading passage without opening the Text controls.

**Set word spacing** applies the existing Small, Medium or Large space-width and
minimum-width preset through anchored reflow. The actions are available to
gestures, multiswipes and text profiles, and leave the current screen and
reading panel in place. Open the action editor after assigning one to enter an
exact scaling value (10–500%) and minimum width (25–100%); ordered gesture and
multiswipe actions can also be added or edited with those exact values.

**Last full-text search results** reopens the retained whole-book result list
for the current document, resetting a chapter-only filter. **Go to search start
page** restores the location saved when that search began while leaving its
results available. Both actions are assignable to gestures, multiswipes and
saved profiles.

**Book map overview** is available from the Navigation menu and dispatcher
bindings. Long-press a reflow chapter row or fixed-page map slot to open it;
reflow books group chapter ranges into one screen, while fixed books open the
root page map. The exact KOReader thumbnail and TOC-depth behavior still needs
comparison.

Fixed-page readers also expose capability-checked **Reflow scan as text**,
**Toggle continuous page scrolling** across fixed-page providers, and **Toggle
two-page spread** actions.
Reflow scan uses the existing OCR-backed text-flow screen and no-ops when the
document has no text capability. These actions reuse the same saved
view settings as the View Layout panel and leave the current page unchanged on
formats that do not support the mode.

Fixed-page gestures also expose Page/Content, Columns/Rows, Manual, and Full/Width/Height content-fit zoom actions. They use the same per-book settings and reject tile/manual zoom when a two-page spread is active.
Named status-bar presets can be applied directly from a gesture or multiswipe. Their stable IDs survive renaming; a deleted preset binding safely does nothing.

The pinned KOReader dispatcher exposes increase/decrease font size in half
steps and a reflow view-mode action. Reader uses its own gesture assignment
interface for those actions. Existing gesture and persistence regressions pass
on the desktop simulator; the new numeric-jump regression is authored but not
run, following the current implementation-first pass. Kindle comparison remains open. Default corner actions
also follow KOReader's reading profile: upper-right toggles the current page
bookmark, upper-left toggles page flipping, and lower-left opens front-light
controls. Upper-left now toggles the persisted **Page flipping** mode. While it
is on, a horizontal drag previews proportional page jumps in a compact overlay;
release commits the preview and cancellation returns to the opening location.
Reader Skim remains available as a separate action. Corner actions work in
both page and continuous-scroll modes. The live preview and mode regressions
are authored but have not been run; the pinned KOReader comparison remains
open. [KOReader font actions
and view mode](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/dispatcher.lua#L240-L277) · [KOReader gesture defaults](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/gestures.koplugin/defaults.lua) · [Reader gesture dispatch](../src/app/gestures.rs)

Reader also exposes KOReader's seven font-weight, eight font-contrast,
three font-hinting and four font-kerning presets as per-book actions for gestures, multiswipes and text
profiles. The actions use the anchored reflow update path and are unavailable
for fixed-page and vertical-writing layouts. Changing weight clears bold
simulation; setting contrast disables the separate text-contrast mode.
Regressions cover preset bounds, persistence, serialization and anchor
retention; execution is deferred.

Reading gestures also has a **Tap interval** setting for bounce filtering. Its
default is 0 ms (off); values from 0 to 2,000 ms are saved per Reader controls.
When enabled, a tap within that interval is ignored only if it is less than
KOReader's DPI-scaled 50-pixel threshold away on both axes. On the 300-DPI
Oasis 3 this is 93.75 framebuffer pixels. Double taps use the same strict
per-axis distance boundary and must arrive before, not at, the configured
deadline. The focused boundary regression is authored but remains unrun during
the implementation pass.

**Long-press interval** defaults to KOReader's 500 ms and accepts 100 ms steps,
up to 100 ms below the configured very-long-press interval. **Swipe interval**
defaults to 900 ms and accepts 100–2,000 ms in 100 ms steps. Reader sends both
persisted values through the pinned Tools interval setter on redraw. The
long-press threshold is applied without restarting Reader. Kindle builds route
the pinned Tools type-B classifier through Reader's multi-touch callback; it
consumes the saved swipe interval and preserves the one-finger hold and pan
path. The Tools revision still needs publication, and its clean-checkout build,
runtime comparison and focused regressions remain open.

Each gesture's binding screen also has **Always active while touch is locked**.
This persists the choice per gesture. While touch is locked, unselected custom
gestures remain blocked; selected single-touch, double-tap, swipe, and
multi-touch bindings can still run. The on-screen Exit and unlock controls keep
priority. Legacy left/right double-tap bindings remain eligible when their
matching legacy gesture is selected. Regressions for locked single-touch and
legacy double-tap routing are authored; they have not been run in this
implementation-first pass.

**Text selection refresh rate** is configurable from 1 to 60 Hz. It limits
partial redraw requests while keeping every intermediate range update and the
release coordinate. Defaults follow KOReader: 30 Hz on desktop and 5 Hz on
low-refresh Kindle hardware. The pinned Kindle input producer already caps
held-pan events at 5 Hz, so choosing a higher value cannot make the device send
more events. The keyboard has its own **Keyboard tap interval** setting (also
0–2,000 ms, default 0). Reader applies it only when an editor is active and the
tap is inside the shared on-screen keyboard area; other taps use **Tap
interval**.

## Gesture action sequences

**Action sequence…** lets any assigned gesture run up to 16 ordered actions.
Choose **Run all actions in order**, **Run one action per gesture** to cycle
through the list, or **Ask with a QuickMenu** to choose one action or run all.
QuickMenu options include center, edge, corner or near-gesture placement and
an optional keep-open setting. In QuickMenu mode, individual actions can have
custom labels and separators. Open an action to replace it, reorder it, edit a
page jump, rename it, or remove it. The previous saved binding-only sequence
format remains readable. The focused persistence, cycling, migration and
QuickMenu regressions are authored but have not been run; comparison with
pinned KOReader remains open.
