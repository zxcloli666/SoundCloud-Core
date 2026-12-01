use std::sync::Arc;

use crate::autopilot::is_local;
use crate::player::Player;
use crate::prefs::prefs;
use crate::types::{QueueOrigin, RepeatMode};

const MIN_UP_NEXT: usize = 3;

impl Player {
    pub(crate) fn schedule_top_up(&self) {
        if self.inputs().director.is_some() {
            return;
        }
        let weak = Arc::downgrade(&self.0);
        let delay = self.0.timing.top_up_delay;
        let runtime = self.0.runtime.clone();
        let timer = self.0.runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let player = Player(inner);
            runtime.spawn(async move { player.top_up().await });
        });
        if let Some(old) = self.pilot().timer.replace(timer.abort_handle()) {
            old.abort();
        }
    }

    async fn top_up(&self) {
        if self.inputs().director.is_some() {
            return;
        }
        let (seed, remaining, repeat) = self.read(|state| {
            (
                state.current.clone(),
                state.queue.remaining(),
                state.queue.repeat,
            )
        });
        let Some(seed) = seed else {
            return;
        };
        if is_local(&seed.urn) || repeat != RepeatMode::Off || remaining >= MIN_UP_NEXT {
            return;
        }
        let prefs = prefs(&self.0.app_store);
        let source = {
            let mut pilot = self.pilot();
            if pilot.topping.as_deref() == Some(seed.urn.as_str()) {
                return;
            }
            if pilot.source.is_none() && !prefs.autoplay {
                return;
            }
            pilot.topping = Some(seed.urn.clone());
            pilot.source.clone()
        };
        let candidates = match &source {
            Some(source) => self.next_page(source).await,
            None => Ok(self.continuation(&seed).await),
        };
        let still = self.inputs().director.is_none()
            && match &source {
                Some(source) => self.is_source(source),
                None => self.read(|state| state.current_urn() == Some(&seed.urn)),
            };
        match candidates {
            Ok(candidates) if still => {
                let fresh = self.unqueued(candidates);
                let origin = source.is_none().then_some(QueueOrigin::Auto);
                self.add(fresh, origin);
            }
            Ok(_) => {}
            Err(error) => tracing::debug!(%error, "[Player] queue top-up failed"),
        }
        let mut pilot = self.pilot();
        if pilot.topping.as_deref() == Some(seed.urn.as_str()) {
            pilot.topping = None;
        }
    }
}
