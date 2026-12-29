//! Reader's two existing light adjustments, with the Launcher's row layout,
//! device levels and icons. The system shade itself stays with Launcher.
use super::{Action, Bars, GUTTER, Item, MIN_TARGET, ReadingControls, Target, Visual};
use crate::app::quick_display::{DisplayLevel, QuickDisplay};
use primitive_app::kindle_device::LEVEL_MAX;
use primitive_ui::{BLACK, Canvas, Layout, PAPER, Rect, SECONDARY, TextStyle, icons};

pub(super) struct Level {
    control: DisplayLevel,
    value: u32,
    row: Rect,
    meter: Rect,
    title: &'static str,
    rtl: bool,
    large: bool,
}

impl Bars {
    pub(super) fn light_rows(
        &mut self,
        y: i32,
        items: Vec<(usize, Item)>,
        controls: &ReadingControls,
        focus: Option<usize>,
        display: &QuickDisplay,
    ) -> i32 {
        let layout = Layout::new(self.width as u32, 0, 4, 5);
        let height = layout.quick_row(0).h;
        // Keep the 72 px glyphs inside 100 px targets. The gesture area of
        // the meter begins exactly where the minus target ends.
        let side = GUTTER - (MIN_TARGET - layout.quick_minus(0).w) / 2;
        let mut used = 0;
        for (ordinal, item) in items {
            let Action::AdjustDisplayLevel(control, delta) = item.action else {
                continue;
            };
            let Some(value) = display.level(control) else {
                continue;
            };
            let meter = if let Some(level) = self.lights.iter().find(|l| l.control == control) {
                level.meter
            } else {
                let row = Rect::new(0, y + used, self.width, height);
                let x = side + MIN_TARGET;
                let meter = Rect::new(x, row.bottom() - MIN_TARGET, self.width - x * 2, MIN_TARGET);
                let name = match control {
                    DisplayLevel::FrontLight => "Front light",
                    DisplayLevel::Warmth => "Warmth",
                };
                self.lights.push(Level {
                    control,
                    value,
                    row,
                    meter,
                    title: controls.interface_language.text(name),
                    rtl: self.rtl,
                    large: controls.large_toolbar,
                });
                used += height;
                meter
            };
            let x = if delta > 0 { meter.right() } else { side };
            let hit = Rect::new(x, meter.y, MIN_TARGET, MIN_TARGET);
            if focus == Some(ordinal) {
                self.menu_focus = Some(self.horizontal(hit));
            }
            self.push_visual(
                hit,
                &item.title,
                Target::Invoke(item.action),
                false,
                Visual::LightStep(delta > 0),
            );
        }
        used
    }

    pub(super) fn light_at(&self, x: f32, y: f32) -> Option<DisplayLevel> {
        self.lights
            .iter()
            .find(|l| l.row.contains(x, y))
            .map(|l| l.control)
    }

    pub(super) fn light_tap(&self, x: f32, y: f32) -> Option<Action> {
        self.lights.iter().find_map(|l| {
            meter_value(l.meter, x, y, l.rtl).map(|value| Action::SetDisplayLevel(l.control, value))
        })
    }
}

pub(super) fn draw(canvas: &mut Canvas, levels: &[Level]) {
    for l in levels {
        let icon = match l.control {
            DisplayLevel::FrontLight => icons::SUN,
            DisplayLevel::Warmth => icons::WARMTH,
        };
        let row = l.row;
        let start = |x, w| {
            if l.rtl {
                row.right() - x - w
            } else {
                row.x + x
            }
        };
        canvas.icon(
            Rect::new(start(GUTTER, 40), row.y + 10, 40, 40),
            icon,
            BLACK,
        );
        let w = row.w - GUTTER * 2 - 150;
        let title = TextStyle::new(if l.large { 36 } else { 30 });
        canvas.text(
            Rect::new(start(GUTTER + 56, w), row.y + 10, w, 48),
            l.title,
            if l.rtl { title.right() } else { title },
        );
        let number = TextStyle::new(if l.large { 32 } else { 26 }).ink(SECONDARY);
        canvas.text(
            Rect::new(start(row.w - GUTTER - 90, 90), row.y + 14, 90, 44),
            &l.value.to_string(),
            if l.rtl { number } else { number.right() },
        );
        draw_meter(canvas, l.meter, l.value, l.rtl);
    }
}

/// 24 adjustment steps, including a selectable zero at the start like
/// Layout::quick_step. Both the full preferences list and the overlay use it.
pub(in crate::app) fn meter_value(rect: Rect, x: f32, y: f32, rtl: bool) -> Option<u32> {
    if !rect.contains(x, y) {
        return None;
    }
    let pixel = x.floor() as i32 - rect.x;
    let offset = if rtl { rect.w - 1 - pixel } else { pixel };
    Some((offset as u32 * (LEVEL_MAX + 1)) / rect.w as u32)
}

