# Contents list settings

Open the upper **Navigation** menu, then choose **Contents settings**. These
list preferences apply to publisher, alternative and custom contents.
The alternative source option is available in reflowable books.

| Setting | Behavior |
| --- | --- |
| Rows per page | 6–24 rows, with 14 by default. The Generated and Custom outline actions count as rows in the Reader list. |
| Entry font size | 10–72 logical units. Automatic selects 24 at six rows and decreases to 14 at 24 rows. The default 14 rows use logical size 19. |

Tap plus or minus for one step, or hold for four. Physical page buttons step
the value by one while the picker is open. **Apply** saves the preference.
With **Automatic**, the font follows later changes to the row count. If a
font would exceed the available row height, Reader draws the largest size
that fits one line and retains your chosen value.

At the 1264×1680 reference size, logical 19 becomes 41 rendered pixels. This
uses KOReader's short-side scaling formula without a screen DPI override.
The one-line cap uses the list's actual height in Reader. Dense rows have
separate branch and heading targets within each row.

The EPUB workflow test sets both row limits, exercises the minimum and
maximum font values, checks reopening and resetting preferences, and verifies
that only selecting a heading adds a jump to the reading history. A second
test interrupts the save and checks that the live settings and draft can be
recovered. The simulator captures use the bundled EPUB.

| Six rows with automatic font | Twenty-four rows with a large requested font | Font picker in dark mode |
| --- | --- | --- |
| <img src="screenshots/contents-density-sparse.png" alt="Six Contents rows with the automatic font and a Next button" width="260"> | <img src="screenshots/contents-density-dense.png" alt="Twenty-four Contents rows with the large font fitted to the available height" width="260"> | <img src="screenshots/contents-density-picker.png" alt="Dark Contents font picker with value 72, Automatic, Cancel, and Apply" width="260"> |

