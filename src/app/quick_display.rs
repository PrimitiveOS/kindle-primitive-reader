use super::{Action, Item, Reader};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DisplayLevel {
    FrontLight,
    Warmth,
}
// Optional footer indicators only. Quick Settings owns lighting changes.
pub(super) struct QuickDisplay {
    #[cfg(all(target_os = "linux", target_arch = "arm", not(test)))]
    sampled: std::cell::Cell<Option<(std::time::Instant, Option<u32>, Option<u32>)>>,
    #[cfg(not(all(target_os = "linux", target_arch = "arm", not(test))))]
    pub(super) levels: (Option<u32>, Option<u32>),
}
impl QuickDisplay {
    pub(super) fn new() -> Self {
        Self {
            #[cfg(all(target_os = "linux", target_arch = "arm", not(test)))]
            sampled: Default::default(),
            #[cfg(not(all(target_os = "linux", target_arch = "arm", not(test))))]
            levels: (Some(12), Some(0)),
        }
    }
    pub(super) fn level(&self, control: DisplayLevel) -> Option<u32> {
        #[cfg(all(target_os = "linux", target_arch = "arm", not(test)))]
        let (_, light, warmth) = {
            use primitive_app::kindle_device::{light_level, warmth_level};
            self.sampled
                .get()
                .filter(|(t, _, _)| t.elapsed().as_secs() == 0)
                .unwrap_or_else(|| {
                    let sample = (std::time::Instant::now(), light_level(), warmth_level());
                    self.sampled.set(Some(sample));
                    sample
                })
        };
        #[cfg(not(all(target_os = "linux", target_arch = "arm", not(test))))]
        let (light, warmth) = self.levels;
        match control {
            DisplayLevel::FrontLight => light,
            DisplayLevel::Warmth => warmth,
        }
    }
}
impl Reader {
    pub(super) fn quick_display_items(&self) -> Vec<Item> {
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
        items
    }
}
