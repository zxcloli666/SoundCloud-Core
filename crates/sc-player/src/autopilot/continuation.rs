use std::sync::Arc;
use std::time::Duration;

use sc_model::Track;

use super::{Advance, Source, fetch, is_local};
use crate::event::EndReason;
use crate::player::{Player, PlayerWeak};
use crate::prefs::prefs;
use crate::recommend::{WaveAsk, WaveSeed, wave_weak};

const WAVE_LIMIT: usize = 20;
const RELATED_LIMIT: usize = 20;

pub(super) async fn continue_from(
    weak: &PlayerWeak,
    seed: &Arc<Track>,
    advance: Advance,
) -> Option<EndReason> {
    let player = weak.upgrade()?;
    if player.inputs().director.is_some()
        || player.stale(seed, advance)
        || player.play_context(seed, advance).await
        || player.stale(seed, advance)
    {
        return None;
    }
    if player.read(|state| state.queue.remaining() > 0) && player.step_on(seed, advance) {
        return None;
    }
    if player.library_wave() {
        player.0.queue_changed.send_replace(None);
        let mut updates = player.0.queue_changed.subscribe();
        player.read(|state| {
            player.0.queue.set(crate::PlayerQueue::of(state));
        });
        let wait = async {
            loop {
                let exhausted = *updates.borrow_and_update();
                if player.stale(seed, advance) || player.inputs().director.is_some() {
                    return None;
                }
                if player.read(|state| state.queue.tracks.is_empty()) {
                    return Some(EndReason::NoContinuation);
                }
                if player.read(|state| state.queue.remaining() > 0) && player.step_on(seed, advance)
                {
                    return None;
                }
                if exhausted == Some(player.queue_revision()) {
                    return Some(EndReason::NoContinuation);
                }
                updates.changed().await.ok()?;
            }
        };
        return tokio::time::timeout(Duration::from_secs(20), wait)
            .await
            .unwrap_or(Some(EndReason::NoContinuation));
    }
    let prefs = prefs(&player.0.app_store);
    if !prefs.autoplay {
        return Some(EndReason::AutoplayOff);
    }
    if is_local(&seed.urn) {
        return Some(EndReason::Local);
    }
    drop(player);
    tracing::debug!(urn = %seed.urn, "[Player] autopilot continues with the wave");
    let fresh = continuation(weak, seed).await;
    let player = weak.upgrade()?;
    if player.inputs().director.is_some() || player.stale(seed, advance) {
        return None;
    }
    if player.read(|state| state.queue.remaining() > 0) && player.step_on(seed, advance) {
        return None;
    }
    if fresh.is_empty() {
        return Some(EndReason::NoContinuation);
    }
    if !player.append_candidates(fresh, None, advance.session, &seed.urn)
        && player.stale(seed, advance)
    {
        return None;
    }
    if player.step_on(seed, advance) {
        None
    } else {
        Some(EndReason::NoContinuation)
    }
}

pub(crate) async fn continuation(weak: &PlayerWeak, seed: &Track) -> Vec<Track> {
    let ask = WaveAsk {
        seed: WaveSeed::Track(seed.urn.clone()),
        cursor: None,
        limit: WAVE_LIMIT,
        moments: false,
    };
    let batch = wave_weak(weak, ask).await;
    let Some((fresh, api)) = weak
        .upgrade()
        .map(|player| (player.unqueued(batch.tracks), player.0.api.clone()))
    else {
        return Vec::new();
    };
    if !fresh.is_empty() {
        return fresh;
    }
    tracing::debug!("[Player] wave is empty, related next");
    let related = match fetch::related(&api, &seed.urn, RELATED_LIMIT).await {
        Ok(related) => related,
        Err(error) => {
            tracing::debug!(%error, "[Player] related failed");
            Vec::new()
        }
    };
    let Some(player) = weak.upgrade() else {
        return Vec::new();
    };
    let hide_liked = prefs(&player.0.app_store).soundwave_hide_liked;
    player.unqueued(player.shown_wave(related, hide_liked))
}

impl Player {
    async fn play_context(&self, seed: &Arc<Track>, advance: Advance) -> bool {
        let Some(source) = self.pilot().source.clone() else {
            return false;
        };
        let mut stalled = 0;
        let mut retries = self.0.timing.source_retries.iter();
        loop {
            let mut cursor = source.lock().await;
            if self.stale(seed, advance) {
                return false;
            }
            if self.read(|state| self.has_next(state)) && self.step_on(seed, advance) {
                return true;
            }
            if !self.is_source(&source) {
                return false;
            }
            let batch = match cursor.next(self).await {
                Ok(batch) => batch,
                Err(_) if self.stale(seed, advance) => return false,
                Err(error) => {
                    if let Some(&delay) = retries.next() {
                        drop(cursor);
                        tracing::debug!(%error, ?delay, "[Player] context source failed, retry");
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    tracing::debug!(%error, "[Player] context source failed, wave next");
                    self.drop_source(&source);
                    return false;
                }
            };
            retries = self.0.timing.source_retries.iter();
            if batch.is_empty() {
                tracing::debug!("[Player] context source is over, wave next");
                self.drop_source(&source);
                return false;
            }
            let added = self.append_candidates(batch, Some(&source), advance.session, &seed.urn);
            if self.stale(seed, advance) {
                return false;
            }
            if added && self.step_on(seed, advance) {
                return true;
            }
            if !added {
                stalled += 1;
                if stalled >= 4 && matches!(*cursor, Source::Wave { .. }) {
                    self.drop_source(&source);
                    return false;
                }
            } else {
                stalled = 0;
            }
        }
    }
}
