# Multi-touch reading gestures

## KOReader behavior at the pinned revision

KOReader exposes four two-finger corner taps, eight directional two-finger
swipes, spread, pinch, clockwise or counter-clockwise rotation, and two-finger
hold/hold-pan gestures. Reader defaults bind east to Contents, west to
Bookmarks, north and south to frontlight up/down when a light is available, and
spread/pinch to font size up/down. Corner taps, diagonal swipes, rotations and
holds have no default action. Two-finger swipes use the full screen. Corner
taps use the same eighth-screen rectangles as the single-finger corner
gestures, and neither corner taps nor stationary holds take over the reading
footer's status or Exit controls.

The two-finger tap duration defaults to 300 ms and is configurable from 100 to
2,000 ms. KOReader accepts a tap only when both contacts finish before the
configured duration and each contact moves less than 20 DPI-scaled pixels on
both axes. It scales the two-finger tap threshold from 20 dp and its pan
threshold from 35 dp; on the Oasis 3 at 300 DPI these become 38 px and 66 px.
Long-press recognition defaults to 500 ms; Swipe interval defaults to 900 ms.
Both are configurable in Reader, with 100 ms steps and 100–2,000 ms swipe
bounds. Direction sectors use the same 0.577 and 1.732 diagonal boundaries as
KOReader.

Sources: [KOReader gesture defaults](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/gestures.koplugin/defaults.lua),
[gesture manager and zones](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/gestures.koplugin/main.lua),
[gesture detector](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/device/gesturedetector.lua),
and [Oasis 3 device profile](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/device/kindle/device.lua).

## Local implementation

Reader-side gesture dispatch supports all 16 configured two-finger tap/swipe/spread/pinch/rotation bindings, plus an assignable stationary **Two-finger hold** action. It maps classified spread/pinch axes to fit modes or distance-scaled zoom actions. Tools commit `1a497ed` adds the Linux type-B slot classifier and routes completed gestures through both legacy and viewport-aware Reader contact loops. The new shared Tools change emits a live hold at the saved long-press threshold, hold-pan samples when both contacts travel at least 66 px in the same direction, and a release when either contact lifts. Samples are paced at 5 Hz, matching the existing low-refresh input cadence. Reader dispatches the hold binding immediately, retains the current saved interval, applies touch-lock and reading-area/footer priorities, and cancels safely when an overlay interrupts the sequence. More than two contacts cancels the lifecycle. The legacy and viewport paths project the midpoint through the active turn; viewport events are generation-fenced to discard stale contacts. The classifier consumes the persisted 900 ms swipe interval and reports directional spread/pinch distance. Regression cases now cover live start/pan/release, early contact loss, screen-turn projection, stale generations, and Reader dispatch; they have not been run. Reader now pins local Tools commit `bd8693f`; it is unpublished, so clean-checkout compilation, controller behavior and pinned-runtime comparison remain open.

## Remaining parity and verification work

- Confirm that the Oasis 3 controller exposes two usable type-B slots and that
  the event parser pairs their lifetimes and positions as expected.
- Compare live hold-pan sampling and first-contact release against KOReader,
  especially when contacts lift at different times or when movement crosses the
  66 px threshold at the same time as the hold interval.
- Exercise top/bottom bars, page Exit, touch-lock, selection, overlays, rapid
  page turns, sleep/wake, and USB interruption so one multi-touch sequence
  cannot trigger a duplicate page action or strand the Reader.
- Publish the pinned Tools revision after the deferred implementation and
  verification pass validates it.
- Unit and functional tests have been authored but not run. Simulator,
  screenshots, Kindle, release, and publication checks remain deferred to the
  verification pass.

The shared input code uses the Linux type-B slot protocol. The [kernel
documentation](https://www.kernel.org/doc/html/latest/input/multi-touch-protocol.html)
describes type A as obsolete and type B as the current slot-based protocol.
