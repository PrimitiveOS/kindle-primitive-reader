# Saved reflow position recovery

When an existing reflow book has a saved reading position, Reader stages its
saved chapter and location before switching away from the current book. If the
chapter cannot be opened or a saved source anchor cannot be resolved in the
current edition, the open fails with an explanation and the saved position is
kept. Reader does not silently replace it with the beginning of the book.

For an ordinary packaged EPUB, if opening the saved position fails but the
beginning can be staged, Reader offers **Open beginning**. The confirmation
explains that it replaces the saved position; Cancel leaves it unchanged. Reader
rechecks the book identity, source stamp and saved position, stages the beginning
again, and persists its position before switching books. A failed check or save
leaves the old position and annotations intact. Folder books, raw-whitespace
positions and migration-dependent openings do not use this recovery path.
The stamp is metadata-based and relies on the supported single-writer storage
model. Mac simulator tests use the bundled Field Notes EPUB and cover the full
prompt journey: Cancel by button or PageBack leaves the saved file byte-for-byte
unchanged; confirming opens at the start and replaces the saved reading position
while keeping a bookmark, a highlighted passage and its note; and confirmation rejects a changed saved
position or EPUB file stamp without replacing the current position. When another
book is already open, its page and active state remain intact while the recovery
prompt is pending or canceled; confirming replaces it only after the target can
be opened. The captured
[recovery prompt](screenshots/resume-recovery-open-beginning.png) shows the user
confirmation before replacement.

The saved anchor also remains authoritative when its passage is omitted by EPUB
CSS. The simulator test injects a `display:none` span into Field Notes, stores an
anchor in that span, closes and reopens Reader, then checks that the same anchor
is still current and is still classified as `CssOmitted`. [Simulator capture](screenshots/css-hidden-resume.png).

If an automatic opening profile refers to a font that is no longer installed,
Reader keeps the saved book settings and source anchor. Simulator coverage now
saves this case, restarts Reader, and verifies the same position, settings and
profile warning after reopening. [Simulator capture](screenshots/auto-profile-resume-fallback.png).

A valid source anchor remains authoritative when its text is temporarily hidden
by a stylesheet. Older page-only records retain their existing page fallback and
may be clamped to the available pages. If an automatic reading profile cannot
preserve an anchor, Reader retries the saved layout instead of applying that
profile. A later explicit reading action can update the position normally.

For an EPUB with a missing spine member, Reader displays a one-page recovery
notice and a forward page turn enters the following spine item. The Mac
simulator test opens the damaged copy of Field Notes EPUB 2, bookmarks the
notice, turns forward, saves, and reopens at the available chapter with the
bookmark intact. [Simulator capture](screenshots/missing-epub-chapter.png).

The outgoing book stays open after a failed switch. The existing switch path
still closes a temporary PDF search-fit view before preparing the new book,
so that transient view and its directional search state may be cleared even
when the switch fails. A viewport change may also decline a CSS-hidden focus
if it cannot place that anchor visibly; the saved position is retained.

The recovery prompt, CSS-hidden anchor persistence and missing-spine recovery
are verified on the Mac simulator with bundled or generated EPUB fixtures. The
normal-picker real-file smoke also opened one local PDF, TXT and HTML document,
saved state and resumed each in a fresh process using separate temporary Reader
data; their pages were not copied into the repository. Additional Documents
corpus files, stylesheet-hidden and automatic-profile cases, and Kindle behavior
still require verification.
