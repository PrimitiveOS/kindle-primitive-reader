# DjVu render modes

Reader stores DjVu's render mode with the current book and exposes the six
KOReader choices under the fixed-page **View layout** panel. The mode is
applied after the same page fit, rotation, pan, crop and deskew transforms as
the normal composite render.

| KOReader mode | Reader behavior |
| --- | --- |
| Color | Uses the normal composite renderer. This is the default and is omitted from saved preferences. |
| Black & white | Uses the page's bilevel mask when it has no color layer; color pages keep the normal composite, matching DjVuLibre's mode behavior. |
| Color only | Requires a color layer and uses the normal composite renderer. Bitonal pages report an unavailable-layer render error. |
| Mask only | Draws the decoded bilevel mask as black on white. |
| Color background | Draws the decoded BG44 or bounded BGjp background layer. |
| Color foreground | Draws the decoded FG44, bounded FGjp, or bounded FGbz palette foreground through the bilevel mask. |

Layer-only modes use the decoder's cached mask or IW44 layers where available.
JPEG-backed layers use Reader's bounded image decoder. FGbz palette indices are
decoded through the existing 8 MiB BZZ output cap. Before requesting an indexed
JB2 decode, Reader reads the Sjbz dimensions and rejects maps above 4,194,304
source pixels (a 16 MiB i32 map). The decoded color-index table has the same
entry limit. Larger palette pages fail closed before allocating the per-pixel
map. Layers are mapped into upright page space before the viewport transform.
Missing or malformed layers fail closed to a Reader render error; the
application does not silently substitute a different layer.

This is an implementation checkpoint, not parity closure. The six output modes
have not yet been compared against pinned KOReader, and the large-page FGbz
limit needs comparison against real books. These items remain open in
[`plan.md`](plan.md#phase-5--formats-lowest-priority--evaluate-licences-first).

Regression cases cover old-book defaulting, per-book preference round trips,
mask extraction, IW44 and JPEG background rendering, JPEG and FGbz foreground
rendering, JB2 dimension preflight, the FGbz index-count boundary, missing-layer
behavior, and the transformed mask path for a rotated page. They are authored
but have not been run as part of the deferred verification pass.
