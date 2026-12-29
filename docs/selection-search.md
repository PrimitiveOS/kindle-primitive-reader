# Find selected text in the book

Choose **Search** in the text selection popup. The [Find bar](screenshots/reader-find-inline.png)
opens above the page with your selection filled in. Reader starts on the current
page. Use the arrows or Kindle page buttons to move between matches. Close the
bar to keep reading at a match. If the selection is too long, edit the excerpt
before starting the search.

To browse every match together, open
the upper **Search** menu, then **Search settings**, and enable **Show all
results on text selection**. Both paths use a case-insensitive literal query.
Search book from a dictionary lookup still opens the results list.

Opening the list and going Back preserves the reading location. It also keeps
the width, pan, rotation and saved view of a zoomed fixed-page book. The EPUB
and PDF workflow tests select text through the reading screen and check
both search modes, cancellation, and persisted settings.

[Selection search results on the Oasis](screenshots/search-from-selection-results.png) · [KOReader selection dispatch](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readersearch.lua#L240-L266)
