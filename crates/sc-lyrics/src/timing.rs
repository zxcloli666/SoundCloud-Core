use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Timing {
    pub retry: Duration,
    pub poll_fast: Duration,
    pub poll_fast_window: Duration,
    pub poll_slow: Duration,
    pub poll_limit: Duration,
    pub background: Duration,
    pub own_retry: Duration,
    pub find_debounce: Duration,
    pub find_fresh: Duration,
    pub align_poll: Duration,
    pub align_poll_limit: usize,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            retry: Duration::from_secs(1),
            poll_fast: Duration::from_secs(3),
            poll_fast_window: Duration::from_secs(30),
            poll_slow: Duration::from_secs(10),
            poll_limit: Duration::from_secs(180),
            background: Duration::from_secs(30),
            own_retry: Duration::from_secs(30),
            find_debounce: Duration::from_millis(450),
            find_fresh: Duration::from_secs(300),
            align_poll: Duration::from_secs(12),
            align_poll_limit: 25,
        }
    }
}
