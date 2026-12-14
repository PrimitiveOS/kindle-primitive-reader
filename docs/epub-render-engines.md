# Reflow renderer choice

Book details exposes **Open with** for documents that use Reader's reflow session, including before the first read:
long-press the document in Library to open its details, then set the provider before opening it. This includes
reflowable EPUBs and the imported text/HTML, Word, spreadsheet, ODT, CHM, Markdown, FictionBook, MOBI, RTF and TCR
formats. Fixed-layout EPUB, PDF, DjVu, XPS, PowerPoint, comics and images keep their fixed-page renderer. Tap the row
to cycle through **Auto (Parley)**, **Parley**, and **Blitz**. The choice is saved with that book and takes effect
the next time Reader opens it. Auto retains Reader's current default provider; a book with no saved value also uses
Auto.

The normal session restore path uses the saved choice, so the engine is consistent when reopening a saved chapter
and position. Blitz currently rejects settings it cannot implement, including publisher block rendering policies,
user CSS, disabled publisher styles, disabled embedded fonts and several font-rendering controls. Reader shows the
existing compatibility error in that case; it does not silently switch providers. Fixed-layout EPUBs do not show
this control because they use the fixed-page reader.

Regressions cover provider capability by format, EPUB/FB2/FB3/Markdown row availability, choosing a provider before
the first read, provider cycling, legacy Auto behavior, persistence and reopen configuration. They have not been
run in this implementation-first pass. KOReader workflow comparison remains open.
