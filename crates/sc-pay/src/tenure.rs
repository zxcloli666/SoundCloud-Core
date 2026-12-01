use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const MONTH_SEC: f64 = 2_629_800.0;
const TIER_MONTHS: [f64; 4] = [0.0, 3.0, 6.0, 12.0];
const MIN_RING: f64 = 0.02;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayTenure {
    pub months: u32,
    pub tier: u8,
    pub next_tier: Option<u8>,
    pub months_to_next: u32,
    pub progress_permille: u32,
    pub ring_permille: u32,
}

fn permille(share: f64) -> u32 {
    (share * 1000.0).round().max(0.0) as u32
}

pub fn tier_of(months: f64) -> u8 {
    if months >= TIER_MONTHS[3] {
        3
    } else if months >= TIER_MONTHS[2] {
        2
    } else if months >= TIER_MONTHS[1] {
        1
    } else {
        0
    }
}

pub fn tenure_of(since: Option<i64>, now_secs: i64) -> Option<PayTenure> {
    let since = since.filter(|&s| s > 0)?;
    let exact = ((now_secs - since) as f64 / MONTH_SEC).max(0.0);
    let tier = tier_of(exact);
    let months = exact.floor() as u32;
    if tier == 3 {
        return Some(PayTenure {
            months,
            tier,
            next_tier: None,
            months_to_next: 0,
            progress_permille: 1000,
            ring_permille: 1000,
        });
    }
    let next = tier + 1;
    let from = TIER_MONTHS[usize::from(tier)];
    let to = TIER_MONTHS[usize::from(next)];
    let progress = (exact - from) / (to - from);
    Some(PayTenure {
        months,
        tier,
        next_tier: Some(next),
        months_to_next: (to - exact).ceil() as u32,
        progress_permille: permille(progress),
        ring_permille: permille(progress.clamp(MIN_RING, 1.0)),
    })
}

pub fn tier_of_since(since: Option<i64>, now_secs: i64) -> u8 {
    tenure_of(since, now_secs).map_or(0, |t| t.tier)
}
