//! Stable page numbering from the source edition, independent of screen geometry.
use super::{
    Action, ActiveBook, Change, Item, Reader, SEARCH_DELAY, SEARCH_REFRESH, Screen, position,
};
use crate::library::{FixedTileAxis, MAX_CROP_MARGIN};
use crate::reading_controls::{FooterTextItem, ReadingControls};
use crate::{Result, Settings, synthetic_pages::CharacterPages};
use primitive_app::with_storage;
use std::{borrow::Cow, io, path::PathBuf, time::Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MarginEdge {
    Left,
    Right,
    Top,
    Bottom,
}

/// KOReader expresses page margins in logical units, then scales those units
/// with `Screen:scaleBySize` (short screen edge / 600 when there is no DPI
/// override). Reader uses the same device-independent scale for its inline
/// margin controls and physical-pixel presets.
pub(super) fn scaled_margin_pixels(units: u32, settings: Settings) -> u32 {
    let short_side = settings.width.min(settings.height);
    units.saturating_mul(short_side).div_ceil(600)
}

const KOREADER_MARGIN_CONTROL_MAX: u32 = 140;

/// Maximum physical value accepted by the interactive margin controls. Keep
/// the existing geometry safety bound for small screens and legacy settings.
pub(super) fn margin_control_limit(settings: Settings, edge: MarginEdge) -> u32 {
    let geometry_limit = match edge {
        MarginEdge::Left | MarginEdge::Right => settings.width.min(settings.height) / 4,
        MarginEdge::Top | MarginEdge::Bottom => settings.height / 4,
    };
    scaled_margin_pixels(KOREADER_MARGIN_CONTROL_MAX, settings).min(geometry_limit)
}

fn scaled_margin_delta(delta: i16, settings: Settings) -> i64 {
    let units = u32::from(delta.unsigned_abs());
    i64::from(scaled_margin_pixels(units, settings)) * i64::from(delta.signum())
}

fn adjusted_margin_value(current: u32, delta: i16, limit: u32, settings: Settings) -> u32 {
    let adjusted = i64::from(current) + scaled_margin_delta(delta, settings);
    if current > limit {
        // Older Reader builds allowed a slightly larger geometry-based range.
        // Keep those saved values stable and let the user reduce them one stock
        // logical step at a time; a positive step cannot push them further out.
        return if delta < 0 {
            adjusted.max(0) as u32
        } else {
            current
        };
    }
    adjusted.clamp(0, i64::from(limit)) as u32
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NumberField {
    BookStride,
    DefaultStride,
    MarginSize,
    ReadingSideMargins,
    ReadingMargin(MarginEdge),
    ContentDpi(u64),
    LogicalFont(u64),
    LineSpacing(u64),
    ProfileValue(usize, crate::reading_profiles::ValueField),
    WordSpacing(super::word_spacing::Draft),
    CornerHoldPause,
    TapInterval,
    KeyboardTapInterval,
    SelectionRefreshRate,
    DoubleTapInterval,
    TwoFingerTapDuration,
    LongPressInterval,
    SwipeInterval,
    GesturePageJump(PageJumpTarget),
    GestureLineSpacing(PageJumpTarget),
    GestureFontSize(PageJumpTarget),
    GestureDisplayLevel(
        PageJumpTarget,
        super::quick_display::DisplayLevel,
        super::quick_display::DisplayLevelAction,
    ),
    GestureZoomOverlap(PageJumpTarget, ZoomOverlapAxis),
    ProfileLineSpacing(usize, Option<usize>),
    ProfileFontSize(usize, Option<usize>),
    ProfileDisplayLevel(
        usize,
        Option<usize>,
        super::quick_display::DisplayLevel,
        super::quick_display::DisplayLevelAction,
    ),
    ProfileZoomOverlap(usize, Option<usize>, ZoomOverlapAxis),
    ScrollDelay,
    AutoTurn,
    AutoTurnOverlapHorizontal,
    AutoTurnOverlapVertical,
    FixedZoomFactor,
    KoreaderZoomFactor,
    FixedTileZoom(FixedTileAxis),
    CropMargin,
    ScanWhiteLevel,
    ReadingGuide(super::reading_guides::Field),
    FooterTrackMinimumWidth,
    FooterTrackMarginWidth,
    FooterTrackHeight,
    FooterBatteryHideThreshold,
    MemoryAlertInterval,
    MemoryAlertThreshold,
    RefreshRate(u8, bool),
    FooterItemFontSize,
    FooterItemWidth(FooterTextItem, u8),
    FooterContainerHeight,
    FooterContainerBottomMargin,
    FooterCustomTextRepetitions,
    CjkScanLength,
    MonospaceScaling,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PageJumpTarget {
    Gesture(super::gestures::Gesture),
    GestureSequence(super::gestures::Gesture, usize),
    GestureSequenceAdd(super::gestures::Gesture),
    MultiswipeBinding(super::gestures::multiswipes::Shape),
    MultiswipeAddAction(super::gestures::multiswipes::Shape),
    MultiswipeAction(super::gestures::multiswipes::Shape, usize),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ZoomOverlapAxis {
    Horizontal,
    Vertical,
}

fn parse_crop_margin(value: &str) -> Option<u8> {
    let value = value.trim();
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole: u8 = if whole.is_empty() && !fraction.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let fraction = match fraction.as_bytes() {
        [] => 0,
        [tens @ b'0'..=b'9'] => (tens - b'0') * 10,
        [tens @ b'0'..=b'9', units @ b'0'..=b'9'] => (tens - b'0') * 10 + units - b'0',
        _ => return None,
    };
    let hundredths = whole.checked_mul(100)?.checked_add(fraction)?;
    (hundredths <= MAX_CROP_MARGIN).then_some(hundredths)
}

fn parse_zoom_factor_hundredths(value: &str) -> Option<u16> {
    let value = value.trim();
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole = if whole.is_empty() && !fraction.is_empty() {
        0
    } else {
        whole.parse::<u16>().ok()?
    };
    let fraction = match fraction.as_bytes() {
        [] => 0,
        [digit @ b'0'..=b'9'] => u16::from(digit - b'0') * 10,
        [tens @ b'0'..=b'9', units @ b'0'..=b'9'] => {
            u16::from(tens - b'0') * 10 + u16::from(units - b'0')
        }
        _ => return None,
    };
    let hundredths = whole.checked_mul(100)?.checked_add(fraction)?;
    (10..=2_000).contains(&hundredths).then_some(hundredths)
}

fn parse_koreader_zoom_factor_hundredths(value: &str, current: u16) -> Option<u16> {
    let value = value.trim();
    let current_text = format!("{}.{:02}", current / 100, current % 100);
    if value == current_text {
        return Some(current);
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole = if whole.is_empty() && !fraction.is_empty() {
        0
    } else {
        whole.parse::<u16>().ok()?
    };
    let tenth = match fraction.as_bytes() {
        [] => 0,
        [digit @ b'0'..=b'9'] => u16::from(digit - b'0'),
        _ => return None,
    };
    let hundredths = whole.checked_mul(100)?.checked_add(tenth * 10)?;
    (10..=1_000).contains(&hundredths).then_some(hundredths)
}

fn parse_logical_font_tenths(value: &str) -> Option<u16> {
    let value = value.trim().parse::<f64>().ok()?;
    if !crate::logical_font::valid(value) {
        return None;
    }
    let tenths = (value * 10.0).round();
    ((value * 10.0 - tenths).abs() < 0.000_001).then_some(tenths as u16)
}

impl NumberField {
    pub(super) fn parent(self) -> Screen {
        match self {
            Self::BookStride => Screen::PageNumbering,
            Self::DefaultStride | Self::MarginSize => Screen::NumberingDefaults,
            Self::ReadingSideMargins | Self::ReadingMargin(_) => Screen::Book,
            Self::MemoryAlertInterval | Self::MemoryAlertThreshold => Screen::MemoryAlertSettings,
            Self::MonospaceScaling => Screen::Typography,
            Self::ContentDpi(_) | Self::LogicalFont(_) | Self::LineSpacing(_) => Screen::Book,
            Self::WordSpacing(draft) => draft.parent(),
            Self::ProfileValue(index, crate::reading_profiles::ValueField::Margin(_)) => {
                Screen::ReadingProfileMargins(index)
            }
            Self::ProfileValue(
                index,
                crate::reading_profiles::ValueField::FontWeight
                | crate::reading_profiles::ValueField::FontContrast,
            ) => Screen::ReadingProfileFontRendering(index),
            Self::ProfileValue(index, _) => Screen::ReadingProfileValues(index),
            Self::AutoTurn => Screen::AutoTurn,
            Self::CornerHoldPause
            | Self::TapInterval
            | Self::KeyboardTapInterval
            | Self::SelectionRefreshRate
            | Self::DoubleTapInterval
            | Self::TwoFingerTapDuration
            | Self::SwipeInterval => Screen::Gestures,
            Self::GesturePageJump(PageJumpTarget::Gesture(gesture)) => {
                Screen::GestureBinding(gesture)
            }
            Self::GestureZoomOverlap(PageJumpTarget::Gesture(gesture), _) => {
                Screen::GestureBinding(gesture)
            }
            Self::GesturePageJump(PageJumpTarget::GestureSequence(gesture, _)) => {
                Screen::GestureSequence(gesture)
            }
            Self::GesturePageJump(PageJumpTarget::GestureSequenceAdd(gesture))
            | Self::GestureLineSpacing(PageJumpTarget::GestureSequenceAdd(gesture))
            | Self::GestureZoomOverlap(PageJumpTarget::GestureSequenceAdd(gesture), _) => {
                Screen::GestureSequence(gesture)
            }
            Self::GestureLineSpacing(PageJumpTarget::Gesture(gesture)) => {
                Screen::GestureBinding(gesture)
            }
            Self::GestureFontSize(PageJumpTarget::Gesture(gesture)) => {
                Screen::GestureBinding(gesture)
            }
            Self::GestureLineSpacing(PageJumpTarget::GestureSequence(gesture, _)) => {
                Screen::GestureSequence(gesture)
            }
            Self::GestureFontSize(PageJumpTarget::GestureSequence(gesture, _))
            | Self::GestureZoomOverlap(PageJumpTarget::GestureSequence(gesture, _), _)
            | Self::GestureFontSize(PageJumpTarget::GestureSequenceAdd(gesture)) => {
                Screen::GestureSequence(gesture)
            }
            Self::GesturePageJump(PageJumpTarget::MultiswipeBinding(shape)) => {
                Screen::MultiswipeBinding(shape)
            }
            Self::GestureLineSpacing(PageJumpTarget::MultiswipeBinding(shape)) => {
                Screen::MultiswipeBinding(shape)
            }
            Self::GestureFontSize(PageJumpTarget::MultiswipeBinding(shape)) => {
                Screen::MultiswipeBinding(shape)
            }
            Self::GestureZoomOverlap(PageJumpTarget::MultiswipeBinding(shape), _) => {
                Screen::MultiswipeBinding(shape)
            }
            Self::GesturePageJump(PageJumpTarget::MultiswipeAddAction(shape)) => {
                Screen::AddMultiswipeAction(shape)
            }
            Self::GestureLineSpacing(PageJumpTarget::MultiswipeAddAction(shape)) => {
                Screen::AddMultiswipeAction(shape)
            }
            Self::GestureFontSize(PageJumpTarget::MultiswipeAddAction(shape)) => {
                Screen::AddMultiswipeAction(shape)
            }
            Self::GestureZoomOverlap(PageJumpTarget::MultiswipeAddAction(shape), _) => {
                Screen::AddMultiswipeAction(shape)
            }
            Self::GesturePageJump(PageJumpTarget::MultiswipeAction(shape, index)) => {
                Screen::EditMultiswipeAction(shape, index)
            }
            Self::GestureLineSpacing(PageJumpTarget::MultiswipeAction(shape, index)) => {
                Screen::EditMultiswipeAction(shape, index)
            }
            Self::GestureFontSize(PageJumpTarget::MultiswipeAction(shape, index)) => {
                Screen::EditMultiswipeAction(shape, index)
            }
            Self::GestureZoomOverlap(PageJumpTarget::MultiswipeAction(shape, index), _) => {
                Screen::EditMultiswipeAction(shape, index)
            }
            Self::ProfileLineSpacing(index, _) => Screen::ReadingProfileActions(index),
            Self::ProfileFontSize(index, _) => Screen::ReadingProfileActions(index),
            Self::ProfileDisplayLevel(index, _, _, _) => Screen::ReadingProfileActions(index),
            Self::ProfileZoomOverlap(index, _, _) => Screen::ReadingProfileActions(index),
            Self::GestureDisplayLevel(target, _, _) => match target {
                PageJumpTarget::Gesture(gesture) => Screen::GestureBinding(gesture),
                PageJumpTarget::GestureSequence(gesture, _)
                | PageJumpTarget::GestureSequenceAdd(gesture) => Screen::GestureSequence(gesture),
                PageJumpTarget::MultiswipeBinding(shape) => Screen::MultiswipeBinding(shape),
                PageJumpTarget::MultiswipeAddAction(shape) => Screen::AddMultiswipeAction(shape),
                PageJumpTarget::MultiswipeAction(shape, index) => {
                    Screen::EditMultiswipeAction(shape, index)
                }
            },
            Self::LongPressInterval => Screen::LongPressSettings,
            Self::ScrollDelay => Screen::Scrolling,
            Self::AutoTurnOverlapHorizontal | Self::AutoTurnOverlapVertical => Screen::AutoTurnPan,
            Self::RefreshRate(_, _) => Screen::ReadingControls,
            Self::FixedZoomFactor
            | Self::KoreaderZoomFactor
            | Self::FixedTileZoom(_)
            | Self::CropMargin
            | Self::ScanWhiteLevel => Screen::Fixed,
            Self::ReadingGuide(_) => Screen::ReadingGuides,
            Self::CjkScanLength => Screen::Dictionaries,
            Self::FooterItemWidth(_, _) => Screen::FooterItemWidths,
            Self::FooterTrackMinimumWidth
            | Self::FooterTrackMarginWidth
            | Self::FooterTrackHeight
            | Self::FooterBatteryHideThreshold
            | Self::FooterItemFontSize
            | Self::FooterContainerHeight
            | Self::FooterContainerBottomMargin
            | Self::FooterCustomTextRepetitions => Screen::FooterSettings,
        }
    }
}

pub(super) struct Scan {
    map: CharacterPages,
    pub(super) deadline: Instant,
    refresh: Instant,
}

impl ActiveBook {
    pub(super) fn page_labels(&self) -> usize {
        self.numbering
            .as_ref()
            .map_or(self.reading.probe.printed_pages.len(), |map| map.count)
    }

    pub(super) fn page_label(&self, row: usize) -> Option<Cow<'_, str>> {
        if let Some(map) = &self.numbering {
            return (row < map.count).then(|| Cow::Owned((row + 1).to_string()));
        }
        Some(Cow::Borrowed(
            &self.reading.probe.printed_pages.get(row)?.label,
        ))
    }
}

impl Reader {
    pub(super) fn page_jump_value(&self, target: PageJumpTarget) -> Option<i16> {
        match target {
            PageJumpTarget::Gesture(gesture) => self.gestures.relative_page_jump(gesture),
            PageJumpTarget::GestureSequence(gesture, index) => self
                .gestures
                .sequence_action(gesture, index)
                .and_then(page_jump_count),
            PageJumpTarget::GestureSequenceAdd(_) => None,
            PageJumpTarget::MultiswipeBinding(shape) => self
                .gestures
                .multiswipes
                .configured_binding(shape)
                .and_then(page_jump_count),
            PageJumpTarget::MultiswipeAddAction(_) => None,
            PageJumpTarget::MultiswipeAction(shape, index) => self
                .gestures
                .multiswipes
                .action_binding(shape, index)
                .and_then(page_jump_count),
        }
    }

    pub(super) fn numbering_path(&self, id: u64) -> PathBuf {
        self.numbering_directory.join(format!("{id:016x}.json"))
    }

    pub(super) fn numbering_items(&self) -> Vec<Item> {
        let Some(book) = &self.active else {
            return Vec::new();
        };
        let mut items = Vec::new();
        if let Some(scan) = &self.numbering_scan {
            items.push(
                Item::new("Numbering chapters", Action::Heading).detail(format!(
                    "{} of {} · {} characters per page",
                    scan.map.chapters.len(),
                    book.reading.probe.chapter_count(),
                    scan.map.stride
                )),
            );
        }
        let published = book.reading.probe.printed_pages.len();
        items.push(
            Item::new(
                if published > 0 {
                    "Publisher page numbers"
                } else {
                    "Screen page numbers"
                },
                Action::SetCharacterPages(None),
            )
            .detail(if published > 0 {
                format!("{published} labels supplied by this edition")
            } else {
                "Follow the current text layout".into()
            }),
        );
        let stride = book.numbering.as_ref().map_or(1500, |m| m.stride);
        items.push(
            Item::new(
                "Character-count pages",
                Action::SetCharacterPages(Some(stride)),
            )
            .detail(format!("{stride} characters per stable page")),
        );
        items.push(
            Item::new(
                "Characters per page",
                Action::Show(Screen::NumberingValue(NumberField::BookStride)),
            )
            .detail("Choose a value from 500 to 3,000"),
        );
        items.push(Item::new(
            "Defaults for new books",
            Action::Show(Screen::NumberingDefaults),
        ));
        let language = self.controls.interface_language;
        for item in &mut items {
            item.title = language.numbering_text(&item.title);
            if let Some(detail) = &mut item.detail {
                *detail = language.numbering_text(detail);
            }
        }
        items
    }

    pub(super) fn numbering_defaults_items(&self) -> Vec<Item> {
        let d = self.controls.numbering;
        let settings = |numbering| {
            Action::SetReadingControls(crate::reading_controls::ReadingControls {
                numbering,
                ..self.controls
            })
        };
        let flag = |title: &str, value, changed| {
            Item::new(title, settings(changed)).detail(if value { "On" } else { "Off" })
        };
        use crate::reading_controls::NumberingDefaults;
        let mut items = vec![
            Item::new(
                "Characters per page",
                Action::Show(Screen::NumberingValue(NumberField::DefaultStride)),
            )
            .detail(
                d.stride
                    .map_or_else(|| "Off".to_owned(), |size| size.to_string()),
            ),
        ];
        if d.stride.is_some() {
            items.push(Item::new(
                "Disable default character count",
                settings(NumberingDefaults { stride: None, ..d }),
            ));
            items.push(flag(
                "Override publisher page numbers",
                d.override_publisher,
                NumberingDefaults {
                    override_publisher: !d.override_publisher,
                    ..d
                },
            ));
        }
        items.extend([
            flag(
                "Ask about publisher numbers",
                d.prompt_publisher,
                NumberingDefaults {
                    prompt_publisher: !d.prompt_publisher,
                    ..d
                },
            ),
            flag(
                "Stable pages in footer",
                d.footer,
                NumberingDefaults {
                    footer: !d.footer,
                    ..d
                },
            ),
            flag(
                "Stable pages in margin",
                d.margins,
                NumberingDefaults {
                    margins: !d.margins,
                    ..d
                },
            ),
            Item::new(
                "Margin label size",
                Action::Show(Screen::NumberingValue(NumberField::MarginSize)),
            )
            .detail(d.label_size.clamp(8, 20).to_string()),
        ]);
        let language = self.controls.interface_language;
        for item in &mut items {
            item.title = language.numbering_text(&item.title);
            if let Some(detail) = &mut item.detail {
                *detail = language.numbering_text(detail);
            }
        }
        items
    }

    pub(super) fn adjust_reading_margin(&mut self, edge: MarginEdge, delta: i16) -> Result<()> {
        let settings = self
            .active
            .as_ref()
            .ok_or("No open book")?
            .reading
            .config
            .settings;
        let current = match edge {
            MarginEdge::Left => settings.left_margin(),
            MarginEdge::Right => settings.right_margin(),
            MarginEdge::Top => settings.top_margin(),
            MarginEdge::Bottom => settings.bottom_margin(),
        };
        let limit = margin_control_limit(settings, edge);
        let value = adjusted_margin_value(current, delta, limit, settings);
        let updated = match edge {
            MarginEdge::Left => Settings {
                margin_left: Some(value),
                ..settings
            },
            MarginEdge::Right => Settings {
                margin_right: Some(value),
                ..settings
            },
            MarginEdge::Top => Settings {
                margin_top: Some(value),
                margin_bottom: if settings.link_vertical_margins {
                    Some(value)
                } else {
                    settings.margin_bottom
                },
                ..settings
            },
            MarginEdge::Bottom => Settings {
                margin_bottom: Some(value),
                margin_top: if settings.link_vertical_margins {
                    Some(value)
                } else {
                    settings.margin_top
                },
                ..settings
            },
        };
        self.activate(Action::Text(updated))
    }

    fn display_level_binding(
        control: super::quick_display::DisplayLevel,
        action: super::quick_display::DisplayLevelAction,
        value: &str,
    ) -> Result<super::gestures::Binding> {
        use super::quick_display::{DisplayLevel as Level, DisplayLevelAction as Kind};

        let limit = primitive_app::kindle_device::LEVEL_MAX;
        match (control, action) {
            (Level::FrontLight, Kind::Set) => {
                let level = value
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|level| *level <= limit)
                    .ok_or("Enter a display level from 0 to 24")?;
                let level = u8::try_from(level).map_err(|_| "Display level is out of range")?;
                Ok(super::gestures::Binding::SetFrontLightLevel(level))
            }
            (Level::Warmth, Kind::Set) => {
                let level = value
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|level| *level <= limit)
                    .ok_or("Enter front light warmth from 0 to 24")?;
                let level = u8::try_from(level).map_err(|_| "Warmth level is out of range")?;
                Ok(super::gestures::Binding::SetWarmthLevel(level))
            }
            (Level::FrontLight, Kind::Adjust) | (Level::Warmth, Kind::Adjust) => {
                let amount = value
                    .trim()
                    .parse::<i16>()
                    .ok()
                    .filter(|amount| {
                        *amount != 0 && i32::from(amount.unsigned_abs()) <= limit as i32
                    })
                    .ok_or("Enter a non-zero adjustment from -24 to 24")?;
                let amount = i8::try_from(amount).map_err(|_| "Adjustment is out of range")?;
                Ok(match control {
                    Level::FrontLight => super::gestures::Binding::AdjustFrontLightLevel(amount),
                    Level::Warmth => super::gestures::Binding::AdjustWarmthLevel(amount),
                })
            }
        }
    }

    fn save_gesture_display_action(
        &mut self,
        target: PageJumpTarget,
        action: super::gestures::Binding,
    ) -> Result<()> {
        match target {
            PageJumpTarget::Gesture(gesture) => {
                self.gestures.set(gesture, action)?;
                self.return_to_gesture_list(gesture);
            }
            PageJumpTarget::GestureSequence(gesture, index) => {
                self.gestures.set_sequence_action(gesture, index, action)?;
                self.show(Screen::GestureSequence(gesture));
            }
            PageJumpTarget::GestureSequenceAdd(gesture) => {
                self.gestures.add_sequence_action(gesture, action)?;
                self.show(Screen::GestureSequence(gesture));
            }
            PageJumpTarget::MultiswipeBinding(shape) => self
                .activate_multiswipe(super::gestures::multiswipes::Command::Bind(shape, action))?,
            PageJumpTarget::MultiswipeAddAction(shape) => self.activate_multiswipe(
                super::gestures::multiswipes::Command::AddAction(shape, action),
            )?,
            PageJumpTarget::MultiswipeAction(shape, index) => self.activate_multiswipe(
                super::gestures::multiswipes::Command::SetAction(shape, index, action),
            )?,
        }
        Ok(())
    }

    pub(super) fn apply_numbering_input(&mut self, field: NumberField) -> Result<()> {
        let value = self.editor.string();
        if let NumberField::RefreshRate(slot, night) = field {
            let rate = value
                .trim()
                .parse::<i16>()
                .ok()
                .filter(|rate| (-1..=200).contains(rate))
                .ok_or("Enter -1 for every chapter, 0 for Never, or 1 to 200 pages")?;
            let mut custom_refresh_rates = self.controls.custom_refresh_rates;
            custom_refresh_rates.set(slot, night, rate)?;
            self.activate(Action::SetReadingControls(ReadingControls {
                custom_refresh_rates,
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if let NumberField::GesturePageJump(target) = field {
            let pages = value
                .trim()
                .parse::<i16>()
                .ok()
                .filter(|pages| (-100..=100).contains(pages) && *pages != 0)
                .ok_or("Enter a relative page count from -100 to -1 or 1 to 100")?;
            let action = super::gestures::Binding::TurnPages(pages);
            match target {
                PageJumpTarget::Gesture(gesture) => {
                    self.gestures.set(gesture, action)?;
                    self.return_to_gesture_list(gesture);
                }
                PageJumpTarget::GestureSequence(gesture, index) => {
                    self.gestures.set_sequence_action(gesture, index, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::GestureSequenceAdd(gesture) => {
                    self.gestures.add_sequence_action(gesture, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::MultiswipeBinding(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::Bind(shape, action),
                )?,
                PageJumpTarget::MultiswipeAddAction(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::AddAction(shape, action),
                )?,
                PageJumpTarget::MultiswipeAction(shape, index) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::SetAction(shape, index, action),
                )?,
            }
            return Ok(());
        }
        if let NumberField::GestureDisplayLevel(target, control, action_kind) = field {
            let action = Self::display_level_binding(control, action_kind, &value)?;
            self.save_gesture_display_action(target, action)?;
            return Ok(());
        }
        if let NumberField::ProfileDisplayLevel(profile_index, action_index, control, action_kind) =
            field
        {
            let action = Self::display_level_binding(control, action_kind, &value)?;
            let profile = self
                .profiles
                .get(profile_index)
                .ok_or("That profile is unavailable")?;
            let mut actions = profile.actions().to_vec();
            if let Some(index) = action_index {
                let selected = actions
                    .get_mut(index)
                    .ok_or("That profile action changed")?;
                let same_action_kind = match (control, action_kind, *selected) {
                    (
                        super::quick_display::DisplayLevel::FrontLight,
                        super::quick_display::DisplayLevelAction::Set,
                        super::gestures::Binding::SetFrontLightLevel(_),
                    )
                    | (
                        super::quick_display::DisplayLevel::FrontLight,
                        super::quick_display::DisplayLevelAction::Adjust,
                        super::gestures::Binding::AdjustFrontLightLevel(_),
                    )
                    | (
                        super::quick_display::DisplayLevel::FrontLight,
                        super::quick_display::DisplayLevelAction::Adjust,
                        super::gestures::Binding::IncreaseFrontLight
                        | super::gestures::Binding::DecreaseFrontLight,
                    )
                    | (
                        super::quick_display::DisplayLevel::Warmth,
                        super::quick_display::DisplayLevelAction::Set,
                        super::gestures::Binding::SetWarmthLevel(_),
                    )
                    | (
                        super::quick_display::DisplayLevel::Warmth,
                        super::quick_display::DisplayLevelAction::Adjust,
                        super::gestures::Binding::AdjustWarmthLevel(_),
                    )
                    | (
                        super::quick_display::DisplayLevel::Warmth,
                        super::quick_display::DisplayLevelAction::Adjust,
                        super::gestures::Binding::IncreaseWarmth
                        | super::gestures::Binding::DecreaseWarmth,
                    ) => true,
                    _ => false,
                };
                if !same_action_kind {
                    return Err("That profile action is no longer a display-level action".into());
                }
                *selected = action;
            } else {
                actions.push(action);
            }
            let mut profiles = self.profiles.clone();
            profiles[profile_index].set_actions(actions)?;
            self.commit_profiles(profiles)?;
            self.show(Screen::ReadingProfileActions(profile_index));
            return Ok(());
        }
        if let NumberField::GestureLineSpacing(target) = field {
            let percent = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|&percent| crate::valid_line_spacing_percent(percent))
                .ok_or("Enter line spacing from 50% to 200%")?;
            let action = super::gestures::Binding::SetLineSpacing(percent);
            match target {
                PageJumpTarget::Gesture(gesture) => {
                    self.gestures.set(gesture, action)?;
                    self.return_to_gesture_list(gesture);
                }
                PageJumpTarget::GestureSequence(gesture, index) => {
                    self.gestures.set_sequence_action(gesture, index, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::GestureSequenceAdd(gesture) => {
                    self.gestures.add_sequence_action(gesture, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::MultiswipeBinding(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::Bind(shape, action),
                )?,
                PageJumpTarget::MultiswipeAddAction(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::AddAction(shape, action),
                )?,
                PageJumpTarget::MultiswipeAction(shape, index) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::SetAction(shape, index, action),
                )?,
            }
            return Ok(());
        }
        if let NumberField::GestureFontSize(target) = field {
            let tenths = parse_logical_font_tenths(&value)
                .ok_or("Enter a logical font size from 12 to 255 in 0.1 steps")?;
            let action = super::gestures::Binding::SetFontSize(tenths);
            match target {
                PageJumpTarget::Gesture(gesture) => {
                    self.gestures.set(gesture, action)?;
                    self.return_to_gesture_list(gesture);
                }
                PageJumpTarget::GestureSequence(gesture, index) => {
                    self.gestures.set_sequence_action(gesture, index, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::GestureSequenceAdd(gesture) => {
                    self.gestures.add_sequence_action(gesture, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::MultiswipeBinding(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::Bind(shape, action),
                )?,
                PageJumpTarget::MultiswipeAddAction(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::AddAction(shape, action),
                )?,
                PageJumpTarget::MultiswipeAction(shape, index) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::SetAction(shape, index, action),
                )?,
            }
            return Ok(());
        }
        if let NumberField::GestureZoomOverlap(target, axis) = field {
            let percent = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|&percent| percent <= 84)
                .ok_or("Enter zoom overlap from 0% to 84%")?;
            let action = match axis {
                ZoomOverlapAxis::Horizontal => {
                    super::gestures::Binding::SetZoomOverlapHorizontal(percent)
                }
                ZoomOverlapAxis::Vertical => {
                    super::gestures::Binding::SetZoomOverlapVertical(percent)
                }
            };
            match target {
                PageJumpTarget::Gesture(gesture) => {
                    self.gestures.set(gesture, action)?;
                    self.return_to_gesture_list(gesture);
                }
                PageJumpTarget::GestureSequence(gesture, index) => {
                    self.gestures.set_sequence_action(gesture, index, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::GestureSequenceAdd(gesture) => {
                    self.gestures.add_sequence_action(gesture, action)?;
                    self.show(Screen::GestureSequence(gesture));
                }
                PageJumpTarget::MultiswipeBinding(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::Bind(shape, action),
                )?,
                PageJumpTarget::MultiswipeAddAction(shape) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::AddAction(shape, action),
                )?,
                PageJumpTarget::MultiswipeAction(shape, index) => self.activate_multiswipe(
                    super::gestures::multiswipes::Command::SetAction(shape, index, action),
                )?,
            }
            return Ok(());
        }
        if let NumberField::ProfileLineSpacing(profile_index, action_index) = field {
            let percent = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|&percent| crate::valid_line_spacing_percent(percent))
                .ok_or("Enter line spacing from 50% to 200%")?;
            let profile = self
                .profiles
                .get(profile_index)
                .ok_or("That profile is unavailable")?;
            if !matches!(profile, crate::reading_profiles::Profile::Text { .. }) {
                return Err("Line spacing actions require a reflowable reading profile".into());
            }
            let mut actions = profile.actions().to_vec();
            let action = super::gestures::Binding::SetLineSpacing(percent);
            match action_index {
                Some(index) => {
                    let selected = actions
                        .get_mut(index)
                        .ok_or("That profile action changed")?;
                    if !matches!(selected, super::gestures::Binding::SetLineSpacing(_)) {
                        return Err("That profile action is no longer line spacing".into());
                    }
                    *selected = action;
                }
                None => {
                    if let Some(existing) = actions
                        .iter_mut()
                        .find(|saved| matches!(saved, super::gestures::Binding::SetLineSpacing(_)))
                    {
                        *existing = action;
                    } else {
                        actions.push(action);
                    }
                }
            }
            let mut profiles = self.profiles.clone();
            profiles[profile_index].set_actions(actions)?;
            self.commit_profiles(profiles)?;
            self.show(Screen::ReadingProfileActions(profile_index));
            return Ok(());
        }
        if let NumberField::ProfileFontSize(profile_index, action_index) = field {
            let tenths = parse_logical_font_tenths(&value)
                .ok_or("Enter a logical font size from 12 to 255 in 0.1 steps")?;
            let profile = self
                .profiles
                .get(profile_index)
                .ok_or("That profile is unavailable")?;
            if !matches!(profile, crate::reading_profiles::Profile::Text { .. }) {
                return Err("Font size actions require a reflowable reading profile".into());
            }
            let mut actions = profile.actions().to_vec();
            let action = super::gestures::Binding::SetFontSize(tenths);
            match action_index {
                Some(index) => {
                    let selected = actions
                        .get_mut(index)
                        .ok_or("That profile action changed")?;
                    if !matches!(selected, super::gestures::Binding::SetFontSize(_)) {
                        return Err("That profile action is no longer font size".into());
                    }
                    *selected = action;
                }
                None => {
                    if let Some(existing) = actions
                        .iter_mut()
                        .find(|saved| matches!(saved, super::gestures::Binding::SetFontSize(_)))
                    {
                        *existing = action;
                    } else {
                        actions.push(action);
                    }
                }
            }
            let mut profiles = self.profiles.clone();
            profiles[profile_index].set_actions(actions)?;
            self.commit_profiles(profiles)?;
            self.show(Screen::ReadingProfileActions(profile_index));
            return Ok(());
        }
        if let NumberField::ProfileZoomOverlap(profile_index, action_index, axis) = field {
            let percent = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|&percent| percent <= 84)
                .ok_or("Enter zoom overlap from 0% to 84%")?;
            let profile = self
                .profiles
                .get(profile_index)
                .ok_or("That profile is unavailable")?;
            if !matches!(profile, crate::reading_profiles::Profile::Fixed { .. }) {
                return Err("Zoom-overlap actions require a fixed-page reading profile".into());
            }
            let action = match axis {
                ZoomOverlapAxis::Horizontal => {
                    super::gestures::Binding::SetZoomOverlapHorizontal(percent)
                }
                ZoomOverlapAxis::Vertical => {
                    super::gestures::Binding::SetZoomOverlapVertical(percent)
                }
            };
            let mut actions = profile.actions().to_vec();
            match action_index {
                Some(index) => {
                    let selected = actions
                        .get_mut(index)
                        .ok_or("That profile action changed")?;
                    let matches_axis = matches!(
                        (axis, *selected),
                        (
                            ZoomOverlapAxis::Horizontal,
                            super::gestures::Binding::SetZoomOverlapHorizontal(_)
                        ) | (
                            ZoomOverlapAxis::Vertical,
                            super::gestures::Binding::SetZoomOverlapVertical(_)
                        )
                    );
                    if !matches_axis {
                        return Err("That profile action is no longer zoom overlap".into());
                    }
                    *selected = action;
                }
                None => {
                    let existing = actions.iter_mut().find(|saved| {
                        matches!(
                            (axis, **saved),
                            (
                                ZoomOverlapAxis::Horizontal,
                                super::gestures::Binding::SetZoomOverlapHorizontal(_)
                            ) | (
                                ZoomOverlapAxis::Vertical,
                                super::gestures::Binding::SetZoomOverlapVertical(_)
                            )
                        )
                    });
                    if let Some(existing) = existing {
                        *existing = action;
                    } else {
                        actions.push(action);
                    }
                }
            }
            let mut profiles = self.profiles.clone();
            profiles[profile_index].set_actions(actions)?;
            self.commit_profiles(profiles)?;
            self.show(Screen::ReadingProfileActions(profile_index));
            return Ok(());
        }
        if field == NumberField::ReadingSideMargins {
            let active = self.active.as_ref().ok_or("No open book")?;
            let settings = active.reading.config.settings;
            let limit = margin_control_limit(settings, MarginEdge::Left);
            let mut parts = value.split(',');
            let left = parts
                .next()
                .unwrap_or_default()
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|pixels| *pixels <= limit);
            let right = parts
                .next()
                .unwrap_or_default()
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|pixels| *pixels <= limit);
            if parts.next().is_some() || left.is_none() || right.is_none() {
                return Err(self
                    .controls
                    .interface_language
                    .numeric_picker_text(
                        "Enter left,right pixels; each is limited to one quarter of the short page edge",
                    )
                    .into());
            }
            return self.activate(Action::Text(Settings {
                margin_left: left,
                margin_right: right,
                ..settings
            }));
        }
        if let NumberField::ReadingMargin(edge) = field {
            let active = self.active.as_ref().ok_or("No open book")?;
            let settings = active.reading.config.settings;
            let pixels = value
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|pixels| {
                    let limit = margin_control_limit(settings, edge);
                    *pixels <= limit
                })
                .ok_or("Enter a margin in pixels within one quarter of the page edge")?;
            let updated = match edge {
                MarginEdge::Left => Settings {
                    margin_left: Some(pixels),
                    ..settings
                },
                MarginEdge::Right => Settings {
                    margin_right: Some(pixels),
                    ..settings
                },
                MarginEdge::Top => Settings {
                    margin_top: Some(pixels),
                    margin_bottom: if settings.link_vertical_margins {
                        Some(pixels)
                    } else {
                        settings.margin_bottom
                    },
                    ..settings
                },
                MarginEdge::Bottom => Settings {
                    margin_bottom: Some(pixels),
                    margin_top: if settings.link_vertical_margins {
                        Some(pixels)
                    } else {
                        settings.margin_top
                    },
                    ..settings
                },
            };
            return self.activate(Action::Text(updated));
        }
        if field == NumberField::CjkScanLength {
            let length = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|length| usize::from(*length) <= crate::dictionary::MAX_CJK_SCAN_LENGTH)
                .ok_or("Enter a CJK look-ahead length from 0 to 1,000")?;
            let mut settings = self.dictionary_settings.clone();
            settings.cjk_scan_length = usize::from(length);
            self.save_source_preferences(settings)?;
            self.show(Screen::Dictionaries);
            return Ok(());
        }
        if field == NumberField::MonospaceScaling {
            let percent = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|percent| (30..=150).contains(percent))
                .ok_or("Enter a monospace font scale from 30% to 150%")?;
            self.set_monospace_scaling(percent)?;
            self.show(field.parent());
            return Ok(());
        }
        if let NumberField::FixedTileZoom(axis) = field {
            let value = value.trim();
            let (whole, fraction) = value.split_once('.').unwrap_or((value, "0"));
            let count = match (whole.parse::<u8>(), fraction.as_bytes()) {
                (Ok(whole @ 0..=8), [digit @ b'0'..=b'9']) => whole * 10 + (digit - b'0'),
                _ => 0,
            };
            return self.activate(Action::SetFixedTileZoom(axis, count));
        }
        if field == NumberField::FixedZoomFactor {
            let factor = parse_zoom_factor_hundredths(&value)
                .ok_or("Enter a zoom factor from 0.1× to 20× with up to two decimal places")?;
            return self.activate(Action::SetFixedZoomFactor(factor));
        }
        if field == NumberField::KoreaderZoomFactor {
            let current = self
                .fixed
                .as_ref()
                .ok_or("Open a fixed-page document first")?
                .reading
                .zoom_factor_hundredths();
            let factor = parse_koreader_zoom_factor_hundredths(&value, current)
                .ok_or("Enter a zoom factor from 0.1× to 10× in 0.1× steps")?;
            return self.activate(Action::SetFixedZoomFactor(factor));
        }
        if field == NumberField::CropMargin {
            let margin = parse_crop_margin(&value)
                .ok_or("Enter 0.00 to 1.50 inches with up to two decimal places")?;
            return self.activate(Action::SetCropMargin(margin));
        }
        if field == NumberField::ScanWhiteLevel {
            let level = value
                .trim()
                .parse::<u8>()
                .map_err(|_| "Enter a white threshold from 0 to 255")?;
            self.activate(Action::ScanWhiteLevel(Some(level)))?;
            self.show(Screen::Fixed);
            return Ok(());
        }
        if field == NumberField::AutoTurn {
            let seconds = value
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=crate::reading_controls::MAX_AUTO_TURN_SECONDS).contains(n))
                .ok_or("Enter an automatic page-turn interval from 1 to 86,400 seconds")?;
            self.set_auto_turn_seconds(seconds)?;
            self.show(field.parent());
            self.notice = Some(self.auto_turn_notice());
            return Ok(());
        }
        if field == NumberField::CornerHoldPause {
            let seconds = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|seconds| super::gestures::CORNER_PAUSE_RANGE.contains(seconds))
                .ok_or("Enter a corner hold pause from 5 to 30 seconds")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                corner_hold_pause_seconds: Some(seconds),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::DoubleTapInterval {
            let milliseconds = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|milliseconds| {
                    (crate::reading_controls::MIN_DOUBLE_TAP_INTERVAL_MS
                        ..=crate::reading_controls::MAX_DOUBLE_TAP_INTERVAL_MS)
                        .contains(milliseconds)
                })
                .ok_or("Enter a double-tap interval from 100 to 2,000 ms")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                double_tap_interval_ms: Some(milliseconds),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::TapInterval {
            let milliseconds = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|milliseconds| {
                    (0..=crate::reading_controls::MAX_TAP_INTERVAL_MS).contains(milliseconds)
                        && milliseconds % 50 == 0
                })
                .ok_or("Enter a tap interval from 0 to 2,000 ms in 50 ms steps")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                tap_interval_ms: Some(milliseconds),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::KeyboardTapInterval {
            let milliseconds = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|milliseconds| {
                    (0..=crate::reading_controls::MAX_TAP_INTERVAL_MS).contains(milliseconds)
                        && milliseconds % 50 == 0
                })
                .ok_or("Enter a keyboard tap interval from 0 to 2,000 ms in 50 ms steps")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                keyboard_tap_interval_ms: Some(milliseconds),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::SelectionRefreshRate {
            let rate = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|rate| {
                    (crate::reading_controls::MIN_SELECTION_REFRESH_RATE_HZ
                        ..=crate::reading_controls::MAX_SELECTION_REFRESH_RATE_HZ)
                        .contains(rate)
                })
                .ok_or("Enter a selection refresh rate from 1 to 60 Hz")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                selection_refresh_rate_hz: Some(rate),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::TwoFingerTapDuration {
            let milliseconds = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|milliseconds| {
                    (crate::reading_controls::MIN_TWO_FINGER_TAP_DURATION_MS
                        ..=crate::reading_controls::MAX_TWO_FINGER_TAP_DURATION_MS)
                        .contains(milliseconds)
                })
                .ok_or("Enter a two-finger tap duration from 100 to 2,000 ms")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                two_finger_tap_duration_ms: Some(milliseconds),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::LongPressInterval {
            let maximum = self
                .controls
                .very_long_press_millis()
                .saturating_sub(100)
                .min(u32::from(
                    crate::reading_controls::MAX_LONG_PRESS_INTERVAL_MS,
                )) as u16;
            let milliseconds = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|milliseconds| {
                    (crate::reading_controls::MIN_LONG_PRESS_INTERVAL_MS..=maximum)
                        .contains(milliseconds)
                        && milliseconds % 100 == 0
                })
                .ok_or("Enter a long-press interval from 100 ms to 100 ms below very long press")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                long_press_interval_ms: Some(milliseconds),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::SwipeInterval {
            let milliseconds = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|milliseconds| {
                    (crate::reading_controls::MIN_SWIPE_INTERVAL_MS
                        ..=crate::reading_controls::MAX_SWIPE_INTERVAL_MS)
                        .contains(milliseconds)
                        && milliseconds % 100 == 0
                })
                .ok_or("Enter a swipe interval from 100 to 2,000 ms in 100 ms steps")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                swipe_interval_ms: Some(milliseconds),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::ScrollDelay {
            return self.apply_scroll_delay();
        }
        if field == NumberField::FooterBatteryHideThreshold {
            let threshold = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|percent| *percent <= 100)
                .ok_or("Enter a battery threshold from 0% to 100%")?;
            let mut controls = self.controls;
            controls.footer_battery_hide_threshold = Some(threshold);
            controls.save(&self.controls_path)?;
            self.controls = controls;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::MemoryAlertInterval {
            let minutes = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|minutes| {
                    (1..=crate::reading_controls::MAX_MEMORY_ALERT_INTERVAL_MINUTES)
                        .contains(minutes)
                })
                .ok_or("Enter a memory check interval from 1 to 60 minutes")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                high_memory_alert_interval_minutes: Some(minutes),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::MemoryAlertThreshold {
            let threshold = value
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|mib| {
                    (crate::reading_controls::MIN_MEMORY_ALERT_THRESHOLD_MIB
                        ..=crate::reading_controls::MAX_MEMORY_ALERT_THRESHOLD_MIB)
                        .contains(mib)
                        && (*mib - crate::reading_controls::MIN_MEMORY_ALERT_THRESHOLD_MIB) % 5 == 0
                })
                .ok_or("Enter a resident memory threshold from 20 to 500 MiB in 5 MiB steps")?;
            self.activate(Action::SetReadingControls(ReadingControls {
                high_memory_alert_threshold_mib: Some(threshold),
                ..self.controls
            }))?;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::FooterItemFontSize {
            let size = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|size| (8..=36).contains(size))
                .ok_or("Enter a footer text size from 8 to 36")?;
            let mut controls = self.controls;
            controls.footer_item_font_size = Some(size);
            controls.save(&self.controls_path)?;
            self.controls = controls;
            self.show(field.parent());
            return Ok(());
        }
        if let NumberField::FooterItemWidth(item, _) = field {
            let width = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|width| (FooterTextItem::MIN..=FooterTextItem::MAX).contains(width))
                .ok_or("Enter a width from 10% to 100%")?;
            self.show(field.parent());
            self.open_footer_width(item, Some(width));
            return Ok(());
        }
        if field == NumberField::FooterCustomTextRepetitions {
            let repetitions = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|number| {
                    (1..=crate::app::footer_custom_text::MAX_REPETITIONS).contains(number)
                })
                .ok_or("Enter a repetition count from 1 to 99")?;
            let mut preference = self.footer_custom_text.clone();
            preference.set_repetitions(repetitions)?;
            crate::app::footer_custom_text::save(&self.footer_custom_text_path, &preference)?;
            self.footer_custom_text = preference;
            self.show(Screen::FooterSettings);
            return Ok(());
        }
        if matches!(
            field,
            NumberField::FooterContainerHeight | NumberField::FooterContainerBottomMargin
        ) {
            let number = value.trim().parse::<u8>().ok();
            let mut controls = self.controls;
            if field == NumberField::FooterContainerHeight {
                controls.footer_container_height = Some(
                    number
                        .filter(|height| (7..=98).contains(height))
                        .ok_or("Enter a footer item height from 7 to 98")?,
                );
            } else {
                controls.footer_container_bottom_margin = Some(
                    number
                        .filter(|margin| *margin <= 49)
                        .ok_or("Enter a footer bottom margin from 0 to 49")?,
                );
            }
            controls.save(&self.controls_path)?;
            self.controls = controls;
            self.show(field.parent());
            return Ok(());
        }
        if field == NumberField::FooterTrackHeight {
            let mut controls = self.controls;
            let style = controls.footer_track_thickness;
            let range = style.height_range();
            let height = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|height| range.contains(height))
                .ok_or_else(|| {
                    format!(
                        "Enter a {} progress bar height from {} to {} pixels",
                        style.label().to_lowercase(),
                        range.start(),
                        range.end()
                    )
                })?;
            match style {
                crate::reading_controls::FooterTrackThickness::Thin => {
                    controls.footer_track_thin_height = Some(height);
                }
                crate::reading_controls::FooterTrackThickness::Thick => {
                    controls.footer_track_thick_height = Some(height);
                }
            }
            controls.save(&self.controls_path)?;
            self.controls = controls;
            self.show(field.parent());
            return Ok(());
        }
        if matches!(
            field,
            NumberField::FooterTrackMinimumWidth | NumberField::FooterTrackMarginWidth
        ) {
            let number = value.trim().parse::<u8>().ok();
            let number = if field == NumberField::FooterTrackMinimumWidth {
                number
                    .filter(|width| (5..=90).contains(width) && width % 5 == 0)
                    .ok_or("Enter a minimum width from 5% to 90% in 5% steps")?
            } else {
                number
                    .filter(|width| *width <= 140)
                    .ok_or("Enter a progress bar margin from 0 to 140 pixels")?
            };
            let mut controls = self.controls;
            if field == NumberField::FooterTrackMinimumWidth {
                controls.footer_track_min_width_pct = Some(number);
            } else {
                controls.footer_track_margin_width = Some(number);
            }
            controls.save(&self.controls_path)?;
            self.controls = controls;
            self.show(field.parent());
            return Ok(());
        }
        if matches!(
            field,
            NumberField::AutoTurnOverlapHorizontal | NumberField::AutoTurnOverlapVertical
        ) {
            let overlap = value
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|value| *value <= 90)
                .ok_or("Enter a zoom overlap from 0% to 90%")?;
            let horizontal = field == NumberField::AutoTurnOverlapHorizontal;
            self.set_fixed_auto_turn_overlap(horizontal, overlap)?;
            self.show(field.parent());
            return Ok(());
        }
        let number = value.trim().parse::<u16>().ok();
        let mut controls = self.controls;
        match field {
            NumberField::ContentDpi(owner) => return self.apply_content_dpi(owner),
            NumberField::LogicalFont(owner) => return self.apply_logical_font_input(owner),
            NumberField::LineSpacing(owner) => return self.apply_line_spacing_input(owner),
            NumberField::ProfileValue(index, field) => {
                return self.apply_profile_value(index, field);
            }
            NumberField::WordSpacing(draft) => return self.apply_word_spacing_input(draft),
            NumberField::ReadingGuide(field) => return self.set_reading_guide(field, &value),
            NumberField::AutoTurn
            | NumberField::CornerHoldPause
            | NumberField::TapInterval
            | NumberField::KeyboardTapInterval
            | NumberField::SelectionRefreshRate
            | NumberField::DoubleTapInterval
            | NumberField::TwoFingerTapDuration
            | NumberField::LongPressInterval
            | NumberField::SwipeInterval
            | NumberField::GesturePageJump(_)
            | NumberField::GestureLineSpacing(_)
            | NumberField::GestureFontSize(_)
            | NumberField::GestureZoomOverlap(_, _)
            | NumberField::GestureDisplayLevel(_, _, _)
            | NumberField::ProfileLineSpacing(_, _)
            | NumberField::ProfileFontSize(_, _)
            | NumberField::ProfileZoomOverlap(_, _, _)
            | NumberField::ProfileDisplayLevel(_, _, _, _)
            | NumberField::ScrollDelay => {
                unreachable!("handled above")
            }
            NumberField::FixedZoomFactor
            | NumberField::KoreaderZoomFactor
            | NumberField::FixedTileZoom(_)
            | NumberField::CropMargin
            | NumberField::ScanWhiteLevel => {
                unreachable!("handled above")
            }
            NumberField::AutoTurnOverlapHorizontal | NumberField::AutoTurnOverlapVertical => {
                unreachable!("handled above")
            }
            NumberField::FooterTrackMinimumWidth => unreachable!("handled above"),
            NumberField::FooterTrackMarginWidth => unreachable!("handled above"),
            NumberField::FooterTrackHeight => unreachable!("handled above"),
            NumberField::FooterBatteryHideThreshold => unreachable!("handled above"),
            NumberField::MemoryAlertInterval | NumberField::MemoryAlertThreshold => {
                unreachable!("handled above")
            }
            NumberField::RefreshRate(_, _) => unreachable!("handled above"),
            NumberField::FooterItemFontSize => unreachable!("handled above"),
            NumberField::FooterItemWidth(_, _) => unreachable!("handled above"),
            NumberField::FooterContainerHeight => unreachable!("handled above"),
            NumberField::FooterContainerBottomMargin => unreachable!("handled above"),
            NumberField::FooterCustomTextRepetitions => unreachable!("handled above"),
            NumberField::CjkScanLength => unreachable!("handled above"),
            NumberField::MonospaceScaling => unreachable!("handled above"),
            NumberField::ReadingSideMargins => unreachable!("handled above"),
            NumberField::ReadingMargin(_) => unreachable!("handled above"),
            NumberField::MarginSize => {
                controls.numbering.label_size = number
                    .filter(|n| (8..=20).contains(n))
                    .ok_or("Enter a size from 8 to 20")?
                    as u8;
                self.publisher_label_canvas.borrow_mut().take();
            }
            NumberField::BookStride | NumberField::DefaultStride => {
                let stride = number
                    .filter(|n| (500..=3000).contains(n))
                    .ok_or("Enter 500 to 3,000 characters")?;
                if field == NumberField::BookStride {
                    return self.set_character_pages(Some(stride));
                }
                controls.numbering.stride = Some(stride);
            }
        }
        controls.save(&self.controls_path)?;
        self.controls = controls;
        self.show(field.parent());
        Ok(())
    }

    pub(super) fn apply_new_numbering_defaults(&mut self) -> bool {
        let Some(active) = self.active.as_ref() else {
            return false;
        };
        if self
            .library
            .state(active.id)
            .is_some_and(|s| s.position.is_some())
        {
            return false;
        }
        let defaults = self.controls.numbering;
        let publisher = !active.reading.probe.printed_pages.is_empty();
        let state = self
            .library
            .remember(&active.entry, active.id, &active.reading.probe.title);
        state.publisher_page_footer = defaults.footer;
        state.publisher_page_margins = defaults.margins;
        if !publisher || defaults.override_publisher {
            state.character_page_stride = defaults.stride.filter(|n| (500..=3000).contains(n));
        }
        publisher && defaults.prompt_publisher && state.character_page_stride.is_none()
    }

    pub(super) fn publisher_offer_items(&self) -> Vec<Item> {
        let Some(active) = &self.active else {
            return Vec::new();
        };
        let language = self.controls.interface_language;
        let count = active.reading.probe.printed_pages.len();
        let mut items = vec![Item::new(
            language.publisher_page_offer_count(count),
            Action::Heading,
        )];
        if let Some(source) = &active.reading.probe.printed_source {
            items.push(
                Item::new(
                    language.publisher_page_text("Print edition source"),
                    Action::Heading,
                )
                .detail(source),
            );
        }
        if !self.publisher_footer_enabled() || !self.publisher_margins_enabled() {
            items.push(Item::new(
                language.publisher_page_text("Show numbers in footer and margin"),
                Action::AcceptPublisherNumbers,
            ));
        }
        items.push(Item::new(
            language.publisher_page_text("Continue reading"),
            Action::Show(Screen::Book),
        ));
        items
    }

    pub(super) fn accept_publisher_numbers(&mut self) -> Result<()> {
        let id = self
            .active
            .as_ref()
            .filter(|a| !a.reading.probe.printed_pages.is_empty())
            .ok_or("No publisher page numbers")?
            .id;
        let state = self
            .library
            .state_mut(id)
            .ok_or("Reading record unavailable")?;
        let before = (state.publisher_page_footer, state.publisher_page_margins);
        (state.publisher_page_footer, state.publisher_page_margins) = (true, true);
        self.mark_dirty();
        if let Err(error) = self.save_library() {
            let state = self.library.state_mut(id).unwrap();
            (state.publisher_page_footer, state.publisher_page_margins) = before;
            return Err(error.into());
        }
        self.show(Screen::Book);
        Ok(())
    }

    pub(super) fn restore_character_pages(&mut self) {
        let Some(active) = &self.active else { return };
        let Some(stride) = self
            .library
            .state(active.id)
            .and_then(|s| s.character_page_stride)
            .filter(|n| (500..=3000).contains(n))
        else {
            return;
        };
        if let Some(map) = CharacterPages::cached(
            &self.numbering_path(active.id),
            active.reading.probe.book,
            active.reading.probe.chapter_count(),
            stride,
        ) {
            self.active.as_mut().unwrap().numbering = Some(map);
        } else if let Err(error) = self.start_numbering(stride) {
            self.report(error);
        }
    }

    pub(super) fn set_character_pages(&mut self, stride: Option<u16>) -> Result<()> {
        // Any reflow document has chapters to count; fixed pages never reach this path.
        let active = self.active.as_ref().ok_or("Open a reflowable book")?;
        if let Some(stride) = stride {
            if active
                .numbering
                .as_ref()
                .is_some_and(|m| m.stride == stride)
            {
                self.numbering_scan = None;
                self.show(Screen::PublisherPages);
                return Ok(());
            }
            self.start_numbering(stride)?;
            self.show(Screen::PageNumbering);
        } else {
            self.remember_numbering(active.id, None)?;
            self.numbering_scan = None;
            let active = self.active.as_mut().unwrap();
            active.reading.probe.publisher_positions.take();
            active.numbering = None;
            self.show(Screen::Book);
        }
        Ok(())
    }

    fn start_numbering(&mut self, stride: u16) -> Result<()> {
        let active = self.active.as_ref().ok_or("Open a reflowable EPUB")?;
        let map = CharacterPages::new(active.reading.probe.book, stride)?;
        let now = Instant::now();
        self.numbering_scan = Some(Scan {
            map,
            deadline: now + SEARCH_DELAY,
            refresh: now,
        });
        Ok(())
    }

    pub(super) fn step_character_pages(&mut self, now: Instant) -> Result<Change> {
        let Some(scan) = &mut self.numbering_scan else {
            return Ok(Change::None);
        };
        let active = self.active.as_ref().ok_or("Open a reflowable EPUB")?;
        let id = active.id;
        let finished = with_storage(|| {
            // Drop the archive before returning to the event loop so USB can own the volume.
            let mut book = active
                .reading
                .config
                .open_book()
                .map_err(io::Error::other)?;
            scan.map.step(&mut book).map_err(io::Error::other)
        })?;
        if !finished {
            let now = now.max(Instant::now());
            scan.deadline = now + SEARCH_DELAY;
            if self.screen == Screen::PageNumbering && now >= scan.refresh {
                scan.refresh = now + SEARCH_REFRESH;
                return Ok(Change::Partial);
            }
            return Ok(Change::None);
        }
        let map = self.numbering_scan.take().unwrap().map;
        map.save(&self.numbering_path(id))?;
        self.remember_numbering(id, Some(map.stride))?;
        let active = self.active.as_mut().unwrap();
        active.reading.probe.publisher_positions.take();
        active.numbering = Some(map);
        if self.screen == Screen::PageNumbering {
            self.show(Screen::PublisherPages);
        }
        Ok(Change::Partial)
    }

    fn remember_numbering(&mut self, id: u64, stride: Option<u16>) -> Result<()> {
        let state = self
            .library
            .state_mut(id)
            .ok_or("Reading record unavailable")?;
        let previous = state.character_page_stride;
        state.character_page_stride = stride;
        self.mark_dirty();
        if let Err(err) = self.save_library() {
            self.library.state_mut(id).unwrap().character_page_stride = previous;
            return Err(err.into());
        }
        Ok(())
    }

    pub(super) fn follow_character_page(&mut self, row: usize) -> Result<()> {
        let active = self.active.as_mut().ok_or("No open book")?;
        let map = active
            .numbering
            .as_ref()
            .ok_or("Character-count pages are unavailable")?;
        let (chapter, point) = map
            .locate(row)
            .ok_or("That stable page is outside the edition")?;
        let previous = position(&active.reading);
        if let Some(point) = point {
            let href = &active.reading.probe.chapter_entries()[chapter].href;
            let anchor = map
                .anchor(chapter, point, href)
                .ok_or("Stable page source unavailable")?;
            active.reading.jump_to_anchor(chapter, &anchor)?;
        } else {
            active.reading.jump(chapter, None)?;
        }
        self.finish_link_jump(previous);
        Ok(())
    }
}

fn page_jump_count(binding: super::gestures::Binding) -> Option<i16> {
    match binding {
        super::gestures::Binding::TurnPages(pages) => Some(pages),
        _ => None,
    }
}
