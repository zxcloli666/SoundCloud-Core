use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use chrono::{DateTime, Datelike};

#[async_trait]
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;

    async fn sleep(&self, ms: u64);

    fn now_secs(&self) -> i64 {
        (self.now_ms() / 1_000) as i64
    }

    fn now_ym(&self, tz_offset: i32) -> (i32, u32) {
        ym_from_secs(self.now_secs(), tz_offset)
    }
}

pub struct SystemClock;

#[async_trait]
impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64)
    }

    async fn sleep(&self, ms: u64) {
        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
    }
}

pub fn ymd_from_secs(secs: i64, tz_offset: i32) -> (i32, u32, u32) {
    DateTime::from_timestamp(secs - i64::from(tz_offset) * 60, 0)
        .map(|dt| (dt.year(), dt.month(), dt.day()))
        .unwrap_or((1970, 1, 1))
}

pub fn ym_from_secs(secs: i64, tz_offset: i32) -> (i32, u32) {
    DateTime::from_timestamp(secs - i64::from(tz_offset) * 60, 0)
        .map(|dt| (dt.year(), dt.month()))
        .unwrap_or((1970, 1))
}

#[cfg(test)]
mod tests {
    use super::ym_from_secs;

    #[test]
    fn the_month_follows_the_local_zone() {
        let utc_dec_31_22h = 1_798_754_400;
        assert_eq!(ym_from_secs(utc_dec_31_22h, 0), (2026, 12));
        assert_eq!(ym_from_secs(utc_dec_31_22h, -180), (2027, 1));
        assert_eq!(ym_from_secs(utc_dec_31_22h - 3_600 * 22, 300), (2026, 12));
    }
}
