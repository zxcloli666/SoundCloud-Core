use crate::autopilot::{continuation, is_local};
use crate::player::{Player, PlayerWeak};
use crate::prefs::prefs;
use crate::types::RepeatMode;

const MIN_UP_NEXT: usize = 3;

struct ToppingGuard {
    weak: PlayerWeak,
    session: u64,
    urn: String,
}

impl Drop for ToppingGuard {
    fn drop(&mut self) {
        if let Some(player) = self.weak.upgrade() {
            let mut pilot = player.pilot();
            if pilot.session == self.session && pilot.topping.as_deref() == Some(self.urn.as_str())
            {
                pilot.topping = None;
            }
        }
    }
}

impl Player {
    pub(crate) fn schedule_top_up(&self) {
        let mut pilot = self.pilot();
        if let Some(old) = pilot.timer.take() {
            old.abort();
        }
        let delay = self.0.timing.top_up_delay;
        let weak = self.downgrade();
        let task = self.0.runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            let Some(player) = weak.upgrade() else {
                return;
            };
            player.0.runtime.spawn(top_up_weak(weak));
        });
        pilot.timer = Some(task.abort_handle());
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
        if repeat != RepeatMode::Off || remaining >= MIN_UP_NEXT || is_local(&seed.urn) {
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
    let _guard = ToppingGuard {
        weak: weak.clone(),
        session,
        urn: seed.urn.clone(),
    };
    if let Some(source) = &source {
        let mut cursor = source.lock().await;
        let Some(player) = weak.upgrade() else {
            return;
        };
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
        let Some(player) = weak.upgrade() else {
            return;
        };
        player.append_candidates(tracks, None, session, &seed.urn);
    }
}
