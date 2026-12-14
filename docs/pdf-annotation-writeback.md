# PDF annotation write-back

Reader keeps PDF write-back off for every book by default. In **Highlights**, choose **Write highlights into this PDF**
to opt in for the open PDF. Reader immediately synchronizes its saved highlights, then keeps the PDF in sync when those
saved marks are edited or removed. Turn the option off to stop writing. Use **Export annotated PDF** when you want a
separate copy instead.

Reader appends an incremental PDF revision. Existing annotations from other apps remain in place; only Reader's own
marked annotations are replaced or removed. Updates are written through a same-folder temporary file and replace the
source only if it still matches the bytes Reader inspected. The Library keeps the book's original Reader identity in
the PDF trailer so changing the file size does not detach its reading position and settings.

Write-back supports unencrypted PDFs up to 16 MiB. Reader rejects signed or certified PDFs, hard-linked files, and
files that change before the atomic replacement. If a write-back fails during an automatic save, Reader still saves
the Library position and annotations, displays the PDF error on the next refresh, and retries write-back on a later
save. The separate-copy export remains available and does not modify the source. The opt-in is stored per book and
travels with Library backup state.

The optional opening reminder and confirmed **Write all** / **Delete all** actions follow KOReader's controls.
Delete all removes Reader-owned marks from the PDF, keeps the saved highlights in Reader, and turns write-back off.
The regression covers opt-in identity stability, saving edited marks, deleting PDF annotations, disabling writes,
the reminder, continued separate-copy export, and preservation of Library state when another app changes the source
PDF before write-back. Regression code is authored but not run yet. Simulator/device file replacement and KOReader
runtime comparison remain open in [the parity plan](plan.md#phase-3--interaction-navigation-and-annotations).
