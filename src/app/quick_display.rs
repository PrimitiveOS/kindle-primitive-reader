use super::{Action, Item, Reader};
use crate::Result;
use primitive_app::kindle_device::LEVEL_MAX;
use std::{
    cell::Cell,
    path::PathBuf,
    time::{Duration, Instant},
};

const SYSTEM_LEVEL_REFRESH: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DisplayLevel {
    FrontLight,
    Warmth,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DisplayLevelAction {
    Set,
    Adjust,
}

impl DisplayLevel {
    fn unavailable_message(self) -> &'static str {
        match self {
            Self::FrontLight => "Front light is unavailable",
            Self::Warmth => "Warmth is unavailable",
        }
    }

    fn adjustment_error(self) -> &'static str {
        match self {
            Self::FrontLight => "Could not adjust front light",
            Self::Warmth => "Could not adjust warmth",
        }
    }
}

#[derive(Default)]
pub(super) struct QuickDisplay {
    light: Cell<Option<u32>>,
    preferred_light: Cell<Option<u32>>,
    warmth: Cell<Option<u32>>,
    last_read: Cell<Option<Instant>>,
    preference_path: Option<PathBuf>,
}

impl QuickDisplay {
    pub fn read(preference_path: PathBuf) -> Self {
        let (light, warmth) = Self::initial_levels();
        let remembered = std::fs::read(&preference_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<u32>(&bytes).ok())
            .filter(|level| (1..=LEVEL_MAX).contains(level));
        Self {
            light: Cell::new(light),
            preferred_light: Cell::new(light.filter(|level| *level > 0).or(remembered)),
            warmth: Cell::new(warmth),
            last_read: Cell::new(Some(Instant::now())),
            preference_path: Some(preference_path),
        }
    }

    fn initial_levels() -> (Option<u32>, Option<u32>) {
        #[cfg(all(target_os = "linux", target_arch = "arm", not(test)))]
        {
            use primitive_app::kindle_device::{light_level, warmth_level};
            (light_level(), warmth_level())
        }
        #[cfg(not(all(target_os = "linux", target_arch = "arm", not(test))))]
        {
            (Some(12), Some(0))
        }
    }

    fn system_levels(&self) -> (Option<u32>, Option<u32>) {
        #[cfg(all(target_os = "linux", target_arch = "arm", not(test)))]
        {
            use primitive_app::kindle_device::{light_level, warmth_level};
            (light_level(), warmth_level())
        }
        #[cfg(not(all(target_os = "linux", target_arch = "arm", not(test))))]
        {
            (self.light.get(), self.warmth.get())
        }
    }

    pub(super) fn level(&self, control: DisplayLevel) -> Option<u32> {
        match control {
            DisplayLevel::FrontLight => self.light.get(),
            DisplayLevel::Warmth => self.warmth.get(),
        }
    }

    fn refresh_due(&self, now: Instant) -> bool {
        self.last_read
            .get()
            .is_none_or(|last| now.saturating_duration_since(last) >= SYSTEM_LEVEL_REFRESH)
    }

    fn apply_levels(&self, light: Option<u32>, warmth: Option<u32>, now: Instant) -> bool {
        let changed = self.light.get() != light || self.warmth.get() != warmth;
        if let Some(level) = light.filter(|level| *level > 0) {
            self.preferred_light.set(Some(level));
        }
        self.light.set(light);
        self.warmth.set(warmth);
        self.last_read.set(Some(now));
        changed
    }

    fn poll_levels(&self, now: Instant, light: Option<u32>, warmth: Option<u32>) -> bool {
        if !self.refresh_due(now) {
            return false;
        }
        self.apply_levels(light, warmth, now)
    }

    /// Refresh the shared device controls at most once per second while their panel is visible.
    pub fn poll(&self, now: Instant) -> bool {
        if !self.refresh_due(now) {
            return false;
        }
        let (light, warmth) = self.system_levels();
        self.apply_levels(light, warmth, now)
    }

    fn refresh_now(&self, now: Instant) {
        let (light, warmth) = self.system_levels();
        self.apply_levels(light, warmth, now);
    }

    pub fn reload(&self) {
        self.refresh_now(Instant::now());
    }

