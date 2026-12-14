# JPEG XR reading support

Reader opens `.jxr`, `.wdp`, and `.hdp` as standalone fixed-page images and as
pages inside CBZ, CBT, and CBR comics. The displayed page follows the stored
orientation and is converted to grayscale for the Kindle display. Transparent
pixels are composited onto white.

The decoder accepts 8-bit grayscale, RGB, and RGBA JPEG XR images. It applies
Reader limits before allocating decode output: 16 MiB compressed input, a
2,200,000-pixel ceiling, and a 6,600,000-sample work ceiling. Image sides also
remain subject to Reader's 4,096-pixel limit. Some larger or higher-bit-depth
images therefore remain unsupported; 16-bit and floating-point output, CMYK,
and n-channel images are outside the decoder subset.

Reader uses the pure-Rust `jpeg-xr` 0.1.0 crate, with no transitive
dependencies. Its package and MIT/Apache-2.0 notices are recorded in
[`docs/licenses/THIRD-PARTY.txt`](licenses/THIRD-PARTY.txt). The 47 × 39
lossless grayscale regression fixture comes from the crate's test vectors and
is identified in [`tests/fixtures/README.md`](../tests/fixtures/README.md).
The grayscale, RGB, alpha-plane, comic, all-eight-orientation, and
format-detection regressions are authored but have not been run; they are
queued for the final verification pass.
