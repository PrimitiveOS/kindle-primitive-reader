//! The Type section has one size control. Its bar uses the book's size presets,
//! while the two ends adjust in half steps and the number opens exact entry.
use super::{
    Action, Bars, Button, Canvas, ConfigRow, MIN_TARGET, Rect, Target, TextStyle, Visual,
    option_defaults,
};
use crate::Settings;
use crate::app::bar_icons::EDIT;
use crate::logical_font::PRESETS;
use primitive_ui::{BLACK, PAPER};

#[derive(Clone, Copy)]
pub(super) struct Size {
    owner: u64,
    pub(super) logical: Option<f64>,
    // Preserve physical-pixel preferences saved before logical sizing.
    pixels: f32,
    half_step_px: f32,
}

impl Size {
    pub(super) fn new(owner: u64, settings: Settings, pending: Option<f64>) -> Self {
        Self {
            owner,
            logical: pending.or(settings.logical_font_size),
            pixels: settings.font_size,
            half_step_px: settings.font_scale.physical_delta(0.5),
        }
    }

    fn readout(self) -> String {
        self.logical
            .map_or_else(|| format!("{} px", self.pixels), |size| size.to_string())
    }

    fn level(self) -> f64 {
        self.logical
            .unwrap_or_else(|| f64::from(self.pixels / (self.half_step_px * 2.)))
    }

    pub(super) fn step(self, settings: Settings, delta: f64) -> Action {
        match self.logical {
            Some(value) => Action::ApplyLogicalFont(self.owner, (value + delta).clamp(12., 255.)),
            None => Action::Text(Settings {
                font_size: (self.pixels + self.half_step_px * (delta * 2.) as f32).clamp(20., 100.),
                ..settings
            }),
        }
    }
}

/// Treat the segmented track as one touch control, like Tools' level meter.
/// Tap and hold use the same hit rectangles, including gaps and mirrored edges.
pub(super) struct Meter {
    pub(super) track: Rect,
    pub(super) size: Size,
    rtl: bool,
    default: Option<usize>,
}

impl Meter {
    pub(super) fn segment(&self, index: usize) -> Rect {
        let track = self.track;
        let edge = |n: usize| (track.w * n as i32) / PRESETS.len() as i32;
        let left = edge(index);
        let right = edge(index + 1);
        let x = if self.rtl {
            track.right() - right
        } else {
            track.x + left
        };
        Rect::new(x, track.y, right - left, track.h)
    }

    pub(super) fn tap(&self, x: f32, y: f32) -> Option<Target> {
        if !self.track.contains(x, y) {
            return None;
        }
        let i = (0..PRESETS.len()).find(|&i| self.segment(i).contains(x, y))?;
        let value = f64::from(PRESETS[i]);
        let action = Action::ApplyLogicalFont(self.size.owner, value);
        Some(if self.size.logical == Some(value) {
            Target::Current(action)
        } else {
            Target::Apply(action, None)
        })
    }

    pub(super) fn draw(&self, canvas: &mut Canvas) {
        let pressed = canvas.control_pressed(self.track, false);
        let y = self.track.y + (self.track.h - 72) / 2;
        for (index, preset) in PRESETS.into_iter().enumerate() {
            let slot = self.segment(index);
            let rect = Rect::new(slot.x + 2, y, slot.w - 4, 72);
            let filled = (f64::from(preset) <= self.size.level()) != pressed;
            canvas.panel(rect, 12, 2, if filled { BLACK } else { PAPER });
            if self.default == Some(index) {
                // The short marker below the track stays visible on both sides
                // of the filled edge and cannot obscure the current value.
                canvas.fill(
                    Rect::new(rect.x + 6, rect.bottom() + 5, rect.w - 12, 5),
                    BLACK,
                );
            }
        }
    }
}

impl Bars {
    pub(super) fn hold_font_step(&self, x: f32, y: f32, settings: Settings) -> Option<Action> {
        let meter = self.font_meter.as_ref()?;
        let button = self
            .buttons
            .iter()
            .find(|button| button.rect.contains(x, y))?;
        let Visual::Stepper(plus) = button.visual else {
            return None;
        };
        Some(meter.size.step(settings, if plus { 4. } else { -4. }))
    }

