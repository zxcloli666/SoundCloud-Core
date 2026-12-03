use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Timing {
    pub poll_timeout: Duration,
    pub quick_timeout: Duration,
    pub clock_warmup_samples: usize,
    pub clock_refresh: Duration,
    pub backoff_base: Duration,
    pub backoff_max: Duration,
    pub open_refresh: Duration,
    pub barrier_timeout: Duration,
    pub gate_timeout: Duration,
    pub start_lead_ms: i64,
    pub heartbeat: Duration,
    pub host_drift_ms: f64,
    pub drift_check: Duration,
    pub align_cooldown: Duration,
    pub notice_cooldown: Duration,
    pub handoff_banner: Duration,
    pub tail_slack_sec: f64,
    pub tail_cut_ms: u64,
    pub profile_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll_timeout: Duration::from_secs(35),
            quick_timeout: Duration::from_secs(12),
            clock_warmup_samples: 3,
            clock_refresh: Duration::from_secs(60),
            backoff_base: Duration::from_secs(1),
            backoff_max: Duration::from_secs(15),
            open_refresh: Duration::from_secs(20),
            barrier_timeout: Duration::from_secs(8),
            gate_timeout: Duration::from_secs(15),
            start_lead_ms: 700,
            heartbeat: Duration::from_secs(15),
            host_drift_ms: 600.0,
            drift_check: Duration::from_secs(1),
            align_cooldown: Duration::from_millis(2_500),
            notice_cooldown: Duration::from_secs(3),
            handoff_banner: Duration::from_secs(8),
            tail_slack_sec: 4.0,
            tail_cut_ms: 50,
            profile_timeout: Duration::from_secs(30),
        }
    }
}

impl Timing {
    pub fn backoff(&self, failures: u32) -> Duration {
        let shift = failures.min(10);
        let mult = 1u32.checked_shl(shift).unwrap_or(u32::MAX);
        self.backoff_base.saturating_mul(mult).min(self.backoff_max)
    }
}