    fn save_preferred_light(&self) {
        let (Some(path), Some(level)) = (&self.preference_path, self.preferred_light.get()) else {
            return;
        };
        if let Ok(bytes) = serde_json::to_vec(&level) {
            let _ = primitive_app::save(path, &bytes);
        }
    }

    pub fn deadline(&self) -> Instant {
        self.last_read
            .get()
            .map_or_else(Instant::now, |last| last + SYSTEM_LEVEL_REFRESH)
    }

    pub fn set(
        &mut self,
        control: DisplayLevel,
        requested: u32,
        language: super::interface_language::InterfaceLanguage,
    ) -> Result<()> {
        let current = self
            .level(control)
            .ok_or_else(|| language.quick_display_text(control.unavailable_message()))?;
        let level = requested.min(LEVEL_MAX);
        if level == current {
            return Ok(());
        }
        #[cfg(all(target_os = "linux", target_arch = "arm", not(test)))]
        {
            use primitive_app::kindle_device::{try_set_light, try_set_warmth};
            let updated = match control {
                DisplayLevel::FrontLight => try_set_light(level),
                DisplayLevel::Warmth => try_set_warmth(level),
            };
            if !updated {
                return Err(language
                    .quick_display_text(control.adjustment_error())
                    .into());
            }
        }
        match control {
            DisplayLevel::FrontLight => {
                self.light.set(Some(level));
                if level > 0 {
                    self.preferred_light.set(Some(level));
                    self.save_preferred_light();
                }
            }
            DisplayLevel::Warmth => self.warmth.set(Some(level)),
        }
        self.last_read.set(Some(Instant::now()));
        Ok(())
    }

    /// Match KOReader's ToggleFrontlight behavior while retaining the last lit level.
    pub fn toggle_frontlight(
        &mut self,
        now: Instant,
        language: super::interface_language::InterfaceLanguage,
    ) -> Result<()> {
        self.refresh_now(now);
        let level = self
            .level(DisplayLevel::FrontLight)
            .ok_or_else(|| language.quick_display_text("Front light is unavailable"))?;
        if level > 0 {
            self.preferred_light.set(Some(level));
            self.save_preferred_light();
            self.set(DisplayLevel::FrontLight, 0, language)
        } else {
            // KOReader restores the previously selected intensity. When Reader starts
            // with the hardware light already off, use a restrained, usable default.
            self.set(
                DisplayLevel::FrontLight,
                self.preferred_light.get().unwrap_or(8),
                language,
            )
        }
    }

    pub fn adjust(
        &mut self,
        control: DisplayLevel,
        amount: i8,
        now: Instant,
        language: super::interface_language::InterfaceLanguage,
    ) -> Result<()> {
        self.refresh_now(now);
        let current = self
            .level(control)
            .ok_or_else(|| language.quick_display_text(control.unavailable_message()))?;
        let requested = (current as i32 + i32::from(amount)).clamp(0, LEVEL_MAX as i32) as u32;
        self.set(control, requested, language)
    }

    pub fn swipe(
        &mut self,
        control: DisplayLevel,
        dx: f32,
        language: super::interface_language::InterfaceLanguage,
    ) -> Result<()> {
        self.refresh_now(Instant::now());
        let current = self
            .level(control)
            .ok_or_else(|| language.quick_display_text(control.unavailable_message()))?;
        let movement = (dx / 48.0).round() as i32;
        let target = (current as i32 + movement).clamp(0, LEVEL_MAX as i32) as u32;
        self.set(control, target, language)
    }
}

