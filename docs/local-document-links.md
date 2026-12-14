# Local document links

Reader asks before opening a supported local document linked from the current
book. Relative XHTML links remain inside that book. Local file URLs, absolute
paths and percent-encoded relative paths can open any Reader-recognized book,
archive, standalone image, or folder-based EPUB format. Fixed-page
external links resolve relative paths from the fixed book's directory and use
the same confirmation. The confirmation keeps its **Close** and **Read**
actions; reading a second book does not alter its source bytes.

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

The simulator integration test opens a two-spine EPUB through an encoded local
link and checks that the resolved chapter and exact source anchor are active.
The mixed XHTML/SVG spine test verifies unambiguous legacy resolution and
fail-closed handling when current and legacy ordinals select different valid
chapters. CHM, HTML/HTMLZ and TXT/PML paths are authored but have not been built
or compared with KOReader. The TXT regressions also check the source block,
character offset, rejection of a second fragment ordinal, and a pointer mapped
through Reader-partitioned sections. The checks are
`app::external_link::local_epub_xpointer_tests::reading_a_local_epub_link_with_a_koreader_xpointer_opens_its_saved_anchor`
and
`cre_pointer::tests::versionless_link_positions_accept_unambiguous_legacy_and_reject_divergent_ordinals`
and
`cre_pointer::tests::versionless_local_text_positions_map_through_reader_partitioned_sections`.

![Reader opened at a local EPUB link's KOReader XPointer target](screenshots/local-document-xpointer-target.png)
