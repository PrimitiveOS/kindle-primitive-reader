# Reading files inside ZIP and RAR archives

Reader lists supported files inside mixed-content `.zip` and `.rar` archives
and opens the selected member through its normal reader. This covers every
standalone format that Reader recognizes, including reflowable documents, PDF
and DjVu, comic archives, and supported images. A ZIP can contain up to four
nested `.zip` archive layers; each can expose supported Reader documents, while
deeper generic ZIPs and generic archives inside RAR are excluded. ZIP members
that use a recognized compound suffix, such as `.fb2.zip`, retain that suffix
in the private cache so Reader dispatches them through the right importer.

Opening an archive that contains one or more selectable files shows the member
list. Nested member paths are grouped into folder rows and can be browsed with
the Library's usual folder navigation. Entering a nested ZIP keeps a return
path to the parent archive and folder. The header identifies the source
archive, its format and size, and the current archive folder; document rows
show their format and size. Rows follow the Library's selected folder-sort
preference. Oversized members remain visible as unavailable entries.
Generic text ZIPs with one directly readable member keep the existing
direct-open behavior; RAR archives and mixed archives use the picker.

Reader validates the archive directory, member paths, duplicate names,
compression method, encryption and symlink flags before presenting entries.
The selected member is streamed through its standalone format size bound and
ZIP CRC check into `reader-archive-cache` beside Reader's private state. The
extracted file is never written into `Documents`; the source archive is
read-only. The cached book uses a stable archive fingerprint and member index
for saved progress, bookmarks and other per-book reading settings.

RAR reading supports independent, non-solid, unencrypted, single-volume RAR4
and RAR5 archives. Reader validates the archive structure and selected member
again before extraction, uses the decoder's header, workspace, dictionary,
output and time limits, and checks available member checksums. Solid archives,
encrypted headers or members, links, split members, multivolume sets, unsafe
paths, duplicate names, self-extracting prefixes, unsupported compression and
nested generic archives inside RAR are not opened. The original archive remains
read-only.

Reader shows only supported standalone members and folders that contain them.
Folder navigation uses in-memory virtual paths and does not extract folders or
write archive contents to `Documents`. Arbitrary-file extraction and
extract-all are outside this reading-focused Reader scope.

The private cache is limited to 256 MiB. Cache files tied to saved reading state
are retained; unreferenced archive folders are pruned before a new extraction.
The source archive and cached ancestors in the active return path are retained
for the duration of nested extraction, including when a nested ZIP does not yet
have a saved-book reference.
The cache cap can prevent opening a member whose standalone format limit is
larger than the available archive-cache budget.

ZIP and RAR member-listing, four-level nested-ZIP opening, one-level nested-ZIP
return navigation, path-rejection and selected-extraction regressions are
authored but have not been run in this implementation-first pass. The nested-ZIP
regressions check that extracting a child member does not prune its active source
or cached ancestors in the parent return chain.
The app-level EPUB/PDF archive test also checks that both formats open and the
original ZIP stays byte-for-byte unchanged. Pinned KOReader comparison, real
mixed-archive coverage and the deferred Reader verification pass remain open in
`docs/plan.md`.
