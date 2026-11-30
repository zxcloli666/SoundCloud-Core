use std::sync::Arc;

use sc_cache::{Ask, Entry, PlaybackQuality};
use sc_model::{StorageQuality, Track};
use sc_settings::AUDIO_CACHE_OFF;
use tokio::time::Instant;

use super::Deck;
use super::copy::length;
use crate::autopilot::is_local;

const AHEAD: usize = 3;

impl Deck {
    pub(crate) fn schedule_preload(&mut self) {
        self.preload_at = Some(Instant::now() + self.pace.preload_delay);
    }

    pub(crate) fn preload_now(&mut self) {
        if self.settings.audio_cache_limit_mb == AUDIO_CACHE_OFF || self.current.is_none() {
            return;
        }
        let upcoming: Vec<Arc<Track>> = {
            let state = self.kit.player.state();
            let inputs = self.kit.player.inputs();
            let from = state.queue.next_slot().unwrap_or(state.queue.tracks.len());
            state
                .queue
                .tracks
                .iter()
                .skip(from)
                .filter(|track| !is_local(&track.urn) && !inputs.skips(track))
                .take(AHEAD)
                .cloned()
                .collect()
        };
        let entries: Vec<Entry> = upcoming
            .iter()
            .map(|track| {
                let file = self.file_for(track);
                Entry {
                    urn: file.urn.clone(),
                    ask: ask_of(&file),
                }
            })
            .collect();
        if !entries.is_empty() {
            self.kit.cache.preload(entries);
        }
    }

    pub(crate) fn file_for(&self, track: &Arc<Track>) -> Arc<Track> {
        let copy = self
            .kit
            .copies
            .known_copy(track, self.settings.play_alt_uploads);
        match copy {
            Some(copy) if self.kit.cache.get_cache_entry(&track.urn).is_none() => copy,
            _ => track.clone(),
        }
    }
}

pub(crate) fn ask_of(track: &Track) -> Ask {
    let stored = track
        .scd_meta
        .as_ref()
        .and_then(|meta| meta.storage_quality);
    Ask {
        duration_ms: Some(u64::from(length(track))),
        storage_quality: stored.and_then(|quality| match quality {
            StorageQuality::Sq => Some(PlaybackQuality::Sq),
            StorageQuality::Hq => Some(PlaybackQuality::Hq),
            StorageQuality::Uq => Some(PlaybackQuality::Uq),
            StorageQuality::Unknown => None,
        }),
        quality: None,
    }
}