    pub(super) fn font_row(
        &mut self,
        row: ConfigRow,
        size: Size,
        bounds: Rect,
        option: &(String, String),
    ) {
        let h = bounds.h / 2;
        let exact_width = 256;
        let readout = Rect::new(bounds.right() - exact_width, bounds.y, exact_width, h);
        let label = self.horizontal(Rect::new(bounds.x, bounds.y, bounds.w - exact_width, h));
        let mut info = option_defaults::OptionInfo::for_row(&row, option);
        info.current = Some(size.readout());
        self.option_info.push((label, info));
        self.row_labels.push((label, row.label));
        let y = bounds.y + h;
        let track = self.horizontal(Rect::new(
            bounds.x + MIN_TARGET,
            y,
            bounds.w - 2 * MIN_TARGET,
            h,
        ));
        let mut meter = Meter {
            track,
            size,
            rtl: self.rtl,
            default: None,
        };
        for (index, choice) in row.choices.into_iter().enumerate() {
            if let Some(plus) = choice.stepper {
                let x = if plus {
                    bounds.right() - MIN_TARGET
                } else {
                    bounds.x
                };
                self.push_visual(
                    Rect::new(x, y, MIN_TARGET, h),
                    &choice.title,
                    Target::Apply(choice.action, choice.feedback),
                    false,
                    Visual::Stepper(plus),
                );
            } else if !choice.live {
                self.buttons.push(Button {
                    rect: self.horizontal(readout),
                    label: choice.title,
                    detail: Some(size.readout()),
                    selected: false,
                    visual: Visual::ExactFont(self.rtl),
                    target: Target::Invoke(choice.action),
                });
            } else {
                if choice.default {
                    meter.default = Some(index);
                }
                if let Some(patch) = choice.default_patch {
                    self.value_holds.push((
                        meter.segment(index),
                        option_defaults::DefaultPrompt {
                            option: option.0.clone(),
                            value: choice.title,
                            patch,
                        },
                    ));
                }
            }
        }
        self.font_meter = Some(meter);
    }
}

pub(super) fn draw_readout(
    canvas: &mut Canvas,
    rect: Rect,
    value: &str,
    size: i32,
    rtl: bool,
    pressed: bool,
) {
    let ink = if pressed { PAPER } else { BLACK };
    if pressed {
        canvas.panel(rect.inset(6), 16, 2, BLACK);
    }
    let glyph = 40;
    let icon_x = if rtl {
        rect.x + 16
    } else {
        rect.right() - 16 - glyph
    };
    canvas.icon(
        Rect::new(icon_x, rect.y + (rect.h - glyph) / 2, glyph, glyph),
        EDIT,
        ink,
    );
    let width = rect.w - glyph - 48;
    let x = if rtl {
        icon_x + glyph + 12
    } else {
        rect.x + 20
    };
    let mut px = size + 6;
    while px > 24 && canvas.measure(value, px) > width - 10 {
        px -= 2;
    }
    let h = px * 5 / 4;
    let style = TextStyle::new(px).bold().ink(ink);
    canvas.text(
        Rect::new(x, rect.y + (rect.h - h) / 2, width, h + 4),
        value,
        if rtl { style } else { style.right() },
    );
}

