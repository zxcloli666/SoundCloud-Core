use crate::autopilot::{continuation, is_local};
use crate::player::{Player, PlayerWeak};
use crate::prefs::prefs;
use crate::types::RepeatMode;

const MIN_UP_NEXT: usize = 3;

impl Player {
    pub(crate) fn schedule_top_up(&self) {
        if self.inputs().director.is_some() {
            return;
        }
        let weak = self.downgrade();
        let delay = self.0.timing.top_up_delay;
        let runtime = self.0.runtime.clone();
        let timer = self.0.runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            runtime.spawn(async move { top_up_weak(weak).await });
        });
        if let Some(old) = self.pilot().timer.replace(timer.abort_handle()) {
            old.abort();
        }
    }
}

async fn top_up_weak(weak: PlayerWeak) {
    let Some((seed, source, session)) = weak.upgrade().and_then(|player| {
        if player.library_wave() || player.inputs().director.is_some() {
            return None;
        }
        let (seed, remaining, repeat) = player.read(|state| {
            (
                state.current.clone(),
                state.queue.remaining(),
                state.queue.repeat,
            )
        });
        let seed = seed?;
        if is_local(&seed.urn) || repeat != RepeatMode::Off || remaining >= MIN_UP_NEXT {
            return None;
        }
        let autoplay = prefs(&player.0.app_store).autoplay;
        let mut pilot = player.pilot();
        if (pilot.source.is_some() && pilot.topping.is_some())
            || pilot.topping.as_deref() == Some(seed.urn.as_str())
        {
            return None;
        }
        if pilot.source.is_none() && !autoplay {
            return None;
        }
        pilot.topping = Some(seed.urn.clone());
        Some((seed, pilot.source.clone(), pilot.session))
    }) else {
        return;
    };
    if let Some(source) = &source {
        let mut cursor = source.lock().await;
        let Some(player) = weak.upgrade() else { return };
        if player.is_source(source)
            && player.inputs().director.is_none()
            && player.read(|state| {
                state.queue.repeat == RepeatMode::Off && state.queue.remaining() < MIN_UP_NEXT
            })
        {
            match cursor.next(&player).await {
                Ok(tracks) => {
                    player.append_candidates(tracks, Some(source), session, &seed.urn);
                }
                Err(error) => tracing::debug!(%error, "[Player] queue top-up failed"),
            }
        }
    } else {
        let tracks = continuation(&weak, &seed).await;
        let Some(player) = weak.upgrade() else { return };
        player.append_candidates(tracks, None, session, &seed.urn);
    }
    let Some(player) = weak.upgrade() else { return };
    let mut pilot = player.pilot();
    if pilot.session == session && pilot.topping.as_deref() == Some(seed.urn.as_str()) {
        pilot.topping = None;
    }
}
