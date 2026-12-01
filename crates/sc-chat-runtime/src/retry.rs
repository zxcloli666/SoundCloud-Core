const RETRY_MIN_MS: u64 = 2_000;
const RETRY_MAX_MS: u64 = 60_000;

pub(crate) const FLOOR_MS: u64 = RETRY_MIN_MS;

pub(crate) fn backoff(failures: u32) -> u64 {
    let exponent = failures.saturating_sub(1).min(5);
    let pause_ms = (RETRY_MIN_MS << exponent).min(RETRY_MAX_MS);
    spread(pause_ms, jitter(pause_ms * 2 / 5)).min(RETRY_MAX_MS)
}

pub(crate) fn busy(retry_ms: u64) -> u64 {
    let base = retry_ms.max(RETRY_MIN_MS);
    spread(base, jitter(base * 2 / 5))
}

pub(crate) fn clock(failures: u32) -> u64 {
    if failures <= 1 { 0 } else { backoff(failures) }
}

pub(crate) fn jitter(max_ms: u64) -> u64 {
    if max_ms == 0 {
        return 0;
    }
    let roll = sc_chat::sc_chat_wire::random_bytes::<8>()
        .map(u64::from_le_bytes)
        .unwrap_or(0);
    roll % (max_ms + 1)
}

pub(crate) fn spread(pause_ms: u64, roll_ms: u64) -> u64 {
    pause_ms - pause_ms / 5 + roll_ms.min(pause_ms * 2 / 5)
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
