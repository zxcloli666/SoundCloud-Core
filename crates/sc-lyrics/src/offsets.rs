use serde::{Deserialize, Serialize};

pub const OFFSET_STEP: f64 = 0.5;
pub const OFFSET_MAX: f64 = 15.0;
pub const OFFSET_KEEP: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Offset {
    pub urn: String,
    pub seconds: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Offsets {
    pub entries: Vec<Offset>,
}

pub fn clamp_offset(value: f64) -> f64 {
    let limited = value.clamp(-OFFSET_MAX, OFFSET_MAX);
    (limited * 10.0 + 0.5).floor() / 10.0
}

pub fn step_offset(current: f64, direction: i32) -> f64 {
    clamp_offset(current + f64::from(direction.signum()) * OFFSET_STEP)
}

impl Offsets {
    pub fn get(&self, urn: &str) -> f64 {
        self.entries
            .iter()
            .find(|entry| entry.urn == urn)
            .map_or(0.0, |entry| entry.seconds)
    }

    pub fn set(&mut self, urn: &str, value: f64) {
        self.entries.retain(|entry| entry.urn != urn);
        let seconds = clamp_offset(value);
        if seconds == 0.0 {
            return;
        }
        let extra = (self.entries.len() + 1).saturating_sub(OFFSET_KEEP);
        self.entries.drain(..extra);
        self.entries.push(Offset {
            urn: urn.to_owned(),
            seconds,
        });
    }
}