pub(in crate::app) fn draw_meter(canvas: &mut Canvas, rect: Rect, level: u32, rtl: bool) {
    let pressed = canvas.control_pressed(rect, false);
    let steps = (LEVEL_MAX + 1) as i32;
    let height = rect.h.min(72);
    let y = rect.y + (rect.h - height) / 2;
    let gap = (rect.w / steps / 3).clamp(0, 3);
    for n in 0..steps {
        let left = (n * rect.w + steps - 1) / steps;
        let right = ((n + 1) * rect.w + steps - 1) / steps;
        let width = right - left - if n + 1 < steps { gap } else { 0 };
        if width <= 0 {
            continue;
        }
        let x = if rtl {
            rect.right() - left - width
        } else {
            rect.x + left
        };
        let segment = Rect::new(x, y, width, height);
        let filled = (n as u32 <= level) != pressed;
        canvas.panel(
            segment,
            width.min(12) / 2,
            2,
            if filled { BLACK } else { PAPER },
        );
    }
}

/// The parent registers the same 100 px control as other buttons in its view.
pub(in crate::app) fn draw_step(canvas: &mut Canvas, rect: Rect, plus: bool, pressed: bool) {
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
        Reader, Screen, TopGroup,
        interface_language::InterfaceLanguage,
        selection_viewport_tests::{canvas, press, tap},
        tests::Fixture,
    };
    use crate::session::ReadingViewport;
    use primitive_app::{App, Change, HEIGHT, WIDTH};
    use primitive_ui::Input;

    #[test]
    fn meter_matches_tools_at_all_levels_and_mirrors_touch_in_rtl() {
        let layout = Layout::new(WIDTH, HEIGHT, 4, 5);
        let bar = layout.quick_bar(0);
        for offset in 0..bar.w {
            let x = (bar.x + offset) as f32;
            let y = (bar.y + bar.h / 2) as f32;
            let expected = layout.quick_step(0, x, y);
            assert_eq!(meter_value(bar, x, y, false), expected);
            assert_eq!(
                meter_value(bar, (bar.right() - 1 - offset) as f32, y, true),
                expected
            );
        }
        assert_eq!(
            meter_value(bar, bar.right() as f32, bar.y as f32, true),
            None
        );
    }

    #[test]
    fn light_rows_collapse_unsupported_levels_and_keep_original_menu_focus() {
        let fixture = Fixture::new();
        let app = fixture.app();
        let mut bars = Bars {
            width: WIDTH as i32,
            ..Default::default()
        };
        let items = app
            .quick_display_items()
            .into_iter()
            .enumerate()
            .filter(|(_, i)| {
                matches!(
                    i.action,
                    Action::AdjustDisplayLevel(DisplayLevel::Warmth, _)
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(items.len(), 2);
        let focus = items[1].0;
        let used = bars.light_rows(100, items, &app.controls, Some(focus), &app.quick_display);
        assert_eq!(used, Layout::new(WIDTH, HEIGHT, 4, 5).quick_row(0).h);
        assert_eq!(bars.lights.len(), 1);
        assert_eq!(bars.lights[0].control, DisplayLevel::Warmth);
        assert_eq!(bars.menu_focus, Some(bars.buttons[1].rect));
        assert_eq!(bars.light_at(50., 99.), None);
        assert_eq!(bars.light_at(50., 100.), Some(DisplayLevel::Warmth));
    }

    #[test]
    fn meter_taps_swipes_and_step_feedback_keep_the_current_page() {
        let fixture = Fixture::new();
        let fonts = [
            "NotoSans-Regular.ttf",
            "NotoSans-Bold.ttf",
            "NotoSansArabic-Regular.ttf",
        ]
        .map(|name| crate::test_fixture(&format!("fonts/{name}")));
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.to_vec()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let position = app.current_history_location();
        let mut frame = canvas(&app, ReadingViewport::PORTRAIT);
        for (rtl, language) in [
            (false, InterfaceLanguage::English),
            (true, InterfaceLanguage::Arabic),
        ] {
            app.controls.interface_language = language;
            app.show(Screen::BookTools);
            app.top_group = Some(TopGroup::Settings);
            let bars = app.reading_bars();
            assert_eq!(bars.lights.len(), 2);
            for level in &bars.lights {
                let meter = level.meter;
                assert!(meter.h >= MIN_TARGET);
                press(&app, &mut frame, meter, rtl);
                let y = (meter.y + meter.h / 2) as f32;
                let zero = if rtl { meter.right() - 1 } else { meter.x };
                assert_eq!(app.input(Input::Tap(zero as f32, y)), Change::Partial);
                assert_eq!(app.quick_display.level(level.control), Some(0));
                let dx = if rtl { -96. } else { 96. };
                assert!(
                    app.swipe_display_control(
                        Input::Swipe {
                            dx,
                            dy: 0.,
                            start_y: y
                        },
                        (meter.x + meter.w / 2) as f32
                    )
                    .is_some()
                );
                assert_eq!(app.quick_display.level(level.control), Some(2));
                for button in &bars.buttons {
                    let Target::Invoke(Action::AdjustDisplayLevel(control, delta)) = &button.target
                    else {
                        continue;
                    };
                    if *control != level.control {
                        continue;
                    }
                    let rect = button.rect;
                    assert!(rect.w >= MIN_TARGET && rect.h >= MIN_TARGET);
                    assert!(rect.right() <= meter.x || rect.x >= meter.right());
                    press(&app, &mut frame, rect, rtl);
                    let before = app.quick_display.level(*control).unwrap();
                    tap(&mut app, rect);
                    assert_eq!(
                        app.quick_display.level(*control),
                        Some(before.saturating_add_signed(i32::from(*delta)))
                    );
                }
            }
            assert_eq!(app.top_group, Some(TopGroup::Settings));
            assert_eq!(app.current_history_location(), position);
        }
    }
}
