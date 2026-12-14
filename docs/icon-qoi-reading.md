# ICO and QOI images

Reader opens `.ico` and `.qoi` files as still images and as pages inside CBZ,
CBT and supported CBR comics. It renders the selected ICO image or the single
QOI canvas in grayscale, compositing transparency onto the page background.

Image input is capped at 16 MiB. Decoded images are limited to 4,096 pixels on
each side and 8,388,608 pixels total, with a 32 MiB decoder allocation ceiling.
An ICO may contain multiple icon sizes; Reader displays the entry selected by
the bounded `image` decoder. QOI animation and embedded metadata are not part
of the format.

The ICO implementation comes from the already-pinned `image` crate. Enabling
QOI adds `qoi` 0.4.1, a pure-Rust decoder under MIT or Apache-2.0. Its source
archive and both notices are listed in `docs/licenses/THIRD-PARTY.txt`.

Regression coverage exercises standalone images, CBZ and CBT pages, extension
recognition and malformed inputs. These regressions are authored and remain in
the deferred verification pass.