/// The parent registers the same 100 px control as other buttons in its view.
pub(super) fn draw_step(canvas: &mut Canvas, rect: Rect, plus: bool, pressed: bool) {
    let x = rect.x + rect.w / 2;
    let y = rect.y + rect.h / 2;
    let ink = if pressed { PAPER } else { BLACK };
    canvas.pill(Rect::new(x - 36, y - 36, 72, 72), 2, 255 - ink);
    canvas.fill(Rect::new(x - 18, y - 2, 36, 4), ink);
    if plus {
        canvas.fill(Rect::new(x - 2, y - 18, 4, 36), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        BarPanel, Reader, Screen, interface_language::InterfaceLanguage, tests::Fixture,
    };
    use primitive_app::{App, Change};
    use primitive_ui::Input;

    #[test]
    fn every_track_pixel_taps_the_corresponding_preset_and_mirrors_in_arabic() {
        let size = Size::new(123, Settings::default(), Some(22.25));
        let track = Rect::new(151, 1240, 944, 104);
        assert_eq!(size.readout(), "22.25");
        for rtl in [false, true] {
            let meter = Meter {
                track,
                size,
                rtl,
                default: Some(3),
            };
            let mut covered = 0;
            for (i, preset) in PRESETS.into_iter().enumerate() {
                let cell = meter.segment(i);
                if rtl {
                    assert_eq!(cell.right(), track.right() - covered);
                } else {
                    assert_eq!(cell.x, track.x + covered);
                }
                covered += cell.w;
                for pixel in cell.x..cell.right() {
                    assert!(
                        matches!(meter.tap(pixel as f32 + 0.5,track.y as f32), Some(Target::Apply(Action::ApplyLogicalFont(123,value),None)) if value==f64::from(preset))
                    );
                }
            }
            assert_eq!(covered, track.w);
            assert!(meter.tap((track.x - 1) as f32, track.y as f32).is_none());
            assert!(meter.tap(track.right() as f32, track.y as f32).is_none());
        }
    }

    #[test]
    fn one_size_control_supports_taps_swipes_steps_custom_values_and_holds() {
        let fixture = Fixture::new();
        let mut app = Reader::open(
            &fixture.root,
            &fixture.state,
            vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        )
        .unwrap();
        app.open_path(&fixture.book).unwrap();
        let id = app.active.as_ref().unwrap().id;
        let logical = |app: &Reader| {
            app.active
                .as_ref()
                .unwrap()
                .reading
                .config
                .settings
                .logical_font_size
        };
        app.apply_logical_font(id, 22.25).unwrap();
        app.open_menu_search_panel(BarPanel::Text);
        let tap = |app: &mut Reader, r: Rect| {
            app.input(Input::Tap((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32))
        };
        let more = app.reading_button("More");
        assert_eq!(tap(&mut app, more), Change::Partial);
        assert_eq!(app.editor.string(), "22.25");
        app.input(Input::PageBack);
        let larger = app.reading_button("Larger text");
        let smaller = app.reading_button("Smaller text");
        tap(&mut app, larger);
        assert_eq!(logical(&app), Some(22.75));
        tap(&mut app, smaller);
        assert_eq!(logical(&app), Some(22.25));
        for (button, value) in [(larger, 26.25), (smaller, 22.25)] {
            app.input(Input::LongTap(
                (button.x + 50) as f32,
                (button.y + 50) as f32,
            ));
            assert_eq!(logical(&app), Some(value));
        }
        for language in [InterfaceLanguage::English, InterfaceLanguage::Arabic] {
            app.controls.interface_language = language;
            let meter = app.reading_bars().font_meter.unwrap();
            tap(&mut app, meter.segment(4));
            assert_eq!(logical(&app), Some(24.));
            let middle = (meter.track.x + meter.track.w / 2) as f32;
            let swipe = Input::Swipe {
                dx: if language.is_rtl() { -96. } else { 96. },
                dy: 0.,
                start_y: (meter.track.y + 50) as f32,
            };
            assert_eq!(app.swipe(swipe, middle), Change::Partial);
            assert_eq!(logical(&app), Some(25.));
            assert_eq!(app.screen, Screen::BookTools);
            assert_eq!(app.reading_panel, Some(BarPanel::Text));
        }
        app.controls.interface_language = InterfaceLanguage::English;
        let title = app.reading_row_help_rect("Font size");
        assert_eq!(
            app.input(Input::LongTap((title.x + 30) as f32, (title.y + 50) as f32)),
            Change::Partial
        );
        assert_eq!(
            app.option_info.as_ref().unwrap().current.as_deref(),
            Some("25")
        );
        app.input(Input::PageBack);
        let size = app.reading_bars().font_meter.unwrap().segment(7);
        assert_eq!(
            app.input(Input::LongTap((size.x + 20) as f32, (size.y + 50) as f32)),
            Change::Partial
        );
        let prompt = app.option_default_prompt.as_ref().unwrap();
        assert_eq!(prompt.option, "Font size");
        assert_eq!(prompt.value, "30");
        assert_eq!(logical(&app), Some(25.));
    }
}
