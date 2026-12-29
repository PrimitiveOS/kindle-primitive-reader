# Find a setting

Open **Settings** beside **Documents** in a book, or choose **Settings**
in the file browser. Tap the magnifying glass beside **Back**. Type part
of a preference name. The search ignores capitalization and matches
punctuation literally.

Each result includes the path to the setting. For example, search for *With
swipes* to find **Settings › Reading › Page turns › With swipes**. Tap
the result and choose **Open** to see the marked row. A long press takes
you directly there. The switch changes only when you tap the row itself.
Use **Back** to return to its parent section.

[Search field](screenshots/settings-search-entry.png) · [Mirrored field](screenshots/settings-search-rtl.png) · [Results](screenshots/menu-search-results.png) · [Path preview](screenshots/menu-search-preview.png) · [Highlighted setting](screenshots/menu-search-target.png)

The results follow the available preferences. Open a book first to see
its format-specific settings. For [Book actions](screenshots/reader-book-actions-sheet.png),
tap **More** in the header. For a title or author, use the field above
the Documents list. To search the current book, choose [Find](screenshots/reader-find-inline.png)
on the bottom bar.

## KOReader comparison

The pinned KOReader **Help › Menu search** searches the live menu tree for
case-insensitive literal substrings, including applicable dynamic descendants.
The stock result opens a breadcrumb confirmation. Its Open button and a
long press each jump to the final control without executing it. The optional
stock **Walk me there** shows an animated sequence. Reader uses one direct
jump and marks the destination in its existing interface.
[Pinned entry callback](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/elements/common_info_menu_table.lua#L40-L46) · [Pinned search and navigation code](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/touchmenu.lua#L976-L1340)

The native replay exercised the Help callback, dynamic items, literal
punctuation, remembered query, breadcrumb confirmation, and the Open and
hold dispatch paths. The fixture records the destination and checks that
search never invokes the target callback. The Mac Reader tests also open
and mark the real result, exercise EPUB and PDF differences, preserve the
reading location, and verify query restoration after reopening. Kindle
touch and E Ink acceptance remain open.
[Stock result and confirmation](screenshots/stock-menu-search-preview.png)

```sh
cargo test --locked --features kindle --lib menu_search
```

Set `READER_MENU_SEARCH_RESULTS_CAPTURE`, `READER_MENU_SEARCH_PREVIEW_CAPTURE`,
and `READER_MENU_SEARCH_TARGET_CAPTURE` to PNG paths to reproduce the Mac
frames. Run [the stock driver](../scripts/koreader-menu-search-check.lua)
in the pinned KOReader runtime with a scratch profile and output directory
to reproduce the stock frame.