[Reader settings tests](../src/app/contents_density/tests.rs) · [KOReader bounds and persistence](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertoc.lua#L1345-L1387) · [Automatic font formula](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/menu.lua#L1546-L1550) · [One-line fit](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/menu.lua#L132-L141)

## Alternative table of contents

In **Navigation › Chapters › Contents settings**, choose **Alternative table of
contents**, then confirm **Use headings**. Reader opens its normal Contents
list with document headings in their source order. Expand the branches to
see nested headings. When the whole book has no headings, the list points
to the start of each readable spine item. Selecting a row adds a jump to
the reading history. Changing modes keeps the current reading position.

Each edition remembers its mode. Use the same setting and confirm
**Restore** to return to publisher contents. Disable custom contents before
changing this setting. Changing modes clears exclusions tied to the previous
outline's depths. It keeps the preferences for applying depth filters.

The pinned Mac comparison replayed the menu, confirmation, saved mode and
restore callbacks from `readertoc.lua` against the native CREngine provider.
It matched the heading hierarchy, soft-hyphen removal, unnamed
intermediate levels, and fragment fallback across both authored EPUBs.
Reader shares alternative anchors with section jumps and chapter-filtered
search. Its outline scan is bounded. The separate CSS `-cr-hint` workflow
remains open.
[Confirmation](screenshots/alternative-contents-landscape-confirmation.png) ·
[Alternative list](screenshots/alternative-contents-landscape.png) ·
[Reader tests](../src/app/alternative_contents/tests.rs) ·
[KOReader menu](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertoc.lua#L1199-L1254) ·
[Native comparison](../scripts/koreader-alternative-contents-check.lua)

### Progress markers in alternative mode

The reading header, book footer and Skim use the alternative outline while
that mode is active. Depth filters apply before headings on the same page
merge into a single marker. For supported paged EPUBs, the existing
background index resolves remote headings against their exact source
anchors. The header uses whole-book rendered page numbers. Footer and
Skim place those same headings on their existing source-weighted tracks.
The reading footer places the chapter and page caption above the bar, with
Exit at the right. Skim uses the same position scale as its seek control.

Before indexing is ready, the header uses the currently laid-out section.
Footer and Skim also show known fragment starts for books without headings.
Remote heading positions in facing-page, scrolling, vertical or oversized
books depend on the bounded index's availability. Custom hidden flows lack
whole-book alternative track markers. Enabling custom contents or restoring
the publisher outline restores their prior marker and chapter paths.

The native comparison checks that pinned KOReader flattens, sorts and
deduplicates the active headings after depth filtering, then supplies the
same pages to its header, footer and Skim. Reader's Mac test verifies three
resolved headings in a separate spine item with the current reading anchor
and history intact.
[Reading header and footer](screenshots/alternative-progress-reading-landscape.png) ·
[Skim](screenshots/alternative-progress-skim-landscape.png) ·
[Stock depth filtering](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertoc.lua#L502-L595) ·
[Native comparison](../scripts/koreader-alternative-contents-check.lua)

### Chapter titles and page ranges in alternative mode

With exact screen pages, Reader uses the active outline's section spans for
the default **Chapter x of y - Page m of n** footer and for chapter pages and
time remaining. Opening pages before the first heading form an untitled
span. Multiple headings on one screen page share a single span. **Use
levels for chapter jumps** applies the selected depth limits to these ranges.

The optional chapter title in the footer, its custom text token, and the
Skim label use the first title on the current page or the last title from
a preceding page. **Chapter titles from ticks only** independently applies the
selected depths to these titles and new [saved marks](bookmark-browser.md#chapter-titles-on-saved-marks).
An unnamed outline level is blank in these reading labels and appears as
**–** in Contents. Whole-book indexing
resolves titles in a preceding EPUB spine item. When the layout is outside
that index, Reader uses the titles it can resolve on the current spine and
the existing chapter-local page numbers.

The native comparison executes the stock footer's title callback, including
a page with multiple headings and unnamed levels. A separate callback case
checks which depths define chapter starts, page counts and pages left.
The Mac replay visits nested headings with Next chapter, selects the two
depth preferences separately, and verifies the same title and range where
a chapter spans two spine items. The navigation history remains tied to the
actual jumps.
[Chapter and page footer](screenshots/alternative-section-count-landscape.png) ·
[Chapter title footer](screenshots/alternative-section-title-landscape.png) ·
[Skim with dark controls](screenshots/alternative-section-skim-landscape.png) ·
[Stock title selection](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertoc.lua#L378-L449) ·
[Stock chapter spans](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readertoc.lua#L598-L739)

## Edit a PDF chapter from Page browser

Open **Contents › Custom contents** and choose **Use custom contents**. Open
**Pages** while reading, or choose **Page browser** from **Manage custom
contents**. Hold a thumbnail and choose **Start chapter here**. On a page with
a saved chapter, **Edit chapter** opens its title and the option to remove it.
Each chapter points to the source page shown in the editor.

Saving, removing or cancelling returns to the same thumbnail group and keeps
the current reading location and bookmarks. Selecting the chapter in Contents
then opens its page. If hidden-flow editing is enabled, the same page action
menu also offers **Mark flow boundary**. **Bookmark page** saves the selected
page independently of its chapter title. [Thumbnail bookmarks](bookmark-browser.md#bookmark-from-page-browser)

<img src="screenshots/fixed-thumbnail-chapter-actions.png" alt="A held PDF thumbnail offers to start a chapter on page six" width="300"> <img src="screenshots/fixed-thumbnail-chapter-edit.png" alt="The PDF chapter title editor identifies the same source page and offers Remove chapter" width="300">

The reference check ran KOReader's pinned thumbnail-hold callback and TOC
editor in Lua with stubbed dialog, bookmark and update services. Six checks
covered cancelling creation, saving, cancelling a title edit, renaming,
removing, and invoking the coexisting hidden-flow action. The editor received
the held page while the browser kept its previous focus. Reader's Mac tests
checked the same named-edit workflow, compared the restored thumbnail frames
pixel for pixel, reopened the saved destination and verified the source PDF
bytes. [KOReader hold callback](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/widget/pagebrowserwidget.lua#L1718-L1788) · [KOReader chapter editor](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerhandmade.lua#L457-L565) · [Reader workflow tests](../src/app/custom_contents.rs)
