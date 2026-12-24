//! Assign touch gestures to existing Reader actions. The SDK owns system gestures.
use super::book_shortcuts;
use super::{
    Action, BookList, DisplayLevel, FooterPreset, Item, Reader, Screen, TopGroup, read_import_file,
};

pub(super) mod multiswipes;
use crate::{Result, reading_controls::ReadingControls, session::ReadingViewport};
use primitive_app::{App, Change};
use primitive_ui::Input;
#[cfg(feature = "multi-touch")]
use primitive_ui::{MultiTouch, MultiTouchDirection};
use serde::{Deserialize, Serialize};

/// The default desktop build uses this local mirror so two-finger gesture logic
/// remains available without the optional Kindle SDK. Kindle builds use the
/// shared `primitive_ui::MultiTouch` type from the pinned Tools revision.
#[cfg(not(feature = "multi-touch"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MultiTouch {
    TwoFingerTap {
        x: f32,
        y: f32,
        held_ms: u32,
        fallback_x: f32,
        fallback_y: f32,
    },
    TwoFingerSwipe {
        dx: f32,
        dy: f32,
        start_x: f32,
        start_y: f32,
    },
    DirectionalPinch {
        direction: MultiTouchDirection,
        distance: f32,
    },
    DirectionalSpread {
        direction: MultiTouchDirection,
        distance: f32,
    },
    Spread,
    Pinch,
    RotateClockwise,
    RotateCounterclockwise,
}

#[cfg(not(feature = "multi-touch"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MultiTouchDirection {
    Horizontal,
    Vertical,
    Diagonal,
}
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) const CORNER_PAUSE_RANGE: std::ops::RangeInclusive<u8> = 5..=30;
// KOReader's Screen:scaleByDPI() uses a 160-DPI logical baseline. Reader's
// current device profile is the 300-DPI Oasis 3, so 50 logical pixels map to
// 93.75 framebuffer pixels. Keep this shared by bounce and double-tap checks.
const fn koreader_dpi_scale(value: f32) -> f32 {
    value * 300.0 / 160.0
}

const DOUBLE_TAP_DISTANCE_PX: f32 = koreader_dpi_scale(50.0);
const SINGLE_TAP_BOUNCE_DISTANCE_PX: f32 = DOUBLE_TAP_DISTANCE_PX;
const MAX_GESTURE_ACTIONS: usize = 16;
const MAX_GESTURE_SEQUENCE_BYTES: usize = 64 * 1024;

pub(super) fn corner_pause_seconds(controls: &ReadingControls) -> u8 {
    controls
        .corner_hold_pause_seconds
        .filter(|value| CORNER_PAUSE_RANGE.contains(value))
        .unwrap_or(10)
}

