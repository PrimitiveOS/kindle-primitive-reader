# KOReader metadata export

From **Book details**, choose **Export KOReader metadata** to save the current PrimitiveOS Reader reading status,
rating/review, imported descriptive fields, and supported per-book reading settings in a KOReader-compatible
`metadata.<format>.lua` sidecar file. Reader places it under
`Documents/reader/exports/koreader/<book-id>/<book-name>.sdr/` so it can be inspected or copied alongside the matching
book when needed.

The copy includes the sampled `partial_md5_checksum`, Reader-supported `summary.status`, `summary.rating`,
`summary.note`, and imported `doc_props` fields,
custom Contents and flow markers, their active/edit flags, explicit fuzzy-search preference, Wikipedia language,
preferred/disabled dictionaries when each has a unique installed KOReader name, and saved per-book logical font size,
line spacing, font-weight delta and kerning mode. A non-default font-hinting choice is also exported. Font size is
limited to 12–255, line spacing to 50–200%, weight delta to -3–+5.5, kerning mode to KOReader's 0–3 values, and
hinting mode to 0–2. Reader also imports and exports the saved typography language, whether embedded language tags are
respected, automatic and algorithmic hyphenation, soft-hyphen-only mode, soft-hyphen trust, and hanging punctuation.
Language tags are validated before they enter book state; `text_lang=nil` clears an explicit override so publication
language rules apply. KOReader's floating-punctuation value is limited to its documented per-book 0/1 form. Reader
also imports and exports KOReader's scroll-page overlap cue and its `none`, `dim`, `arrow`, `line` or
`dashed_line` marker style. These settings remain per-book preferences. Markers export only when Reader can encode an
exact source XPointer for EPUB or a one-based page number for a fixed document. Unsupported locations and ambiguous or uninstalled dictionaries stop the export with
an error rather than being dropped. Values are bounded, Lua strings are escaped, and duplicate dictionary names are
rejected.

The import preview exposes supported typography and hyphenation values with the other reading settings. Applying them
requires the sampled book fingerprint to match. Reader saves them to that book and applies them the next time it is
opened, so the current page is not repaginated underneath the import flow.

Reading status is transferred explicitly with the sidecar summary. KOReader `reading`, `abandoned`, and `complete`
map to Reader **Reading**, **On hold**, and **Finished**. An explicit Reader **Unread** export writes `status=nil`,
which clears a stale status when merging into an existing copy. Importing a missing or nil status leaves the local
status unchanged. Status-only summaries can be previewed and applied after the book fingerprint matches.

When an adjacent sidecar exists, export reads it under the same bounded, literal-only parser used for import and
merges the generated values into the separate export copy. Reader-owned fields replace their previous values;
unknown top-level fields and unknown nested `summary`/`doc_props` entries are retained. Executable or malformed Lua
is rejected. The current book and its `.sdr` directory are never opened for writing.

The serializer and UI regressions cover round-trip values, invalid data rejection, unknown-field retention, and
source-file preservation. They have not been run yet. Pinned-runtime comparison, remaining per-book settings,
profile triggers, the action editor, and a full import/export workflow remain open in
[the parity plan](plan.md#phase-4--lookup-status-and-local-reading-data).
