use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::eq::Equalizer;
use crate::fx::Fx;
use crate::speed::Speed;

pub const TRACK_SOUND_CAP: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TrackSound {
    pub speed: Speed,
    pub eq: Equalizer,
    pub fx: Fx,
    #[serde(alias = "usedAt")]
    pub used_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Active {
    pub urn: String,
    pub baseline: Speed,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub struct Tracks {
    pub overrides: BTreeMap<String, TrackSound>,
    pub active: Option<Active>,
}

impl Tracks {
    pub(crate) fn current(&self) -> Option<&TrackSound> {
        let active = self.active.as_ref()?;
        self.overrides.get(&active.urn)
    }

    pub(crate) fn current_mut(&mut self) -> Option<&mut TrackSound> {
        let active = self.active.as_ref()?;
        let sound = self.overrides.get_mut(&active.urn)?;
        sound.used_at = now_ms();
        Some(sound)
    }

    pub(crate) fn keep(&mut self, urn: &str, sound: TrackSound) {
        let used_at = now_ms().max(sound.used_at);
        self.overrides
            .insert(urn.to_owned(), TrackSound { used_at, ..sound });
        self.trim(urn);
    }

    pub(crate) fn trim(&mut self, kept: &str) {
        let extra = self.overrides.len().saturating_sub(TRACK_SOUND_CAP);
        if extra == 0 {
            return;
        }
        let mut stale: Vec<(u64, String)> = self
            .overrides
            .iter()
            .filter(|(urn, _)| urn.as_str() != kept)
            .map(|(urn, sound)| (sound.used_at, urn.clone()))
            .collect();
        stale.sort();
        for (_, urn) in stale.into_iter().take(extra) {
            self.overrides.remove(&urn);
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}
