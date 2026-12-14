# Book information

Open **Book details** from the Reader library or reading controls. Reader loads
publication metadata in the background. When a description is available,
**Read description** opens a paginated text view. Use the physical page buttons,
swipes or on-screen controls to move through it, and Back to return to the same
Book details page. Imported KOReader description overrides take precedence over
the publication text. Descriptions are bounded and cached by book edition;
reading one never changes the document.

Choose **Edit book information** to change title, authors, series, series index, language, keywords or description in Reader's per-book metadata. Open one field at a time, save it back to the draft, then choose **Save book information** to persist the group. Canceling a field discards only that field's current edit; leaving the list discards the unsaved draft. Empty fields clear that Reader override. The series index must be numeric, and each field is bounded to 16 KiB.

Reader uses the edited title and authors in its library rows and opening metadata. The source publication and any adjacent KOReader sidecar remain untouched. Exporting KOReader metadata continues to create a separate copy under **Reader exports**.

The editor can also change metadata that was imported from a fingerprint-matched KOReader sidecar. Custom covers are managed separately from descriptive metadata: choose a supported image from Documents in **Book details**, preview it with **View cover**, or clear the override. The original book and image stay unchanged. A small grayscale thumbnail is cached for the Library list and regenerated when a new cover is selected; malformed cache entries fall back to the normal document icon. The Library has saved Details and three-column Cover mosaic layouts. It extracts declared covers from EPUB, FB2, FB3 and MOBI in a serial background worker with a bounded memory cache; unsupported or invalid covers keep their typed fallback. Details and mosaic entries show saved progress and reading status during normal name sorting, while the dedicated reading sorts retain their focused labels. Exact pages-read counts and pinned KOReader appearance/choice comparisons remain open.

Regressions for field editing, description pagination and return navigation, cover persistence, thumbnail-cache
decoding and source-file preservation are authored but have not been run. Simulator screenshots and Kindle
acceptance remain in the deferred verification phase.
