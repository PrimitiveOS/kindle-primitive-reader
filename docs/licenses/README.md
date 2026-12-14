# Reader release notices

The staged package includes the project software terms in `LICENSE` and
the project documentation and artwork terms in `LICENSE-DOCS`.

[THIRD-PARTY.txt](THIRD-PARTY.txt) records the locked Kindle dependency versions,
licences, and exact source links. The source of each MPL 2.0 component is
available from its listed crate archive. PrimitiveOS Tools is used under its
PolyForm Noncommercial option. Reader uses self_cell under its Apache 2.0
option. The USB drive-mode artwork is from PrimitiveOS
Launcher. [Launcher artwork terms](https://github.com/PrimitiveOS/kindle-primitive-launcher#licence)

- [SRELL](SRELL.txt) covers the ECMAScript engine used in reflow search. The ARMHF binary uses the same LLVM [libc++](ocr/libcxx-LICENSE), [libc++abi](ocr/libcxxabi-LICENSE) and [libunwind](ocr/libunwind-LICENSE) runtimes already distributed with OCR.
- [American and British English hyphenation patterns](ENGLISH-HYPHENATION.txt) cover the dictionaries compiled into native reflow.
- [Spanish, Italian, and Portuguese hyphenation patterns](HYPHENATION-ES-IT-PT.txt) record the upstream versions, checksums, and terms for those dictionaries.
- [Estonian and Finnish hyphenation patterns](HYPHENATION-ET-FI.txt) record the upstream versions, checksums, and terms for those dictionaries.
- [Danish and Dutch hyphenation patterns](HYPHENATION-DA-NL.txt) record the upstream versions, checksums, and terms for those dictionaries.
- [Wuff](WUFF.txt) contains the MIT terms for the isolated WOFF 2 decoder.
- [chardetng](CHARDETNG-APACHE.txt) contains the Apache 2.0 and MIT notices
  for bounded legacy TXT charset detection.
- [French and German hyphenation patterns](HYPHENATION-FR-DE.txt) record the upstream versions, checksums, and terms for those dictionaries.
- [Bulgarian, Galician, Irish and Ukrainian hyphenation patterns](HYPHENATION-BG-GL-GA.txt) record their individual upstream terms and checksums.
- [Hungarian hyphenation patterns](HYPHENATION-HU.txt) include the original source under [MPL 1.1](MPL-1.1.txt); distribution review is pending.
- [Malayalam hyphenation patterns](HYPHENATION-ML.txt) include the original source and MIT terms.
- [Greek hyphenation patterns](HYPHENATION-EL.txt) include the original Ancient Greek source under [LPPL 1.3c](LPPL-1.3c.txt).
- [Classical and liturgical Latin hyphenation patterns](HYPHENATION-LA.txt) include the original sources and MIT terms.
- [Georgian hyphenation patterns](HYPHENATION-KA.txt) include the original source and MIT terms.
- [Esperanto hyphenation patterns](HYPHENATION-EO.txt) include the original pattern and m4 source under [LPPL 1.3c](LPPL-1.3c.txt).
- [Friulian hyphenation patterns](HYPHENATION-FUR.txt) include the original source and MIT terms.
- [Basque hyphenation patterns](HYPHENATION-EU.txt) include the original source, permission notice, and description of the generated subset.
- [Romansh hyphenation patterns](HYPHENATION-RM.txt) include the original source and MIT terms.
- [Piedmontese hyphenation patterns](HYPHENATION-PMS.txt) include the original source and MIT terms.
- [Welsh hyphenation patterns](HYPHENATION-CY.txt) include the original source and MIT terms.
- [Occitan hyphenation patterns](HYPHENATION-OC.txt) include the original source and MIT terms.
- [Icelandic hyphenation patterns](HYPHENATION-IS.txt) include the original source under [LPPL 1.3c](LPPL-1.3c.txt).
- [Lithuanian hyphenation patterns](HYPHENATION-LT.txt) include the original source and MIT terms.
- [Norwegian hyphenation patterns](HYPHENATION-NO.txt) include the original source and its copyright and permission notice.
- [Croatian hyphenation patterns](HYPHENATION-HR.txt) include the original source under [LPPL 1.3c](LPPL-1.3c.txt).
- [Turkish hyphenation patterns](HYPHENATION-TR.txt) include the original source under [LPPL 1.3c](LPPL-1.3c.txt).
- [Catalan hyphenation patterns](HYPHENATION-CA.txt) include the original source under [LPPL 1.3c](LPPL-1.3c.txt).
- [Swedish hyphenation patterns](HYPHENATION-SV.txt) include the original source under [LPPL 1.3c](LPPL-1.3c.txt).
- [Russian hyphenation patterns](HYPHENATION-RU.txt) include the original source and [LPPL 1.3c](LPPL-1.3c.txt).
- [Polish hyphenation patterns](HYPHENATION-PL.txt) record the upstream source, checksum and selected MIT terms.
- [Slovak and Slovenian hyphenation patterns](HYPHENATION-SK-SL.txt) record their upstream sources, checksums and selected MIT terms.
- [PDF assets](pdf/README.md) covers embedded fonts, character maps, and colour
  profiles supplied by the Hayro PDF libraries.
- The KOReader statistics importer links the SQLite 3.50.2 amalgamation
  included in libsqlite3-sys 0.35.0. The SQLite sources carry the authors'
  copyright disclaimers. The Rust bindings and wrapper notices are in
  [THIRD-PARTY.txt](THIRD-PARTY.txt). [Exact crate source](https://static.crates.io/crates/libsqlite3-sys/libsqlite3-sys-0.35.0.crate)
- [Nerd Fonts Symbols](NERDFONTS.txt) covers the MIT-licensed private-use
  symbol fallback font included with Reader.
- [Noto Sans Arabic](OFL-NotoSansArabic.txt) is bundled under the SIL Open Font
  License 1.1 as a shaping and glyph fallback for Arabic text and interface labels.
- [STIX Two Math](OFL-STIX-Two-Math.txt) is bundled under the SIL Open Font
  License 1.1 for OpenType MATH formula layout.
- [RTF OEM mappings](RTF-OEM.txt) records Unicode's CP437/CP850 source tables
  and the accompanying [Unicode notice](UNICODE-DATA.txt). Distribution review
  remains open.
- [Isolated lossless WebP](WEBP-LOSSLESS.txt) records the pinned decoder, local
  allocation-limit patch and packaged MIT/Apache notices. Distribution review
  remains open.
- The MIT-licensed [vendored DjVu BZZ decoder](../../vendor/djvu-bzz) pins the
  upstream source and adds Reader's decoded-output limit.
- [Rust Standard Library notices](runtime/RUST-COPYRIGHT.html),
  [Apache 2.0](runtime/RUST-APACHE.txt), and [MIT](runtime/RUST-MIT.txt) come
  from the Rust 1.100.0 distribution used for the ARMHF build.
- [musl copyright](runtime/MUSL-COPYRIGHT.txt) and [Zig MIT](runtime/ZIG-MIT.txt)
  come from the Zig 0.17.1 distribution used for the ARMHF build.

Run `python3 docs/licenses/collect.py` after changing the locked dependencies.
It uses the cached Cargo sources and fetches upstream texts for crates published
without licence files. Update the bundled asset and runtime notices when their
versions change.

The JPEG XR decoder and its MIT/Apache-2.0 notices are included in the locked
dependency list; the small decoder vector used by Reader regressions is
identified in [`tests/fixtures/README.md`](../../tests/fixtures/README.md). The
QOI decoder's MIT/Apache-2.0 notices are included as well.
