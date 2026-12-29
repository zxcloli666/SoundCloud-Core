use super::{Advance, fetch, is_local};
use crate::event::EndReason;
use crate::player::PlayerWeak;
use crate::prefs::prefs;
use crate::recommend::{WaveAsk, WaveSeed, wave_weak};

use sc_model::Track;
use std::sync::Arc;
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
        let mut updates = player.0.queue_changed.subscribe();
        player.read(|state| {
            if state.queue.remaining() > 0 {
                player.0.queue.set(crate::PlayerQueue::of(state));
            }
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
        return tokio::time::timeout(std::time::Duration::from_secs(20), wait)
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
    let Some((fresh, api)) = weak.upgrade().map(|player| {
        (
            player.wave_picks(batch.tracks, &player.tracks(), true),
            player.0.api.clone(),
        )
    }) else {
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
    player.wave_picks(related, &player.tracks(), true)
}
