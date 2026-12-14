# Additional reading file extensions

Reader recognizes `.epub3` as an EPUB, including extracted publication folders,
and uses the existing EPUB parser, content limits, positions, whole-book page
index and embedded-font handling. `.log` uses the plain-text reader. `.log.zip`
and `.md.zip` use the bounded single-document ZIP importer, requiring exactly
one `.log` or `.md` member respectively. `.html.zip` and `.htm.zip` use the
HTMLZ importer. It retains its prior choice when exactly one top-level HTML
file exists. Otherwise, a unique top-level `index` or `default` file is
accepted; without a top-level HTML file, one nested HTML file or one unique
nested default is accepted. In these newly supported cases, duplicate or
ambiguous candidates are rejected. Relative CSS
and image paths use the selected member's directory and stay inside the
archive. This compound-suffix importer remains separate from general mixed
archive browsing. A plain `.zip` uses the Library archive picker and can open
any selected standalone Reader format, including PDF, EPUB and office files,
without writing extracted content into `Documents` (`docs/archive-reading.md`).
[Compressed text](text-zip-reading.md)

The in-memory ZIP candidate remains limited to its documented text, markup and
FictionBook formats. General mixed-archive member selection is handled through
the Library picker and bounded private cache instead. [Generic ZIP
candidate](generic-zip-reading.md)

An `.xml` file with an XHTML `html` root uses the standalone XHTML reader; one
with a FictionBook root uses the FB2 adapter, including its namespace and
structure checks. Other XML is shown as literal source text so that markup and
values remain visible; Reader does not claim general XML stylesheet or document
layout support. XML and other content still have the existing input and layout
size limits. The file suffix chooses a provider, and the provider validates the
actual content before reading it.

KOReader's pinned CREngine registration lists these suffixes, but its archive
selection and general XML rendering support are broader than these bounded
adapters. The new aliases and authored malformed/ambiguous ZIP checks have not
been built or tested in the simulator or on Kindle. [Pinned registrations](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/document/credocument.lua#L1594-L1624)
