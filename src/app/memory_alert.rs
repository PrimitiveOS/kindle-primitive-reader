//! Low-frequency resident-memory checks for long reading sessions.
use primitive_app::Change;
use primitive_ui::{Canvas, Input, Rect, Sheet, SheetAction};
use std::time::{Duration, Instant};

use super::Reader;

#[derive(Default)]
pub(super) struct Monitor {
    next_check: Option<Instant>,
}

impl Monitor {
    pub(super) fn new(enabled: bool, now: Instant) -> Self {
        Self {
            next_check: enabled.then_some(now),
        }
    }

    pub(super) fn configure(&mut self, enabled: bool, now: Instant) {
        self.next_check = enabled.then_some(now);
    }

    pub(super) fn reschedule(&mut self, interval_minutes: u8, now: Instant) {
        if self.next_check.is_some() {
            self.next_check =
                Some(now + Duration::from_secs(u64::from(interval_minutes.clamp(1, 60)) * 60));
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.next_check
    }

    pub(super) fn poll(
        &mut self,
        now: Instant,
        memory_mib: Option<u64>,
        threshold_mib: u16,
        interval_minutes: u8,
    ) -> Option<u64> {
        if !self.next_check.is_some_and(|deadline| deadline <= now) {
            return None;
        }
        self.next_check =
            Some(now + Duration::from_secs(u64::from(interval_minutes.clamp(1, 60)) * 60));
        memory_mib.filter(|usage| *usage >= u64::from(threshold_mib))
    }
}

impl Reader {
    fn memory_alert_sheet(&self) -> Sheet<'_> {
        let (width, height) = self.reading_viewport().dimensions();
        Sheet::centered(
            Rect::new(0, 0, width as i32, height as i32),
            "High memory usage",
            &self.memory_alert_detail,
            "Exit Reader",
        )
    }

    pub(super) fn draw_memory_alert_confirmation(&self, canvas: &mut Canvas) {
        if self.memory_alert_confirmation {
            self.memory_alert_sheet().draw(canvas, None);
        }
    }

    pub(super) fn memory_alert_confirmation_input(&mut self, input: Input) -> Option<Change> {
        if !self.memory_alert_confirmation || matches!(input, Input::Sleep | Input::Wake) {
            return None;
        }
        let action = match input {
            Input::Tap(x, y) => self.memory_alert_sheet().hit(x, y),
            Input::PageBack => Some(SheetAction::Cancel),
            _ => None,
        };
        let Some(action) = action else {
            return Some(Change::None);
        };
        self.memory_alert_confirmation = false;
        self.memory_alert_detail.clear();
        self.notice = None;
        Some(match action {
            SheetAction::Confirm => self.exit(),
            SheetAction::Cancel => Change::Partial,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_repeats_each_interval_while_high_and_stops_below_threshold() {
        let start = Instant::now();
        let mut monitor = Monitor::new(true, start);
        assert_eq!(monitor.poll(start, Some(100), 100, 5), Some(100));
        assert_eq!(
            monitor.poll(start + Duration::from_secs(60), Some(180), 100, 5),
            None
        );
        assert_eq!(
            monitor.poll(start + Duration::from_secs(5 * 60), Some(180), 100, 5),
            Some(180)
        );
        assert_eq!(
            monitor.poll(start + Duration::from_secs(10 * 60), Some(99), 100, 5),
            None
        );
        assert_eq!(
            monitor.poll(start + Duration::from_secs(15 * 60), Some(100), 100, 5),
            Some(100)
        );
    }

    #[test]
    fn disabled_or_unavailable_memory_does_not_warn_and_interval_is_bounded() {
        let start = Instant::now();
        let mut monitor = Monitor::default();
        assert_eq!(monitor.poll(start, Some(500), 20, 1), None);
        monitor.configure(true, start);
        assert_eq!(monitor.poll(start, None, 20, 0), None);
        assert_eq!(monitor.deadline(), Some(start + Duration::from_secs(60)));
        monitor.reschedule(30, start);
        assert_eq!(
            monitor.deadline(),
            Some(start + Duration::from_secs(30 * 60))
        );
        monitor.configure(false, start);
        assert_eq!(monitor.deadline(), None);
    }
}

#[cfg(test)]
mod reader_tests {
    use crate::app::tests::Fixture;
    use primitive_app::Change;
    use primitive_ui::Input;

    #[test]
    fn memory_warning_settings_are_available_and_disabled_by_default() {
        let fixture = Fixture::new();
        let reader = fixture.app();
        assert!(!reader.controls.high_memory_alert);
        assert_eq!(reader.memory_alert_items().len(), 3);
    }

    #[test]
    fn memory_warning_can_be_dismissed_without_exiting_reader() {
        let fixture = Fixture::new();
        let mut reader = fixture.app();
        reader.memory_alert_confirmation = true;
        reader.memory_alert_detail = "High resident memory".into();

        assert_eq!(
            reader.memory_alert_confirmation_input(Input::PageBack),
            Some(Change::Partial)
        );
        assert!(!reader.memory_alert_confirmation);
    }
}
