# Local document links

Reader asks before opening a supported local document linked from the current
book. Relative XHTML links remain inside that book. Local file URLs, absolute
paths and percent-encoded relative paths can open any Reader-recognized book,
archive, standalone image, or folder-based EPUB format. Fixed-page
external links resolve relative paths from the fixed book's directory and use
the same confirmation. The confirmation keeps its **Close** and **Read**
actions; reading a second book does not alter its source bytes.
Generic ZIP and RAR links are offered only when the file has the matching
archive-family signature, matching the library's archive admission checks.

For fixed-page documents, a numeric `?pos=` opens the requested one-based page.
For EPUB links, Reader accepts KOReader's normalized CREEngine XPointer,
percent-decodes it once, resolves it against the linked EPUB, and opens the
exact source anchor. A CHM target maps the one-based `DocFragment` ordinal to
KOReader's home, Contents, and URL-string-table order when Reader can
reconstruct that order, then resolves within the corresponding imported topic.
If the order is incomplete or ambiguous, Reader rejects the jump. A
single-chapter HTML or HTMLZ target uses the same bounded selector and
source-anchor mapper against its imported XHTML. TXT/PML and other single-file
reflow targets preserve source-relative anchors. Large TXT/ODT documents keep
their original XHTML compressed and resolve a link against that source before
mapping the anchor into Reader's bounded section; this keeps Reader's internal
pagination split from changing KOReader's `DocFragment[1]` target. A non-CHM
fragment ordinal other than one remains unsupported. A successful jump adds the
prior reading location to Reader's return history. A `?pos=` value is used only
when it is the first and only query value, following KOReader's
`ReaderLink:openFileFromLink` behavior.

EPUB links do not carry a KOReader DOM version. Reader therefore tries the
current and legacy spine-ordinal interpretations and follows the target only
when both resolve to the same source position, or only one interpretation is
valid. If the interpretations point to different valid chapters, Reader reports
the ambiguity instead of guessing. This covers legacy links when the old and
new spine maps agree, and when the document itself disambiguates the mapping.
Reader applies no XPointer to fixed-page documents. Malformed, unsupported or
unresolvable positions are not translated into a guessed page.

Computer-simulator validation for local-link admission and positions passes:

- `local_document` (3/3) covers Read/Close confirmation, encoded and relative
  paths, invalid ZIP/RAR decoys, a valid ZIP, ordinary directories named with
  a book extension, and the extracted-EPUB `mimetype` marker.
- `reading_a_local_` (2/2) opens the linked EPUB at its exact cross-spine
  XPointer and opens the requested PDF page.
- `versionless_` (4/4) checks current/legacy EPUB ordinal agreement and
  ambiguity rejection, single-file loose formats, and TXT/ODT anchors mapped
  through Reader-partitioned sections.
- `read_confirmation_opens_the_supported_local_reflow_provider_matrix` (1/1)
  opens TXT, PML, HTML file URLs, HTMLZ and a valid OpenDocument Text package
  through the Read confirmation. The reviewed ODT frame is
  [here](screenshots/reader-local-odt-link.png).

Direct TXT/PML, HTML/HTMLZ and ODT link-opening flows now pass in the simulator.
A direct CHM-link workflow, broader real-book provider matrix and
pinned-KOReader comparison remain open.
The tests are
`app::external_link::local_epub_xpointer_tests::reading_a_local_epub_link_with_a_koreader_xpointer_opens_its_saved_anchor`,
`app::external_link::local_pdf_position_tests::reading_a_local_pdf_link_with_a_page_opens_that_page`,
`app::external_link::local_document_popup_tests::local_document_links_read_the_file_or_close_and_keep_the_book_open`,
`app::link_taps::local_document_tests::local_document_links_include_every_reader_supported_format`,
`app::link_taps::local_document_tests::local_documents_resolve_only_existing_book_files_and_keep_chapter_links_internal`,
`cre_pointer::tests::versionless_link_positions_accept_unambiguous_legacy_and_reject_divergent_ordinals`,
`cre_pointer::tests::versionless_local_text_positions_resolve_only_inside_the_single_imported_document`,
`cre_pointer::tests::versionless_local_text_positions_map_through_reader_partitioned_sections`, and
`cre_pointer::tests::versionless_local_positions_resolve_in_single_chapter_loose_formats`, and
`app::external_link::local_reflow_provider_tests::read_confirmation_opens_the_supported_local_reflow_provider_matrix`.

![Reader opened at a local EPUB link's KOReader XPointer target](screenshots/local-document-xpointer-target.png)
