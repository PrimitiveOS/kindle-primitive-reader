//! Reader-wide settings snapshots for open and opening books.

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use primitive_app::viewport::LogicalTurn;
use primitive_app::with_storage;
use serde::{Deserialize, Serialize};

use crate::app::gestures::Binding;
use crate::document_defaults::{FixedDefaults, validate_preferences};
use crate::library::{BookPreferences, FixedPreferences, FixedTileAxis};

mod fields;
pub(crate) mod opening;
mod values;
pub(crate) use fields::Field;
pub(crate) use values::{MarginEdge, ProfileZoomChoice, ProfileZoomTarget, ValueField};

const MAX_BYTES: u64 = 32 * 1024;
const MAX_PROFILES: usize = 16;
const MAX_PROFILE_ACTIONS: usize = 128;
pub(crate) const MAX_NAME: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OnClose {
    Apply,
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RotationMode {
    CounterClockwise,
    Upright,
    Clockwise,
    UpsideDown,
}

impl RotationMode {
    pub(crate) const ALL: [Self; 4] = [
        Self::CounterClockwise,
        Self::Upright,
        Self::Clockwise,
        Self::UpsideDown,
    ];

    pub(crate) fn from_turn(turn: LogicalTurn) -> Self {
        match turn {
            LogicalTurn::Counterclockwise => Self::CounterClockwise,
            LogicalTurn::Upright => Self::Upright,
            LogicalTurn::Clockwise => Self::Clockwise,
            LogicalTurn::UpsideDown => Self::UpsideDown,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::CounterClockwise => "Counterclockwise · 90°",
            Self::Upright => "Upright · 0°",
            Self::Clockwise => "Clockwise · 90°",
            Self::UpsideDown => "Upside down · 180°",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ClosingOptions {
    pub(crate) conditions: opening::Conditions,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) time: Option<opening::TimeWindow>,
}

/// A stable gesture-binding id for a profile name (FNV-1a), so a gesture
/// keeps naming the same profile across restarts, as KOReader binds by name.
pub(crate) fn binding_id(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum Profile {
    Text {
        name: String,
        /// KOReader's "Show notification on executing".
        #[serde(default, skip_serializing_if = "is_false")]
        notify: bool,
        preferences: BookPreferences,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<Field>>,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_open: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_start: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_timer_expiry: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_wake: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rotation_modes: Vec<RotationMode>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        actions: Vec<Binding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening: Option<opening::Conditions>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening_time: Option<opening::TimeWindow>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening_execution: Option<opening::Execution>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        apply_on_close: Option<OnClose>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        closing: Option<ClosingOptions>,
    },
    Fixed {
        name: String,
        /// KOReader's "Show notification on executing".
        #[serde(default, skip_serializing_if = "is_false")]
        notify: bool,
        fixed: FixedProfile,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<Field>>,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_open: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_start: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_timer_expiry: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_on_wake: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rotation_modes: Vec<RotationMode>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        actions: Vec<Binding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening: Option<opening::Conditions>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening_time: Option<opening::TimeWindow>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening_execution: Option<opening::Execution>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        apply_on_close: Option<OnClose>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        closing: Option<ClosingOptions>,
    },
}

impl Profile {
    pub(crate) fn applies_on_start(&self) -> bool {
        match self {
            Self::Text { apply_on_start, .. } | Self::Fixed { apply_on_start, .. } => {
                *apply_on_start
            }
        }
    }

    pub(crate) fn set_apply_on_start(&mut self, enabled: bool) {
        match self {
            Self::Text { apply_on_start, .. } | Self::Fixed { apply_on_start, .. } => {
                *apply_on_start = enabled;
            }
        }
    }

    pub(crate) fn applies_on_timer_expiry(&self) -> bool {
        match self {
            Self::Text {
                apply_on_timer_expiry,
                ..
            }
            | Self::Fixed {
                apply_on_timer_expiry,
                ..
            } => *apply_on_timer_expiry,
        }
    }

    pub(crate) fn set_apply_on_timer_expiry(&mut self, enabled: bool) {
        match self {
            Self::Text {
                apply_on_timer_expiry,
                ..
            }
            | Self::Fixed {
                apply_on_timer_expiry,
                ..
            } => *apply_on_timer_expiry = enabled,
        }
    }

    pub(crate) fn applies_on_wake(&self) -> bool {
        match self {
            Self::Text { apply_on_wake, .. } | Self::Fixed { apply_on_wake, .. } => *apply_on_wake,
        }
    }

    pub(crate) fn set_apply_on_wake(&mut self, enabled: bool) {
        match self {
            Self::Text { apply_on_wake, .. } | Self::Fixed { apply_on_wake, .. } => {
                *apply_on_wake = enabled;
            }
        }
    }

    pub(crate) fn rotation_modes(&self) -> &[RotationMode] {
        match self {
            Self::Text { rotation_modes, .. } | Self::Fixed { rotation_modes, .. } => {
                rotation_modes
            }
        }
    }

    pub(crate) fn set_rotation_mode(&mut self, mode: RotationMode, enabled: bool) {
        let modes = match self {
            Self::Text { rotation_modes, .. } | Self::Fixed { rotation_modes, .. } => {
                rotation_modes
            }
        };
        if enabled {
            if !modes.contains(&mode) && modes.len() < RotationMode::ALL.len() {
                modes.push(mode);
            }
        } else {
            modes.retain(|saved| *saved != mode);
        }
    }

    pub(crate) fn actions(&self) -> &[Binding] {
        match self {
            Self::Text { actions, .. } | Self::Fixed { actions, .. } => actions,
        }
    }

    pub(crate) fn set_actions(&mut self, actions: Vec<Binding>) -> io::Result<()> {
        if actions.len() > MAX_PROFILE_ACTIONS
            || actions.iter().any(|action| !action.profile_eligible())
            || actions
                .iter()
                .enumerate()
                .any(|(index, action)| actions[..index].contains(action))
        {
            return Err(invalid());
        }
        match self {
            Self::Text { actions: saved, .. } | Self::Fixed { actions: saved, .. } => {
                *saved = actions;
            }
        }
        Ok(())
    }

    pub(crate) fn move_action(&mut self, from: usize, to: usize) -> io::Result<()> {
        let actions = match self {
            Self::Text { actions, .. } | Self::Fixed { actions, .. } => actions,
        };
        if from >= actions.len() || to >= actions.len() {
            return Err(invalid());
        }
        let action = actions.remove(from);
        actions.insert(to, action);
        Ok(())
    }

    pub(crate) fn apply_on_close(&self) -> Option<OnClose> {
        match self {
            Self::Text { apply_on_close, .. } | Self::Fixed { apply_on_close, .. } => {
                *apply_on_close
            }
        }
    }

    pub(crate) fn set_apply_on_close(&mut self, policy: Option<OnClose>) {
        match self {
            Self::Text { apply_on_close, .. } | Self::Fixed { apply_on_close, .. } => {
                *apply_on_close = policy
            }
        }
    }

    pub(crate) fn closing_options(&self) -> Option<&ClosingOptions> {
        match self {
            Self::Text { closing, .. } | Self::Fixed { closing, .. } => closing.as_ref(),
        }
    }

    pub(crate) fn set_closing_options(&mut self, options: ClosingOptions) {
        let value =
            (options.conditions.has_matchers() || options.time.is_some()).then_some(options);
        match self {
            Self::Text { closing, .. } | Self::Fixed { closing, .. } => *closing = value,
        }
    }

    pub(crate) fn matches_closing(&self, context: &opening::Book<'_>) -> Option<OnClose> {
        let mode = self.apply_on_close()?;
        self.closing_options()
            .is_none_or(|options| {
                options.time.is_none_or(|window| {
                    context
                        .local_minute
                        .is_some_and(|minute| window.includes(minute))
                }) && (!options.conditions.has_matchers() || options.conditions.matches(context))
            })
            .then_some(mode)
    }

    pub(crate) fn opening_execution(&self) -> Option<opening::Execution> {
        match self {
            Self::Text {
                opening_execution, ..
            }
            | Self::Fixed {
                opening_execution, ..
            } => *opening_execution,
        }
    }

    pub(crate) fn set_opening_execution(&mut self, options: opening::Execution) {
        match self {
            Self::Text {
                opening_execution, ..
            }
            | Self::Fixed {
                opening_execution, ..
            } => *opening_execution = Some(options),
        }
    }

    pub(crate) fn needs_opening_queue(&self) -> bool {
        self.opening_execution()
            .is_some_and(|options| options.ask || options.timing != opening::Timing::Prompt)
    }

    pub(crate) fn opening_time(&self) -> Option<opening::TimeWindow> {
        match self {
            Self::Text { opening_time, .. } | Self::Fixed { opening_time, .. } => *opening_time,
        }
    }

    pub(crate) fn set_opening_time(&mut self, time: Option<opening::TimeWindow>) {
        match self {
            Self::Text { opening_time, .. } | Self::Fixed { opening_time, .. } => {
                *opening_time = time
            }
        }
    }

    pub(crate) fn opening_time_matches(&self, minute: Option<u16>) -> bool {
        self.opening_time()
            .is_none_or(|window| minute.is_some_and(|minute| window.includes(minute)))
    }

    pub(crate) fn applies_on_open(&self) -> bool {
        match self {
            Self::Text { apply_on_open, .. } | Self::Fixed { apply_on_open, .. } => *apply_on_open,
        }
    }

    pub(crate) fn set_apply_on_open(&mut self, enabled: bool) {
        match self {
            Self::Text {
                apply_on_open,
                opening,
                ..
            }
            | Self::Fixed {
                apply_on_open,
                opening,
                ..
            } => {
                *apply_on_open = enabled;
                if enabled {
                    *opening = None;
                }
            }
        }
    }

    pub(crate) fn opening_conditions(&self) -> Option<&opening::Conditions> {
        match self {
            Self::Text { opening, .. } | Self::Fixed { opening, .. } => opening.as_ref(),
        }
    }

    pub(crate) fn set_opening_conditions(&mut self, conditions: opening::Conditions) {
        self.set_apply_on_open(false);
        match self {
            Self::Text { opening, .. } | Self::Fixed { opening, .. } => {
                *opening = (conditions != opening::Conditions::default()).then_some(conditions);
            }
        }
    }

    pub(crate) fn matches_opening(&self, context: &opening::Book<'_>) -> bool {
        self.opening_time_matches(context.local_minute)
            && (self.applies_on_open()
                || self
                    .opening_conditions()
                    .is_some_and(|rules| rules.matches(context)))
    }

    pub(crate) fn notifies(&self) -> bool {
        match self {
            Self::Text { notify, .. } | Self::Fixed { notify, .. } => *notify,
        }
    }

    pub(crate) fn set_notifies(&mut self, on: bool) {
        match self {
            Self::Text { notify, .. } | Self::Fixed { notify, .. } => *notify = on,
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Text { name, .. } | Self::Fixed { name, .. } => name,
        }
    }

    #[cfg(test)]
    pub(crate) fn text_preferences(&self) -> &BookPreferences {
        match self {
            Self::Text { preferences, .. } => preferences,
            Self::Fixed { .. } => panic!("Expected a reflowable-book profile"),
        }
    }

    pub(crate) fn set_name(&mut self, value: &str) {
        match self {
            Self::Text { name, .. } | Self::Fixed { name, .. } => *name = value.to_owned(),
        }
    }

    pub(crate) fn available(&self) -> Vec<Field> {
        match self {
            Self::Text { .. } => Field::TEXT.to_vec(),
            Self::Fixed { fixed, .. } => fixed.provider.fields().collect(),
        }
    }

    pub(crate) fn selection(&self) -> Vec<Field> {
        self.mask().clone().unwrap_or_else(|| self.available())
    }

    fn mask(&self) -> &Option<Vec<Field>> {
        match self {
            Self::Text { fields, .. } | Self::Fixed { fields, .. } => fields,
        }
    }

    pub(crate) fn set_fields(&mut self, selection: Vec<Field>) -> io::Result<()> {
        let available = self.available();
        validate_selection(&selection, &available)?;
        let ordered: Vec<_> = available
            .iter()
            .copied()
            .filter(|field| selection.contains(field))
            .collect();
        let fields = (ordered != available).then_some(ordered);
        match self {
            Self::Text { fields: stored, .. } | Self::Fixed { fields: stored, .. } => {
                *stored = fields
            }
        }
        Ok(())
    }

    pub(crate) fn apply_text(&self, current: &BookPreferences) -> Option<BookPreferences> {
        let Self::Text {
            preferences,
            fields,
            ..
        } = self
        else {
            return None;
        };
        let Some(fields) = fields else {
            let mut settings = preferences.clone();
            if settings.publisher_render_mode.is_none() {
                settings.publisher_render_mode = current.publisher_render_mode;
            }
            return Some(settings);
        };
        let mut settings = current.clone();
        for field in fields {
            field.merge_text(preferences, &mut settings);
        }
        Some(settings)
    }

    pub(crate) fn update_from(&mut self, snapshot: Self) -> io::Result<()> {
        let selection = self.selection();
        match (self, snapshot) {
            (
                Self::Text { preferences, .. },
                Self::Text {
                    preferences: current,
                    ..
                },
            ) => {
                for field in selection {
                    field.merge_text(&current, preferences);
                }
            }
            (Self::Fixed { fixed, .. }, Self::Fixed { fixed: current, .. })
                if fixed.provider == current.provider =>
            {
                let mut values = fixed.values();
                let prior_values = values;
                let mut tile = if selection.contains(&Field::ZoomTargetFit) {
                    current.tile
                } else {
                    fixed.tile
                };
                for field in &selection {
                    if *field == Field::EmbeddedTextReflow
                        && fixed.settings.fixed_text_reflow.is_none()
                    {
                        continue;
                    }
                    if *field == Field::ReflowColumns
                        && fixed.settings.fixed_reflow_columns.is_none()
                    {
                        continue;
                    }
                    if *field == Field::ReflowWordGap
                        && fixed.settings.fixed_reflow_word_gap.is_none()
                    {
                        continue;
                    }
                    if *field == Field::ReflowAlignment
                        && fixed.settings.fixed_reflow_alignment.is_none()
                    {
                        continue;
                    }
                    if *field == Field::ReflowDirection
                        && fixed.settings.fixed_reflow_direction.is_none()
                        && fixed.settings.fixed_text_reflow_direction.is_none()
                    {
                        continue;
                    }
                    if *field == Field::ReflowTextSize
                        && fixed.settings.fixed_reflow_text_scale.is_none()
                        && fixed.settings.fixed_reflow_text_height.is_none()
                    {
                        continue;
                    }
                    if *field == Field::ReflowQuality
                        && fixed.settings.fixed_reflow_quality.is_none()
                    {
                        continue;
                    }
                    field.merge_view(current.values(), &mut values);
                }
                if let Some(active) = tile.as_mut() {
                    let (count_field, prior_count, current_count) = match active.axis {
                        FixedTileAxis::Columns => (
                            Field::ZoomColumns,
                            fixed
                                .tile
                                .filter(|tile| tile.axis == FixedTileAxis::Columns)
                                .map(|tile| tile.count_tenths)
                                .or(prior_values.zoom_columns_tenths),
                            current
                                .tile
                                .filter(|tile| tile.axis == FixedTileAxis::Columns)
                                .map(|tile| tile.count_tenths)
                                .or(current.values().zoom_columns_tenths),
                        ),
                        FixedTileAxis::Rows => (
                            Field::ZoomRows,
                            fixed
                                .tile
                                .filter(|tile| tile.axis == FixedTileAxis::Rows)
                                .map(|tile| tile.count_tenths)
                                .or(prior_values.zoom_rows_tenths),
                            current
                                .tile
                                .filter(|tile| tile.axis == FixedTileAxis::Rows)
                                .map(|tile| tile.count_tenths)
                                .or(current.values().zoom_rows_tenths),
                        ),
                    };
                    active.count_tenths = if selection.contains(&count_field) {
                        current_count.unwrap_or(20)
                    } else {
                        prior_count.unwrap_or(active.count_tenths)
                    };
                }
                fixed.settings = FixedDefaults::from_view(values);
                fixed.tile = tile;
            }
            _ => {
                return Err(io::Error::other(
                    "Open a book that matches this profile's format",
                ));
            }
        }
        Ok(())
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FixedProvider {
    #[default]
    Pdf,
    Djvu,
    Comic,
    Epub,
    Xps,
    Pptx,
    Image,
}

impl FixedProvider {
    fn is_pdf(&self) -> bool {
        *self == Self::Pdf
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF documents",
            Self::Djvu => "DjVu documents",
            Self::Comic => "Comics",
            Self::Epub => "Fixed-layout EPUB",
            Self::Xps => "XPS documents",
            Self::Pptx => "PowerPoint presentations",
            Self::Image => "Images",
        }
    }

    fn fields(self) -> impl Iterator<Item = Field> {
        Field::FIXED
            .iter()
            .copied()
            .filter(move |field| match field {
                // Decode expands the legacy aggregate before validation.
                Field::FitAndZoom => false,
                Field::ScrollGap => true,
                Field::ScanContrast => {
                    matches!(self, Self::Pdf | Self::Djvu | Self::Comic)
                }
                Field::ScanWhites => matches!(self, Self::Pdf | Self::Djvu | Self::Comic),
                Field::Dewatermark => matches!(self, Self::Pdf | Self::Djvu | Self::Comic),
                Field::ReflowColumns
                | Field::ReflowWordGap
                | Field::ReflowAlignment
                | Field::ReflowDirection
                | Field::ReflowQuality
                | Field::ReflowTextSize
                | Field::TextSpacing
                | Field::EmbeddedTextReflow => matches!(self, Self::Pdf | Self::Djvu),
                Field::Straighten => matches!(self, Self::Pdf | Self::Djvu | Self::Epub),
                Field::Spreads | Field::ReadingDirection => {
                    matches!(self, Self::Comic | Self::Epub)
                }
                _ => true,
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FixedProfile {
    #[serde(default, skip_serializing_if = "FixedProvider::is_pdf")]
    pub(crate) provider: FixedProvider,
    settings: FixedDefaults,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tile: Option<Tile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tile {
    pub(crate) axis: FixedTileAxis,
    pub(crate) count_tenths: u8,
}

impl FixedProfile {
    pub(crate) fn from_view(provider: FixedProvider, view: FixedPreferences) -> Self {
        let mut portable = FixedPreferences::default();
        for field in provider.fields() {
            field.merge_view(view, &mut portable);
        }
        if provider == FixedProvider::Djvu {
            portable.scan_gamma_tenths = None;
        }
        Self {
            provider,
            settings: FixedDefaults::from_view(portable),
            tile: view.tile_zoom.map(|tile| Tile {
                axis: tile.axis,
                count_tenths: tile.count_tenths,
            }),
        }
    }

    pub(crate) fn values(self) -> FixedPreferences {
        self.settings.apply(FixedPreferences::default())
    }

    pub(crate) fn project(
        self,
        fields: &[Field],
        mut view: FixedPreferences,
    ) -> (FixedPreferences, Option<Tile>) {
        let values = self.values();
        let current_tile = view.tile_zoom.map(|tile| Tile {
            axis: tile.axis,
            count_tenths: tile.count_tenths,
        });
        for field in fields {
            let saved_value = match field {
                Field::EmbeddedTextReflow => self.settings.fixed_text_reflow.is_some(),
                Field::ReflowColumns => self.settings.fixed_reflow_columns.is_some(),
                Field::ReflowWordGap => self.settings.fixed_reflow_word_gap.is_some(),
                Field::ReflowAlignment => self.settings.fixed_reflow_alignment.is_some(),
                Field::ReflowDirection => {
                    self.settings.fixed_reflow_direction.is_some()
                        || self.settings.fixed_text_reflow_direction.is_some()
                }
                Field::ReflowTextSize => {
                    self.settings.fixed_reflow_text_scale.is_some()
                        || self.settings.fixed_reflow_text_height.is_some()
                }
                Field::ReflowQuality => self.settings.fixed_reflow_quality.is_some(),
                _ => true,
            };
            if !saved_value {
                continue;
            }
            field.merge_view(values, &mut view);
        }
        let mut tile = if fields.contains(&Field::ZoomTargetFit) {
            view.tile_zoom = None;
            view.precise_scale = None;
            self.tile
        } else {
            current_tile
        };
        if let Some(active) = tile.as_mut() {
            active.count_tenths = match active.axis {
                FixedTileAxis::Columns => view.zoom_columns_tenths,
                FixedTileAxis::Rows => view.zoom_rows_tenths,
            }
            .or_else(|| {
                current_tile
                    .filter(|current| current.axis == active.axis)
                    .map(|current| current.count_tenths)
            })
            .unwrap_or(active.count_tenths);
        }
        (view, tile)
    }

    fn is_valid(self) -> bool {
        let view = self.values();
        let mut expected = Self::from_view(self.provider, view).settings;
        if self.settings.fixed_reflow_columns.is_none() {
            expected.fixed_reflow_columns = None;
        }
        if self.settings.fixed_reflow_word_gap.is_none() {
            expected.fixed_reflow_word_gap = None;
        }
        if self.settings.fixed_reflow_alignment.is_none() {
            expected.fixed_reflow_alignment = None;
        }
        if self.settings.fixed_reflow_direction.is_none() {
            expected.fixed_reflow_direction = None;
        }
        if self.settings.fixed_text_reflow_direction.is_none() {
            expected.fixed_text_reflow_direction = None;
        }
        if self.settings.fixed_reflow_text_scale.is_none()
            && self.settings.fixed_reflow_text_height.is_none()
        {
            expected.fixed_reflow_text_scale = None;
        }
        if self.settings.fixed_reflow_quality.is_none() {
            expected.fixed_reflow_quality = None;
        }
        // Profiles written before embedded-text reflow existed leave this field absent;
        // applying them must keep the book's current mode unchanged.
        if self.settings.fixed_text_reflow.is_none() {
            expected.fixed_text_reflow = None;
        }
        // A legacy profile without the manual-zoom flag keeps it absent.
        if self.settings.manual_zoom.is_none() {
            expected.manual_zoom = None;
        }
        view.is_valid()
            && self.settings.migrated() == expected
            && self.tile.is_none_or(|tile| {
                (1..=80).contains(&tile.count_tenths)
                    && view.zoom == 0
                    && view.precise_scale.is_none()
                    && !view.manual_zoom
                    && view.content_fit.is_none()
                    && !view.width_fit
                    && !view.height_fit
                    && !view.spread
                    && !(self.provider == FixedProvider::Epub && view.epub_spread.unwrap_or(false))
            })
    }
}

fn validate_selection(selection: &[Field], available: &[Field]) -> io::Result<()> {
    let supported = available
        .iter()
        .filter(|field| selection.contains(field))
        .count();
    if supported != selection.len() {
        return Err(invalid());
    }
    Ok(())
}

fn read(path: &Path) -> io::Result<Vec<Profile>> {
    let info = match fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if !info.is_file() || info.len() > MAX_BYTES {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    decode(serde_json::from_slice(&bytes).map_err(io::Error::other)?)
}

pub(crate) fn load(path: &Path) -> Vec<Profile> {
    with_storage(|| read(path)).unwrap_or_default()
}

pub(crate) fn decode(value: serde_json::Value) -> io::Result<Vec<Profile>> {
    let mut profiles: Vec<Profile> = serde_json::from_value(value).map_err(io::Error::other)?;
    for profile in &mut profiles {
        let Profile::Fixed {
            fixed,
            fields: Some(fields),
            ..
        } = &mut *profile
        else {
            continue;
        };
        if !fields.contains(&Field::FitAndZoom) {
            continue;
        }
        let mut selected = fields.clone();
        selected.retain(|field| *field != Field::FitAndZoom);
        selected.extend([
            Field::ZoomTargetFit,
            Field::ManualZoomFactor,
            Field::ZoomColumns,
            Field::ZoomRows,
        ]);
        let available: Vec<_> = fixed.provider.fields().collect();
        let migrated: Vec<_> = available
            .iter()
            .copied()
            .filter(|field| selected.contains(field))
            .collect();
        if let Profile::Fixed {
            fields: saved_fields,
            ..
        } = &mut *profile
        {
            *saved_fields = (migrated != available).then_some(migrated);
        }
    }
    validate(&profiles)?;
    Ok(profiles)
}

fn validate(profiles: &[Profile]) -> io::Result<()> {
    let mut names = std::collections::BTreeSet::new();
    if profiles.len() > MAX_PROFILES {
        return Err(io::Error::other("Reader reached its reading profile limit"));
    }
    for profile in profiles {
        if !valid_name(profile.name()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Enter a profile name up to 48 characters",
            ));
        }
        let modes = profile.rotation_modes();
        if modes.len() > RotationMode::ALL.len()
            || modes
                .iter()
                .enumerate()
                .any(|(index, mode)| modes[..index].contains(mode))
        {
            return Err(invalid());
        }
        let actions = profile.actions();
        if actions.len() > MAX_PROFILE_ACTIONS
            || actions.iter().any(|action| !action.profile_eligible())
            || actions
                .iter()
                .enumerate()
                .any(|(index, action)| actions[..index].contains(action))
        {
            return Err(invalid());
        }
        if !names.insert(profile.name().to_lowercase()) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "A reading profile already uses that name",
            ));
        }
        if let Some(fields) = profile.mask() {
            validate_selection(fields, &profile.available())?;
        }
        if profile
            .opening_conditions()
            .is_some_and(|conditions| profile.applies_on_open() || !conditions.valid())
            || profile.opening_time().is_some_and(|time| !time.valid())
            || profile.closing_options().is_some_and(|options| {
                !options.conditions.valid()
                    || options.conditions.folder_path.is_some()
                    || options.conditions.new_only
                    || options
                        .conditions
                        .orientations
                        .contains(&crate::reading_controls::ReadingOrientation::FollowLauncher)
                    || options.time.is_some_and(|time| !time.valid())
            })
            || profile
                .opening_execution()
                .is_some_and(|options| !options.timing.valid())
        {
            return Err(invalid());
        }
        match profile {
            Profile::Text { preferences, .. } => validate_preferences(preferences)?,
            Profile::Fixed { fixed, .. } if !fixed.is_valid() => return Err(invalid()),
            Profile::Fixed { .. } => {}
        }
    }
    Ok(())
}

pub(crate) fn save(path: &Path, previous: &[Profile], profiles: &[Profile]) -> io::Result<()> {
    validate(profiles)?;
    let bytes = serde_json::to_vec(profiles).map_err(io::Error::other)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    with_storage(|| {
        let existing = read(path).map_err(|_| {
            io::Error::other(
                "Saved reading profiles could not be read. The original file was kept.",
            )
        })?;
        if existing != previous {
            return Err(io::Error::other(
                "Reading profiles changed on disk. Reopen Reader before editing them.",
            ));
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let scratch = path.with_file_name(format!(
            ".reading-profiles-{}-{}.tmp",
            std::process::id(),
            stamp.as_nanos(),
        ));
        let mut file = fs::File::create_new(&scratch)?;
        let write = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = write.and_then(|()| fs::rename(&scratch, path));
        if result.is_err() {
            let _ = fs::remove_file(scratch);
        }
        result
    })
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME
        && !name.chars().any(char::is_control)
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Reading profiles exceed Reader's supported format or limits",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::FixedReflowQuality;

    #[test]
    fn legacy_profiles_default_timer_expiry_trigger_to_off() {
        let profile = Profile::Text {
            name: "Legacy".into(),
            notify: false,
            preferences: BookPreferences::default(),
            fields: None,
            apply_on_open: false,
            apply_on_start: false,
            apply_on_timer_expiry: true,
            apply_on_wake: false,
            rotation_modes: vec![],
            actions: vec![],
            opening: None,
            opening_time: None,
            opening_execution: None,
            apply_on_close: None,
            closing: None,
        };
        let mut legacy = serde_json::to_value([profile]).unwrap();
        legacy[0]
            .as_object_mut()
            .unwrap()
            .remove("apply_on_timer_expiry");
        let decoded = decode(legacy).unwrap();
        assert!(!decoded[0].applies_on_timer_expiry());
    }

    #[test]
    fn legacy_profiles_default_wake_trigger_to_off() {
        let profile = Profile::Text {
            name: "Legacy".into(),
            notify: false,
            preferences: BookPreferences::default(),
            fields: None,
            apply_on_open: false,
            apply_on_start: false,
            apply_on_timer_expiry: false,
            apply_on_wake: true,
            rotation_modes: vec![RotationMode::Upright],
            actions: vec![],
            opening: None,
            opening_time: None,
            opening_execution: None,
            apply_on_close: None,
            closing: None,
        };
        let mut legacy = serde_json::to_value([profile]).unwrap();
        legacy[0].as_object_mut().unwrap().remove("apply_on_wake");
        legacy[0].as_object_mut().unwrap().remove("rotation_modes");
        let decoded = decode(legacy).unwrap();
        assert!(!decoded[0].applies_on_wake());
        assert!(decoded[0].rotation_modes().is_empty());
    }

    #[test]
    fn profile_actions_keep_execution_order_and_reject_invalid_entries() {
        let mut profile = Profile::Text {
            name: "Actions".into(),
            notify: false,
            preferences: BookPreferences::default(),
            fields: None,
            apply_on_open: false,
            apply_on_start: false,
            apply_on_timer_expiry: false,
            apply_on_wake: false,
            rotation_modes: vec![],
            actions: vec![],
            opening: None,
            opening_time: None,
            opening_execution: None,
            apply_on_close: None,
            closing: None,
        };
        let first = Binding::TogglePublisherFooter;
        let second = Binding::TogglePublisherMargins;
        profile.set_actions(vec![first, second]).unwrap();
        profile.move_action(1, 0).unwrap();
        assert_eq!(profile.actions(), [second, first]);

        let reopened = decode(serde_json::to_value([profile]).unwrap()).unwrap();
        assert_eq!(reopened[0].actions(), [second, first]);

        let mut invalid_profile = reopened[0].clone();
        assert!(
            invalid_profile
                .set_actions(vec![Binding::PassThrough])
                .is_err()
        );
        assert!(invalid_profile.set_actions(vec![first, first]).is_err());
    }

    #[test]
    fn applying_a_legacy_profile_without_quality_preserves_the_books_choice() {
        let legacy: FixedProfile =
            serde_json::from_str(r#"{"provider":"pdf","settings":{}}"#).unwrap();
        assert!(legacy.is_valid());
        let current = FixedPreferences {
            fixed_reflow_quality: Some(FixedReflowQuality::High),
            fixed_text_reflow: true,
            ..FixedPreferences::default()
        };
        let (applied, _) =
            legacy.project(&[Field::ReflowQuality, Field::EmbeddedTextReflow], current);
        assert_eq!(applied.fixed_reflow_quality, Some(FixedReflowQuality::High));
        assert!(applied.fixed_text_reflow);
    }

    #[test]
    fn applying_a_saved_profile_quality_overrides_the_books_choice() {
        let profile = FixedProfile::from_view(
            FixedProvider::Pdf,
            FixedPreferences {
                fixed_reflow_quality: Some(FixedReflowQuality::Low),
                ..FixedPreferences::default()
            },
        );
        let current = FixedPreferences {
            fixed_reflow_quality: Some(FixedReflowQuality::High),
            ..FixedPreferences::default()
        };
        let (applied, _) = profile.project(&[Field::ReflowQuality], current);
        assert_eq!(applied.fixed_reflow_quality, Some(FixedReflowQuality::Low));
    }
}
