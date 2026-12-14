//! KOReader-style fixed-page zoom-overlap controls and exact-value editing.
use super::{step_buttons::StepButtons, *};

const DECREASE: Rect = Rect::new(48, LIST_Y + 286, 352, 112);
const CURRENT: Rect = Rect::new(424, LIST_Y + 286, 416, 112);
const INCREASE: Rect = Rect::new(864, LIST_Y + 286, 352, 112);

impl Reader {
    fn is_zoom_overlap_editor(&self) -> bool {
        matches!(
            self.screen,
            Screen::NumberingValue(
                NumberField::GestureZoomOverlap(_, _) | NumberField::ProfileZoomOverlap(_, _, _)
            )
        )
    }

    fn zoom_overlap_value(&self) -> Result<u8> {
        self.editor
            .string()
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|&value| value <= 84)
            .ok_or_else(|| "Enter zoom overlap from 0% to 84%".into())
    }

    pub(super) fn zoom_overlap_input(&mut self, input: Input) -> Option<Change> {
        if !self.is_zoom_overlap_editor() {
            return None;
        }
        let layout = self.numeric_layout();
        let [decrease, _, increase] = layout.steps([DECREASE, CURRENT, INCREASE], false);
        let Some(delta) = StepButtons::new(decrease, increase).delta(input, 5) else {
            return None;
        };
        Some(match self.zoom_overlap_value() {
            Ok(value) => {
                let value = (i16::from(value) + delta).clamp(0, 84) as u8;
                self.editor.text = value.to_string().chars().collect();
                self.editor.caret = self.editor.text.len();
                self.notice = None;
                Change::Partial
            }
            Err(error) => self.report(error),
        })
    }

    pub(super) fn draw_zoom_overlap_editor(&self, canvas: &mut Canvas) {
        if !self.is_zoom_overlap_editor() {
            return;
        }
        let layout = self.numeric_layout();
        let [decrease, current, increase] = layout.steps([DECREASE, CURRENT, INCREASE], false);
        StepButtons::new(decrease, increase).draw(canvas);
        let value = self
            .editor
            .string()
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|&value| value <= 84)
            .map_or_else(|| "Overlap".to_owned(), |value| format!("{value}%"));
        canvas.button(current, &value, false, false);
        canvas.text(
            layout.detail(Rect::new(48, LIST_Y + 428, 1168, 150), false),
            "Tap −/+ for 1%; hold for 5%. Enter 0–84% and press Set.",
            CAPTION.lines(2),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::Fixture;

    fn center(rect: Rect) -> (f32, f32) {
        ((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32)
    }

    #[test]
    fn overlap_editor_matches_stock_one_and_five_percent_steps_and_bounds() {
        let fixture = Fixture::new();
        let pdf = fixture.root.join("Zoom overlap steps.pdf");
        std::fs::write(&pdf, crate::fixed::tests::document()).unwrap();
        let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
        let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
        app.open_path(&pdf).unwrap();

        let gesture = crate::app::gestures::Gesture::TapBottomLeft;
        let target = PageJumpTarget::Gesture(gesture);
        let field = NumberField::GestureZoomOverlap(target, ZoomOverlapAxis::Horizontal);
        app.gestures
            .set(
                gesture,
                crate::app::gestures::Binding::SetZoomOverlapHorizontal(40),
            )
            .unwrap();
        app.show(Screen::NumberingValue(field));
        let [decrease, _, increase] = app
            .numeric_layout()
            .steps([DECREASE, CURRENT, INCREASE], false);

        let (x, y) = center(decrease);
        assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
        assert_eq!(app.editor.string(), "39");
        let (x, y) = center(increase);
        assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
        assert_eq!(app.editor.string(), "44");

        app.editor.text = "83".chars().collect();
        let (x, y) = center(increase);
        assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
        assert_eq!(app.editor.string(), "84");
        assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
        assert_eq!(app.editor.string(), "84");

        app.editor.text = "1".chars().collect();
        let (x, y) = center(decrease);
        assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
        assert_eq!(app.editor.string(), "0");
    }
}
