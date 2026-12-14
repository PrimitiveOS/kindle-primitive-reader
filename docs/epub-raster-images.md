# EPUB raster illustrations

EPUB reading pages reuse Reader's bounded still-image decoders for JPEG XR (`.jxr`, `.wdp`, `.hdp`), JPEG 2000
(`.jp2`, `.j2k`), TGA, Farbfeld (`.ff`), ICO and QOI illustrations. JPEG XR and JPEG 2000 use their existing
signature-aware decoders. TGA is selected only from the validated resource extension or a recognized data-URI MIME
type because TGA has no reliable magic signature.

Each added illustration is decoded through `ImagePage`, converted to grayscale, then encoded as a PNG with a
16 MiB output cap before it enters the existing EPUB image layout. Source archive bytes and resource paths are not
rewritten. The decoded image still uses the existing side, pixel, input-byte and per-chapter illustration limits.
Formats already handled by the EPUB path, including JPEG, PNG, BMP, PNM, GIF, WebP and TIFF, retain their existing
handling.

The focused regressions cover bounded TGA conversion, data-URI MIME hinting, unchanged source bytes and the standard
PNG no-conversion path. They are authored but have not been run in this implementation-first pass. Other image
formats remain out of scope until their decoders, resource limits and dependency terms are reviewed.