impl Reader {
    pub(super) fn quick_display_items(&self) -> Vec<Item> {
        self.quick_display.poll(Instant::now());
        let current = self.controls;
        let language = current.interface_language;
        let label = |english: &str| language.quick_display_text(english);
        let mut items = Vec::new();
        // Under Primitive Launcher the theme is the launcher's: no light or dark switch here.
        if !self.under_launcher() {
            items.push(
                Item::new(
                    label("Interface palette"),
                    Action::SetReadingControls(crate::reading_controls::ReadingControls {
                        palette: current.palette.next(),
                        ..current
                    }),
                )
                .detail(label(current.palette.label())),
            );
        }
        if !self.under_launcher() {
            let orientation = self.displayed_reading_orientation();
            items.push(
                Item::new(
                    label("Screen orientation"),
                    Action::SetReadingOrientation(self.next_reading_orientation()),
                )
                .detail(label(orientation.label())),
            );
        } else if let Some(system) = &self.system_theme {
            // Launcher owns screen rotation. Show the shared preferences as
            // read-only status so Reader never saves a competing copy.
            system.refresh();
            let rotation = match system.rotation() {
                crate::reading_controls::LauncherRotation::Upright => label("Upright"),
                crate::reading_controls::LauncherRotation::UpsideDown => label("Upside down"),
            };
            items.push(Item::new(label("System rotation"), Action::Heading).detail(rotation));
            items.push(Item::new(label("Auto rotation"), Action::Heading).detail(
                if system.auto_rotation() {
                    label("On")
                } else {
                    label("Off")
                },
            ));
        }
        items.extend([
            Item::new(label("Refresh screen now"), Action::RefreshDisplay),
            Item::new(
                label("Reading status bar"),
                Action::Show(super::Screen::FooterSettings),
            )
            .detail(language.status_bar_mode_text(current.status_bar.label())),
        ]);
        for control in [DisplayLevel::FrontLight, DisplayLevel::Warmth] {
            if let Some(level) = self.quick_display.level(control) {
                let detail = format!("{level} / {LEVEL_MAX}");
                let (decrease, increase) = match control {
                    DisplayLevel::FrontLight => ("Front light −", "Front light +"),
                    DisplayLevel::Warmth => ("Warmth −", "Warmth +"),
                };
                items.push(
                    Item::new(label(decrease), Action::AdjustDisplayLevel(control, -1))
                        .detail(&detail),
                );
                items.push(
                    Item::new(label(increase), Action::AdjustDisplayLevel(control, 1))
                        .detail(&detail),
                );
            }
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_level_poll_updates_stale_values_and_respects_its_interval() {
        let start = Instant::now();
        let display = QuickDisplay {
            light: Cell::new(Some(4)),
            preferred_light: Cell::new(Some(4)),
            warmth: Cell::new(Some(7)),
            last_read: Cell::new(Some(start)),
            preference_path: None,
        };

        assert!(!display.poll_levels(start + Duration::from_millis(500), Some(9), Some(12)));
        assert_eq!(display.level(DisplayLevel::FrontLight), Some(4));
        assert!(display.poll_levels(start + SYSTEM_LEVEL_REFRESH, Some(9), Some(12)));
        assert_eq!(display.level(DisplayLevel::FrontLight), Some(9));
        assert_eq!(display.level(DisplayLevel::Warmth), Some(12));
        assert!(!display.poll_levels(start + SYSTEM_LEVEL_REFRESH, Some(9), Some(12)));
        assert_eq!(display.deadline(), start + SYSTEM_LEVEL_REFRESH * 2);
    }

    #[test]
    fn frontlight_toggle_restores_the_last_nonzero_level() {
        let start = Instant::now();
        let mut display = QuickDisplay {
            light: Cell::new(Some(13)),
            preferred_light: Cell::new(Some(13)),
            warmth: Cell::new(Some(0)),
            last_read: Cell::new(Some(start)),
            preference_path: None,
        };

        display
            .toggle_frontlight(
                start,
                super::super::interface_language::InterfaceLanguage::English,
            )
            .unwrap();
        assert_eq!(display.level(DisplayLevel::FrontLight), Some(0));
        display
            .toggle_frontlight(
                start,
                super::super::interface_language::InterfaceLanguage::English,
            )
            .unwrap();
        assert_eq!(display.level(DisplayLevel::FrontLight), Some(13));
    }

    #[test]
    fn frontlight_toggle_uses_a_moderate_level_when_started_off() {
        let start = Instant::now();
        let mut display = QuickDisplay {
            light: Cell::new(Some(0)),
            preferred_light: Cell::new(None),
            warmth: Cell::new(Some(0)),
            last_read: Cell::new(Some(start)),
            preference_path: None,
        };

        display
            .toggle_frontlight(
                start,
                super::super::interface_language::InterfaceLanguage::English,
            )
            .unwrap();
        assert_eq!(display.level(DisplayLevel::FrontLight), Some(8));
    }
}
