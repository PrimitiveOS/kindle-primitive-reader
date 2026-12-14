# Image format coverage against KOReader

This is an extension inventory against the pinned KOReader v2026.07.1 source.
It checks Reader's standalone and comic image decoder dispatch; it does not
claim pixel-level decoder parity or EPUB embedded-image parity.

| KOReader extension(s) | KOReader registration | Reader format/decoder |
| --- | --- | --- |
| `.gif` | `document/picdocument.lua`; also `DocumentRegistry.image_ext` | `Gif`; bounded frame-zero decoding |
| `.jpg`, `.jpeg` | `document/picdocument.lua`; also `DocumentRegistry.image_ext` | `Jpeg`; bounded raster decoder |
| `.png` | `document/picdocument.lua`; also `DocumentRegistry.image_ext` | `Png`; bounded raster decoder |
| `.webp` | `document/picdocument.lua`; also `DocumentRegistry.image_ext` | `WebP`; bounded still-image decoder |
| `.svg` | `DocumentRegistry.image_ext`; CRE provider | `Svg`; bounded rasterization |
| `.tif`, `.tiff` | `DocumentRegistry.image_ext`; PDF provider | `Tiff`; bounded first-directory decoding |
| `.hdp`, `.wdp`, `.jxr` | PDF provider (JPEG XR) | `JpegXr`; pure-Rust bounded decoder |
| `.j2k`, `.jp2` | PDF provider (JPEG 2000) | `Jpeg2000`; bounded decoder |
| `.pam`, `.pbm`, `.pgm`, `.pnm`, `.ppm` | PDF provider (portable any/binary/graymap formats) | `Pnm`; bounded raster decoder |

Reader also supports `.bmp`, `.ico`, `.tga`, `.qoi`, and `.ff` (Farbfeld),
with extension-aware decoding where the format cannot be reliably guessed from
its bytes. No additional image suffix from the pinned KOReader registration
inventory is currently missing from Reader. The implementation work for image
format inventory is therefore complete; decoder behavior, malformed-input
bounds, orientation, archive-member handling, EPUB inclusion and visual parity
remain subject to the plan's deferred verification work.

## Pinned-source evidence

- KOReader's generic image viewer accepts `.gif`, `.jpeg`, `.jpg`, `.png`,
  `.svg`, `.tif`, `.tiff`, and `.webp` through
  `build/parity-review/koreader-macos-reference/sources/koreader/frontend/document/documentregistry.lua`.
- The picture providers add JPEG XR, JPEG 2000, and PNM variants in
  `.../frontend/document/pdfdocument.lua`; GIF, JPEG, PNG, and WebP also have
  dedicated PicDocument registration in `.../frontend/document/picdocument.lua`.
- Reader maps extensions in `src/library.rs` and dispatches bounded decoding
  in `src/comic.rs`, with JPEG 2000 and TIFF decoders in `src/jpeg2000.rs` and
  `src/tiff_image.rs`.
