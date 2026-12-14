# Edited highlight text

Reader now supports the saved-highlight text workflow found in the pinned KOReader reference. KOReader records the
replacement wording in its highlight `text`, marks it with `text_edited`, provides Edit/Reset text actions, and can
filter the saved-mark list to edited highlights. The comparison source is
[KOReader `readerbookmark.lua`](https://raw.githubusercontent.com/koreader/koreader/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerbookmark.lua)
and [KOReader `readerhighlight.lua`](https://raw.githubusercontent.com/koreader/koreader/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerhighlight.lua).

Reader keeps replacement wording in an optional `edited_text` field. The original EPUB text selection, or the PDF/DjVu
page bounds and source text, remain the authority for navigation and rendering. Reset clears the override. Editing back
to the source wording also clears it. Edited wording appears in saved-mark lists, mark review, and annotation exports;
the Extend action is unavailable while the displayed wording no longer represents the anchored source range.

KOReader sidecar import and annotation exchange preserve the `text_edited` flag. An edited quote may differ from text
resolved at its saved source pointers, but Reader still requires the source pointers or fixed-page geometry to resolve.
Older records without `text_edited` keep the prior exact-text validation. Imported edits remain local to Reader's state;
the original EPUB/PDF bytes are not changed.

The simulator regression covers editing, reset, filtering, save/reopen, KOReader sidecar import, EPUB exchange, and
PDF exchange. The UI captures are [text editing](screenshots/highlight-edited-text-editor.png) and the
[edited-only saved-mark list](screenshots/highlight-edited-text-filter.png). Full popup and list interaction comparison
against KOReader remains open in the [gap register](koreader-gap-register.md#highlights-and-annotations-plan-34).
