use crate::autopilot::{continuation, is_local};
use crate::player::{Player, PlayerWeak};
use crate::prefs::prefs;
use crate::types::{QueueOrigin, RepeatMode};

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
    let Some((seed, source)) = weak.upgrade().and_then(|player| {
        if player.inputs().director.is_some() {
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
        if pilot.topping.as_deref() == Some(seed.urn.as_str()) {
            return None;
        }
        if pilot.source.is_none() && !autoplay {
            return None;
        }
        pilot.topping = Some(seed.urn.clone());
        Some((seed, pilot.source.clone()))
    }) else {
        return;
    };
    let candidates = match &source {
        Some(source) => {
            let Some(player) = weak.upgrade() else {
                return;
            };
            player.next_page(source).await
        }
        None => Ok(continuation(&weak, &seed).await),
    };
    let Some(player) = weak.upgrade() else {
        return;
    };
    let still = player.inputs().director.is_none()
        && match &source {
            Some(source) => player.is_source(source),
            None => player.read(|state| state.current_urn() == Some(&seed.urn)),
        };
    match candidates {
        Ok(candidates) if still => {
            let fresh = player.unqueued(candidates);
            let origin = source.is_none().then_some(QueueOrigin::Auto);
            player.add(fresh, origin);
        }
        Ok(_) => {}
        Err(error) => tracing::debug!(%error, "[Player] queue top-up failed"),
    }
    let mut pilot = player.pilot();
    if pilot.topping.as_deref() == Some(seed.urn.as_str()) {
        pilot.topping = None;
    }
}
