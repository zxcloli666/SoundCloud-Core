use std::time::Duration;

use tokio::time::Instant;

use crate::window::Window;

const WINDOW: Duration = Duration::from_secs(60);
const THRESHOLD: usize = 3;
const COOLDOWN: Duration = Duration::from_secs(60);
const RE_ARM: Duration = Duration::from_secs(120);

pub(crate) struct Degraded {
    bad: Window,
    until: Option<Instant>,
}

impl Default for Degraded {
    fn default() -> Self {
        Self {
            bad: Window::new(WINDOW),
            until: None,
        }
    }
}

impl Degraded {
    pub(crate) fn active(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }

    pub(crate) fn until(&self) -> Option<Instant> {
        self.until
    }

    pub(crate) fn mark(&mut self, now: Instant) -> Instant {
        self.bad.clear();
        let until = now + COOLDOWN;
        self.until = Some(until);
        until
    }

    pub(crate) fn note_bad(&mut self, now: Instant) -> Option<Instant> {
        let threshold = self.threshold(now);
        if self.bad.hit(now) < threshold {
            return None;
        }
        Some(self.mark(now))
    }

    fn threshold(&self, now: Instant) -> usize {
        let fresh = self
            .until
            .is_some_and(|until| now.saturating_duration_since(until) < RE_ARM);
        if fresh { 1 } else { THRESHOLD }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn three_bad_answers_in_a_minute_degrade_main_for_a_minute() {
        let start = Instant::now();
        let mut degraded = Degraded::default();
        assert!(degraded.note_bad(start).is_none());
        assert!(degraded.note_bad(at(start, 20)).is_none());
        assert_eq!(degraded.note_bad(at(start, 40)), Some(at(start, 100)));
        assert!(degraded.active(at(start, 99)));
        assert!(!degraded.active(at(start, 100)));
    }

    #[test]
    fn bad_answers_spread_wider_than_the_window_do_not_degrade() {
        let start = Instant::now();
        let mut degraded = Degraded::default();
        for step in 0..5 {
            assert!(degraded.note_bad(at(start, 35 * step)).is_none());
        }
        assert!(!degraded.active(at(start, 200)));
    }

    #[test]
    fn the_half_open_check_needs_one_bad_answer_after_expiry() {
        let start = Instant::now();
        let mut degraded = Degraded::default();
        degraded.mark(start);
        assert!(!degraded.active(at(start, 61)));
        assert_eq!(degraded.note_bad(at(start, 70)), Some(at(start, 130)));
        assert!(degraded.active(at(start, 71)));
    }

    #[test]
    fn a_main_healthy_through_the_re_arm_window_needs_three_again() {
        let start = Instant::now();
        let mut degraded = Degraded::default();
        degraded.mark(start);
        assert!(degraded.note_bad(at(start, 60 + 121)).is_none());
        assert!(degraded.note_bad(at(start, 60 + 122)).is_none());
        assert!(degraded.note_bad(at(start, 60 + 123)).is_some());
    }

    #[test]
    fn a_bad_answer_while_degraded_extends_the_cooldown() {
        let start = Instant::now();
        let mut degraded = Degraded::default();
        degraded.mark(start);
        assert_eq!(degraded.note_bad(at(start, 30)), Some(at(start, 90)));
    }
}
