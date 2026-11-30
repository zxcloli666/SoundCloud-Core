use std::time::Duration;

use tokio::time::Instant;

use crate::api::Api;
use crate::event::ApiEvent;
use crate::window::Window;

const RATE_WINDOW: Duration = Duration::from_secs(15);
const RATE_BURST: usize = 3;

pub(crate) struct Trouble {
    rate: Window,
    open: bool,
}

impl Default for Trouble {
    fn default() -> Self {
        Self {
            rate: Window::new(RATE_WINDOW),
            open: false,
        }
    }
}

impl Trouble {
    fn rate_limited(&mut self, now: Instant) -> bool {
        if self.rate.hit(now) < RATE_BURST {
            return false;
        }
        self.rate.clear();
        self.open = true;
        true
    }

    fn worked(&mut self) -> bool {
        self.rate.clear();
        std::mem::take(&mut self.open)
    }
}

impl Api {
    pub(crate) fn note_rate_limit(&self) {
        if self.trouble().rate_limited(Instant::now()) {
            tracing::warn!("[Api] rate limit burst");
            self.emit(ApiEvent::RateLimited);
        }
    }

    pub(crate) fn note_rejected(&self) {
        self.trouble().open = true;
        self.emit(ApiEvent::SessionRejected);
    }

    pub(crate) fn note_success(&self, authenticated: bool) {
        if authenticated && self.trouble().worked() {
            self.emit(ApiEvent::SessionWorks);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_rate_limits_in_the_window_make_a_burst() {
        let start = Instant::now();
        let mut trouble = Trouble::default();
        assert!(!trouble.rate_limited(start));
        assert!(!trouble.rate_limited(start + Duration::from_secs(5)));
        assert!(trouble.rate_limited(start + Duration::from_secs(10)));
        assert!(!trouble.rate_limited(start + Duration::from_secs(11)));
    }

    #[test]
    fn spread_out_rate_limits_never_burst() {
        let start = Instant::now();
        let mut trouble = Trouble::default();
        for step in 0..6 {
            assert!(!trouble.rate_limited(start + Duration::from_secs(8 * step)));
        }
    }

    #[test]
    fn a_success_clears_the_count_and_reports_once() {
        let start = Instant::now();
        let mut trouble = Trouble::default();
        trouble.rate_limited(start);
        trouble.rate_limited(start);
        assert!(!trouble.worked());
        assert!(!trouble.rate_limited(start));
        trouble.open = true;
        assert!(trouble.worked());
        assert!(!trouble.worked());
    }
}
