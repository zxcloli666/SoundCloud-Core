use std::time::Duration;

use crate::error::ApiError;

const RECOVERY_BASE_MS: f64 = 2_000.0;
const RECOVERY_PER_QUERY_MS: f64 = 250.0;
const RECOVERY_MAX_MS: f64 = 15_000.0;
const RETRY_AFTER_SPREAD: f64 = 0.5;
const RETRY_MAX_MS: u64 = 30_000;

pub fn recovery_delay(active_queries: usize, random: f64) -> Duration {
    let spread =
        (RECOVERY_BASE_MS + active_queries as f64 * RECOVERY_PER_QUERY_MS).min(RECOVERY_MAX_MS);
    Duration::from_millis((random * spread).round() as u64)
}

pub fn retry_after(seconds: u64, random: f64) -> Duration {
    let ms = seconds as f64 * 1000.0 * (1.0 + random * RETRY_AFTER_SPREAD);
    Duration::from_millis(ms.round() as u64)
}

pub fn retry_delay(failures: u32, error: &ApiError, random: f64) -> Duration {
    match error.shed() {
        Some(seconds) => retry_after(seconds, random),
        None => Duration::from_millis(
            1000u64
                .saturating_mul(2u64.saturating_pow(failures))
                .min(RETRY_MAX_MS),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shed(seconds: u64) -> ApiError {
        ApiError::Status {
            status: 503,
            body: String::new(),
            retry_after: Some(seconds),
        }
    }

    #[test]
    fn recovery_spreads_with_the_number_of_queries_up_to_a_cap() {
        assert_eq!(recovery_delay(0, 1.0), Duration::from_millis(2_000));
        assert_eq!(recovery_delay(8, 1.0), Duration::from_millis(4_000));
        assert_eq!(recovery_delay(1_000, 1.0), Duration::from_millis(15_000));
        assert_eq!(recovery_delay(8, 0.0), Duration::ZERO);
        assert_eq!(recovery_delay(8, 0.5), Duration::from_millis(2_000));
    }

    #[test]
    fn retry_after_adds_up_to_half_on_top() {
        assert_eq!(retry_after(10, 0.0), Duration::from_secs(10));
        assert_eq!(retry_after(10, 1.0), Duration::from_secs(15));
        assert_eq!(retry_after(4, 0.25), Duration::from_millis(4_500));
    }

    #[test]
    fn a_shed_answer_waits_its_retry_after_and_others_back_off() {
        assert_eq!(retry_delay(0, &shed(20), 0.0), Duration::from_secs(20));
        let plain = ApiError::Status {
            status: 500,
            body: String::new(),
            retry_after: Some(20),
        };
        assert_eq!(retry_delay(0, &plain, 0.0), Duration::from_secs(1));
        assert_eq!(retry_delay(3, &plain, 0.0), Duration::from_secs(8));
        assert_eq!(retry_delay(10, &plain, 0.0), Duration::from_secs(30));
        assert_eq!(retry_delay(64, &plain, 0.0), Duration::from_secs(30));
    }
}
