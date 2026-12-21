use sc_chat::{ChatError, ChatPhase, Millis};
use serde::{Deserialize, Serialize};

use crate::Inner;
use crate::halt::Halt;
use crate::retry;

const WINDOW_MS: Millis = 24 * 3_600_000;
const RECHECK_MS: u64 = 5 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum DeviceLimit {
    Daily { opens_by: Millis },
    Cap { devices_max: u32 },
}

impl Inner {
    pub(crate) fn limited(&self, error: &ChatError, devices_max: u32) -> Option<Halt> {
        let known = self.status.read(|status| status.device_limit);
        let limit = next_limit(error, known, self.clock.now_ms(), devices_max)?;
        tracing::info!(?limit, "chat device sign-in is limited");
        self.status
            .update(|status| status.device_limit = Some(limit));
        Some(limit_wait())
    }

    pub(crate) fn unlimited(&self) {
        self.status.update(|status| status.device_limit = None);
    }
}

pub(crate) fn next_limit(
    error: &ChatError,
    known: Option<DeviceLimit>,
    now: Millis,
    devices_max: u32,
) -> Option<DeviceLimit> {
    match error {
        ChatError::RequestLimit => Some(DeviceLimit::Daily {
            opens_by: opens_by(known, now),
        }),
        ChatError::DeviceCap => Some(DeviceLimit::Cap { devices_max }),
        _ => None,
    }
}

pub(crate) fn opens_by(known: Option<DeviceLimit>, now: Millis) -> Millis {
    match known {
        Some(DeviceLimit::Daily { opens_by }) if opens_by > now => opens_by,
        _ => now + WINDOW_MS,
    }
}

pub(crate) fn limit_wait() -> Halt {
    let pause = retry::spread(RECHECK_MS, retry::jitter(RECHECK_MS * 2 / 5));
    Halt::Wait(ChatPhase::Starting, pause)
}

#[cfg(test)]
#[path = "limit_tests.rs"]
mod tests;