fn within_double_tap_window(
    first: (f32, f32),
    deadline: Instant,
    second: (f32, f32),
    now: Instant,
) -> bool {
    now < deadline
        && (first.0 - second.0).abs() < DOUBLE_TAP_DISTANCE_PX
        && (first.1 - second.1).abs() < DOUBLE_TAP_DISTANCE_PX
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Gesture {
    TapTopLeft,
    TapTopRight,
    TapBottomLeft,
    TapBottomRight,
    HoldTopLeft,
    HoldTopRight,
    HoldBottomLeft,
    HoldBottomRight,
    LeftUp,
    LeftDown,
    RightUp,
    RightDown,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    ShortDiagonal,
    DoubleTapTopLeft,
    DoubleTapTopRight,
    DoubleTapBottomLeft,
    DoubleTapBottomRight,
    // Retained so old preference files continue to resolve their left/right override.
    DoubleTapLeft,
    DoubleTapRight,
    TwoFingerTapTopLeft,
    TwoFingerTapTopRight,
    TwoFingerTapBottomLeft,
    TwoFingerTapBottomRight,
    TwoFingerHold,
    TwoFingerSwipeNorth,
    TwoFingerSwipeNorthEast,
    TwoFingerSwipeEast,
    TwoFingerSwipeSouthEast,
    TwoFingerSwipeSouth,
    TwoFingerSwipeSouthWest,
    TwoFingerSwipeWest,
    TwoFingerSwipeNorthWest,
    Spread,
    Pinch,
    RotateClockwise,
    RotateCounterclockwise,
}

impl Gesture {
    pub(super) const ALL: [(Self, &'static str); 38] = [
        (Self::TapTopLeft, "Tap upper left"),
        (Self::TapTopRight, "Tap upper right"),
        (Self::TapBottomLeft, "Tap lower left"),
        (Self::TapBottomRight, "Tap lower right"),
        (Self::HoldTopLeft, "Hold upper left"),
        (Self::HoldTopRight, "Hold upper right"),
        (Self::HoldBottomLeft, "Hold lower left"),
        (Self::HoldBottomRight, "Hold lower right"),
        (Self::LeftUp, "Left edge up"),
        (Self::LeftDown, "Left edge down"),
        (Self::RightUp, "Right edge up"),
        (Self::RightDown, "Right edge down"),
        (Self::TopLeft, "Top edge left"),
        (Self::TopRight, "Top edge right"),
        (Self::BottomLeft, "Bottom edge left"),
        (Self::BottomRight, "Bottom edge right"),
        (Self::ShortDiagonal, "Short diagonal swipe"),
        (Self::DoubleTapTopLeft, "Double tap upper left"),
        (Self::DoubleTapTopRight, "Double tap upper right"),
        (Self::DoubleTapBottomLeft, "Double tap lower left"),
        (Self::DoubleTapBottomRight, "Double tap lower right"),
        (Self::TwoFingerTapTopLeft, "Two-finger tap upper left"),
        (Self::TwoFingerTapTopRight, "Two-finger tap upper right"),
        (Self::TwoFingerTapBottomLeft, "Two-finger tap lower left"),
        (Self::TwoFingerTapBottomRight, "Two-finger tap lower right"),
        (Self::TwoFingerHold, "Two-finger hold"),
        (Self::TwoFingerSwipeNorth, "Two-finger swipe north"),
        (Self::TwoFingerSwipeNorthEast, "Two-finger swipe north-east"),
        (Self::TwoFingerSwipeEast, "Two-finger swipe east"),
        (Self::TwoFingerSwipeSouthEast, "Two-finger swipe south-east"),
        (Self::TwoFingerSwipeSouth, "Two-finger swipe south"),
        (Self::TwoFingerSwipeSouthWest, "Two-finger swipe south-west"),
        (Self::TwoFingerSwipeWest, "Two-finger swipe west"),
        (Self::TwoFingerSwipeNorthWest, "Two-finger swipe north-west"),
        (Self::Spread, "Two-finger spread"),
        (Self::Pinch, "Two-finger pinch"),
        (Self::RotateClockwise, "Two-finger rotate clockwise"),
        (
            Self::RotateCounterclockwise,
            "Two-finger rotate counter-clockwise",
        ),
    ];

    pub(super) const MAX_BINDINGS: usize = 64;
    pub(super) fn label(self) -> &'static str {
        Self::ALL.iter().find(|entry| entry.0 == self).unwrap().1
    }

    fn touch(input: Input, viewport: ReadingViewport) -> Option<Self> {
        let (x, y, hold) = match input {
            Input::Tap(x, y) => (x, y, false),
            Input::LongTap(x, y) => (x, y, true),
            _ => return None,
        };
        let (width, height) = viewport.dimensions();
        let (width, height) = (width as f32, height as f32);
        let page_height = viewport.page_height() as f32;
        // Leave the visible footer, including Exit, available even if a corner is reassigned.
        if !(0.0..page_height).contains(&y) || !(0.0..width).contains(&x) {
            return None;
        }
        let right = x >= width * 0.875;
        let bottom = y >= height * 0.875;
        if (!right && x >= width / 8.0) || (!bottom && y >= height / 8.0) {
            return None;
        }
        Some(match (hold, bottom, right) {
            (false, false, false) => Self::TapTopLeft,
            (false, false, true) => Self::TapTopRight,
            (false, true, false) => Self::TapBottomLeft,
            (false, true, true) => Self::TapBottomRight,
            (true, false, false) => Self::HoldTopLeft,
            (true, false, true) => Self::HoldTopRight,
            (true, true, false) => Self::HoldBottomLeft,
            (true, true, true) => Self::HoldBottomRight,
        })
    }

    fn swipe(input: Input, x: f32, viewport: ReadingViewport) -> Option<Self> {
        let Input::Swipe { dx, dy, start_y: y } = input else {
            return None;
        };
        let (width, height) = viewport.dimensions();
        let (width, height) = (width as f32, height as f32);
        if !x.is_finite()
            || !y.is_finite()
            || !dx.is_finite()
            || !dy.is_finite()
            || !(0.0..width).contains(&x)
            || !(0.0..height).contains(&y)
        {
            return None;
        }
        let (ax, ay) = (dx.abs(), dy.abs());
        if ax.max(ay) < 72.0 {
            return None;
        }
        if ay > ax * 1.5 {
            // Top/bottom menu swipes retain priority at their shared corners.
            if !(height / 8.0..height * 0.875).contains(&y) {
                return None;
            }
            if x < 100.0 {
                return Some(if dy < 0.0 {
                    Self::LeftUp
                } else {
                    Self::LeftDown
                });
            }
            if x >= width - 100.0 {
                return Some(if dy < 0.0 {
                    Self::RightUp
                } else {
                    Self::RightDown
                });
            }
        } else if ax > ay * 1.5 {
            if y < 100.0 {
                return Some(if dx < 0.0 {
                    Self::TopLeft
                } else {
                    Self::TopRight
                });
            }
            if y >= height - 100.0 {
                return Some(if dx < 0.0 {
                    Self::BottomLeft
                } else {
                    Self::BottomRight
                });
            }
        } else if ax.hypot(ay) <= width / 4.0 {
            return Some(Self::ShortDiagonal);
        }
        None
    }

    fn multi_touch(input: MultiTouch, viewport: ReadingViewport) -> Option<Self> {
        match input {
            MultiTouch::TwoFingerTap { x, y, .. } => {
                let (width, height) = viewport.dimensions();
                let (width, height) = (width as f32, height as f32);
                if !(0.0..viewport.page_height() as f32).contains(&y) || !(0.0..width).contains(&x)
                {
                    return None;
                }
                let right = x >= width * 0.875;
                let bottom = y >= height * 0.875;
                if (!right && x >= width / 8.0) || (!bottom && y >= height / 8.0) {
                    return None;
                }
                Some(match (bottom, right) {
                    (false, false) => Self::TwoFingerTapTopLeft,
                    (false, true) => Self::TwoFingerTapTopRight,
                    (true, false) => Self::TwoFingerTapBottomLeft,
                    (true, true) => Self::TwoFingerTapBottomRight,
                })
            }
            MultiTouch::TwoFingerSwipe {
                dx,
                dy,
                start_x,
                start_y,
            } => {
                let (width, height) = viewport.dimensions();
                if !dx.is_finite()
                    || !dy.is_finite()
                    || !start_x.is_finite()
                    || !start_y.is_finite()
                    || !(0.0..width as f32).contains(&start_x)
                    || !(0.0..height as f32).contains(&start_y)
                {
                    return None;
                }
                let ax = dx.abs();
                let ay = dy.abs();
                // The shared input classifier already applies KOReader's per-contact pan
                // threshold; rechecking the midpoint here would reject shorter valid swipes.
                if ay > 0.577 * ax && ay < 1.732 * ax {
                    Some(match (dx > 0.0, dy > 0.0) {
                        (true, true) => Self::TwoFingerSwipeSouthEast,
                        (true, false) => Self::TwoFingerSwipeNorthEast,
                        (false, true) => Self::TwoFingerSwipeSouthWest,
                        (false, false) => Self::TwoFingerSwipeNorthWest,
                    })
                } else if ax > ay {
                    Some(if dx > 0.0 {
                        Self::TwoFingerSwipeEast
                    } else {
                        Self::TwoFingerSwipeWest
                    })
                } else {
                    Some(if dy > 0.0 {
                        Self::TwoFingerSwipeSouth
                    } else {
                        Self::TwoFingerSwipeNorth
                    })
                }
            }
            MultiTouch::DirectionalSpread { distance, .. }
            | MultiTouch::DirectionalPinch { distance, .. }
                if !distance.is_finite() || distance < 0.0 =>
            {
                None
            }
            MultiTouch::DirectionalSpread { .. } | MultiTouch::Spread => Some(Self::Spread),
            MultiTouch::DirectionalPinch { .. } | MultiTouch::Pinch => Some(Self::Pinch),
            MultiTouch::RotateClockwise => Some(Self::RotateClockwise),
            MultiTouch::RotateCounterclockwise => Some(Self::RotateCounterclockwise),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Binding {
    Default,
    Ignore,
    PassThrough,
    Next,
    Previous,
    Contents,
    Bookmarks,
    SearchBookmarks,
    PageBrowser,
    Bookmark,
    Skim,
    TogglePageFlipping,
    ToggleBookmarkFlipping,
    Find,
    LastSearchResults,
    GoToSearchStartPage,
    Dictionary,
    CycleDictionaryPresets,
    SetDictionaryPreset(u64),
    SetTypographyLanguage(u64),
    Highlights,
    BookMap,
    BookMapOverview,
    GoTo,
    FirstPage,
    LastPage,
    RandomPage,
    PinCurrentPage,
    GoToPinnedPage,
    Back,
    Forward,
    AddLocationToHistory,
    ClearLocationHistory,
    NavigationBack,
    Refresh,
    Controls,
    SearchMenus,
    ToggleReadingOrder,
    SetReadingOrder(bool),
    SetVisiblePages(u8),
    SetHorizontalMargins(u8),
    SetTopMargin(u8),
    SetBottomMargin(u8),
    SetVerticalMarginsLinked(bool),
    PauseCornerHolds,
    ShowBottomMenu,
    PreviousBookmark,
    NextBookmark,
    FirstBookmark,
    LastBookmark,
    LatestBookmark,
    NearestLink,
    NearestInternalLink,
    PreviousPageLink,
    NextPageLink,
    FollowPageLink,
    ToggleLinks,
    ToggleAlternativeContents,
    ToggleCustomContents,
    ToggleHiddenFlows,
    TogglePanelZoom,
    FrontLight,
    ToggleFrontLight,
    IncreaseFrontLight,
    DecreaseFrontLight,
    IncreaseWarmth,
    DecreaseWarmth,
    SetFrontLightLevel(u8),
    AdjustFrontLightLevel(i8),
    SetWarmthLevel(u8),
    AdjustWarmthLevel(i8),
    CycleStatusBar,
    ToggleChapterProgressBar,
    ToggleRotation,
    RotateClockwise,
    RotateCounterclockwise,
    InvertRotation,
    SwapPageTurnButtons,
    SetPageTurnButtons(bool),
    ToggleCornerHolds,
    LockTouch,
    UnlockTouch,
    ToggleTouch,
    ChooseOcrLanguage,
    SetOrientation(crate::reading_controls::ReadingOrientation),
    Exit,
    SetFixedDither(bool),
    SetFixedPageGap(u16),
    SetScanContrast(u16),
    SetCropMargin(u8),
    SetContinuousScroll(bool),
    SetReflow(bool),
    SetPageRefresh(crate::reading_controls::PageRefresh),
    SetDayPageRefresh(crate::reading_controls::PageRefresh),
    SetNightPageRefresh(crate::reading_controls::PageRefresh),
    SearchHistory,
    SearchCollections,
    OpenDocuments,
    OpenCollections,
    OpenBookmarkBrowser,
    OpenMetadataArchive,
    OpenGestureOverview,
    /// KOReader's statistics plug-in actions (`statistics.koplugin`).
    SetStatistics(bool),
    ToggleStatistics,
    StatisticsProgress,
    StatisticsTimeRange,
    StatisticsCalendar,
    StatisticsToday,
    BookStatistics,
    /// KOReader's `movetoarchive.koplugin` action.
    MoveToArchive,
    ExportAnnotationTransfer,
    ToggleBookCss,
    SetDewatermark(bool),
    CropPage,
    SetReflowDirection(crate::library::FixedReflowDirection),
    SetTileZoom(crate::library::FixedTileAxis, u8),
    TogglePanVerticalFirst,
    TogglePanBottomToTop,
    ReflowTextLarger,
    ReflowTextSmaller,
    SetZoomFactor(u16),
    SetReflowSpacing(crate::library::FixedReflowSpacing),
    SetReflowColumns(crate::library::FixedReflowColumns),
    SetReflowWordGap(crate::library::FixedReflowWordGap),
    SetReflowQuality(crate::library::FixedReflowQuality),
    SetReflowAlignment(crate::library::FixedReflowAlignment),
    SetRefreshOnChapterBoundaries(bool),
    ToggleRefreshOnChapterBoundaries,
    SetNoRefreshOnSecondChapterPage(bool),
    ToggleNoRefreshOnSecondChapterPage,
    SetRefreshOnPagesWithImages(bool),
    ToggleRefreshOnPagesWithImages,
    TogglePublisherFooter,
    TogglePublisherMargins,
    CyclePageOverlapStyle,
    SetPageOverlapStyle(crate::PageOverlapStyle),
    SaveReadingData,
    ExportAnnotations,
    HighlightStyles,
    CycleHighlightStyle,
    CycleHighlightAction,
    ReadingFont,
    DeviceFonts,
    SetReadingFont(u64),
    Typography,
    ToggleCustomHyphenation,
    ToggleHangingPunctuation,
    StyleTweaks,
    EditBookTweak,
    ToggleStyleTweaks,
    FooterPresets,
    FooterPreset(u64),
    /// KOReader's "Profile %1" action: run a saved reading profile, named by a
    /// stable hash of its name (`reading_profiles::binding_id`).
    ApplyProfile(u64),
    Vocabulary,
    Wikipedia,
    Translate,
    AutoTurnSettings,
    ShowReadAlarm,
    ShowReadTimer,
    StartReadTimer,
    StartReadTimerIfIdle,
    StopReadTimer,
    RecentBooks,
    BookDetails,
    PreviousChapter,
    NextChapter,
    BookStatus,
    BookInfo,
    BookDescription,
    BookCover,
    PreviousBook,
    PreviousFileInFolder,
    NextFileInFolder,
    FavoriteBooks,
    FitPageWidth,
    FitPageHeight,
    ZoomToPage,
    ZoomToContent,
    ZoomToColumns,
    ZoomToRows,
    ManualZoom,
    ChangeZoomFactor,
    FitContentFull,
    FitContentWidth,
    FitContentHeight,
    ToggleContinuousScroll,
    ToggleTwoPageSpread,
    RegionalZoom,
    IncreaseFont,
    DecreaseFont,
    TogglePageScroll,
    ToggleReflow,
    ReflowScan,
    SetForceOcr(bool),
    SetScanStraighten(u8),
    SetZoomOverlapHorizontal(u8),
    SetZoomOverlapVertical(u8),
    PreviousTenPages,
    NextTenPages,
    TurnPages(i16),
    SetLineSpacing(u16),
    SetFontSize(u16),
    SetFontWeight(i8),
    SetFontContrast(u8),
    SetFontHinting(crate::FontHinting),
    SetFontKerning(crate::FontKerningMode),
    SetPublisherStyles(bool),
    SetEmbeddedFonts(bool),
    SetRenderDpi(u16),
    SetSmoothImages(bool),
    SetNightImagesInverted(bool),
    SetPageScroll(bool),
    SetTopStatusHeader(bool),
    SetPublisherRenderMode(crate::PublisherRenderMode),
    SetWordSpacing(crate::WordSpacePercent),
    SetWordExpansion(u8),
    BookShortcut(u64),
    /// Toggle one style tweak (KOReader's "toggle tweak" dispatcher action). The id is a preset id.
    StyleTweak(TweakId),
    /// Toggle one book-scope preset without opening the Style Tweaks screen.
    ToggleBookTweak(TweakId),
    SetHighlightAction(crate::reading_controls::SelectionLongPressAction),
}

/// A preset id. A saved id must name a current preset, and maps back to the static one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TweakId(&'static str);

impl TweakId {
    pub(super) fn new(preset: &crate::user_styles::Preset) -> Self {
        Self(preset.id)
    }

    pub(super) fn id(self) -> &'static str {
        self.0
    }
}

impl Serialize for TweakId {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for TweakId {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        crate::user_styles::preset(&id)
            .map(|preset| Self(preset.id))
            .ok_or_else(|| serde::de::Error::custom("unknown style tweak"))
    }
}

impl Binding {
    pub(super) const ALL: [(Self, &'static str); 346] = [
        (Self::Default, "Default behavior"),
        (Self::Ignore, "Do nothing"),
        (Self::PassThrough, "Pass through"),
        (Self::Next, "Next page"),
        (Self::Previous, "Previous page"),
        (Self::Contents, "Contents"),
        (Self::Bookmarks, "Bookmarks"),
        (
            Self::SearchBookmarks,
            "Search bookmarks, highlights and notes",
        ),
        (Self::PageBrowser, "Page browser"),
        (Self::Bookmark, "Toggle bookmark"),
        (Self::Skim, "Skim"),
        (Self::TogglePageFlipping, "Toggle page flipping"),
        (Self::ToggleBookmarkFlipping, "Toggle bookmark flipping"),
        (Self::Find, "Find in book"),
        (Self::LastSearchResults, "Last full-text search results"),
        (Self::GoToSearchStartPage, "Go to search start page"),
        (Self::Dictionary, "Dictionary"),
        (
            Self::CycleDictionaryPresets,
            "Cycle through dictionary presets",
        ),
        (Self::Highlights, "Highlights"),
        (Self::BookMap, "Book map"),
        (Self::BookMapOverview, "Book map overview"),
        (Self::GoTo, "Go to page"),
        (Self::FirstPage, "First page"),
        (Self::LastPage, "Last page"),
        (Self::RandomPage, "Random page"),
        (Self::PinCurrentPage, "Pin current page"),
        (Self::GoToPinnedPage, "Go to pinned page"),
        (Self::Back, "Previous location"),
        (Self::Forward, "Next location"),
        (Self::AddLocationToHistory, "Add location to history"),
        (Self::ClearLocationHistory, "Clear location history"),
        (Self::NavigationBack, "Back (navigation settings)"),
        (Self::Refresh, "Refresh screen"),
        (Self::Controls, "Reading controls"),
        (Self::SearchMenus, "Menu search"),
        (Self::ToggleReadingOrder, "Toggle page turn direction"),
        (Self::SetReadingOrder(true), "Set page turns right-to-left"),
        (Self::SetReadingOrder(false), "Set page turns left-to-right"),
        (Self::SetVisiblePages(1), "Set one page"),
        (Self::SetVisiblePages(2), "Set two columns"),
        (Self::SetHorizontalMargins(0), "Set L/R margins: 5"),
        (Self::SetHorizontalMargins(1), "Set L/R margins: 10"),
        (Self::SetHorizontalMargins(2), "Set L/R margins: 15"),
        (Self::SetHorizontalMargins(3), "Set L/R margins: 20"),
        (Self::SetHorizontalMargins(4), "Set L/R margins: 30"),
        (Self::SetHorizontalMargins(5), "Set L/R margins: 50"),
        (Self::SetHorizontalMargins(6), "Set L/R margins: 70"),
        (Self::SetHorizontalMargins(7), "Set L/R margins: 100"),
        (Self::SetHorizontalMargins(8), "Set L/R margins: 140"),
        (Self::SetTopMargin(0), "Set top margin: 5"),
        (Self::SetTopMargin(1), "Set top margin: 10"),
        (Self::SetTopMargin(2), "Set top margin: 15"),
        (Self::SetTopMargin(3), "Set top margin: 20"),
        (Self::SetTopMargin(4), "Set top margin: 30"),
        (Self::SetTopMargin(5), "Set top margin: 50"),
        (Self::SetTopMargin(6), "Set top margin: 70"),
        (Self::SetTopMargin(7), "Set top margin: 100"),
        (Self::SetTopMargin(8), "Set top margin: 140"),
        (Self::SetBottomMargin(0), "Set bottom margin: 5"),
        (Self::SetBottomMargin(1), "Set bottom margin: 10"),
        (Self::SetBottomMargin(2), "Set bottom margin: 15"),
        (Self::SetBottomMargin(3), "Set bottom margin: 20"),
        (Self::SetBottomMargin(4), "Set bottom margin: 30"),
        (Self::SetBottomMargin(5), "Set bottom margin: 50"),
        (Self::SetBottomMargin(6), "Set bottom margin: 70"),
        (Self::SetBottomMargin(7), "Set bottom margin: 100"),
        (Self::SetBottomMargin(8), "Set bottom margin: 140"),
        (
            Self::SetVerticalMarginsLinked(false),
            "Set top/bottom margin sync: Off",
        ),
        (
            Self::SetVerticalMarginsLinked(true),
            "Set top/bottom margin sync: On",
        ),
        (Self::PauseCornerHolds, "Pause corner holds"),
        (Self::ShowBottomMenu, "Show bottom menu"),
        (Self::PreviousBookmark, "Previous bookmark"),
        (Self::NextBookmark, "Next bookmark"),
        (Self::FirstBookmark, "First bookmark"),
        (Self::LastBookmark, "Last bookmark"),
        (Self::LatestBookmark, "Go to latest bookmark"),
        (Self::NearestLink, "Follow nearest link"),
        (Self::NearestInternalLink, "Follow nearest internal link"),
        (Self::PreviousPageLink, "Select previous text link"),
        (Self::NextPageLink, "Select next text link"),
        (Self::FollowPageLink, "Follow selected text link"),
        (Self::ToggleLinks, "Toggle tap to follow links"),
        (
            Self::ToggleAlternativeContents,
            "Toggle alternative contents",
        ),
        (Self::ToggleCustomContents, "Toggle custom contents"),
        (Self::ToggleHiddenFlows, "Toggle custom hidden flows"),
        (Self::TogglePanelZoom, "Toggle panel zoom"),
        (Self::FrontLight, "Front light controls"),
        (Self::ToggleFrontLight, "Toggle front light"),
        (Self::IncreaseFrontLight, "Increase front light brightness"),
        (Self::DecreaseFrontLight, "Decrease front light brightness"),
        (Self::IncreaseWarmth, "Increase front light warmth"),
        (Self::DecreaseWarmth, "Decrease front light warmth"),
        (Self::CycleStatusBar, "Toggle status bar"),
        (
            Self::ToggleChapterProgressBar,
            "Toggle chapter progress bar",
        ),
        (Self::ToggleRotation, "Toggle portrait and landscape"),
        (Self::RotateClockwise, "Rotate 90° clockwise"),
        (Self::RotateCounterclockwise, "Rotate 90° counterclockwise"),
        (Self::InvertRotation, "Rotate 180°"),
        (Self::SwapPageTurnButtons, "Swap page-turn buttons"),
        (Self::SetPageTurnButtons(true), "Invert page-turn buttons"),
        (Self::SetPageTurnButtons(false), "Normal page-turn buttons"),
        (
            Self::ToggleCornerHolds,
            "Toggle ignoring long-press on corners",
        ),
        (Self::LockTouch, "Lock page touch"),
        (Self::UnlockTouch, "Unlock page touch"),
        (Self::ToggleTouch, "Toggle page touch"),
        (Self::ChooseOcrLanguage, "Choose recognition language"),
        (
            Self::SetOrientation(crate::reading_controls::ReadingOrientation::FollowLauncher),
            "Orientation: follow Launcher",
        ),
        (
            Self::SetOrientation(crate::reading_controls::ReadingOrientation::Upright),
            "Orientation: upright",
        ),
        (
            Self::SetOrientation(crate::reading_controls::ReadingOrientation::UpsideDown),
            "Orientation: upside down",
        ),
        (
            Self::SetOrientation(crate::reading_controls::ReadingOrientation::LandscapeLeft),
            "Orientation: landscape left",
        ),
        (
            Self::SetOrientation(crate::reading_controls::ReadingOrientation::LandscapeRight),
            "Orientation: landscape right",
        ),
        (Self::Exit, "Exit Reader"),
        (Self::SetFixedDither(true), "Image dithering: on"),
        (Self::SetFixedDither(false), "Image dithering: off"),
        (Self::SetFixedPageGap(0), "Page gap: 0 px"),
        (Self::SetFixedPageGap(12), "Page gap: 12 px"),
        (Self::SetFixedPageGap(24), "Page gap: 24 px"),
        (Self::SetFixedPageGap(48), "Page gap: 48 px"),
        (Self::SetScanContrast(8), "Contrast: 0.8"),
        (Self::SetScanContrast(10), "Contrast: 1.0"),
        (Self::SetScanContrast(15), "Contrast: 1.5"),
        (Self::SetScanContrast(20), "Contrast: 2.0"),
        (Self::SetScanContrast(40), "Contrast: 4.0"),
        (Self::SetScanContrast(60), "Contrast: 6.0"),
        (Self::SetScanContrast(100), "Contrast: 10.0"),
        (Self::SetScanContrast(500), "Contrast: 50.0"),
        (Self::SetCropMargin(5), "Crop margin: 0.05 in"),
        (Self::SetCropMargin(10), "Crop margin: 0.10 in"),
        (Self::SetCropMargin(25), "Crop margin: 0.25 in"),
        (Self::SetCropMargin(40), "Crop margin: 0.40 in"),
        (Self::SetCropMargin(55), "Crop margin: 0.55 in"),
        (Self::SetCropMargin(70), "Crop margin: 0.70 in"),
        (Self::SetCropMargin(85), "Crop margin: 0.85 in"),
        (Self::SetCropMargin(100), "Crop margin: 1.00 in"),
        (
            Self::SetReflowSpacing(crate::library::FixedReflowSpacing::Small),
            "Reflow spacing: small",
        ),
        (
            Self::SetReflowSpacing(crate::library::FixedReflowSpacing::Medium),
            "Reflow spacing: medium",
        ),
        (
            Self::SetReflowSpacing(crate::library::FixedReflowSpacing::Large),
            "Reflow spacing: large",
        ),
        (
            Self::SetReflowColumns(crate::library::FixedReflowColumns::One),
            "Reflow columns: 1",
        ),
        (
            Self::SetReflowColumns(crate::library::FixedReflowColumns::Two),
            "Reflow columns: 2",
        ),
        (
            Self::SetReflowColumns(crate::library::FixedReflowColumns::Three),
            "Reflow columns: 3",
        ),
        (
            Self::SetReflowWordGap(crate::library::FixedReflowWordGap::Small),
            "Reflow word gap: small",
        ),
        (
            Self::SetReflowWordGap(crate::library::FixedReflowWordGap::Auto),
            "Reflow word gap: auto",
        ),
        (
            Self::SetReflowWordGap(crate::library::FixedReflowWordGap::Large),
            "Reflow word gap: large",
        ),
        (
            Self::SetReflowQuality(crate::library::FixedReflowQuality::Low),
            "Reflow quality: low",
        ),
        (
            Self::SetReflowQuality(crate::library::FixedReflowQuality::Default),
            "Reflow quality: default",
        ),
        (
            Self::SetReflowQuality(crate::library::FixedReflowQuality::High),
            "Reflow quality: high",
        ),
        (
            Self::SetReflowAlignment(crate::library::FixedReflowAlignment::Auto),
            "Reflow alignment: auto",
        ),
        (
            Self::SetReflowAlignment(crate::library::FixedReflowAlignment::Left),
            "Reflow alignment: left",
        ),
        (
            Self::SetReflowAlignment(crate::library::FixedReflowAlignment::Center),
            "Reflow alignment: center",
        ),
        (
            Self::SetReflowAlignment(crate::library::FixedReflowAlignment::Right),
            "Reflow alignment: right",
        ),
        (
            Self::SetReflowAlignment(crate::library::FixedReflowAlignment::Justify),
            "Reflow alignment: justify",
        ),
        (Self::SetContinuousScroll(true), "Continuous scroll: on"),
        (Self::SetContinuousScroll(false), "Continuous scroll: off"),
        (Self::SetReflow(true), "Reflow: on"),
        (Self::SetReflow(false), "Reflow: off"),
        (
            Self::SetPageRefresh(crate::reading_controls::PageRefresh::Default),
            "Full refresh: never",
        ),
        (
            Self::SetPageRefresh(crate::reading_controls::PageRefresh::EveryPage),
            "Full refresh: every page",
        ),
        (
            Self::SetPageRefresh(crate::reading_controls::PageRefresh::EverySixPages),
            "Full refresh: every 6 pages",
        ),
        (
            Self::SetPageRefresh(crate::reading_controls::PageRefresh::EveryChapter),
            "Full refresh: every chapter",
        ),
        (
            Self::SetDayPageRefresh(crate::reading_controls::PageRefresh::Default),
            "Day full refresh: never",
        ),
        (
            Self::SetDayPageRefresh(crate::reading_controls::PageRefresh::EveryPage),
            "Day full refresh: every page",
        ),
        (
            Self::SetDayPageRefresh(crate::reading_controls::PageRefresh::EverySixPages),
            "Day full refresh: every 6 pages",
        ),
        (
            Self::SetDayPageRefresh(crate::reading_controls::PageRefresh::EveryChapter),
            "Day full refresh: every chapter",
        ),
        (
            Self::SetNightPageRefresh(crate::reading_controls::PageRefresh::Default),
            "Night full refresh: never",
        ),
        (
            Self::SetNightPageRefresh(crate::reading_controls::PageRefresh::EveryPage),
            "Night full refresh: every page",
        ),
        (
            Self::SetNightPageRefresh(crate::reading_controls::PageRefresh::EverySixPages),
            "Night full refresh: every 6 pages",
        ),
        (
            Self::SetNightPageRefresh(crate::reading_controls::PageRefresh::EveryChapter),
            "Night full refresh: every chapter",
        ),
        (Self::SearchHistory, "Search reading history"),
        (Self::SearchCollections, "Search collections"),
        (Self::OpenDocuments, "Open Documents"),
        (Self::OpenCollections, "Open collections"),
        (Self::OpenBookmarkBrowser, "Open bookmark browser"),
        (Self::OpenMetadataArchive, "Open book metadata archive"),
        (Self::OpenGestureOverview, "Open gesture overview"),
        (Self::SetStatistics(true), "Reading statistics: enable"),
        (Self::SetStatistics(false), "Reading statistics: disable"),
        (Self::ToggleStatistics, "Reading statistics: toggle"),
        (
            Self::StatisticsProgress,
            "Reading statistics: show progress",
        ),
        (
            Self::StatisticsTimeRange,
            "Reading statistics: show time range",
        ),
        (
            Self::StatisticsCalendar,
            "Reading statistics: show calendar view",
        ),
        (
            Self::StatisticsToday,
            "Reading statistics: show today's timeline",
        ),
        (Self::BookStatistics, "Reading statistics: current book"),
        (Self::MoveToArchive, "Move current book to archive"),
        (
            Self::ExportAnnotationTransfer,
            "Export annotation transfer file",
        ),
        (Self::ToggleBookCss, "Toggle book CSS"),
        (Self::SetDewatermark(true), "Dewatermark: on"),
        (Self::SetDewatermark(false), "Dewatermark: off"),
        (Self::CropPage, "Crop page"),
        (
            Self::SetReflowDirection(crate::library::FixedReflowDirection::LeftToRight),
            "Reflow direction: left to right",
        ),
        (
            Self::SetReflowDirection(crate::library::FixedReflowDirection::RightToLeft),
            "Reflow direction: right to left",
        ),
        (
            Self::SetReflowDirection(crate::library::FixedReflowDirection::TopToBottomRightToLeft),
            "Reflow direction: vertical",
        ),
        (
            Self::SetTileZoom(crate::library::FixedTileAxis::Columns, 20),
            "Zoom to 2 columns",
        ),
        (
            Self::SetTileZoom(crate::library::FixedTileAxis::Columns, 30),
            "Zoom to 3 columns",
        ),
        (
            Self::SetTileZoom(crate::library::FixedTileAxis::Columns, 40),
            "Zoom to 4 columns",
        ),
        (
            Self::SetTileZoom(crate::library::FixedTileAxis::Rows, 20),
            "Zoom to 2 rows",
        ),
        (
            Self::SetTileZoom(crate::library::FixedTileAxis::Rows, 30),
            "Zoom to 3 rows",
        ),
        (
            Self::SetTileZoom(crate::library::FixedTileAxis::Rows, 40),
            "Zoom to 4 rows",
        ),
        (Self::TogglePanVerticalFirst, "Toggle pan order"),
        (Self::TogglePanBottomToTop, "Toggle vertical pan direction"),
        (Self::ReflowTextLarger, "Reflow text larger"),
        (Self::ReflowTextSmaller, "Reflow text smaller"),
        (Self::SetZoomFactor(150), "Zoom factor: 1.5×"),
        (Self::SetZoomFactor(200), "Zoom factor: 2×"),
        (Self::SetZoomFactor(300), "Zoom factor: 3×"),
        (Self::SetZoomFactor(400), "Zoom factor: 4×"),
        (
            Self::SetRefreshOnChapterBoundaries(true),
            "Enable chapter-boundary refresh",
        ),
        (
            Self::SetRefreshOnChapterBoundaries(false),
            "Disable chapter-boundary refresh",
        ),
        (
            Self::ToggleRefreshOnChapterBoundaries,
            "Toggle chapter-boundary refresh",
        ),
        (
            Self::SetNoRefreshOnSecondChapterPage(true),
            "Skip refresh on chapter second pages",
        ),
        (
            Self::SetNoRefreshOnSecondChapterPage(false),
            "Refresh on chapter second pages",
        ),
        (
            Self::ToggleNoRefreshOnSecondChapterPage,
            "Toggle second-page chapter refresh",
        ),
        (
            Self::SetRefreshOnPagesWithImages(true),
            "Refresh pages with images",
        ),
        (
            Self::SetRefreshOnPagesWithImages(false),
            "Skip refresh on pages with images",
        ),
        (
            Self::ToggleRefreshOnPagesWithImages,
            "Toggle refresh on pages with images",
        ),
        (Self::TogglePublisherFooter, "Toggle publisher page footer"),
        (
            Self::TogglePublisherMargins,
            "Toggle publisher page margins",
        ),
        (Self::CyclePageOverlapStyle, "Cycle page overlap marker"),
        (Self::SaveReadingData, "Save reading data"),
        (Self::ExportAnnotations, "Export annotations"),
        (Self::HighlightStyles, "Highlight styles"),
        (Self::CycleHighlightStyle, "Cycle highlight style"),
        (Self::CycleHighlightAction, "Cycle highlight action"),
        (Self::ReadingFont, "Reading font"),
        (Self::DeviceFonts, "Use device fonts"),
        (Self::Typography, "Typography settings"),
        (Self::ToggleCustomHyphenation, "Toggle custom hyphenation"),
        (Self::ToggleHangingPunctuation, "Toggle hanging punctuation"),
        (Self::StyleTweaks, "Style tweaks"),
        (Self::EditBookTweak, "Edit book-specific style tweak"),
        (Self::ToggleStyleTweaks, "Toggle style tweaks"),
        (Self::FooterPresets, "Status bar presets"),
        (Self::Vocabulary, "Vocabulary"),
        (Self::Wikipedia, "Wikipedia lookup"),
        (Self::Translate, "Translate current page"),
        (Self::AutoTurnSettings, "Automatic page turns"),
        (Self::ShowReadAlarm, "Set read alarm"),
        (Self::ShowReadTimer, "Set read timer interval"),
        (Self::StartReadTimer, "Start read timer"),
        (
            Self::StartReadTimerIfIdle,
            "Start read timer if not running",
        ),
        (Self::StopReadTimer, "Stop read timer"),
        (Self::RecentBooks, "Recent books"),
        (Self::BookDetails, "Book details"),
        (Self::PreviousChapter, "Previous chapter"),
        (Self::NextChapter, "Next chapter"),
        (Self::BookStatus, "Book status"),
        (Self::BookInfo, "Book information"),
        (Self::BookDescription, "Book description"),
        (Self::BookCover, "Book cover"),
        (Self::PreviousBook, "Open previous book"),
        (
            Self::PreviousFileInFolder,
            "Open previous file in book folder",
        ),
        (Self::NextFileInFolder, "Open next file in book folder"),
        (Self::FavoriteBooks, "Favorite books"),
        (Self::FitPageWidth, "Fit page width"),
        (Self::FitPageHeight, "Fit page height"),
        (Self::ZoomToPage, "Zoom to page"),
        (Self::ZoomToContent, "Zoom to content"),
        (Self::ZoomToColumns, "Zoom to columns"),
        (Self::ZoomToRows, "Zoom to rows"),
        (Self::ManualZoom, "Manual zoom"),
        (Self::ChangeZoomFactor, "Change zoom factor"),
        (Self::FitContentFull, "Fit content full"),
        (Self::FitContentWidth, "Fit content width"),
        (Self::FitContentHeight, "Fit content height"),
        (
            Self::ToggleContinuousScroll,
            "Toggle continuous page scrolling",
        ),
        (Self::ToggleTwoPageSpread, "Toggle two-page spread"),
        (Self::RegionalZoom, "Toggle regional zoom"),
        (Self::IncreaseFont, "Increase font size"),
        (Self::DecreaseFont, "Decrease font size"),
        (Self::TogglePageScroll, "Toggle pages and scrolling"),
        (Self::ToggleReflow, "Toggle embedded-text reflow"),
        (Self::ReflowScan, "Reflow scan as text"),
        (Self::SetForceOcr(false), "Prefer embedded text before OCR"),
        (Self::SetForceOcr(true), "Force OCR"),
        (
            Self::SetScanStraighten(0),
            "Set scan auto-straightening: Off",
        ),
        (
            Self::SetScanStraighten(5),
            "Set scan auto-straightening: 5°",
        ),
        (
            Self::SetScanStraighten(10),
            "Set scan auto-straightening: 10°",
        ),
        (
            Self::SetScanStraighten(15),
            "Set scan auto-straightening: 15°",
        ),
        (
            Self::SetScanStraighten(25),
            "Set scan auto-straightening: 25°",
        ),
        (
            Self::SetZoomOverlapHorizontal(0),
            "Set horizontal zoom overlap: 0%",
        ),
        (
            Self::SetZoomOverlapHorizontal(12),
            "Set horizontal zoom overlap: 12%",
        ),
        (
            Self::SetZoomOverlapHorizontal(24),
            "Set horizontal zoom overlap: 24%",
        ),
        (
            Self::SetZoomOverlapHorizontal(36),
            "Set horizontal zoom overlap: 36%",
        ),
        (
            Self::SetZoomOverlapHorizontal(48),
            "Set horizontal zoom overlap: 48%",
        ),
        (
            Self::SetZoomOverlapHorizontal(60),
            "Set horizontal zoom overlap: 60%",
        ),
        (
            Self::SetZoomOverlapHorizontal(72),
            "Set horizontal zoom overlap: 72%",
        ),
        (
            Self::SetZoomOverlapHorizontal(84),
            "Set horizontal zoom overlap: 84%",
        ),
        (
            Self::SetZoomOverlapVertical(0),
            "Set vertical zoom overlap: 0%",
        ),
        (
            Self::SetZoomOverlapVertical(12),
            "Set vertical zoom overlap: 12%",
        ),
        (
            Self::SetZoomOverlapVertical(24),
            "Set vertical zoom overlap: 24%",
        ),
        (
            Self::SetZoomOverlapVertical(36),
            "Set vertical zoom overlap: 36%",
        ),
        (
            Self::SetZoomOverlapVertical(48),
            "Set vertical zoom overlap: 48%",
        ),
        (
            Self::SetZoomOverlapVertical(60),
            "Set vertical zoom overlap: 60%",
        ),
        (
            Self::SetZoomOverlapVertical(72),
            "Set vertical zoom overlap: 72%",
        ),
        (
            Self::SetZoomOverlapVertical(84),
            "Set vertical zoom overlap: 84%",
        ),
        (Self::PreviousTenPages, "Jump back 10 pages"),
        (Self::NextTenPages, "Jump forward 10 pages"),
        (
            Self::SetWordSpacing(crate::WordSpacePercent::SMALL),
            "Set word spacing: Small",
        ),
        (
            Self::SetWordSpacing(crate::WordSpacePercent::MEDIUM),
            "Set word spacing: Medium",
        ),
        (
            Self::SetWordSpacing(crate::WordSpacePercent::LARGE),
            "Set word spacing: Large",
        ),
        (Self::SetWordExpansion(0), "Set word expansion: None"),
        (Self::SetWordExpansion(5), "Set word expansion: Some"),
        (Self::SetWordExpansion(15), "Set word expansion: More"),
        (Self::SetFontWeight(-2), "Set font weight: -1"),
        (Self::SetFontWeight(-1), "Set font weight: -0.5"),
        (Self::SetFontWeight(0), "Set font weight: 0"),
        (Self::SetFontWeight(1), "Set font weight: +0.5"),
        (Self::SetFontWeight(2), "Set font weight: +1"),
        (Self::SetFontWeight(3), "Set font weight: +1.5"),
        (Self::SetFontWeight(6), "Set font weight: +3"),
        (Self::SetFontContrast(10), "Set font contrast: 0.80"),
        (Self::SetFontContrast(15), "Set font contrast: 1.00"),
        (Self::SetFontContrast(25), "Set font contrast: 1.45"),
        (Self::SetFontContrast(30), "Set font contrast: 1.90"),
        (Self::SetFontContrast(36), "Set font contrast: 2.50"),
        (Self::SetFontContrast(43), "Set font contrast: 4.00"),
        (Self::SetFontContrast(49), "Set font contrast: 8.00"),
        (Self::SetFontContrast(56), "Set font contrast: 15.00"),
        (
            Self::SetFontHinting(crate::FontHinting::Off),
            "Set font hinting: Off",
        ),
        (
            Self::SetFontHinting(crate::FontHinting::Native),
            "Set font hinting: Native",
        ),
        (
            Self::SetFontHinting(crate::FontHinting::Auto),
            "Set font hinting: Auto",
        ),
        (
            Self::SetFontKerning(crate::FontKerningMode::Off),
            "Set font kerning: Off",
        ),
        (
            Self::SetFontKerning(crate::FontKerningMode::Fast),
            "Set font kerning: Fast",
        ),
        (
            Self::SetFontKerning(crate::FontKerningMode::Good),
            "Set font kerning: Good",
        ),
        (
            Self::SetFontKerning(crate::FontKerningMode::Best),
            "Set font kerning: Best",
        ),
        (Self::SetPublisherStyles(false), "Set publisher CSS: Off"),
        (Self::SetPublisherStyles(true), "Set publisher CSS: On"),
        (Self::SetEmbeddedFonts(false), "Set embedded fonts: Off"),
        (Self::SetEmbeddedFonts(true), "Set embedded fonts: On"),
        (Self::SetRenderDpi(0), "Set content DPI: Off"),
        (Self::SetRenderDpi(48), "Set content DPI: 48"),
        (Self::SetRenderDpi(96), "Set content DPI: 96"),
        (Self::SetRenderDpi(167), "Set content DPI: 167"),
        (Self::SetRenderDpi(212), "Set content DPI: 212"),
        (Self::SetRenderDpi(300), "Set content DPI: 300"),
        (Self::SetSmoothImages(false), "Set image scaling: Fast"),
        (Self::SetSmoothImages(true), "Set image scaling: Best"),
        (
            Self::SetNightImagesInverted(false),
            "Set night images: Original",
        ),
        (
            Self::SetNightImagesInverted(true),
            "Set night images: Inverted",
        ),
        (Self::SetPageScroll(false), "Set page mode: Paged"),
        (Self::SetPageScroll(true), "Set page mode: Continuous"),
        (
            Self::SetTopStatusHeader(false),
            "Set top status header: Off",
        ),
        (Self::SetTopStatusHeader(true), "Set top status header: On"),
        (
            Self::SetPublisherRenderMode(crate::PublisherRenderMode::Legacy),
            "Set render mode: Legacy",
        ),
        (
            Self::SetPublisherRenderMode(crate::PublisherRenderMode::Flat),
            "Set render mode: Flat",
        ),
        (
            Self::SetPublisherRenderMode(crate::PublisherRenderMode::Book),
            "Set render mode: Book",
        ),
        (
            Self::SetPublisherRenderMode(crate::PublisherRenderMode::Web),
            "Set render mode: Web",
        ),
    ];

    pub(crate) fn profile_eligible(self) -> bool {
        !matches!(self, Self::Default | Self::Ignore | Self::PassThrough) && self.valid_argument()
    }

    pub(super) fn valid_argument(self) -> bool {
        match self {
            Self::TurnPages(pages) => (-100..=100).contains(&pages) && pages != 0,
            Self::SetLineSpacing(percent) => crate::valid_line_spacing_percent(percent),
            Self::SetFontSize(tenths) => (120..=2_550).contains(&tenths),
            Self::SetFontWeight(half_steps) => [-2, -1, 0, 1, 2, 3, 6].contains(&half_steps),
            Self::SetFontContrast(index) => crate::font_render::GAMMA_PRESETS.contains(&index),
            Self::SetWordSpacing(value) => value.valid(),
            Self::SetWordExpansion(value) => value <= 20,
            Self::SetVisiblePages(pages) => (1..=2).contains(&pages),
            Self::SetScanStraighten(limit) => matches!(limit, 0 | 5 | 10 | 15 | 25),
            Self::SetZoomOverlapHorizontal(percent) | Self::SetZoomOverlapVertical(percent) => {
                percent <= 84
            }
            Self::SetHorizontalMargins(index)
            | Self::SetTopMargin(index)
            | Self::SetBottomMargin(index) => index < 9,
            Self::SetRenderDpi(dpi) => crate::RENDER_DPI_PRESETS.contains(&dpi),
            Self::SetFrontLightLevel(level) => {
                u32::from(level) <= primitive_app::kindle_device::LEVEL_MAX
            }
            Self::SetWarmthLevel(level) => {
                u32::from(level) <= primitive_app::kindle_device::LEVEL_MAX
            }
            Self::AdjustFrontLightLevel(amount) | Self::AdjustWarmthLevel(amount) => {
                amount != 0
                    && u32::from(amount.unsigned_abs()) <= primitive_app::kindle_device::LEVEL_MAX
            }
            Self::SetPublisherRenderMode(mode) => matches!(
                mode,
                crate::PublisherRenderMode::Legacy
                    | crate::PublisherRenderMode::Flat
                    | crate::PublisherRenderMode::Book
                    | crate::PublisherRenderMode::Web
            ),
            _ => true,
        }
    }

    fn is_margin_action(self) -> bool {
        matches!(
            self,
            Self::SetHorizontalMargins(_)
                | Self::SetTopMargin(_)
                | Self::SetBottomMargin(_)
                | Self::SetVerticalMarginsLinked(_)
        )
    }

    pub(super) fn display_level_editor(
        self,
    ) -> Option<(DisplayLevel, super::quick_display::DisplayLevelAction)> {
        use super::quick_display::DisplayLevelAction as Kind;
        match self {
            Self::SetFrontLightLevel(_) => Some((DisplayLevel::FrontLight, Kind::Set)),
            Self::AdjustFrontLightLevel(_)
            | Self::IncreaseFrontLight
            | Self::DecreaseFrontLight => Some((DisplayLevel::FrontLight, Kind::Adjust)),
            Self::SetWarmthLevel(_) => Some((DisplayLevel::Warmth, Kind::Set)),
            Self::AdjustWarmthLevel(_) | Self::IncreaseWarmth | Self::DecreaseWarmth => {
                Some((DisplayLevel::Warmth, Kind::Adjust))
            }
            _ => None,
        }
    }

    pub(super) fn display_level_argument(
        self,
        control: DisplayLevel,
        action: super::quick_display::DisplayLevelAction,
    ) -> Option<i16> {
        use super::quick_display::DisplayLevelAction as Kind;
        match (control, action, self) {
            (DisplayLevel::FrontLight, Kind::Set, Self::SetFrontLightLevel(level))
            | (DisplayLevel::Warmth, Kind::Set, Self::SetWarmthLevel(level)) => {
                Some(i16::from(level))
            }
            (DisplayLevel::FrontLight, Kind::Adjust, Self::AdjustFrontLightLevel(amount))
            | (DisplayLevel::Warmth, Kind::Adjust, Self::AdjustWarmthLevel(amount)) => {
                Some(i16::from(amount))
            }
            (DisplayLevel::FrontLight, Kind::Adjust, Self::IncreaseFrontLight)
            | (DisplayLevel::Warmth, Kind::Adjust, Self::IncreaseWarmth) => Some(1),
            (DisplayLevel::FrontLight, Kind::Adjust, Self::DecreaseFrontLight)
            | (DisplayLevel::Warmth, Kind::Adjust, Self::DecreaseWarmth) => Some(-1),
            _ => None,
        }
    }

    fn apply_margin_action(self, settings: crate::Settings) -> Option<crate::Settings> {
        let value = |index: u8, edge: super::character_page_settings::MarginEdge| {
            let units = super::reading_bars::bottom_config::KOREADER_MARGIN_STOPS
                .get(usize::from(index))?
                .0;
            let pixels = super::character_page_settings::scaled_margin_pixels(units, settings);
            Some(
                pixels.min(super::character_page_settings::margin_control_limit(
                    settings, edge,
                )),
            )
        };
        match self {
            Self::SetHorizontalMargins(index) => {
                let margin = value(index, super::character_page_settings::MarginEdge::Left)?;
                Some(crate::Settings {
                    margin_left: Some(margin),
                    margin_right: Some(margin),
                    ..settings
                })
            }
            Self::SetTopMargin(index) => {
                let margin = value(index, super::character_page_settings::MarginEdge::Top)?;
                Some(crate::Settings {
                    margin_top: Some(margin),
                    margin_bottom: if settings.link_vertical_margins {
                        Some(margin)
                    } else {
                        settings.margin_bottom
                    },
                    ..settings
                })
            }
            Self::SetBottomMargin(index) => {
                let margin = value(index, super::character_page_settings::MarginEdge::Bottom)?;
                Some(crate::Settings {
                    margin_bottom: Some(margin),
                    margin_top: if settings.link_vertical_margins {
                        Some(margin)
                    } else {
                        settings.margin_top
                    },
                    ..settings
                })
            }
            Self::SetVerticalMarginsLinked(linked) => {
                if linked {
                    let middle = (settings.top_margin() + settings.bottom_margin()).div_ceil(2);
                    Some(crate::Settings {
                        margin_top: Some(middle),
                        margin_bottom: Some(middle),
                        link_vertical_margins: true,
                        ..settings
                    })
                } else {
                    Some(crate::Settings {
                        link_vertical_margins: false,
                        ..settings
                    })
                }
            }
            _ => None,
        }
    }

    pub(super) fn label(self, shortcuts: &book_shortcuts::State) -> String {
        if let Self::TurnPages(pages) = self {
            format!("Turn pages by {pages:+}")
        } else if let Self::BookShortcut(id) = self {
            shortcuts.binding_label(id)
        } else if let Self::StyleTweak(id) = self {
            crate::user_styles::preset(id.id())
                .map_or(id.id(), |preset| preset.title)
                .into()
        } else if let Self::ToggleBookTweak(id) = self {
            format!(
                "Toggle: {}",
                crate::user_styles::preset(id.id()).map_or(id.id(), |preset| preset.title)
            )
        } else if let Self::SetHighlightAction(action) = self {
            format!("Highlight action: {}", action.label())
        } else if let Self::SetLineSpacing(percent) = self {
            format!("Set line spacing: {percent}%")
        } else if let Self::SetFontSize(tenths) = self {
            format!("Set font size: {}.{}", tenths / 10, tenths % 10)
        } else if let Self::SetFrontLightLevel(level) = self {
            format!("Set front light brightness: {level}")
        } else if let Self::AdjustFrontLightLevel(amount) = self {
            format!("Adjust front light brightness by {amount:+}")
        } else if let Self::SetWarmthLevel(level) = self {
            format!("Set front light warmth: {level}")
        } else if let Self::AdjustWarmthLevel(amount) = self {
            format!("Adjust front light warmth by {amount:+}")
        } else if let Self::SetFontWeight(half_steps) = self {
            format!("Set font weight: {:+}", f32::from(half_steps) / 2.0)
        } else if let Self::SetFontContrast(index) = self {
            format!(
                "Set font contrast: {}",
                crate::font_render::gamma_label(index)
            )
        } else if let Self::SetFontHinting(mode) = self {
            format!("Set font hinting: {mode:?}")
        } else if let Self::SetFontKerning(mode) = self {
            format!("Set font kerning: {mode:?}")
        } else if let Self::SetWordSpacing(value) = self {
            let name = if value == crate::WordSpacePercent::SMALL {
                "Small"
            } else if value == crate::WordSpacePercent::MEDIUM {
                "Medium"
            } else if value == crate::WordSpacePercent::LARGE {
                "Large"
            } else {
                return format!("Set word spacing: {}% / {}%", value.scaling, value.minimum);
            };
            format!("Set word spacing: {name}")
        } else if let Self::SetWordExpansion(value) = self {
            format!("Set word expansion: {value}%")
        } else if let Self::SetRenderDpi(dpi) = self {
            if dpi == 0 {
                "Set content DPI: Off".into()
            } else {
                format!("Set content DPI: {dpi}")
            }
        } else if let Self::SetPageOverlapStyle(style) = self {
            format!("Page overlap: {}", style.label())
        } else if let Self::SetZoomOverlapHorizontal(percent) = self {
            format!("Set horizontal zoom overlap: {percent}%")
        } else if let Self::SetZoomOverlapVertical(percent) = self {
            format!("Set vertical zoom overlap: {percent}%")
        } else if matches!(self, Self::SetDictionaryPreset(_)) {
            "Load dictionary preset".into()
        } else if let Self::SetTypographyLanguage(id) = self {
            crate::typography_language::binding_entry(id).map_or_else(
                || "Set unavailable typography language".into(),
                |entry| format!("Set typography language: {}", entry.title),
            )
        } else if matches!(self, Self::SetReadingFont(_)) {
            "Set reading font".into()
        } else if matches!(self, Self::FooterPreset(_)) {
            "Apply saved status bar preset".into()
        } else if matches!(self, Self::ApplyProfile(_)) {
            "Apply reading profile".into()
        } else {
            Self::ALL
                .iter()
                .find(|entry| entry.0 == self)
                .unwrap()
                .1
                .into()
        }
    }

    pub(super) fn label_with_dictionary_presets(
        self,
        shortcuts: &book_shortcuts::State,
        presets: &super::dictionary_presets::Settings,
    ) -> String {
        if let Self::SetDictionaryPreset(id) = self {
            presets.binding_name(id).map_or_else(
                || "Unavailable dictionary preset".into(),
                |name| format!("Load dictionary preset: {name}"),
            )
        } else {
            self.label(shortcuts)
        }
    }
}

pub(super) struct GestureBindings {
    path: PathBuf,
    sequences_path: PathBuf,
    always_active_path: PathBuf,
    bindings: BTreeMap<Gesture, Binding>,
    sequences: BTreeMap<Gesture, GestureSequence>,
    sequence_cycle: BTreeMap<Gesture, usize>,
    always_active: BTreeSet<Gesture>,
    corner_pause_until: Option<Instant>,
    claimed_corner_hold: bool,
    replaying_hold_release: bool,
    last_tap: Option<RecentTap>,
    last_selection_refresh: Option<Instant>,
    pub(super) pending_double_tap: Option<PendingDoubleTap>,
    pub(super) replaying_double_tap: bool,
    pub(super) multiswipes: multiswipes::Multiswipes,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
struct GestureSequence {
    actions: Vec<GestureSequenceAction>,
    mode: multiswipes::RunMode,
    quick_menu_position: multiswipes::QuickMenuPosition,
    quick_menu_keep_open: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(super) struct GestureSequenceAction {
    pub(super) binding: Binding,
    pub(super) name: Option<String>,
    pub(super) separator_after: bool,
}

impl<'de> Deserialize<'de> for GestureSequenceAction {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(default)]
        struct Entry {
            binding: Binding,
            name: Option<String>,
            separator_after: bool,
        }

        impl Default for Entry {
            fn default() -> Self {
                Self {
                    binding: Binding::Ignore,
                    name: None,
                    separator_after: false,
                }
            }
        }

        #[derive(Deserialize)]
        #[serde(untagged)]
        enum StoredAction {
            Entry(Entry),
            Legacy(Binding),
        }

        Ok(match StoredAction::deserialize(deserializer)? {
            StoredAction::Entry(entry) => Self {
                binding: entry.binding,
                name: entry.name,
                separator_after: entry.separator_after,
            },
            StoredAction::Legacy(binding) => Self {
                binding,
                ..Default::default()
            },
        })
    }
}

impl Default for GestureSequenceAction {
    fn default() -> Self {
        Self {
            binding: Binding::Ignore,
            name: None,
            separator_after: false,
        }
    }
}

impl Default for GestureSequence {
    fn default() -> Self {
        Self {
            actions: Vec::new(),
            mode: multiswipes::RunMode::ExecuteAll,
            quick_menu_position: multiswipes::QuickMenuPosition::Center,
            quick_menu_keep_open: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct RecentTap {
    x: f32,
    y: f32,
    at: Instant,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PendingDoubleTap {
    x: f32,
    y: f32,
    deadline: Instant,
    screen: Screen,
    book_id: Option<u64>,
    page: Option<usize>,
}

impl GestureBindings {
    pub fn load(data: &Path) -> Self {
        let path = data.join("reading-gestures.json");
        let sequences_path = data.join("reading-gesture-sequences.json");
        let always_active_path = data.join("reading-gesture-always-active.json");
        let mut bindings: BTreeMap<Gesture, Binding> = read_import_file(&path, 8192)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        bindings.retain(|_, binding| binding.valid_argument());
        let sequences = read_import_file(&sequences_path, MAX_GESTURE_SEQUENCE_BYTES as u64)
            .ok()
            .and_then(|bytes| {
                serde_json::from_slice::<BTreeMap<Gesture, GestureSequence>>(&bytes).ok()
            })
            .map(|mut sequences| {
                sequences.retain(|_, sequence| {
                    let valid = !sequence.actions.is_empty()
                        && sequence.actions.len() <= MAX_GESTURE_ACTIONS
                        && sequence.actions.iter().all(|action| {
                            Self::valid_sequence_action(action.binding)
                                && action.name.as_ref().is_none_or(|name| {
                                    name.chars().count() <= 40
                                        && name.chars().all(|character| !character.is_control())
                                })
                        });
                    valid
                });
                sequences
            })
            .unwrap_or_default();
        let always_active = read_import_file(&always_active_path, 8192)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            path,
            sequences_path,
            always_active_path,
            bindings,
            sequences,
            sequence_cycle: BTreeMap::new(),
            always_active,
            corner_pause_until: None,
            claimed_corner_hold: false,
            replaying_hold_release: false,
            last_tap: None,
            last_selection_refresh: None,
            pending_double_tap: None,
            replaying_double_tap: false,
            multiswipes: multiswipes::Multiswipes::load(data),
        }
    }
    pub(super) fn get(&self, gesture: Gesture) -> Binding {
        self.bindings
            .get(&gesture)
            .copied()
            .unwrap_or(Binding::Default)
    }

    fn valid_sequence_action(binding: Binding) -> bool {
        !matches!(
            binding,
            Binding::Default | Binding::PassThrough | Binding::TurnPages(0)
        ) && binding.valid_argument()
    }

    pub(super) fn sequence(&self, gesture: Gesture) -> Option<&[GestureSequenceAction]> {
        self.sequences
            .get(&gesture)
            .map(|sequence| sequence.actions.as_slice())
    }

    pub(super) fn sequence_action(&self, gesture: Gesture, index: usize) -> Option<Binding> {
        self.sequences
            .get(&gesture)?
            .actions
            .get(index)
            .map(|action| action.binding)
    }

    pub(super) fn line_spacing_at_target(&self, target: super::PageJumpTarget) -> Option<u16> {
        let binding = match target {
            super::PageJumpTarget::Gesture(gesture) => Some(self.get(gesture)),
            super::PageJumpTarget::GestureSequence(gesture, index) => {
                self.sequence_action(gesture, index)
            }
            super::PageJumpTarget::GestureSequenceAdd(_) => None,
            super::PageJumpTarget::MultiswipeBinding(shape) => {
                self.multiswipes.configured_binding(shape)
            }
            super::PageJumpTarget::MultiswipeAddAction(_) => None,
            super::PageJumpTarget::MultiswipeAction(shape, index) => {
                self.multiswipes.action_binding(shape, index)
            }
        }?;
        match binding {
            Binding::SetLineSpacing(percent) if crate::valid_line_spacing_percent(percent) => {
                Some(percent)
            }
            _ => None,
        }
    }

    pub(super) fn word_spacing_at_target(
        &self,
        target: super::PageJumpTarget,
    ) -> Option<crate::WordSpacePercent> {
        let binding = match target {
            super::PageJumpTarget::Gesture(gesture) => Some(self.get(gesture)),
            super::PageJumpTarget::GestureSequence(gesture, index) => {
                self.sequence_action(gesture, index)
            }
            super::PageJumpTarget::GestureSequenceAdd(_) => None,
            super::PageJumpTarget::MultiswipeBinding(shape) => {
                self.multiswipes.configured_binding(shape)
            }
            super::PageJumpTarget::MultiswipeAddAction(_) => None,
            super::PageJumpTarget::MultiswipeAction(shape, index) => {
                self.multiswipes.action_binding(shape, index)
            }
        }?;
        match binding {
            Binding::SetWordSpacing(value) if value.valid() => Some(value),
            _ => None,
        }
    }

    pub(super) fn font_size_at_target(&self, target: super::PageJumpTarget) -> Option<u16> {
        let binding = match target {
            super::PageJumpTarget::Gesture(gesture) => Some(self.get(gesture)),
            super::PageJumpTarget::GestureSequence(gesture, index) => {
                self.sequence_action(gesture, index)
            }
            super::PageJumpTarget::GestureSequenceAdd(_) => None,
            super::PageJumpTarget::MultiswipeBinding(shape) => {
                self.multiswipes.configured_binding(shape)
            }
            super::PageJumpTarget::MultiswipeAddAction(_) => None,
            super::PageJumpTarget::MultiswipeAction(shape, index) => {
                self.multiswipes.action_binding(shape, index)
            }
        }?;
        match binding {
            Binding::SetFontSize(tenths) if (120..=2_550).contains(&tenths) => Some(tenths),
            _ => None,
        }
    }

    pub(super) fn display_level_argument_at_target(
        &self,
        target: super::PageJumpTarget,
        control: DisplayLevel,
        action: super::quick_display::DisplayLevelAction,
    ) -> Option<i16> {
        let binding = match target {
            super::PageJumpTarget::Gesture(gesture) => Some(self.get(gesture)),
            super::PageJumpTarget::GestureSequence(gesture, index) => {
                self.sequence_action(gesture, index)
            }
            super::PageJumpTarget::GestureSequenceAdd(_) => None,
            super::PageJumpTarget::MultiswipeBinding(shape) => {
                self.multiswipes.configured_binding(shape)
            }
            super::PageJumpTarget::MultiswipeAddAction(_) => None,
            super::PageJumpTarget::MultiswipeAction(shape, index) => {
                self.multiswipes.action_binding(shape, index)
            }
        }?;
        binding.display_level_argument(control, action)
    }

    pub(super) fn display_level_action_items(&self, target: super::PageJumpTarget) -> Vec<Item> {
        let selected = match target {
            super::PageJumpTarget::Gesture(gesture) => self.get(gesture),
            super::PageJumpTarget::GestureSequence(gesture, index) => self
                .sequence_action(gesture, index)
                .unwrap_or(Binding::Default),
            super::PageJumpTarget::GestureSequenceAdd(_) => Binding::Default,
            super::PageJumpTarget::MultiswipeBinding(shape) => self
                .multiswipes
                .configured_binding(shape)
                .unwrap_or(Binding::Default),
            super::PageJumpTarget::MultiswipeAddAction(_) => Binding::Default,
            super::PageJumpTarget::MultiswipeAction(shape, index) => self
                .multiswipes
                .action_binding(shape, index)
                .unwrap_or(Binding::Default),
        };
        Self::display_level_action_items_for_binding(target, selected)
    }

    pub(super) fn display_level_action_items_for_binding(
        target: super::PageJumpTarget,
        selected: Binding,
    ) -> Vec<Item> {
        use super::quick_display::DisplayLevelAction as Kind;
        [
            (
                "Set front light brightness…",
                DisplayLevel::FrontLight,
                Kind::Set,
                "Choose a brightness from 0 to 24",
            ),
            (
                "Adjust front light brightness…",
                DisplayLevel::FrontLight,
                Kind::Adjust,
                "Choose a step from -24 to -1 or 1 to 24",
            ),
            (
                "Set front light warmth…",
                DisplayLevel::Warmth,
                Kind::Set,
                "Choose a warmth from 0 to 24",
            ),
            (
                "Adjust front light warmth…",
                DisplayLevel::Warmth,
                Kind::Adjust,
                "Choose a step from -24 to -1 or 1 to 24",
            ),
        ]
        .into_iter()
        .map(|(title, control, action, help)| {
            let current = selected.display_level_argument(control, action);
            let detail = current.map_or_else(
                || help.to_owned(),
                |value| {
                    if action == Kind::Adjust {
                        format!("Current step: {value:+}")
                    } else {
                        format!("Current value: {value}")
                    }
                },
            );
            Item::new(
                title,
                Action::Show(Screen::NumberingValue(
                    super::NumberField::GestureDisplayLevel(target, control, action),
                )),
            )
            .detail(detail)
        })
        .collect()
    }

    pub(super) fn zoom_overlap_at_target(
        &self,
        target: super::PageJumpTarget,
        axis: super::ZoomOverlapAxis,
    ) -> Option<u8> {
        let binding = match target {
            super::PageJumpTarget::Gesture(gesture) => Some(self.get(gesture)),
            super::PageJumpTarget::GestureSequence(gesture, index) => {
                self.sequence_action(gesture, index)
            }
            super::PageJumpTarget::GestureSequenceAdd(_) => None,
            super::PageJumpTarget::MultiswipeBinding(shape) => {
                self.multiswipes.configured_binding(shape)
            }
            super::PageJumpTarget::MultiswipeAddAction(_) => None,
            super::PageJumpTarget::MultiswipeAction(shape, index) => {
                self.multiswipes.action_binding(shape, index)
            }
        }?;
        match (axis, binding) {
            (super::ZoomOverlapAxis::Horizontal, Binding::SetZoomOverlapHorizontal(percent))
            | (super::ZoomOverlapAxis::Vertical, Binding::SetZoomOverlapVertical(percent))
                if percent <= 84 =>
            {
                Some(percent)
            }
            _ => None,
        }
    }

    fn has_binding(&self, gesture: Gesture) -> bool {
        self.sequences.contains_key(&gesture) || self.get(gesture) != Binding::Default
    }

    fn sequence_edit_actions(&self, gesture: Gesture) -> Vec<GestureSequenceAction> {
        self.sequences.get(&gesture).map_or_else(
            || {
                let binding = self.get(gesture);
                Self::valid_sequence_action(binding)
                    .then_some(GestureSequenceAction {
                        binding,
                        ..Default::default()
                    })
                    .into_iter()
                    .collect()
            },
            |sequence| sequence.actions.clone(),
        )
    }

    fn save_sequence(
        &mut self,
        gesture: Gesture,
        actions: Vec<GestureSequenceAction>,
    ) -> Result<()> {
        if actions.len() > MAX_GESTURE_ACTIONS
            || actions
                .iter()
                .any(|action| !Self::valid_sequence_action(action.binding))
        {
            return Err("A gesture sequence needs 1–16 supported actions".into());
        }
        let mut updated = self.sequences.clone();
        if actions.is_empty() {
            updated.remove(&gesture);
        } else {
            let mut sequence = updated.remove(&gesture).unwrap_or_default();
            sequence.actions = actions;
            updated.insert(gesture, sequence);
        }
        self.persist_sequences(updated)?;
        self.sequence_cycle.remove(&gesture);
        Ok(())
    }

    fn persist_sequences(&mut self, updated: BTreeMap<Gesture, GestureSequence>) -> Result<()> {
        let bytes = serde_json::to_vec(&updated)?;
        if bytes.len() > MAX_GESTURE_SEQUENCE_BYTES {
            return Err("Saved gesture sequences exceed the 64 KiB storage limit".into());
        }
        primitive_app::save(&self.sequences_path, &bytes)?;
        self.sequences = updated;
        Ok(())
    }

    pub(super) fn sequence_mode(&self, gesture: Gesture) -> multiswipes::RunMode {
        self.sequences
            .get(&gesture)
            .map_or(multiswipes::RunMode::default(), |sequence| sequence.mode)
    }

    pub(super) fn set_sequence_mode(
        &mut self,
        gesture: Gesture,
        mode: multiswipes::RunMode,
    ) -> Result<()> {
        let mut updated = self.sequences.clone();
        updated
            .get_mut(&gesture)
            .ok_or("Gesture sequence no longer exists")?
            .mode = mode;
        self.persist_sequences(updated)?;
        self.sequence_cycle.remove(&gesture);
        Ok(())
    }

    pub(super) fn sequence_quick_menu_position(
        &self,
        gesture: Gesture,
    ) -> multiswipes::QuickMenuPosition {
        self.sequences
            .get(&gesture)
            .map_or(multiswipes::QuickMenuPosition::default(), |sequence| {
                sequence.quick_menu_position
            })
    }

    pub(super) fn set_sequence_quick_menu_position(
        &mut self,
        gesture: Gesture,
        position: multiswipes::QuickMenuPosition,
    ) -> Result<()> {
        let mut updated = self.sequences.clone();
        updated
            .get_mut(&gesture)
            .ok_or("Gesture sequence no longer exists")?
            .quick_menu_position = position;
        self.persist_sequences(updated)
    }

    pub(super) fn sequence_quick_menu_keep_open(&self, gesture: Gesture) -> bool {
        self.sequences
            .get(&gesture)
            .is_some_and(|sequence| sequence.quick_menu_keep_open)
    }

    pub(super) fn toggle_sequence_quick_menu_keep_open(&mut self, gesture: Gesture) -> Result<()> {
        let mut updated = self.sequences.clone();
        let sequence = updated
            .get_mut(&gesture)
            .ok_or("Gesture sequence no longer exists")?;
        sequence.quick_menu_keep_open = !sequence.quick_menu_keep_open;
        self.persist_sequences(updated)
    }

    pub(super) fn next_sequence_action(&mut self, gesture: Gesture) -> Option<Binding> {
        let Some(actions) = self
            .sequences
            .get(&gesture)
            .map(|sequence| &sequence.actions)
        else {
            return None;
        };
        if actions.is_empty() {
            return None;
        }
        let next = self.sequence_cycle.entry(gesture).or_default();
        let binding = actions[*next % actions.len()].binding;
        *next = (*next + 1) % actions.len();
        Some(binding)
    }

    pub(super) fn add_sequence_action(&mut self, gesture: Gesture, binding: Binding) -> Result<()> {
        if !Self::valid_sequence_action(binding) {
            return Err("This action cannot be added to a gesture sequence".into());
        }
        let mut actions = self.sequence_edit_actions(gesture);
        if actions.len() >= MAX_GESTURE_ACTIONS {
            return Err(
                format!("A gesture sequence supports {MAX_GESTURE_ACTIONS} actions").into(),
            );
        }
        actions.push(GestureSequenceAction {
            binding,
            ..Default::default()
        });
        self.save_sequence(gesture, actions)
    }

    pub(super) fn set_sequence_action(
        &mut self,
        gesture: Gesture,
        index: usize,
        binding: Binding,
    ) -> Result<()> {
        if !Self::valid_sequence_action(binding) {
            return Err("This action cannot be used in a gesture sequence".into());
        }
        let mut actions = self.sequence_edit_actions(gesture);
        let action = actions
            .get_mut(index)
            .ok_or("Gesture action no longer exists")?;
        action.binding = binding;
        self.save_sequence(gesture, actions)
    }

    pub(super) fn move_sequence_action(
        &mut self,
        gesture: Gesture,
        index: usize,
        delta: isize,
    ) -> Result<()> {
        let mut actions = self.sequence_edit_actions(gesture);
        let destination = index
            .checked_add_signed(delta)
            .filter(|destination| *destination < actions.len())
            .ok_or("Gesture action cannot move farther in that direction")?;
        actions.swap(index, destination);
        self.save_sequence(gesture, actions)
    }

    pub(super) fn rename_sequence_action(
        &mut self,
        gesture: Gesture,
        index: usize,
        name: &str,
    ) -> Result<()> {
        let mut actions = self.sequence_edit_actions(gesture);
        let action = actions
            .get_mut(index)
            .ok_or("Gesture action no longer exists")?;
        let cleaned = name
            .chars()
            .filter(|character| !character.is_control())
            .take(40)
            .collect::<String>();
        let trimmed = cleaned.trim();
        action.name = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        self.save_sequence(gesture, actions)
    }

    pub(super) fn sequence_action_name(&self, gesture: Gesture, index: usize) -> Option<&str> {
        self.sequences
            .get(&gesture)?
            .actions
            .get(index)?
            .name
            .as_deref()
    }

    pub(super) fn toggle_sequence_separator(
        &mut self,
        gesture: Gesture,
        index: usize,
    ) -> Result<()> {
        let mut actions = self.sequence_edit_actions(gesture);
        let action = actions
            .get_mut(index)
            .ok_or("Gesture action no longer exists")?;
        action.separator_after = !action.separator_after;
        self.save_sequence(gesture, actions)
    }

    pub(super) fn sequence_separator(&self, gesture: Gesture, index: usize) -> bool {
        self.sequences
            .get(&gesture)
            .and_then(|sequence| sequence.actions.get(index))
            .is_some_and(|action| action.separator_after)
    }

    pub(super) fn remove_sequence_action(&mut self, gesture: Gesture, index: usize) -> Result<()> {
        let mut actions = self.sequence_edit_actions(gesture);
        if index >= actions.len() {
            return Err("Gesture action no longer exists".into());
        }
        actions.remove(index);
        if actions.is_empty() {
            self.save_sequence(gesture, actions)?;
            self.set(gesture, Binding::Default)?;
        } else {
            self.save_sequence(gesture, actions)?;
        }
        Ok(())
    }

    pub(super) fn clear_sequence(&mut self, gesture: Gesture) -> Result<()> {
        self.save_sequence(gesture, Vec::new())
    }

    pub(super) fn relative_page_jump(&self, gesture: Gesture) -> Option<i16> {
        let binding = if let Some(actions) = self.sequence(gesture) {
            if actions.len() != 1 {
                return None;
            }
            actions[0].binding
        } else {
            self.get(gesture)
        };
        match binding {
            Binding::TurnPages(pages) => Some(pages),
            _ => None,
        }
    }

    fn is_always_active(&self, gesture: Gesture) -> bool {
        self.always_active.contains(&gesture)
    }

    pub(super) fn toggle_always_active(&mut self, gesture: Gesture) -> Result<()> {
        let mut updated = self.always_active.clone();
        if !updated.remove(&gesture) {
            updated.insert(gesture);
        }
        primitive_app::save(&self.always_active_path, &serde_json::to_vec(&updated)?)?;
        self.always_active = updated;
        Ok(())
    }

    fn suppress_bounced_tap(&mut self, input: Input, interval_ms: u16, now: Instant) -> bool {
        if matches!(input, Input::Sleep | Input::Wake) {
            self.last_tap = None;
            return false;
        }
        let Input::Tap(x, y) = input else {
            return false;
        };
        if !x.is_finite() || !y.is_finite() {
            return false;
        }

        let interval = Duration::from_millis(u64::from(interval_ms));
        let bounced = interval_ms > 0
            && self.last_tap.is_some_and(|previous| {
                now.checked_duration_since(previous.at)
                    .is_some_and(|elapsed| elapsed < interval)
                    && (previous.x - x).abs() < SINGLE_TAP_BOUNCE_DISTANCE_PX
                    && (previous.y - y).abs() < SINGLE_TAP_BOUNCE_DISTANCE_PX
            });
        if !bounced {
            self.last_tap = Some(RecentTap { x, y, at: now });
        }
        bounced
    }

    pub(super) fn reset_selection_refresh(&mut self) {
        self.last_selection_refresh = None;
    }

    pub(super) fn selection_refresh_due(&mut self, rate_hz: u8, now: Instant) -> bool {
        let rate = rate_hz.clamp(
            crate::reading_controls::MIN_SELECTION_REFRESH_RATE_HZ,
            crate::reading_controls::MAX_SELECTION_REFRESH_RATE_HZ,
        );
        let interval = Duration::from_nanos(1_000_000_000 / u64::from(rate));
        if self.last_selection_refresh.is_some_and(|last| {
            now.checked_duration_since(last)
                .is_some_and(|elapsed| elapsed < interval)
        }) {
            return false;
        }
        self.last_selection_refresh = Some(now);
        true
    }
    pub fn set(&mut self, gesture: Gesture, binding: Binding) -> Result<()> {
        if !binding.valid_argument() {
            return Err("This reading action has an invalid saved value".into());
        }
        let mut sequences = self.sequences.clone();
        if sequences.remove(&gesture).is_some() {
            primitive_app::save(&self.sequences_path, &serde_json::to_vec(&sequences)?)?;
            self.sequences = sequences;
            self.sequence_cycle.remove(&gesture);
        }
        let mut updated = self.bindings.clone();
        if binding == Binding::Default {
            updated.remove(&gesture);
        } else {
            updated.insert(gesture, binding);
        }
        primitive_app::save(&self.path, &serde_json::to_vec(&updated)?)?;
        self.bindings = updated;
        Ok(())
    }
    pub fn gestures(
        &self,
        shortcuts: &book_shortcuts::State,
        dictionary_presets: &super::dictionary_presets::Settings,
    ) -> Vec<Item> {
        Gesture::ALL
            .iter()
            .map(|&(g, title)| {
                let detail = self.sequence(g).map_or_else(
                    || {
                        self.get(g)
                            .label_with_dictionary_presets(shortcuts, dictionary_presets)
                    },
                    |actions| format!("{} actions", actions.len()),
                );
                Item::new(title, Action::Show(Screen::GestureBinding(g))).detail(detail)
            })
            .collect()
    }

    pub(super) fn sequence_items(
        &self,
        gesture: Gesture,
        shortcuts: &book_shortcuts::State,
        dictionary_presets: &super::dictionary_presets::Settings,
    ) -> Vec<Item> {
        let actions = self.sequence_edit_actions(gesture);
        let mut items = Vec::with_capacity(actions.len().saturating_mul(4) + 3);
        if self.sequence(gesture).is_none()
            && let Some(action) = actions.first()
        {
            items.push(
                Item::new("Current action", Action::Heading).detail(
                    action
                        .binding
                        .label_with_dictionary_presets(shortcuts, dictionary_presets),
                ),
            );
        }
        for (index, action) in actions.iter().enumerate() {
            let binding = action.binding;
            let label = self
                .sequence_action_name(gesture, index)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    binding.label_with_dictionary_presets(shortcuts, dictionary_presets)
                });
            let mut row = Item::new(
                format!("{}. {label}", index + 1),
                Action::Show(Screen::GestureSequenceAction(gesture, index)),
            );
            if self.sequence_action_name(gesture, index).is_some() {
                row = row
                    .detail(binding.label_with_dictionary_presets(shortcuts, dictionary_presets));
            }
            items.push(row);
        }
        if actions.len() < MAX_GESTURE_ACTIONS {
            items.push(Item::new(
                "Add action…",
                Action::Show(Screen::GestureSequenceChoices(gesture, None)),
            ));
        } else {
            items.push(Item::new(
                format!("Sequence limit · {MAX_GESTURE_ACTIONS} actions"),
                Action::Heading,
            ));
        }
        if self.sequence(gesture).is_some() {
            let mode_title = match self.sequence_mode(gesture) {
                multiswipes::RunMode::ExecuteAll => "Run all actions in order",
                multiswipes::RunMode::OneByOne => "Run one action per gesture",
                multiswipes::RunMode::QuickMenu => "Ask with a QuickMenu",
            };
            items.push(
                Item::new(
                    mode_title,
                    Action::Show(Screen::GestureSequenceMode(gesture)),
                )
                .detail("Change gesture behavior"),
            );
            if self.sequence_mode(gesture) == multiswipes::RunMode::QuickMenu {
                let position = self.sequence_quick_menu_position(gesture);
                let position_label = Self::quick_menu_position_label(position);
                items.push(
                    Item::new(
                        "QuickMenu options",
                        Action::Show(Screen::GestureSequenceQuickMenu(gesture)),
                    )
                    .detail(format!(
                        "{} · {}",
                        position_label,
                        if self.sequence_quick_menu_keep_open(gesture) {
                            "stays open"
                        } else {
                            "closes after choice"
                        }
                    )),
                );
            }
            items.push(Item::new(
                "Clear sequence and keep the single-action binding",
                Action::ClearGestureSequence(gesture),
            ));
        }
        items
    }

    pub(super) fn sequence_action_items(
        &self,
        gesture: Gesture,
        index: usize,
        shortcuts: &book_shortcuts::State,
        dictionary_presets: &super::dictionary_presets::Settings,
    ) -> Vec<Item> {
        let Some(binding) = self.sequence_action(gesture, index) else {
            return vec![Item::new(
                "Gesture action no longer exists",
                Action::Heading,
            )];
        };
        let custom_name = self.sequence_action_name(gesture, index);
        let heading = Item::new(
            custom_name.map(str::to_owned).unwrap_or_else(|| {
                binding.label_with_dictionary_presets(shortcuts, dictionary_presets)
            }),
            Action::Heading,
        );
        let mut items = vec![if custom_name.is_some() {
            heading.detail(binding.label_with_dictionary_presets(shortcuts, dictionary_presets))
        } else {
            heading
        }];
        items.push(Item::new(
            "Change action…",
            Action::Show(Screen::GestureSequenceChoices(gesture, Some(index))),
        ));
        if self.sequence_mode(gesture) == multiswipes::RunMode::QuickMenu {
            items.push(Item::new(
                "Rename QuickMenu action",
                Action::Show(Screen::GestureSequenceActionName(gesture, index)),
            ));
            items.push(
                Item::new(
                    if self.sequence_separator(gesture, index) {
                        "Separator after action · On"
                    } else {
                        "Separator after action · Off"
                    },
                    Action::ToggleGestureSequenceSeparator(gesture, index),
                )
                .detail("Adds a divider in the QuickMenu"),
            );
        }
        if index > 0 {
            items.push(Item::new(
                "Move up",
                Action::MoveGestureSequenceAction(gesture, index, -1),
            ));
        }
        let len = self.sequence(gesture).map_or(0, |actions| actions.len());
        if index + 1 < len {
            items.push(Item::new(
                "Move down",
                Action::MoveGestureSequenceAction(gesture, index, 1),
            ));
        }
        if let Binding::TurnPages(pages) = binding {
            items.push(
                Item::new(
                    "Change page count…",
                    Action::Show(Screen::NumberingValue(super::NumberField::GesturePageJump(
                        super::PageJumpTarget::GestureSequence(gesture, index),
                    ))),
                )
                .detail(format!("Turn pages by {pages:+}")),
            );
        }
        if let Binding::SetLineSpacing(percent) = binding {
            items.push(
                Item::new(
                    "Change line spacing…",
                    Action::Show(Screen::NumberingValue(
                        super::NumberField::GestureLineSpacing(
                            super::PageJumpTarget::GestureSequence(gesture, index),
                        ),
                    )),
                )
                .detail(format!("Set line spacing to {percent}%")),
            );
        }
        if let Binding::SetFontSize(tenths) = binding {
            items.push(
                Item::new(
                    "Change font size…",
                    Action::Show(Screen::NumberingValue(super::NumberField::GestureFontSize(
                        super::PageJumpTarget::GestureSequence(gesture, index),
                    ))),
                )
                .detail(format!(
                    "Set font size to {}.{}",
                    tenths / 10,
                    tenths % 10
                )),
            );
        }
        if let Some((control, action_kind)) = binding.display_level_editor() {
            let title = match (control, action_kind) {
                (DisplayLevel::FrontLight, super::quick_display::DisplayLevelAction::Set) => {
                    "Change front light brightness…"
                }
                (DisplayLevel::FrontLight, super::quick_display::DisplayLevelAction::Adjust) => {
                    "Change brightness step…"
                }
                (DisplayLevel::Warmth, super::quick_display::DisplayLevelAction::Set) => {
                    "Change front light warmth…"
                }
                (DisplayLevel::Warmth, super::quick_display::DisplayLevelAction::Adjust) => {
                    "Change warmth step…"
                }
            };
            let current = self
                .display_level_argument_at_target(
                    super::PageJumpTarget::GestureSequence(gesture, index),
                    control,
                    action_kind,
                )
                .unwrap_or_default();
            items.push(
                Item::new(
                    title,
                    Action::Show(Screen::NumberingValue(
                        super::NumberField::GestureDisplayLevel(
                            super::PageJumpTarget::GestureSequence(gesture, index),
                            control,
                            action_kind,
                        ),
                    )),
                )
                .detail(
                    if action_kind == super::quick_display::DisplayLevelAction::Adjust {
                        format!("Current step: {current:+}")
                    } else {
                        format!("Current value: {current}")
                    },
                ),
            );
        }
        for (axis, value) in [
            (
                super::ZoomOverlapAxis::Horizontal,
                matches!(binding, Binding::SetZoomOverlapHorizontal(_)),
            ),
            (
                super::ZoomOverlapAxis::Vertical,
                matches!(binding, Binding::SetZoomOverlapVertical(_)),
            ),
        ] {
            if value {
                let percent = self
                    .zoom_overlap_at_target(
                        super::PageJumpTarget::GestureSequence(gesture, index),
                        axis,
                    )
                    .unwrap_or(40);
                let (title, axis_title) = match axis {
                    super::ZoomOverlapAxis::Horizontal => {
                        ("Change horizontal zoom overlap…", "horizontal")
                    }
                    super::ZoomOverlapAxis::Vertical => {
                        ("Change vertical zoom overlap…", "vertical")
                    }
                };
                items.push(
                    Item::new(
                        title,
                        Action::Show(Screen::NumberingValue(
                            super::NumberField::GestureZoomOverlap(
                                super::PageJumpTarget::GestureSequence(gesture, index),
                                axis,
                            ),
                        )),
                    )
                    .detail(format!("Set {axis_title} overlap to {percent}%")),
                );
            }
        }
        if len > 1 {
            items.push(Item::new(
                "Remove action",
                Action::RemoveGestureSequenceAction(gesture, index),
            ));
        }
        items
    }

    pub(super) fn sequence_mode_items(&self, gesture: Gesture) -> Vec<Item> {
        let selected = self.sequence_mode(gesture);
        [
            (
                multiswipes::RunMode::ExecuteAll,
                "Run all actions in order",
                "Every assigned action runs when the gesture is recognized",
            ),
            (
                multiswipes::RunMode::OneByOne,
                "Run one action per gesture",
                "Repeat the gesture to cycle through its actions",
            ),
            (
                multiswipes::RunMode::QuickMenu,
                "Ask with a QuickMenu",
                "Choose one action or run the full sequence",
            ),
        ]
        .into_iter()
        .map(|(mode, title, detail)| {
            let item =
                Item::new(title, Action::SetGestureSequenceMode(gesture, mode)).detail(detail);
            if mode == selected {
                item.detail("Selected")
            } else {
                item
            }
        })
        .collect()
    }

    pub(super) fn sequence_quick_menu_items(&self, gesture: Gesture) -> Vec<Item> {
        let position = self.sequence_quick_menu_position(gesture);
        vec![
            Item::new(
                format!("Position · {}", Self::quick_menu_position_label(position)),
                Action::Show(Screen::GestureSequenceQuickMenuPosition(gesture)),
            ),
            Item::new(
                if self.sequence_quick_menu_keep_open(gesture) {
                    "Keep open after choosing · On"
                } else {
                    "Keep open after choosing · Off"
                },
                Action::ToggleGestureSequenceQuickMenuKeepOpen(gesture),
            )
            .detail("Applies when an action keeps the current reading view open"),
        ]
    }

    pub(super) fn sequence_quick_menu_position_items(&self, gesture: Gesture) -> Vec<Item> {
        let selected = self.sequence_quick_menu_position(gesture);
        Self::quick_menu_positions()
            .into_iter()
            .map(|(position, label)| {
                let item = Item::new(
                    label,
                    Action::SetGestureSequenceQuickMenuPosition(gesture, position),
                );
                if position == selected {
                    item.detail("Selected")
                } else {
                    item
                }
            })
            .collect()
    }

    fn quick_menu_positions() -> [(multiswipes::QuickMenuPosition, &'static str); 10] {
        use multiswipes::QuickMenuPosition as Position;
        [
            (Position::Center, "Center"),
            (Position::Top, "Top"),
            (Position::Bottom, "Bottom"),
            (Position::Left, "Left"),
            (Position::Right, "Right"),
            (Position::TopLeft, "Top left"),
            (Position::TopRight, "Top right"),
            (Position::BottomLeft, "Bottom left"),
            (Position::BottomRight, "Bottom right"),
            (Position::Gesture, "Near gesture"),
        ]
    }

    fn quick_menu_position_label(position: multiswipes::QuickMenuPosition) -> &'static str {
        Self::quick_menu_positions()
            .into_iter()
            .find_map(|(candidate, label)| (candidate == position).then_some(label))
            .unwrap_or("Center")
    }

    pub(super) fn sequence_choices(
        &self,
        gesture: Gesture,
        index: Option<usize>,
        shortcuts: &book_shortcuts::State,
        footer_presets: &[FooterPreset],
        fonts: &[String],
        selected_font: Option<&str>,
        dictionary_presets: &super::dictionary_presets::Settings,
    ) -> Vec<Item> {
        let mut items = self.choices(
            gesture,
            shortcuts,
            footer_presets,
            fonts,
            selected_font,
            dictionary_presets,
        );
        let selected = index.and_then(|index| self.sequence_action(gesture, index));
        if let Some(selected) = selected {
            for item in &mut items {
                if matches!(&item.action, Action::BindGesture(_, binding) if *binding == selected) {
                    item.detail = Some("Selected".into());
                }
            }
        }
        items.retain(|item| {
            !matches!(
                &item.action,
                Action::ToggleGestureAlwaysActive(_)
                    | Action::Show(Screen::GestureSequence(_))
                    | Action::Show(Screen::NumberingValue(super::NumberField::GesturePageJump(
                        super::PageJumpTarget::Gesture(_)
                    )))
                    | Action::Show(Screen::NumberingValue(
                        super::NumberField::GestureLineSpacing(super::PageJumpTarget::Gesture(_))
                    ))
                    | Action::Show(Screen::NumberingValue(super::NumberField::GestureFontSize(
                        super::PageJumpTarget::Gesture(_)
                    )))
                    | Action::Show(Screen::NumberingValue(
                        super::NumberField::GestureDisplayLevel(
                            super::PageJumpTarget::Gesture(_),
                            _,
                            _,
                        ),
                    ))
                    | Action::Show(Screen::NumberingValue(
                        super::NumberField::GestureZoomOverlap(
                            super::PageJumpTarget::Gesture(_),
                            _,
                        )
                    ))
            )
        });
        for item in &mut items {
            if let Action::BindGesture(_, binding) = &item.action {
                let binding = *binding;
                if matches!(binding, Binding::Default | Binding::PassThrough) {
                    item.action = Action::Heading;
                } else {
                    item.action = index.map_or_else(
                        || Action::AddGestureSequenceAction(gesture, binding),
                        |index| Action::SetGestureSequenceAction(gesture, index, binding),
                    );
                }
            }
        }
        items.retain(|item| !matches!(&item.action, Action::Heading));
        items.push(Item::new(
            "Turn pages by…",
            index.map_or(Action::AddGestureSequenceJump(gesture), |index| {
                Action::SetGestureSequenceJump(gesture, index)
            }),
        ));
        let target = index.map_or(
            super::PageJumpTarget::GestureSequenceAdd(gesture),
            |index| super::PageJumpTarget::GestureSequence(gesture, index),
        );
        items.push(
            Item::new(
                if index.is_some() {
                    "Set line spacing…"
                } else {
                    "Add line spacing action…"
                },
                Action::Show(Screen::NumberingValue(
                    super::NumberField::GestureLineSpacing(target),
                )),
            )
            .detail(match selected {
                Some(Binding::SetLineSpacing(percent)) => format!("Current action: {percent}%"),
                _ => "Set an exact percentage from 50 to 200".into(),
            }),
        );
        let font_target = index.map_or(
            super::PageJumpTarget::GestureSequenceAdd(gesture),
            |index| super::PageJumpTarget::GestureSequence(gesture, index),
        );
        items.push(
            Item::new(
                if index.is_some() {
                    "Set font size…"
                } else {
                    "Add font size action…"
                },
                Action::Show(Screen::NumberingValue(super::NumberField::GestureFontSize(
                    font_target,
                ))),
            )
            .detail(match selected {
                Some(Binding::SetFontSize(tenths)) => {
                    format!("Current action: {}.{}", tenths / 10, tenths % 10)
                }
                _ => "Set an exact logical size from 12 to 255".into(),
            }),
        );
        items.extend(self.display_level_action_items(target));
        let zoom_target = index.map_or(
            super::PageJumpTarget::GestureSequenceAdd(gesture),
            |index| super::PageJumpTarget::GestureSequence(gesture, index),
        );
        for axis in [
            super::ZoomOverlapAxis::Horizontal,
            super::ZoomOverlapAxis::Vertical,
        ] {
            let (title, axis_title) = match axis {
                super::ZoomOverlapAxis::Horizontal => (
                    if index.is_some() {
                        "Set horizontal zoom overlap…"
                    } else {
                        "Add horizontal zoom overlap action…"
                    },
                    "horizontal",
                ),
                super::ZoomOverlapAxis::Vertical => (
                    if index.is_some() {
                        "Set vertical zoom overlap…"
                    } else {
                        "Add vertical zoom overlap action…"
                    },
                    "vertical",
                ),
            };
            let percent = selected
                .and_then(|binding| match (axis, binding) {
                    (
                        super::ZoomOverlapAxis::Horizontal,
                        Binding::SetZoomOverlapHorizontal(percent),
                    )
                    | (
                        super::ZoomOverlapAxis::Vertical,
                        Binding::SetZoomOverlapVertical(percent),
                    ) => Some(percent),
                    _ => None,
                })
                .unwrap_or(40);
            items.push(
                Item::new(
                    title,
                    Action::Show(Screen::NumberingValue(
                        super::NumberField::GestureZoomOverlap(zoom_target, axis),
                    )),
                )
                .detail(format!(
                    "Set any {axis_title} overlap from 0% to 84%; current {percent}%"
                )),
            );
        }
        items
    }

    pub fn choices(
        &self,
        gesture: Gesture,
        shortcuts: &book_shortcuts::State,
        footer_presets: &[FooterPreset],
        fonts: &[String],
        selected_font: Option<&str>,
        dictionary_presets: &super::dictionary_presets::Settings,
    ) -> Vec<Item> {
        let current = self.get(gesture);
        let mut items: Vec<_> = Binding::ALL
            .iter()
            .filter(|(binding, _)| *binding != Binding::PassThrough)
            .map(|&(b, title)| {
                let item = Item::new(title, Action::BindGesture(gesture, b));
                if b == current {
                    item.detail("Selected")
                } else {
                    item
                }
            })
            .collect();
        items.push(
            Item::new(
                "Action sequence…",
                Action::Show(Screen::GestureSequence(gesture)),
            )
            .detail(self.sequence(gesture).map_or_else(
                || "Add ordered actions".to_owned(),
                |actions| format!("{} actions · tap to edit", actions.len()),
            )),
        );
        items.extend(
            shortcuts.binding_items(current, |binding| Action::BindGesture(gesture, binding)),
        );
        items.push(
            Item::new(
                "Turn pages by…",
                Action::Show(Screen::NumberingValue(super::NumberField::GesturePageJump(
                    super::PageJumpTarget::Gesture(gesture),
                ))),
            )
            .detail(match self.relative_page_jump(gesture) {
                Some(pages) => format!("Turn pages by {pages:+}"),
                None => "Set a relative page count".into(),
            }),
        );
        items.push(
            Item::new(
                "Set line spacing…",
                Action::Show(Screen::NumberingValue(
                    super::NumberField::GestureLineSpacing(super::PageJumpTarget::Gesture(gesture)),
                )),
            )
            .detail(match current {
                Binding::SetLineSpacing(percent) => format!("Current action: {percent}%"),
                _ => "Set an exact percentage from 50 to 200".into(),
            }),
        );
        items.push(
            Item::new(
                "Set font size…",
                Action::Show(Screen::NumberingValue(super::NumberField::GestureFontSize(
                    super::PageJumpTarget::Gesture(gesture),
                ))),
            )
            .detail(match current {
                Binding::SetFontSize(tenths) => {
                    format!("Current action: {}.{}", tenths / 10, tenths % 10)
                }
                _ => "Set an exact logical size from 12 to 255".into(),
            }),
        );
        items.extend(self.display_level_action_items(super::PageJumpTarget::Gesture(gesture)));
        for axis in [
            super::ZoomOverlapAxis::Horizontal,
            super::ZoomOverlapAxis::Vertical,
        ] {
            let (title, axis_title) = match axis {
                super::ZoomOverlapAxis::Horizontal => {
                    ("Set horizontal zoom overlap…", "horizontal")
                }
                super::ZoomOverlapAxis::Vertical => ("Set vertical zoom overlap…", "vertical"),
            };
            let percent = self
                .zoom_overlap_at_target(super::PageJumpTarget::Gesture(gesture), axis)
                .unwrap_or(40);
            items.push(
                Item::new(
                    title,
                    Action::Show(Screen::NumberingValue(
                        super::NumberField::GestureZoomOverlap(
                            super::PageJumpTarget::Gesture(gesture),
                            axis,
                        ),
                    )),
                )
                .detail(format!(
                    "Set any {axis_title} overlap from 0% to 84%; current {percent}%"
                )),
            );
        }
        // Every style tweak can be bound, after the fixed actions and the book shortcuts.
        items.extend(crate::user_styles::PRESETS.iter().map(|preset| {
            let binding = Binding::StyleTweak(TweakId::new(preset));
            let item = Item::new(preset.title, Action::BindGesture(gesture, binding));
            if binding == current {
                item.detail("Selected")
            } else {
                item
            }
        }));
        items.extend(
            crate::reading_controls::SelectionLongPressAction::ALL
                .into_iter()
                .map(|action| {
                    let binding = Binding::SetHighlightAction(action);
                    let item = Item::new(
                        binding.label(shortcuts),
                        Action::BindGesture(gesture, binding),
                    );
                    if binding == current {
                        item.detail("Selected")
                    } else {
                        item
                    }
                }),
        );
        items.extend(crate::PageOverlapStyle::ALL.into_iter().map(|style| {
            let binding = Binding::SetPageOverlapStyle(style);
            let item = Item::new(
                binding.label(shortcuts),
                Action::BindGesture(gesture, binding),
            );
            if binding == current {
                item.detail("Selected")
            } else {
                item
            }
        }));
        multiswipes::append_font_bindings(
            &mut items,
            fonts,
            Some(current),
            selected_font,
            |binding| Action::BindGesture(gesture, binding),
        );
        multiswipes::append_typography_language_bindings(
            &mut items,
            Some(current),
            None,
            |binding| Action::BindGesture(gesture, binding),
        );
        items.extend(crate::user_styles::PRESETS.iter().map(|preset| {
            let binding = Binding::ToggleBookTweak(TweakId::new(preset));
            let title = format!("Toggle: {}", preset.title);
            let item = Item::new(title, Action::BindGesture(gesture, binding));
            if binding == current {
                item.detail("Selected")
            } else {
                item
            }
        }));
        items.extend(footer_presets.iter().map(|preset| {
            let binding = Binding::FooterPreset(preset.id);
            let item = Item::new(&preset.name, Action::BindGesture(gesture, binding));
            if binding == current {
                item.detail("Selected")
            } else {
                item
            }
        }));
        items.push(
            Item::new(
                "Always active while touch is locked",
                Action::ToggleGestureAlwaysActive(gesture),
            )
            .detail(if self.is_always_active(gesture) {
                "On"
            } else {
                "Off"
            }),
        );
        items.extend(dictionary_presets.names().filter_map(|name| {
            let id = super::dictionary_presets::dispatcher_binding_id(name);
            (dictionary_presets.binding_name(id) == Some(name)).then(|| {
                let binding = Binding::SetDictionaryPreset(id);
                let item = Item::new(
                    format!("Load dictionary preset: {name}"),
                    Action::BindGesture(gesture, binding),
                );
                if binding == current {
                    item.detail("Selected")
                } else {
                    item
                }
            })
        }));
        items
    }

    fn corner_holds_paused(&self, controls: &ReadingControls, now: Instant) -> bool {
        controls.ignore_corner_holds || self.corner_pause_until.is_some_and(|until| now < until)
    }

    fn pause_corner_holds(&mut self, controls: &ReadingControls, now: Instant) -> bool {
        if self.corner_holds_paused(controls, now) {
            return false;
        }
        self.corner_pause_until =
            Some(now + Duration::from_secs(u64::from(corner_pause_seconds(controls))));
        true
    }

    pub(super) fn consume_assigned_corner_hold(&mut self, input: Input) -> bool {
        if !self.claimed_corner_hold {
            return false;
        }
        match input {
            Input::HoldPan(..) => true,
            Input::HoldRelease { .. } => {
                self.claimed_corner_hold = false;
                true
            }
            Input::Sleep
            | Input::Wake
            | Input::HoldStart(..)
            | Input::Tap(..)
            | Input::LongTap(..) => {
                self.claimed_corner_hold = false;
                false
            }
            _ => false,
        }
    }

    pub(super) fn clear_assigned_corner_hold(&mut self) {
        self.claimed_corner_hold = false;
    }

    pub(super) fn reserves_swipe(
        &self,
        input: Input,
        start_x: f32,
        viewport: ReadingViewport,
    ) -> bool {
        Gesture::swipe(input, start_x, viewport).is_some_and(|gesture| {
            self.has_binding(gesture)
                || matches!(
                    gesture,
                    Gesture::LeftUp
                        | Gesture::LeftDown
                        | Gesture::RightUp
                        | Gesture::RightDown
                        | Gesture::ShortDiagonal
                )
        })
    }
}

impl Reader {
    fn dispatch_gesture_sequence(
        &mut self,
        gesture: Gesture,
        location: Option<(f32, f32)>,
    ) -> Option<Change> {
        let actions = self.gestures.sequence(gesture)?.to_vec();
        match self.gestures.sequence_mode(gesture) {
            multiswipes::RunMode::OneByOne => {
                let binding = self.gestures.next_sequence_action(gesture)?;
                self.dispatch_gesture_binding(binding, location)
            }
            multiswipes::RunMode::QuickMenu => {
                let viewport = self.reading_viewport();
                let (width, height) = viewport.dimensions();
                let center = (width as f32 / 2.0, height as f32 / 2.0);
                let anchor = location.unwrap_or(center);
                let entries = actions
                    .iter()
                    .map(|action| (action.binding, action.name.clone(), action.separator_after))
                    .collect::<Vec<_>>();
                self.multiswipe_menu = Some(multiswipes::QuickMenu::for_gesture(
                    format!("{} · choose an action", gesture.label()),
                    &entries,
                    location.unwrap_or(center),
                    anchor,
                    width as i32,
                    height as i32,
                    self.gestures.sequence_quick_menu_position(gesture),
                    self.gestures.sequence_quick_menu_keep_open(gesture),
                    self.dictionary_settings.presets.clone(),
                ));
                Some(Change::Partial)
            }
            multiswipes::RunMode::ExecuteAll => {
                let mut result = None;
                for action in actions {
                    if let Some(change) = self.dispatch_gesture_binding(action.binding, location) {
                        result =
                            Some(result.map_or(change, |previous| merge_changes(previous, change)));
                        if result == Some(Change::Exit) {
                            break;
                        }
                    }
                }
                result
            }
        }
    }

    fn dispatch_gesture_action(
        &mut self,
        gesture: Gesture,
        binding: Binding,
        location: Option<(f32, f32)>,
    ) -> Option<Change> {
        if self.gestures.sequence(gesture).is_some() {
            self.dispatch_gesture_sequence(gesture, location)
        } else {
            self.dispatch_gesture_binding(binding, location)
        }
    }

    pub(super) fn multi_touch_input(&mut self, input: MultiTouch) -> Change {
        if self.screen == Screen::BookMap && matches!(input, MultiTouch::TwoFingerSwipe { .. }) {
            self.show(if self.fixed.is_some() {
                Screen::Fixed
            } else {
                Screen::Book
            });
            return Change::Full;
        }
        let pending_change = self.gestures.pending_double_tap.take().and_then(|pending| {
            self.double_tap_context_matches(pending)
                .then(|| self.replay_double_tap(pending))
        });
        if let MultiTouch::TwoFingerTap {
            held_ms,
            fallback_x,
            fallback_y,
            ..
        } = input
        {
            let hold_interval = u32::from(self.controls.long_press_interval_ms());
            if held_ms < hold_interval
                && held_ms >= u32::from(self.controls.two_finger_tap_duration_ms())
            {
                let fallback = self.input(Input::Tap(fallback_x, fallback_y));
                return pending_change.map_or(fallback, |pending| merge_changes(pending, fallback));
            }
        }
        if !self.reading_overlays_clear()
            || self.selection.is_some()
            || self.pdf_selection.is_some()
        {
            return pending_change.unwrap_or(Change::None);
        }
        let viewport = self.reading_viewport();
        let (viewport_width, _) = viewport.dimensions();
        let two_finger_hold = matches!(
            input,
            MultiTouch::TwoFingerTap { x, y, held_ms, .. }
                if held_ms >= u32::from(self.controls.long_press_interval_ms())
                    && x.is_finite()
                    && y.is_finite()
                    && (0.0..viewport_width as f32).contains(&x)
                    && (0.0..viewport.page_height() as f32).contains(&y)
        );
        let gesture = if two_finger_hold {
            Some(Gesture::TwoFingerHold)
        } else {
            Gesture::multi_touch(input, viewport)
        };
        let Some(gesture) = gesture else {
            return pending_change.unwrap_or(Change::None);
        };
        if self.touch_locked && !self.gestures.is_always_active(gesture) {
            return pending_change.unwrap_or(Change::None);
        }
        self.gestures.multiswipes.clear_contact();
        self.finish_interrupted_scroll();
        self.auto_turn.activity(Instant::now());
        let binding = self.gestures.get(gesture);
        let sequence = self.gestures.sequence(gesture).is_some();
        let change = if sequence {
            self.dispatch_gesture_sequence(gesture, None)
                .unwrap_or(Change::None)
        } else if binding == Binding::Default {
            match gesture {
                Gesture::TwoFingerSwipeEast => self
                    .dispatch_gesture_binding(Binding::Contents, None)
                    .unwrap_or(Change::None),
                Gesture::TwoFingerSwipeWest => self
                    .dispatch_gesture_binding(Binding::Bookmarks, None)
                    .unwrap_or(Change::None),
                Gesture::TwoFingerSwipeNorth | Gesture::TwoFingerSwipeSouth => {
                    let MultiTouch::TwoFingerSwipe { dy, .. } = input else {
                        return pending_change.unwrap_or(Change::None);
                    };
                    #[cfg(all(target_os = "linux", target_arch = "arm"))]
                    {
                        self.quick_display.reload();
                    }
                    let level = DisplayLevel::FrontLight;
                    if self.quick_display.level(level).is_none() {
                        Change::None
                    } else {
                        self.auto_turn.activity(Instant::now());
                        match self
                            .quick_display
                            .swipe(level, -dy, self.controls.interface_language)
                        {
                            Ok(()) => Change::None,
                            Err(error) => self.report(error),
                        }
                    }
                }
                Gesture::Spread | Gesture::Pinch => {
                    let spreading = gesture == Gesture::Spread;
                    if self.controls.page_flipping && self.fixed.is_some() {
                        // KOReader's diagonal pinch sets zoom mode "page": fit the whole page
                        // on both axes (ReaderZooming:onPinch), not just a page-target zoom
                        // that keeps the previous width or height axis.
                        if matches!(
                            input,
                            MultiTouch::DirectionalPinch {
                                direction: MultiTouchDirection::Diagonal,
                                ..
                            }
                        ) {
                            return self
                                .activate(Action::FitPage(false))
                                .map(|()| self.applied_change())
                                .unwrap_or_else(|error| self.report(error));
                        }
                        let binding = match (input, spreading) {
                            (
                                MultiTouch::DirectionalSpread {
                                    direction: MultiTouchDirection::Horizontal,
                                    ..
                                },
                                true,
                            ) => Binding::FitContentWidth,
                            (
                                MultiTouch::DirectionalSpread {
                                    direction: MultiTouchDirection::Vertical,
                                    ..
                                },
                                true,
                            ) => Binding::FitContentHeight,
                            (
                                MultiTouch::DirectionalSpread {
                                    direction: MultiTouchDirection::Diagonal,
                                    ..
                                },
                                true,
                            ) => Binding::FitContentFull,
                            (
                                MultiTouch::DirectionalPinch {
                                    direction: MultiTouchDirection::Horizontal,
                                    ..
                                },
                                false,
                            ) => Binding::FitPageWidth,
                            (
                                MultiTouch::DirectionalPinch {
                                    direction: MultiTouchDirection::Vertical,
                                    ..
                                },
                                false,
                            ) => Binding::FitPageHeight,
                            (MultiTouch::Spread, true) => Binding::ZoomToContent,
                            (MultiTouch::Pinch, false) => Binding::ZoomToPage,
                            _ => return pending_change.unwrap_or(Change::None),
                        };
                        self.dispatch_gesture_binding(binding, None)
                            .unwrap_or(Change::None)
                    } else {
                        let delta = font_gesture_delta(input, self.reading_viewport());
                        let direction = if spreading { 1 } else { -1 };
                        self.adjust_font_for_multitouch(direction * i16::from(delta))
                    }
                }
                _ => Change::None,
            }
        } else {
            let location = match input {
                MultiTouch::TwoFingerTap { x, y, .. } => Some((x, y)),
                MultiTouch::TwoFingerSwipe {
                    start_x, start_y, ..
                } => Some((start_x, start_y)),
                _ => None,
            };
            self.dispatch_gesture_binding(binding, location)
                .unwrap_or(Change::None)
        };
        pending_change.map_or(change, |pending| merge_changes(pending, change))
    }

    #[cfg(feature = "multi-touch")]
    pub(super) fn multi_touch_hold_input(&mut self, hold: primitive_app::MultiTouchHold) -> Change {
        use primitive_app::MultiTouchHoldPhase;

        match hold.phase {
            MultiTouchHoldPhase::Start => {
                let held_ms = hold.elapsed.as_millis().min(u128::from(u32::MAX)) as u32;
                self.multi_touch_input(MultiTouch::TwoFingerTap {
                    x: hold.end.0,
                    y: hold.end.1,
                    held_ms,
                    fallback_x: hold.end.0,
                    fallback_y: hold.end.1,
                })
            }
            MultiTouchHoldPhase::Pan | MultiTouchHoldPhase::Release
                if !self.reading_overlays_clear()
                    || self.selection.is_some()
                    || self.pdf_selection.is_some() =>
            {
                self.cancel_active_touch()
            }
            MultiTouchHoldPhase::Pan | MultiTouchHoldPhase::Release => Change::None,
            MultiTouchHoldPhase::Cancel => self.cancel_active_touch(),
        }
    }

    pub(super) fn double_tap_input(&mut self, input: Input) -> Option<Change> {
        let tap_interval_ms = self.tap_interval_for_input(input);
        if self
            .gestures
            .suppress_bounced_tap(input, tap_interval_ms, Instant::now())
        {
            return Some(Change::None);
        }
        if matches!(input, Input::Sleep | Input::Wake) {
            self.gestures.pending_double_tap = None;
            return None;
        }

        let now = Instant::now();
        let current_tap = match input {
            Input::Tap(x, y) if self.double_tap_eligible(x, y) => Some((x, y)),
            _ => None,
        };

        if let Some(pending) = self.gestures.pending_double_tap.take() {
            if !self.double_tap_context_matches(pending) {
                if let Some((x, y)) = current_tap {
                    self.gestures.pending_double_tap = Some(self.pending_double_tap(x, y, now));
                    return Some(Change::None);
                }
                return None;
            }
            if let Some((x, y)) = current_tap
                && within_double_tap_window((pending.x, pending.y), pending.deadline, (x, y), now)
            {
                return Some(self.dispatch_double_tap(x, y));
            }

            let previous = self.replay_double_tap(pending);
            if let Some((x, y)) = current_tap
                && self.double_tap_eligible(x, y)
            {
                self.gestures.pending_double_tap = Some(self.pending_double_tap(x, y, now));
                return Some(previous);
            }

            self.gestures.replaying_double_tap = true;
            let current = self.input(input);
            self.gestures.replaying_double_tap = false;
            return Some(merge_changes(previous, current));
        }

        let (x, y) = current_tap?;
        self.gestures.pending_double_tap = Some(self.pending_double_tap(x, y, now));
        Some(Change::None)
    }

    fn tap_interval_for_input(&self, input: Input) -> u16 {
        match input {
            Input::Tap(x, y) if self.tap_hits_active_keyboard(x, y) => {
                self.controls.keyboard_tap_interval_ms()
            }
            _ => self.controls.tap_interval_ms(),
        }
    }

    pub(super) fn double_tap_deadline(&self) -> Option<Instant> {
        self.gestures
            .pending_double_tap
            .map(|pending| pending.deadline)
    }

    pub(super) fn finish_double_tap(&mut self, now: Instant) -> Option<Change> {
        let pending = self
            .gestures
            .pending_double_tap
            .filter(|pending| pending.deadline <= now)?;
        self.gestures.pending_double_tap = None;
        Some(
            if self.double_tap_context_matches(pending)
                && self.double_tap_eligible(pending.x, pending.y)
            {
                self.replay_double_tap(pending)
            } else {
                Change::None
            },
        )
    }

    fn pending_double_tap(&self, x: f32, y: f32, now: Instant) -> PendingDoubleTap {
        PendingDoubleTap {
            x,
            y,
            deadline: now
                + Duration::from_millis(u64::from(self.controls.double_tap_interval_ms())),
            screen: self.screen,
            book_id: self.open_book_id(),
            page: self
                .active
                .as_ref()
                .map(|book| book.reading.page)
                .or_else(|| self.fixed.as_ref().map(|book| book.reading.page())),
        }
    }

    fn double_tap_context_matches(&self, pending: PendingDoubleTap) -> bool {
        self.screen == pending.screen
            && self.open_book_id() == pending.book_id
            && self
                .active
                .as_ref()
                .map(|book| book.reading.page)
                .or_else(|| self.fixed.as_ref().map(|book| book.reading.page()))
                == pending.page
    }

    fn double_tap_eligible(&self, x: f32, y: f32) -> bool {
        if !self.reading_overlays_clear()
            || self.selection.is_some()
            || self.pdf_selection.is_some()
            || !x.is_finite()
            || !y.is_finite()
            || self.saved_mark_at(x, y)
        {
            return false;
        }
        let viewport = self.reading_viewport();
        let (width, _) = viewport.dimensions();
        if !(0.0..width as f32).contains(&x) || !(0.0..viewport.page_height() as f32).contains(&y) {
            return false;
        }
        let gesture = self.double_tap_gesture(x, y);
        let legacy = if x < width as f32 / 2.0 {
            Gesture::DoubleTapLeft
        } else {
            Gesture::DoubleTapRight
        };
        if self.touch_locked {
            let active_gesture = if self.gestures.has_binding(gesture) {
                gesture
            } else {
                legacy
            };
            return self.gestures.has_binding(active_gesture)
                && self.gestures.is_always_active(active_gesture);
        }
        // A double-tap candidate holds every single tap until its window closes, so only
        // wait when a double tap can do something. KOReader disables double taps unless the
        // reader enables them (`nilOrTrue("disable_double_tap")`, readerui.lua), and turns
        // them on by itself only in Page flipping mode (readerpaging.lua). Fixed pages
        // therefore wait only while page flipping; an unassigned double tap there zooms.
        self.controls.double_tap_page_jump
            || (self.fixed.is_some() && self.page_flipping_active())
            || self.gestures.has_binding(gesture)
            || self.gestures.has_binding(legacy)
    }

    fn replay_double_tap(&mut self, pending: PendingDoubleTap) -> Change {
        self.gestures.replaying_double_tap = true;
        let change = self.input(Input::Tap(pending.x, pending.y));
        self.gestures.replaying_double_tap = false;
        change
    }

    fn dispatch_double_tap(&mut self, x: f32, y: f32) -> Change {
        let left = x < self.reading_viewport().dimensions().0 as f32 / 2.0;
        let gesture = self.double_tap_gesture(x, y);
        let legacy = if left {
            Gesture::DoubleTapLeft
        } else {
            Gesture::DoubleTapRight
        };
        let active_gesture = if self.gestures.has_binding(gesture) {
            gesture
        } else {
            legacy
        };
        if !self.gestures.has_binding(active_gesture) {
            if self.fixed.is_some()
                && (self.controls.page_flipping || !self.controls.double_tap_page_jump)
            {
                return self
                    .dispatch_gesture_binding(Binding::RegionalZoom, Some((x, y)))
                    .unwrap_or(Change::None);
            }
            return self.change_page_by_relative(if left { -10 } else { 10 });
        }
        self.dispatch_gesture_action(
            active_gesture,
            self.gestures.get(active_gesture),
            Some((x, y)),
        )
        .unwrap_or(Change::None)
    }

    fn double_tap_gesture(&self, x: f32, y: f32) -> Gesture {
        let (width, _) = self.reading_viewport().dimensions();
        let top = y < self.reading_viewport().page_height() as f32 / 2.0;
        match (top, x < width as f32 / 2.0) {
            (true, true) => Gesture::DoubleTapTopLeft,
            (true, false) => Gesture::DoubleTapTopRight,
            (false, true) => Gesture::DoubleTapBottomLeft,
            (false, false) => Gesture::DoubleTapBottomRight,
        }
    }

    pub(super) fn reading_gesture_items(&self) -> Vec<Item> {
        let multiswipes_enabled = self.gestures.multiswipes.enabled();
        let toggle = Action::Multiswipe(multiswipes::Command::Toggle);
        let submenu = |screen| {
            if multiswipes_enabled {
                Action::Show(screen)
            } else {
                Action::Heading
            }
        };
        let mut items = vec![
            Item::new(
                "Tap interval",
                Action::Show(Screen::NumberingValue(super::NumberField::TapInterval)),
            )
            .detail(format!("{} ms", self.controls.tap_interval_ms())),
            Item::new(
                "Keyboard tap interval",
                Action::Show(Screen::NumberingValue(
                    super::NumberField::KeyboardTapInterval,
                )),
            )
            .detail(format!("{} ms", self.controls.keyboard_tap_interval_ms())),
            Item::new(
                "Text selection refresh rate",
                Action::Show(Screen::NumberingValue(
                    super::NumberField::SelectionRefreshRate,
                )),
            )
            .detail(format!("{} Hz", self.controls.selection_refresh_rate_hz())),
            Item::new(
                "Double tap page jump",
                Action::SetReadingControls(ReadingControls {
                    double_tap_page_jump: !self.controls.double_tap_page_jump,
                    ..self.controls
                }),
            )
            .detail(if self.controls.double_tap_page_jump {
                "On"
            } else {
                "Off"
            }),
            Item::new(
                "Double-tap interval",
                Action::Show(Screen::NumberingValue(
                    super::NumberField::DoubleTapInterval,
                )),
            )
            .detail(format!("{} ms", self.controls.double_tap_interval_ms())),
            Item::new(
                "Two-finger tap duration",
                Action::Show(Screen::NumberingValue(
                    super::NumberField::TwoFingerTapDuration,
                )),
            )
            .detail(format!("{} ms", self.controls.two_finger_tap_duration_ms())),
            Item::new(
                "Swipe interval",
                Action::Show(Screen::NumberingValue(super::NumberField::SwipeInterval)),
            )
            .detail(format!("{} ms", self.controls.swipe_interval_ms())),
            Item::new("Page flipping", Action::TogglePageFlipping).detail(
                if self.controls.page_flipping {
                    "On · swipe horizontally to preview pages"
                } else {
                    "Off"
                },
            ),
            Item::new("Multiswipes", toggle).detail("Draw a shape with one finger"),
            Item::new("Preset multiswipes", submenu(Screen::Multiswipes)),
            Item::new("Custom multiswipes", submenu(Screen::CustomMultiswipes)),
            Item::new("Gesture overview", Action::Show(Screen::GestureOverview)),
        ];
        items.extend(
            self.gestures
                .gestures(&self.book_shortcuts, &self.dictionary_settings.presets),
        );
        items.extend([
            Item::new(
                "Ignore long-press on corners",
                Action::SetReadingControls(ReadingControls {
                    ignore_corner_holds: !self.controls.ignore_corner_holds,
                    ..self.controls
                }),
            ),
            Item::new(
                "Corner hold pause",
                Action::Show(Screen::NumberingValue(super::NumberField::CornerHoldPause)),
            )
            .detail(format!("{} seconds", corner_pause_seconds(&self.controls))),
            self.scroll_settings_item(),
        ]);
        items
    }

    pub(super) fn return_to_gesture_list(&mut self, gesture: Gesture) {
        self.show(Screen::Gestures);
        if let Some(index) = self.reading_gesture_items().iter().position(
            |item| matches!(item.action, Action::Show(Screen::GestureBinding(item_gesture)) if item_gesture == gesture),
        ) {
            self.list_page = index / self.list_geometry().rows;
        }
    }

    pub(super) fn start_assigned_corner_hold(&mut self, x: f32, y: f32) -> Option<Change> {
        let change = self.assigned_gesture(Input::LongTap(x, y), None)?;
        self.touch_hold = None;
        self.gestures.claimed_corner_hold = true;
        Some(change)
    }

    pub(super) fn unassigned_hold_release(&mut self, x: f32, y: f32) -> Change {
        // A physical hold was already routed at its contact origin. In
        // particular, an expired timed pause must not claim its release.
        self.gestures.replaying_hold_release = true;
        let change = self.input(Input::LongTap(x, y));
        self.gestures.replaying_hold_release = false;
        change
    }

    pub(super) fn assigned_gesture(
        &mut self,
        input: Input,
        swipe_x: Option<f32>,
    ) -> Option<Change> {
        if !matches!(self.screen, Screen::Book | Screen::Fixed | Screen::Library)
            || self.selection.is_some()
            || self.pdf_selection.is_some()
        {
            return None;
        }
        if matches!(input, Input::LongTap(..))
            && (self.gestures.replaying_hold_release
                || self
                    .gestures
                    .corner_holds_paused(&self.controls, Instant::now())
                || (self.screen != Screen::Library && !self.touch_selection_enabled()))
        {
            return None;
        }
        if self.screen == Screen::Library
            && matches!(input, Input::Tap(x, y) | Input::LongTap(x, y) if self.navigation_layout().back().contains(x, y))
        {
            return None;
        }
        let viewport = self.reading_viewport();
        let gesture = match swipe_x {
            Some(x) => Gesture::swipe(input, x, viewport)?,
            None => Gesture::touch(input, viewport)?,
        };
        if self.touch_locked && !self.gestures.is_always_active(gesture) {
            return None;
        }
        let binding = self.gestures.get(gesture);
        let has_sequence = self.gestures.sequence(gesture).is_some();
        let binding = match (has_sequence, binding, gesture) {
            (false, Binding::Default, Gesture::TapTopLeft) => Binding::TogglePageFlipping,
            (false, Binding::Default, Gesture::TapTopRight) => Binding::Bookmark,
            (false, Binding::Default, Gesture::TapBottomLeft) => Binding::ToggleFrontLight,
            (_, binding, _) => binding,
        };
        let library_actions_allowed = self.gestures.sequence(gesture).map_or_else(
            || {
                matches!(
                    binding,
                    Binding::NavigationBack | Binding::BookShortcut(_) | Binding::StyleTweak(_)
                )
            },
            |actions| {
                actions.iter().all(|action| {
                    matches!(
                        action.binding,
                        Binding::NavigationBack | Binding::BookShortcut(_) | Binding::StyleTweak(_)
                    )
                })
            },
        );
        if self.screen == Screen::Library && !library_actions_allowed {
            return None;
        }
        if !has_sequence && let (Binding::Default, Input::Swipe { dy, .. }) = (binding, input) {
            let level = match gesture {
                Gesture::LeftUp | Gesture::LeftDown => Some(DisplayLevel::FrontLight),
                Gesture::RightUp | Gesture::RightDown => Some(DisplayLevel::Warmth),
                _ => None,
            };
            if let Some(level) = level {
                #[cfg(all(target_os = "linux", target_arch = "arm"))]
                {
                    self.quick_display.reload();
                }
                self.quick_display.level(level)?;
                self.auto_turn.activity(Instant::now());
                return Some(
                    match self
                        .quick_display
                        .swipe(level, -dy, self.controls.interface_language)
                    {
                        Ok(()) => Change::None,
                        Err(error) => self.report(error),
                    },
                );
            }
        }
        if binding == Binding::Default && !has_sequence {
            if gesture == Gesture::ShortDiagonal {
                self.auto_turn.activity(Instant::now());
                self.pages_since_refresh = 0;
                return Some(Change::Full);
            }
            return None;
        }
        let location = match input {
            Input::Tap(x, y) | Input::LongTap(x, y) => Some((x, y)),
            Input::Swipe { start_y, .. } => swipe_x.map(|x| (x, start_y)),
            _ => None,
        };
        self.dispatch_gesture_action(gesture, binding, location)
    }

    pub(super) fn dispatch_gesture_binding(
        &mut self,
        binding: Binding,
        location: Option<(f32, f32)>,
    ) -> Option<Change> {
        self.auto_turn.activity(Instant::now());
        let fixed = self.fixed.is_some();
        let supports_pdf_djvu_scan_controls = self.fixed.as_ref().is_some_and(|fixed| {
            matches!(
                fixed.reading.profile_provider(),
                Some(
                    crate::reading_profiles::FixedProvider::Pdf
                        | crate::reading_profiles::FixedProvider::Djvu
                )
            )
        });
        if binding == Binding::RegionalZoom {
            let (x, y) = location?;
            let Some(fixed) = self.fixed.as_mut() else {
                return Some(self.unavailable_reading_action());
            };
            let result = fixed.reading.toggle_regional_zoom(x, y);
            return Some(match result {
                Ok(true) => {
                    self.record_position();
                    self.applied_change()
                }
                Ok(false) => Change::None,
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetForceOcr(enabled) = binding {
            if !supports_pdf_djvu_scan_controls {
                return Some(self.unavailable_reading_action());
            }
            return Some(match self.activate(Action::ForceOcr(enabled)) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        binding.label(&self.book_shortcuts),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetScanStraighten(limit) = binding {
            if !binding.valid_argument() {
                return Some(self.report("Choose a supported scan auto-straightening preset"));
            }
            if !supports_pdf_djvu_scan_controls {
                return Some(self.unavailable_reading_action());
            }
            return Some(match self.activate(Action::StraightenScan(limit)) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        binding.label(&self.book_shortcuts),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetWordSpacing(value) = binding {
            if !value.valid() {
                return Some(self.report("Word spacing percentages are out of range"));
            }
            if fixed
                || self
                    .active
                    .as_ref()
                    .is_none_or(|active| active.reading.probe.is_vertical())
            {
                return Some(self.unavailable_reading_action());
            }
            let Some(owner) = self.active.as_ref().map(|active| active.id) else {
                return Some(self.unavailable_reading_action());
            };
            return Some(match self.apply_word_spacing_direct(owner, value) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        format!("Word spacing · {}% / {}%", value.scaling, value.minimum),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetWordExpansion(value) = binding {
            if value > 20 {
                return Some(self.report("Enter word expansion from 0% to 20%"));
            }
            if self.fixed.is_some()
                || self
                    .active
                    .as_ref()
                    .is_none_or(|active| active.reading.probe.is_vertical())
            {
                return Some(self.unavailable_reading_action());
            }
            let mut preferences = match self.current_text_preferences() {
                Ok(preferences) => preferences,
                Err(error) => return Some(self.report(error)),
            };
            preferences.word_expansion = Some(value);
            return Some(match self.apply_text_profile(preferences) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        format!("Word expansion · {value}%"),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetFontWeight(half_steps) = binding {
            if !binding.valid_argument() {
                return Some(self.report("That font-weight preset is unavailable"));
            }
            if fixed
                || self
                    .active
                    .as_ref()
                    .is_none_or(|active| active.reading.probe.is_vertical())
            {
                return Some(self.unavailable_reading_action());
            }
            let mut preferences = match self.current_text_preferences() {
                Ok(preferences) => preferences,
                Err(error) => return Some(self.report(error)),
            };
            let weight = f32::from(half_steps) / 2.0;
            preferences.font_weight_delta = Some(weight);
            preferences.bold_text = false;
            return Some(match self.apply_text_profile(preferences) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        format!("Font weight · {weight:+}"),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetFontContrast(index) = binding {
            if !binding.valid_argument() {
                return Some(self.report("That font-contrast preset is unavailable"));
            }
            if fixed
                || self
                    .active
                    .as_ref()
                    .is_none_or(|active| active.reading.probe.is_vertical())
            {
                return Some(self.unavailable_reading_action());
            }
            let mut preferences = match self.current_text_preferences() {
                Ok(preferences) => preferences,
                Err(error) => return Some(self.report(error)),
            };
            preferences.font_gamma_index = Some(index);
            preferences.text_contrast = false;
            return Some(match self.apply_text_profile(preferences) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        format!("Font contrast · {}", crate::font_render::gamma_label(index)),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetFontHinting(mode) = binding {
            if fixed
                || self
                    .active
                    .as_ref()
                    .is_none_or(|active| active.reading.probe.is_vertical())
            {
                return Some(self.unavailable_reading_action());
            }
            let mut preferences = match self.current_text_preferences() {
                Ok(preferences) => preferences,
                Err(error) => return Some(self.report(error)),
            };
            preferences.font_hinting = mode;
            return Some(match self.apply_text_profile(preferences) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        format!("Font hinting · {mode:?}"),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetFontKerning(mode) = binding {
            if fixed
                || self
                    .active
                    .as_ref()
                    .is_none_or(|active| active.reading.probe.is_vertical())
            {
                return Some(self.unavailable_reading_action());
            }
            let mut preferences = match self.current_text_preferences() {
                Ok(preferences) => preferences,
                Err(error) => return Some(self.report(error)),
            };
            preferences.font_kerning = Some(mode != crate::FontKerningMode::Off);
            preferences.font_kerning_mode = Some(mode);
            return Some(match self.apply_text_profile(preferences) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        format!("Font kerning · {mode:?}"),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetReadingFont(id) = binding {
            if fixed {
                return Some(self.unavailable_reading_action());
            }
            let fonts = match crate::reading_fonts::available(&self.fonts_directory) {
                Ok(fonts) => fonts,
                Err(error) => return Some(self.report(error)),
            };
            let mut matching_fonts = fonts
                .into_iter()
                .filter(|font| crate::reading_fonts::dispatcher_binding_id(font) == id);
            let Some(font) = matching_fonts.next() else {
                return Some(Change::None);
            };
            if matching_fonts.next().is_some() {
                return Some(Change::None);
            }
            return Some(match self.activate(Action::SetFont(Some(font))) {
                Ok(()) => self.applied_change(),
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetTypographyLanguage(id) = binding {
            if fixed || self.active.is_none() {
                return Some(self.unavailable_reading_action());
            }
            let Some(entry) = crate::typography_language::binding_entry(id) else {
                return Some(Change::None);
            };
            return Some(match self.set_book_typography_language(entry.tag) {
                Ok(()) => self.applied_change(),
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetLineSpacing(percent) = binding {
            if !crate::valid_line_spacing_percent(percent) {
                return Some(self.report("Enter line spacing from 50% to 200%"));
            }
            let Some(owner) = self.active.as_ref().map(|active| active.id) else {
                return Some(self.unavailable_reading_action());
            };
            return Some(match self.apply_line_spacing(owner, percent) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::More,
                        format!("Line spacing · {percent}%"),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetFontSize(tenths) = binding {
            if !(120..=2_550).contains(&tenths) {
                return Some(self.report("Enter a font size from 12 to 255"));
            }
            if fixed {
                return Some(self.unavailable_reading_action());
            }
            let Some(owner) = self.active.as_ref().map(|active| active.id) else {
                return Some(self.unavailable_reading_action());
            };
            let size = f64::from(tenths) / 10.0;
            return Some(match self.apply_logical_font(owner, size) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        format!("Font size · {size:.1}"),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetZoomOverlapHorizontal(overlap)
        | Binding::SetZoomOverlapVertical(overlap) = binding
        {
            if !binding.valid_argument() {
                return Some(self.report("Choose a supported zoom overlap preset"));
            }
            if self.fixed.is_none() {
                return Some(self.unavailable_reading_action());
            }
            let horizontal = matches!(binding, Binding::SetZoomOverlapHorizontal(_));
            return Some(
                match self.set_fixed_auto_turn_overlap(horizontal, overlap) {
                    Ok(()) => {
                        self.notify_reading(
                            super::reading_notifications::Source::Dispatcher,
                            binding.label(&self.book_shortcuts),
                        );
                        self.applied_change()
                    }
                    Err(error) => self.report(error),
                },
            );
        }
        if let Binding::SetPageOverlapStyle(style) = binding {
            let fixed_preferences = self.fixed.as_ref().map(|fixed| {
                (
                    fixed.reading.allows_page_overlap(),
                    fixed.reading.preferences(),
                )
            });
            let action = match fixed_preferences {
                Some((false, _)) => return Some(self.unavailable_reading_action()),
                Some((true, preferences)) => {
                    Action::SetFixedPageOverlap(preferences.page_overlap_enabled, style)
                }
                None => {
                    let Some(active) = self.active.as_ref() else {
                        return Some(self.unavailable_reading_action());
                    };
                    Action::Text(crate::Settings {
                        page_overlap_style: style,
                        ..active.reading.config.settings
                    })
                }
            };
            return Some(match self.activate(action) {
                Ok(()) => self.applied_change(),
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetVisiblePages(pages) = binding {
            if !binding.valid_argument() {
                return Some(self.report("Choose one page or two columns"));
            }
            if self.fixed.is_some() || self.active.is_none() {
                return Some(self.unavailable_reading_action());
            }
            return Some(match self.activate(Action::FacingPages(pages == 2)) {
                Ok(_) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        if pages == 2 {
                            "Two columns"
                        } else {
                            "One page"
                        },
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if binding.is_margin_action() {
            if !binding.valid_argument() {
                return Some(self.report("Choose a supported KOReader margin preset"));
            }
            if fixed {
                return Some(self.unavailable_reading_action());
            }
            let Some(settings) = self
                .active
                .as_ref()
                .and_then(|active| binding.apply_margin_action(active.reading.config.settings))
            else {
                return Some(self.unavailable_reading_action());
            };
            return Some(match self.activate(Action::Text(settings)) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        binding.label(&self.book_shortcuts),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetPublisherStyles(enabled) | Binding::SetEmbeddedFonts(enabled) = binding {
            if fixed {
                return Some(self.unavailable_reading_action());
            }
            if matches!(binding, Binding::SetEmbeddedFonts(true)) {
                self.prepare_embedded_font_inventory();
            }
            let Some(active) = self.active.as_ref() else {
                return Some(self.unavailable_reading_action());
            };
            let settings = active.reading.config.settings;
            if matches!(binding, Binding::SetEmbeddedFonts(true))
                && (!settings.publisher_styles
                    || !active.has_embedded_fonts(Some(
                        crate::book_style::MediaContext::from_settings(settings),
                    )))
            {
                return Some(self.unavailable_reading_action());
            }
            let settings = match binding {
                Binding::SetPublisherStyles(_) => crate::Settings {
                    publisher_styles: enabled,
                    ..settings
                },
                Binding::SetEmbeddedFonts(_) => crate::Settings {
                    embedded_fonts: enabled,
                    ..settings
                },
                _ => unreachable!(),
            };
            return Some(match self.activate(Action::Text(settings)) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        binding.label(&self.book_shortcuts),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetRenderDpi(dpi) = binding {
            if !binding.valid_argument() {
                return Some(self.report("Choose a supported content DPI preset"));
            }
            if fixed {
                return Some(self.unavailable_reading_action());
            }
            let Some(active) = self.active.as_ref() else {
                return Some(self.unavailable_reading_action());
            };
            return Some(
                match self.activate(Action::Text(crate::Settings {
                    render_dpi: dpi,
                    ..active.reading.config.settings
                })) {
                    Ok(()) => {
                        self.notify_reading(
                            super::reading_notifications::Source::Dispatcher,
                            binding.label(&self.book_shortcuts),
                        );
                        self.applied_change()
                    }
                    Err(error) => self.report(error),
                },
            );
        }
        if let Binding::SetPublisherRenderMode(mode) = binding {
            if !binding.valid_argument() {
                return Some(self.report("Choose a supported publisher render mode"));
            }
            return Some(match self.set_book_publisher_render_mode(mode) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        binding.label(&self.book_shortcuts),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetPageScroll(scroll) = binding {
            let Some(active) = self.active.as_ref() else {
                return Some(self.unavailable_reading_action());
            };
            if active.reading.probe.is_vertical() {
                return Some(self.unavailable_reading_action());
            }
            return Some(match self.activate(Action::ReadingMode(scroll)) {
                Ok(()) => {
                    self.notify_view_mode();
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetTopStatusHeader(enabled) = binding {
            if self.active.is_none() {
                return Some(self.unavailable_reading_action());
            }
            return Some(match self.activate(Action::TopStatusHeader(enabled)) {
                Ok(()) => self.applied_change(),
                Err(error) => self.report(error),
            });
        }
        if let Binding::SetSmoothImages(value) | Binding::SetNightImagesInverted(value) = binding {
            if fixed {
                return Some(self.unavailable_reading_action());
            }
            let Some(active) = self.active.as_ref() else {
                return Some(self.unavailable_reading_action());
            };
            let settings = match binding {
                Binding::SetSmoothImages(_) => crate::Settings {
                    smooth_images: value,
                    ..active.reading.config.settings
                },
                Binding::SetNightImagesInverted(_) => crate::Settings {
                    invert_night_images: value,
                    ..active.reading.config.settings
                },
                _ => unreachable!(),
            };
            return Some(match self.activate(Action::Text(settings)) {
                Ok(()) => {
                    self.notify_reading(
                        super::reading_notifications::Source::Dispatcher,
                        binding.label(&self.book_shortcuts),
                    );
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        match binding {
            Binding::LastSearchResults => {
                return Some(match self.show_last_search_results() {
                    Ok(()) => Change::Partial,
                    Err(error) => self.report(error),
                });
            }
            Binding::GoToSearchStartPage => {
                return Some(match self.go_to_search_origin() {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            _ => {}
        }
        match binding {
            Binding::ApplyProfile(id) => {
                let Some(index) = self
                    .profiles
                    .iter()
                    .position(|profile| crate::reading_profiles::binding_id(profile.name()) == id)
                else {
                    return Some(self.report("That profile is no longer saved"));
                };
                let return_screen = self.screen;
                return Some(match self.activate(Action::ApplyProfile(index)) {
                    Ok(()) => {
                        if self.screen != return_screen {
                            self.show(return_screen);
                        }
                        self.applied_change()
                    }
                    Err(error) => self.report(error),
                });
            }
            Binding::FooterPreset(id) => {
                let Some(index) = self
                    .footer_presets
                    .iter()
                    .position(|preset| preset.id == id)
                else {
                    return Some(Change::None);
                };
                let return_screen = self.screen;
                return Some(match self.activate(Action::ApplyFooterPreset(index)) {
                    Ok(()) => {
                        self.show(return_screen);
                        self.applied_change()
                    }
                    Err(error) => self.report(error),
                });
            }
            Binding::ShowReadAlarm => {
                self.open_read_alarm_picker();
                return Some(Change::Partial);
            }
            Binding::ShowReadTimer => {
                self.open_read_timer_interval();
                return Some(Change::Partial);
            }
            Binding::StartReadTimer => return Some(self.start_read_timer(false)),
            Binding::StartReadTimerIfIdle => return Some(self.start_read_timer(true)),
            Binding::StopReadTimer => {
                let change = self.read_alarm.stop();
                if change != Change::None {
                    self.notice = Some("Read timer stopped".into());
                }
                return Some(change);
            }
            Binding::PreviousPageLink => return Some(self.select_page_link(false)),
            Binding::NextPageLink => return Some(self.select_page_link(true)),
            Binding::FollowPageLink => return Some(self.follow_selected_page_link()),
            Binding::ClearLocationHistory => {
                self.clear_location_history();
                self.notice = Some("Location history cleared".into());
                return Some(Change::Partial);
            }
            Binding::ToggleStyleTweaks => {
                if self.fixed.is_some() || self.active.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                return Some(match self.toggle_book_style_tweaks() {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Binding::ToggleBookmarkFlipping => {
                return Some(match self.toggle_bookmark_flipping() {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Binding::ToggleBookTweak(id) => {
                if self.fixed.is_some() || self.active.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                return Some(match self.toggle_book_style_tweak(id.id()) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Binding::AddLocationToHistory => {
                let Some(location) = self.current_history_location() else {
                    return Some(Change::None);
                };
                Self::remember_location(&mut self.back, location);
                self.notice = Some("Location added to history".into());
                return Some(Change::Partial);
            }
            Binding::ToggleReadingOrder | Binding::SetReadingOrder(_) => {
                if self.open_book_id().is_none() {
                    return Some(self.unavailable_reading_action());
                }
                let right_to_left = match binding {
                    Binding::ToggleReadingOrder => !self.touch_turn_inverted(false),
                    Binding::SetReadingOrder(right_to_left) => right_to_left,
                    _ => unreachable!(),
                };
                let order = if right_to_left {
                    super::page_turn_settings::Order::RightToLeft
                } else {
                    super::page_turn_settings::Order::LeftToRight
                };
                return Some(
                    self.change_page_turn_setting(super::page_turn_settings::Command::Order(order))
                        .map(|()| {
                            self.notify_reading(
                                super::reading_notifications::Source::Dispatcher,
                                if right_to_left {
                                    "Right-to-left page turning"
                                } else {
                                    "Left-to-right page turning"
                                },
                            );
                            self.applied_change()
                        })
                        .unwrap_or_else(|error| self.report(error)),
                );
            }
            _ => {}
        }
        let action = match binding {
            Binding::Default
            | Binding::PassThrough
            | Binding::LastSearchResults
            | Binding::GoToSearchStartPage
            | Binding::SetReadingFont(_) => return None,
            Binding::Ignore => return Some(Change::None),
            Binding::Next => return Some(self.input(Input::PageForward)),
            Binding::Previous => return Some(self.input(Input::PageBack)),
            Binding::PreviousTenPages => return Some(self.change_page_by_relative(-10)),
            Binding::NextTenPages => return Some(self.change_page_by_relative(10)),
            Binding::TurnPages(pages) => {
                return Some(self.change_page_by_relative(isize::from(pages)));
            }
            Binding::Controls => {
                let x = self.reading_viewport().dimensions().0 as f32 / 2.0;
                return Some(self.open_reading_edge(true, x));
            }
            Binding::ShowBottomMenu => {
                let x = self.reading_viewport().dimensions().0 as f32 / 2.0;
                return Some(self.open_reading_edge(false, x));
            }
            Binding::SearchMenus => Action::SearchReadingMenus,
            Binding::ToggleReadingOrder | Binding::SetReadingOrder(_) => return None,
            Binding::PauseCornerHolds => {
                if !self
                    .gestures
                    .pause_corner_holds(&self.controls, Instant::now())
                {
                    return Some(Change::None);
                }
                self.notice = Some(format!(
                    "Corner holds paused for {} seconds",
                    corner_pause_seconds(&self.controls)
                ));
                return Some(Change::Partial);
            }
            Binding::Contents => Action::Show(if fixed {
                Screen::FixedContents
            } else {
                Screen::Contents
            }),
            Binding::Bookmarks => Action::Show(if fixed {
                Screen::FixedBookmarks
            } else {
                Screen::Bookmarks
            }),
            Binding::SearchBookmarks => Action::Show(Screen::BookmarkFind),
            Binding::PageBrowser => Action::Overview,
            Binding::Bookmark => Action::ToggleBookmark,
            Binding::Skim => Action::Skim,
            Binding::TogglePageFlipping => Action::TogglePageFlipping,
            Binding::ToggleBookmarkFlipping => return None,
            Binding::Find => Action::Show(Screen::Find),
            Binding::Dictionary => Action::Show(Screen::DictionaryEntry),
            Binding::CycleDictionaryPresets => {
                Action::DictionaryPreset(super::dictionary_presets::Command::Cycle)
            }
            Binding::SetDictionaryPreset(id) => {
                Action::DictionaryPreset(super::dictionary_presets::Command::ApplyBinding(id))
            }
            Binding::Highlights => Action::Show(Screen::Highlights),
            Binding::BookMap => {
                if self.active.is_none() && self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::Show(Screen::BookMap)
            }
            Binding::BookMapOverview => {
                if self.active.is_none() && self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::BookMapOverview
            }
            Binding::GoTo => Action::Show(Screen::GoToPage),
            Binding::FirstPage => Action::FirstPage,
            Binding::LastPage => Action::LastPage,
            Binding::RandomPage => Action::RandomPage,
            Binding::PinCurrentPage => Action::PinCurrentPage,
            Binding::GoToPinnedPage => Action::GoToPinnedPage,
            Binding::Back => Action::ReturnToLocation,
            Binding::Forward => Action::NextLocation,
            Binding::Refresh => Action::RefreshDisplay,
            Binding::NavigationBack => return Some(self.navigation_back()),
            Binding::PreviousBookmark | Binding::NextBookmark => {
                let direction = if binding == Binding::PreviousBookmark {
                    super::chapter_navigation::Direction::Previous
                } else {
                    super::chapter_navigation::Direction::Next
                };
                return Some(match self.start_saved_mark_search(direction) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Binding::FirstBookmark | Binding::LastBookmark => {
                let direction = if binding == Binding::FirstBookmark {
                    super::chapter_navigation::Direction::Previous
                } else {
                    super::chapter_navigation::Direction::Next
                };
                return Some(
                    match self.start_adjacent_mark_search(direction, true, true) {
                        Ok(()) => self.applied_change(),
                        Err(error) => self.report(error),
                    },
                );
            }
            Binding::LatestBookmark => return self.jump_to_latest_bookmark(),
            Binding::NearestLink => {
                let (x, y) = location?;
                return self.follow_nearest_link_at(x, y);
            }
            Binding::NearestInternalLink => {
                let (x, y) = location?;
                return self.follow_nearest_internal_link_at(x, y);
            }
            Binding::PreviousPageLink | Binding::NextPageLink | Binding::FollowPageLink => {
                return None;
            }
            Binding::ToggleAlternativeContents => Action::ToggleAlternativeContents,
            Binding::ToggleCustomContents => Action::ToggleCustomContents,
            Binding::ToggleHiddenFlows => Action::Flow(super::hidden_flows::FlowAction::Toggle),
            Binding::ToggleLinks => {
                return Some(
                    match self.activate(Action::ToggleLinkPreference(
                        super::link_taps::LinkPreference::Follow,
                    )) {
                        Ok(()) => {
                            let on =
                                super::link_taps::LinkPreference::Follow.checked(self.controls);
                            self.notify_reading(
                                super::reading_notifications::Source::Dispatcher,
                                format!("Tap to follow links: {}", if on { "on" } else { "off" }),
                            );
                            self.applied_change()
                        }
                        Err(error) => self.report(error),
                    },
                );
            }
            Binding::TogglePanelZoom => {
                let Some((supported, enabled)) = self.fixed.as_ref().map(|fixed| {
                    let comic = fixed.entry.format.is_comic();
                    (
                        comic || fixed.reading.supports_text(),
                        fixed.reading.preferences().panel_zoom_is_enabled(comic),
                    )
                }) else {
                    return Some(self.unavailable_reading_action());
                };
                if !supported {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetPanelZoomEnabled(!enabled)
            }
            Binding::ToggleContinuousScroll => {
                let Some((supported, continuous)) = self.fixed.as_ref().map(|fixed| {
                    (
                        fixed.reading.supports_continuous(),
                        fixed.reading.is_continuous(),
                    )
                }) else {
                    return Some(self.unavailable_reading_action());
                };
                if !supported {
                    return Some(self.unavailable_reading_action());
                }
                Action::FixedScroll(!continuous)
            }
            Binding::ToggleTwoPageSpread => {
                let Some((supported, spread)) = self
                    .fixed
                    .as_ref()
                    .map(|fixed| (fixed.reading.supports_spreads(), fixed.reading.is_spread()))
                else {
                    return Some(self.unavailable_reading_action());
                };
                if !supported {
                    return Some(self.unavailable_reading_action());
                }
                Action::ComicSpread(!spread)
            }
            Binding::ZoomToPage | Binding::ZoomToContent => {
                if self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::ZoomTargetContent(binding == Binding::ZoomToContent)
            }
            Binding::ReflowTextLarger | Binding::ReflowTextSmaller => {
                return Some(self.step_reflow_text(binding == Binding::ReflowTextLarger));
            }
            Binding::TogglePanVerticalFirst | Binding::TogglePanBottomToTop => {
                if self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::AutoTurnPan(if binding == Binding::TogglePanVerticalFirst {
                    super::AutoTurnPanChange::ToggleVerticalFirst
                } else {
                    super::AutoTurnPanChange::ToggleBottomToTop
                })
            }
            Binding::SetTileZoom(axis, count) => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_tile_zoom())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetFixedTileZoom(axis, count)
            }
            Binding::ZoomToColumns | Binding::ZoomToRows => {
                let axis = if binding == Binding::ZoomToColumns {
                    crate::library::FixedTileAxis::Columns
                } else {
                    crate::library::FixedTileAxis::Rows
                };
                let Some((supported, count)) = self.fixed.as_ref().map(|fixed| {
                    (
                        fixed.reading.supports_tile_zoom(),
                        fixed.reading.tile_zoom_count_tenths(axis),
                    )
                }) else {
                    return Some(self.unavailable_reading_action());
                };
                if !supported {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetFixedTileZoom(axis, count)
            }
            Binding::ManualZoom => {
                let Some(fixed) = self.fixed.as_ref() else {
                    return Some(self.unavailable_reading_action());
                };
                if fixed.reading.is_spread() {
                    return Some(self.unavailable_reading_action());
                }
                Action::ZoomTargetManual
            }
            Binding::SetZoomFactor(hundredths) => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| !fixed.reading.is_spread())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetFixedZoomFactor(hundredths)
            }
            Binding::ChangeZoomFactor => {
                let Some(fixed) = self.fixed.as_ref() else {
                    return Some(self.unavailable_reading_action());
                };
                if fixed.reading.is_spread() {
                    return Some(self.unavailable_reading_action());
                }
                Action::Show(Screen::NumberingValue(
                    super::NumberField::KoreaderZoomFactor,
                ))
            }
            Binding::FitContentFull | Binding::FitContentWidth | Binding::FitContentHeight => {
                if self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                let fit = match binding {
                    Binding::FitContentFull => crate::library::FixedContentFit::Full,
                    Binding::FitContentWidth => crate::library::FixedContentFit::Width,
                    Binding::FitContentHeight => crate::library::FixedContentFit::Height,
                    _ => unreachable!(),
                };
                Action::FitContent(fit)
            }
            Binding::FrontLight => {
                let x = self.reading_viewport().dimensions().0 as f32 / 2.0;
                let change = self.open_reading_edge(true, x);
                self.top_group = Some(TopGroup::Settings);
                return Some(change);
            }
            Binding::ToggleFrontLight => {
                return Some(match self.activate(Action::ToggleFrontLight) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Binding::IncreaseFrontLight => Action::AdjustDisplayLevel(DisplayLevel::FrontLight, 1),
            Binding::DecreaseFrontLight => Action::AdjustDisplayLevel(DisplayLevel::FrontLight, -1),
            Binding::IncreaseWarmth => Action::AdjustDisplayLevel(DisplayLevel::Warmth, 1),
            Binding::DecreaseWarmth => Action::AdjustDisplayLevel(DisplayLevel::Warmth, -1),
            Binding::SetFrontLightLevel(level) => {
                Action::SetDisplayLevel(DisplayLevel::FrontLight, u32::from(level))
            }
            Binding::AdjustFrontLightLevel(amount) => {
                Action::AdjustDisplayLevel(DisplayLevel::FrontLight, amount)
            }
            Binding::SetWarmthLevel(level) => {
                Action::SetDisplayLevel(DisplayLevel::Warmth, u32::from(level))
            }
            Binding::AdjustWarmthLevel(amount) => {
                Action::AdjustDisplayLevel(DisplayLevel::Warmth, amount)
            }
            Binding::CycleStatusBar => {
                let status_bar = if self.controls.footer_all_at_once {
                    if self.controls.status_bar == crate::reading_controls::StatusBar::Minimal {
                        crate::reading_controls::StatusBar::PageNumbers
                    } else {
                        crate::reading_controls::StatusBar::Minimal
                    }
                } else {
                    self.controls.status_bar.next()
                };
                Action::SetReadingControls(ReadingControls {
                    status_bar,
                    ..self.controls
                })
            }
            Binding::SwapPageTurnButtons => Action::SetReadingControls(ReadingControls {
                invert_page_turn_buttons: !self.controls.invert_page_turn_buttons,
                ..self.controls
            }),
            Binding::SetPageTurnButtons(inverted) => Action::SetReadingControls(ReadingControls {
                invert_page_turn_buttons: inverted,
                ..self.controls
            }),
            Binding::ToggleCornerHolds => Action::SetReadingControls(ReadingControls {
                ignore_corner_holds: !self.controls.ignore_corner_holds,
                ..self.controls
            }),
            Binding::LockTouch => Action::LockTouch,
            // KOReader's touch_input_on / toggle_touch_input: bound to an
            // "always active" gesture they work while touch is locked (G-11).
            Binding::UnlockTouch | Binding::ToggleTouch if self.touch_locked => {
                self.touch_locked = false;
                self.notice = None;
                return Some(Change::Partial);
            }
            Binding::UnlockTouch => return Some(Change::None),
            Binding::ToggleTouch => Action::LockTouch,
            // KOReader's kopt_doc_language: the installed packs vary, so the
            // gesture opens the picker; choosing recognizes and saves it.
            Binding::ChooseOcrLanguage => {
                if self.fixed.is_none() || self.ocr_assets.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::Show(Screen::OcrLanguage)
            }
            Binding::SetOrientation(orientation) => {
                if orientation.is_landscape() && !self.landscape_choices_available() {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetReadingOrientation(orientation)
            }
            // KOReader's `exit`: the same close path as the footer's Exit button.
            Binding::Exit => return Some(self.exit()),
            Binding::SetReflowSpacing(value) => {
                return Some(self.change_flow_preferences(false, |prefs| {
                    prefs.spacing = value;
                }));
            }
            Binding::SetReflowColumns(value) => {
                return Some(self.change_flow_preferences(true, |prefs| {
                    prefs.columns = value;
                }));
            }
            Binding::SetReflowWordGap(value) => {
                return Some(self.change_flow_preferences(true, |prefs| {
                    prefs.word_gap = value;
                }));
            }
            Binding::SetReflowQuality(value) => {
                return Some(self.change_flow_preferences(true, |prefs| {
                    prefs.quality = value;
                }));
            }
            Binding::SetReflowAlignment(value) => {
                return Some(self.change_flow_preferences(true, |prefs| {
                    prefs.alignment = value;
                }));
            }
            Binding::SetPageRefresh(refresh) => Action::SetReadingControls(ReadingControls {
                page_refresh: refresh,
                night_page_refresh: None,
                ..self.controls
            }),
            Binding::SetDayPageRefresh(refresh) => Action::SetReadingControls(ReadingControls {
                page_refresh: refresh,
                ..self.controls
            }),
            Binding::SetNightPageRefresh(refresh) => Action::SetReadingControls(ReadingControls {
                night_page_refresh: Some(refresh),
                ..self.controls
            }),
            Binding::SetContinuousScroll(enabled) => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_continuous())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::FixedScroll(enabled)
            }
            Binding::SetReflow(enabled) => {
                let Some(fixed) = self
                    .fixed
                    .as_ref()
                    .filter(|fixed| fixed.reading.supports_text())
                else {
                    return Some(self.unavailable_reading_action());
                };
                if fixed.reading.preferences().fixed_text_reflow == enabled {
                    return Some(Change::None);
                }
                Action::ToggleReflow
            }
            Binding::SetFixedDither(enabled) => {
                if self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::FixedDither(enabled)
            }
            Binding::SetFixedPageGap(gap) => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_continuous())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::FixedGap(gap)
            }
            Binding::SetScanContrast(tenths) => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_scan_gamma())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::ScanGamma(tenths)
            }
            Binding::SetCropMargin(hundredths) => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.crop_margin_applies())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetCropMargin(hundredths)
            }
            Binding::ToggleRotation => {
                // Portrait and landscape swap only where landscape layouts exist.
                if !self.landscape_choices_available() {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetReadingOrientation(self.rotated_reading_orientation(1))
            }
            Binding::RotateClockwise => {
                Action::SetReadingOrientation(self.rotated_reading_orientation(1))
            }
            Binding::RotateCounterclockwise => {
                Action::SetReadingOrientation(self.rotated_reading_orientation(3))
            }
            Binding::InvertRotation => {
                Action::SetReadingOrientation(self.rotated_reading_orientation(2))
            }
            Binding::ToggleChapterProgressBar => {
                use crate::reading_controls::ProgressScope;
                let scope = match self.controls.footer_scope {
                    ProgressScope::Book => ProgressScope::Chapter,
                    ProgressScope::Chapter | ProgressScope::Off => ProgressScope::Book,
                };
                Action::SetReadingControls(ReadingControls {
                    footer_scope: scope,
                    ..self.controls
                })
            }
            Binding::SetRefreshOnChapterBoundaries(enabled) => {
                Action::SetReadingControls(ReadingControls {
                    refresh_on_chapter_boundaries: enabled,
                    ..self.controls
                })
            }
            Binding::ToggleRefreshOnChapterBoundaries => {
                Action::SetReadingControls(ReadingControls {
                    refresh_on_chapter_boundaries: !self.controls.refresh_on_chapter_boundaries,
                    ..self.controls
                })
            }
            Binding::SetNoRefreshOnSecondChapterPage(disabled) => {
                Action::SetReadingControls(ReadingControls {
                    no_refresh_on_second_chapter_page: disabled,
                    ..self.controls
                })
            }
            Binding::ToggleNoRefreshOnSecondChapterPage => {
                Action::SetReadingControls(ReadingControls {
                    no_refresh_on_second_chapter_page: !self
                        .controls
                        .no_refresh_on_second_chapter_page,
                    ..self.controls
                })
            }
            Binding::SetRefreshOnPagesWithImages(enabled) => {
                Action::SetReadingControls(ReadingControls {
                    no_refresh_on_pictures: !enabled,
                    ..self.controls
                })
            }
            Binding::ToggleRefreshOnPagesWithImages => {
                Action::SetReadingControls(ReadingControls {
                    no_refresh_on_pictures: !self.controls.no_refresh_on_pictures,
                    ..self.controls
                })
            }
            Binding::TogglePublisherFooter => Action::TogglePublisherFooter,
            Binding::TogglePublisherMargins => Action::TogglePublisherMargins,
            Binding::CyclePageOverlapStyle => {
                if self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| !fixed.reading.allows_page_overlap())
                {
                    return Some(self.unavailable_reading_action());
                }
                if let Some(fixed) = &self.fixed {
                    let preferences = fixed.reading.preferences();
                    Action::SetFixedPageOverlap(
                        preferences.page_overlap_enabled,
                        next_page_overlap_style(preferences.page_overlap_style.unwrap_or_default()),
                    )
                } else if let Some(active) = &self.active {
                    let settings = active.reading.config.settings;
                    Action::Text(crate::Settings {
                        page_overlap_style: next_page_overlap_style(settings.page_overlap_style),
                        ..settings
                    })
                } else {
                    return Some(self.unavailable_reading_action());
                }
            }
            Binding::SaveReadingData => Action::SaveBookData,
            Binding::SetPageOverlapStyle(_)
            | Binding::SetVisiblePages(_)
            | Binding::SetHorizontalMargins(_)
            | Binding::SetTopMargin(_)
            | Binding::SetBottomMargin(_)
            | Binding::SetVerticalMarginsLinked(_)
            | Binding::SetTypographyLanguage(_)
            | Binding::SetLineSpacing(_)
            | Binding::SetFontSize(_)
            | Binding::SetFontWeight(_)
            | Binding::SetFontContrast(_)
            | Binding::SetFontHinting(_)
            | Binding::SetFontKerning(_)
            | Binding::SetPublisherStyles(_)
            | Binding::SetEmbeddedFonts(_)
            | Binding::SetRenderDpi(_)
            | Binding::SetSmoothImages(_)
            | Binding::SetNightImagesInverted(_)
            | Binding::SetPageScroll(_)
            | Binding::SetTopStatusHeader(_)
            | Binding::SetPublisherRenderMode(_)
            | Binding::SetForceOcr(_)
            | Binding::SetScanStraighten(_)
            | Binding::SetZoomOverlapHorizontal(_)
            | Binding::SetZoomOverlapVertical(_)
            | Binding::SetWordSpacing(_)
            | Binding::SetWordExpansion(_) => return None,
            Binding::ExportAnnotations => Action::Show(Screen::ExportAnnotations),
            Binding::HighlightStyles => Action::HighlightStyle,
            Binding::CycleHighlightStyle => {
                let change = self.cycle_highlight_style();
                let style = self.effective_highlight_style().label();
                self.notify_reading(
                    super::reading_notifications::Source::Dispatcher,
                    format!("Default highlight style: {style}"),
                );
                return Some(change);
            }
            Binding::CycleHighlightAction => {
                let actions = crate::reading_controls::SelectionLongPressAction::ALL;
                let index = actions
                    .iter()
                    .position(|action| *action == self.controls.selection_long_press_action)
                    .unwrap_or(0);
                Action::SetReadingControls(ReadingControls {
                    selection_long_press_action: actions[(index + 1) % actions.len()],
                    ..self.controls
                })
            }
            Binding::SetHighlightAction(action) => Action::SetReadingControls(ReadingControls {
                selection_long_press_action: action,
                ..self.controls
            }),
            Binding::ReadingFont => {
                if fixed {
                    return Some(self.unavailable_reading_action());
                }
                Action::ShowFonts
            }
            Binding::DeviceFonts => {
                if fixed {
                    return Some(self.unavailable_reading_action());
                }
                Action::SetFont(None)
            }
            Binding::Typography => Action::Show(Screen::Typography),
            Binding::ToggleCustomHyphenation => {
                Action::SetUserHyphenation(!self.user_hyphenation.enabled)
            }
            Binding::ToggleHangingPunctuation => {
                let Some((vertical, currently_enabled)) = self.active.as_ref().map(|active| {
                    (
                        active.reading.probe.is_vertical(),
                        active.reading.probe.settings.hanging_punctuation,
                    )
                }) else {
                    return Some(self.unavailable_reading_action());
                };
                if vertical {
                    return Some(self.unavailable_reading_action());
                }
                let enabled = !currently_enabled;
                let mut preferences = match self.current_text_preferences() {
                    Ok(preferences) => preferences,
                    Err(error) => return Some(self.report(error)),
                };
                preferences.hanging_punctuation = Some(enabled);
                return Some(match self.apply_text_profile(preferences) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Binding::StyleTweaks => Action::Show(Screen::StyleTweaks),
            Binding::EditBookTweak => Action::Style(super::style_tweaks::Command::Edit),
            Binding::ToggleStyleTweaks | Binding::ToggleBookTweak(_) => return None,
            Binding::FooterPresets => Action::Show(Screen::FooterPresets),
            Binding::FooterPreset(_) | Binding::ApplyProfile(_) => return None,
            Binding::Vocabulary => Action::Show(Screen::Vocabulary),
            Binding::Wikipedia => {
                let selected = self
                    .pdf_selection
                    .as_ref()
                    .map(|selection| selection.text().to_owned())
                    .or_else(|| {
                        self.selection
                            .as_ref()
                            .map(|selection| selection.text.clone())
                    })
                    .unwrap_or_default();
                let query = crate::dictionary::clean_selection(&selected);
                return Some(match self.prepare_online_text(true, &query) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                });
            }
            Binding::Translate => Action::TranslatePage,
            Binding::AutoTurnSettings => Action::Show(Screen::AutoTurn),
            Binding::RecentBooks => Action::ListBooks(BookList::Recent),
            Binding::SearchHistory => Action::SearchBookList(BookList::Recent),
            Binding::SearchCollections => Action::SearchBookList(BookList::AllCollections),
            Binding::OpenDocuments => Action::Show(Screen::Library),
            // KOReader opens the default collection, when one is set.
            Binding::OpenCollections => match self.library.default_collection() {
                Some(name) => Action::ListBooks(BookList::Collection(name.to_owned())),
                None => Action::Show(Screen::OrganizeLibrary),
            },
            Binding::OpenBookmarkBrowser => {
                Action::BookmarkBrowser(super::bookmark_browser::Command::Open)
            }
            Binding::OpenMetadataArchive => {
                Action::MetadataArchive(super::metadata_archive::Command::Open)
            }
            Binding::OpenGestureOverview => Action::Show(Screen::GestureOverview),
            Binding::SetStatistics(_) | Binding::ToggleStatistics => {
                let mut options = self.reading_history.options();
                options.enabled = match binding {
                    Binding::SetStatistics(enabled) => enabled,
                    _ => !options.enabled,
                };
                Action::ReadingHistory(super::reading_history::Command::Configure(options))
            }
            Binding::StatisticsProgress => Action::ReadingHistory(
                super::reading_history::Command::Show(super::reading_history::Page::Progress),
            ),
            Binding::StatisticsTimeRange => Action::ReadingHistory(
                super::reading_history::Command::Show(super::reading_history::Page::TimeRange),
            ),
            Binding::StatisticsCalendar => Action::ReadingHistory(
                super::reading_history::Command::Show(super::reading_history::Page::Calendar),
            ),
            Binding::StatisticsToday => {
                Action::ReadingHistory(super::reading_history::Command::Today)
            }
            Binding::MoveToArchive => {
                if self.active.is_none() && self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::BookArchive(super::book_archive::Command::Move)
            }
            Binding::BookStatistics => {
                Action::ReadingHistory(super::reading_history::Command::Show(
                    super::reading_history::Page::CurrentStatistics,
                ))
            }
            Binding::ExportAnnotationTransfer => {
                if self.active.is_none() && self.fixed.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::AnnotationExchange(super::annotation_exchange::Command::Export)
            }
            Binding::ToggleBookCss => {
                if self.active.is_none() {
                    return Some(self.unavailable_reading_action());
                }
                Action::Style(super::style_tweaks::Command::ToggleCustom)
            }
            Binding::SetDewatermark(enabled) => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_dewatermark())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::Dewatermark(enabled)
            }
            Binding::SetReflowDirection(direction) => {
                let scan = self.text_flow.as_ref().is_some_and(|flow| flow.is_scan());
                return Some(self.change_flow_preferences(false, |prefs| {
                    if scan {
                        prefs.direction = direction;
                    } else {
                        prefs.text_direction = direction.into();
                    }
                }));
            }
            Binding::CropPage => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_crop())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::CropPage
            }
            Binding::BookStatus | Binding::BookInfo => Action::OrganizeCurrent,
            Binding::BookDescription => Action::OpenCurrentBookDescription,
            Binding::BookCover => Action::ViewCurrentBookCover,
            Binding::BookDetails => Action::OrganizeCurrent,
            Binding::PreviousChapter => {
                Action::Chapter(super::chapter_navigation::Direction::Previous)
            }
            Binding::NextChapter => Action::Chapter(super::chapter_navigation::Direction::Next),
            Binding::PreviousBook => Action::OpenPreviousDocument,
            Binding::PreviousFileInFolder => {
                Action::OpenFolderFile(crate::library::FolderDirection::Previous)
            }
            Binding::NextFileInFolder => {
                Action::OpenFolderFile(crate::library::FolderDirection::Next)
            }
            Binding::FavoriteBooks => Action::ListBooks(BookList::Favorites),
            Binding::FitPageWidth if fixed => Action::FitPage(true),
            Binding::FitPageHeight if fixed => Action::FitHeight,
            Binding::FitPageWidth | Binding::FitPageHeight => {
                return Some(self.unavailable_reading_action());
            }
            Binding::RegionalZoom => return None,
            Binding::AddLocationToHistory => return None,
            Binding::ClearLocationHistory => return None,
            Binding::ShowReadAlarm
            | Binding::ShowReadTimer
            | Binding::StartReadTimer
            | Binding::StartReadTimerIfIdle
            | Binding::StopReadTimer => return None,
            Binding::IncreaseFont | Binding::DecreaseFont => {
                if fixed {
                    return Some(
                        self.activate(Action::AdjustFixedZoomFactor(
                            if binding == Binding::IncreaseFont {
                                10
                            } else {
                                -10
                            },
                        ))
                        .map(|()| self.applied_change())
                        .unwrap_or_else(|error| self.report(error)),
                    );
                }
                let Some(active) = self.active.as_ref() else {
                    return Some(self.unavailable_reading_action());
                };
                let owner = active.id;
                let [larger, smaller, _] = super::text_size_items(
                    active.reading.config.settings,
                    owner,
                    self.pending_logical_size(owner),
                );
                if binding == Binding::IncreaseFont {
                    larger.action
                } else {
                    smaller.action
                }
            }
            Binding::TogglePageScroll => {
                let Some((vertical, scrolling)) = self.active.as_ref().map(|active| {
                    (
                        active.reading.probe.is_vertical(),
                        active.reading.config.scroll,
                    )
                }) else {
                    return Some(self.unavailable_reading_action());
                };
                if vertical {
                    return Some(self.unavailable_reading_action());
                }
                Action::ReadingMode(!scrolling)
            }
            Binding::ToggleReflow => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_text())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::ToggleReflow
            }
            Binding::ReflowScan => {
                if !self
                    .fixed
                    .as_ref()
                    .is_some_and(|fixed| fixed.reading.supports_text())
                {
                    return Some(self.unavailable_reading_action());
                }
                Action::ReflowScan
            }
            Binding::BookShortcut(id) => Action::BookShortcut(book_shortcuts::Command::Launch(id)),
            Binding::StyleTweak(id) => {
                Action::Style(super::style_tweaks::Command::Preset(id.id().into()))
            }
        };
        Some(match self.activate(action) {
            Ok(()) => {
                // KOReader says what a toggle or cycle gesture chose.
                let message: Option<String> = match binding {
                    Binding::Back => Some("Returned to previous location".into()),
                    Binding::Forward => Some("Returned to next location".into()),
                    Binding::CycleHighlightAction | Binding::SetHighlightAction(_) => {
                        Some(format!(
                            "Default highlight action: {}",
                            self.controls.selection_long_press_action.label()
                        ))
                    }
                    Binding::TogglePageScroll => {
                        self.notify_view_mode();
                        None
                    }
                    Binding::SetFixedPageGap(gap) => Some(format!("Page gap: {gap}")),
                    Binding::CyclePageOverlapStyle => self
                        .page_overlap_style_now()
                        .map(|style| format!("Page overlap style: {}", style.label())),
                    Binding::IncreaseFont | Binding::DecreaseFont => {
                        self.active.as_ref().map(|active| {
                            format!("Font size: {}", active.reading.config.settings.font_label())
                        })
                    }
                    _ => None,
                };
                if let Some(message) = message {
                    self.notify_reading(super::reading_notifications::Source::Dispatcher, message);
                }
                self.applied_change()
            }
            Err(error) => self.report(error),
        })
    }

    /// KOReader's "View mode set to: …".
    fn notify_view_mode(&mut self) {
        let scrolling = self
            .active
            .as_ref()
            .is_some_and(|active| active.reading.config.scroll);
        self.notify_reading(
            super::reading_notifications::Source::Dispatcher,
            if scrolling {
                "View mode: continuous"
            } else {
                "View mode: page"
            },
        );
    }

    fn page_overlap_style_now(&self) -> Option<crate::PageOverlapStyle> {
        if let Some(fixed) = &self.fixed {
            return Some(
                fixed
                    .reading
                    .preferences()
                    .page_overlap_style
                    .unwrap_or_default(),
            );
        }
        self.active
            .as_ref()
            .map(|active| active.reading.config.settings.page_overlap_style)
    }

    fn unavailable_reading_action(&mut self) -> Change {
        let message = self
            .controls
            .interface_language
            .reading_action_feedback("This action isn't available in the current reading view");
        self.report(message)
    }

    fn start_read_timer(&mut self, only_if_idle: bool) -> Change {
        match self
            .read_alarm
            .start_saved_interval(Instant::now(), only_if_idle)
        {
            super::read_alarm::StartSavedInterval::AlreadyRunning => Change::None,
            super::read_alarm::StartSavedInterval::NeedsInterval => {
                self.open_read_timer_interval();
                Change::Partial
            }
            super::read_alarm::StartSavedInterval::Started(minutes) => {
                self.show(self.surface_screen());
                self.notice = Some(format!(
                    "Timer started · {:02}:{:02}",
                    minutes / 60,
                    minutes % 60
                ));
                Change::Partial
            }
        }
    }
}

/// Convert KOReader's gesture-distance rule into its discrete font-size delta.
/// `text_size_items` uses half-point increments for deliberate menu actions; a
/// spread/pinch carries KOReader's larger 1–5 logical-point delta instead.
fn font_gesture_delta(input: MultiTouch, viewport: ReadingViewport) -> u8 {
    const STEPS: [u8; 15] = [0, 1, 1, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 5];
    let (direction, distance) = match input {
        MultiTouch::DirectionalSpread {
            direction,
            distance,
        }
        | MultiTouch::DirectionalPinch {
            direction,
            distance,
        } => (direction, distance),
        // Older producers did not send a distance. Preserve their one-step behavior.
        MultiTouch::Spread | MultiTouch::Pinch => return 1,
        _ => return 0,
    };
    if !distance.is_finite() || distance <= 0.0 {
        return 0;
    }
    let (width, height) = viewport.dimensions();
    let (width, height) = (width as f32, height as f32);
    let axis = match direction {
        MultiTouchDirection::Horizontal => width,
        MultiTouchDirection::Vertical => height,
        MultiTouchDirection::Diagonal => width.hypot(height),
    };
    if !axis.is_finite() || axis <= 0.0 {
        return 0;
    }
    let step = (30.0 * distance / axis).ceil() as usize;
    if step == 0 {
        // KOReader indexes its Lua table from 1; an index of 0 falls back to
        // the largest step. Real classified gestures normally exceed this.
        5
    } else {
        STEPS.get(step - 1).copied().unwrap_or(5)
    }
}

impl Reader {
    fn adjust_font_for_multitouch(&mut self, signed_delta: i16) -> Change {
        if signed_delta == 0 {
            return Change::None;
        }
        let action = if self.fixed.is_some() {
            Action::AdjustFixedZoomFactor(signed_delta * 10)
        } else {
            let Some(active) = self.active.as_ref() else {
                return Change::None;
            };
            let owner = active.id;
            let settings = active.reading.config.settings;
            if let Some(size) = self
                .pending_logical_size(owner)
                .or(settings.logical_font_size)
            {
                Action::ApplyLogicalFont(owner, (size + f64::from(signed_delta)).clamp(12.0, 255.0))
            } else {
                let font_size = settings.font_size
                    + settings.font_scale.physical_delta(f64::from(signed_delta));
                Action::Text(crate::Settings {
                    font_size: font_size.clamp(20.0, 100.0),
                    ..settings
                })
            }
        };
        self.activate(action)
            .map(|()| self.applied_change())
            .unwrap_or_else(|error| self.report(error))
    }
}

fn next_page_overlap_style(current: crate::PageOverlapStyle) -> crate::PageOverlapStyle {
    let styles = crate::PageOverlapStyle::ALL;
    let index = styles
        .iter()
        .position(|style| *style == current)
        .unwrap_or(0);
    styles[(index + 1) % styles.len()]
}

fn merge_changes(first: Change, second: Change) -> Change {
    match (first, second) {
        (Change::Exit, _) | (_, Change::Exit) => Change::Exit,
        (Change::Full, _) | (_, Change::Full) => Change::Full,
        (Change::Partial, _) | (_, Change::Partial) => Change::Partial,
        _ => Change::None,
    }
}

impl Reader {
    /// Change one reflow layout choice from a gesture, as the Layout panel's
    /// Apply would, and keep it with the book. `scan_only` choices exist only
    /// when reflowing a scanned page.
    /// KOReader's `kopt_font_fine_tune`: one text-size step on a reflowed scan,
    /// kept with the book.
    pub(super) fn step_reflow_text(&mut self, larger: bool) -> Change {
        let (Some(flow), Some(fixed)) = (&mut self.text_flow, &mut self.fixed) else {
            return self.unavailable_reading_action();
        };
        if !flow.is_scan() {
            return self.unavailable_reading_action();
        }
        match flow.step_scan_text_scale(larger, &fixed.reading) {
            Ok(false) => Change::None,
            Ok(true) => {
                super::save_flow_preferences(&mut fixed.reading, flow.preferences());
                self.record_position();
                Change::Full
            }
            Err(error) => self.report(error),
        }
    }

    pub(super) fn change_flow_preferences(
        &mut self,
        scan_only: bool,
        change: impl FnOnce(&mut crate::text_flow::FlowPreferences),
    ) -> Change {
        let (Some(flow), Some(fixed)) = (&mut self.text_flow, &mut self.fixed) else {
            return self.unavailable_reading_action();
        };
        if scan_only && !flow.is_scan() {
            return self.unavailable_reading_action();
        }
        let previous = flow.preferences();
        let mut next = previous;
        change(&mut next);
        if next == previous {
            return Change::None;
        }
        if let Err(error) = flow.apply_preferences(next, &fixed.reading) {
            return self.report(error);
        }
        super::save_flow_preferences(&mut fixed.reading, next);
        self.record_position();
        Change::Full
    }
}
#[cfg(test)]
mod tests;
