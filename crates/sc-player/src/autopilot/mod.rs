mod arm;
pub(crate) mod fetch;
mod source;
mod top_up;

use std::collections::HashSet;
use std::sync::Arc;

use sc_api::ApiError;
use sc_model::Track;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::AbortHandle;

use crate::event::EndReason;
use crate::player::{Player, PlayerWeak};
use crate::prefs::prefs;
use crate::recommend::{WaveAsk, WaveSeed, wave_weak};
use crate::types::QueueOrigin;

pub(crate) use fetch::segment;
pub(crate) use source::Source;

const LOCAL_PREFIX: &str = "local:tracks:";
const WAVE_LIMIT: usize = 20;
const RELATED_LIMIT: usize = 20;

pub(crate) type Shared = Arc<AsyncMutex<Source>>;

#[derive(Default)]
pub(crate) struct Pilot {
    pub session: u64,
    pub source: Option<Shared>,
    pub in_flight: Option<u64>,
    pub topping: Option<String>,
    pub timer: Option<AbortHandle>,
}

impl Player {
    pub(crate) fn reset_pilot(&self) {
        let mut pilot = self.pilot();
        pilot.session += 1;
        pilot.source = None;
        pilot.topping = None;
    }

    pub(crate) fn autopilot(&self, seed: Arc<Track>) {
        if self.inputs().director.is_some() {
            return;
        }
        let session = {
            let mut pilot = self.pilot();
            if pilot.in_flight == Some(pilot.session) {
                tracing::debug!("[Player] autopilot already in flight");
                return;
            }
            pilot.in_flight = Some(pilot.session);
            pilot.session
        };
        let weak = self.downgrade();
        self.0.runtime.spawn(async move {
            let ended = continue_from(&weak, &seed, session).await;
            let Some(player) = weak.upgrade() else {
                return;
            };
            {
                let mut pilot = player.pilot();
                if pilot.in_flight == Some(session) {
                    pilot.in_flight = None;
                }
            }
            if let Some(reason) = ended {
                player.stop(reason);
            }
        });
    }

    async fn play_context(&self, seed: &Arc<Track>, session: u64) -> bool {
        let Some(source) = self.pilot().source.clone() else {
            return false;
        };
        loop {
            let batch = match self.pull(&source, seed, session).await {
                Ok(batch) => batch,
                Err(_) if self.stale(seed, session) => return false,
                Err(error) => {
                    tracing::debug!(%error, "[Player] context source failed, wave next");
                    self.drop_source(&source);
                    return false;
                }
            };
            if !self.is_source(&source) {
                return !self.stale(seed, session)
                    && self.read(|state| state.queue.remaining() > 0)
                    && self.step_on();
            }
            if batch.is_empty() {
                tracing::debug!("[Player] context source is over, wave next");
                self.drop_source(&source);
                return false;
            }
            let fresh = self.unqueued(batch);
            let added = !fresh.is_empty();
            self.add(fresh, None);
            if self.stale(seed, session) {
                return false;
            }
            if added && self.step_on() {
                return true;
            }
        }
    }

    async fn pull(
        &self,
        source: &Shared,
        seed: &Arc<Track>,
        session: u64,
    ) -> Result<Vec<Track>, ApiError> {
        for delay in self.0.timing.source_retries.clone() {
            match self.next_page(source).await {
                Ok(batch) => return Ok(batch),
                Err(error) if self.stale(seed, session) => return Err(error),
                Err(error) => {
                    tracing::debug!(%error, ?delay, "[Player] context source failed, retry");
                    tokio::time::sleep(delay).await;
                    if self.stale(seed, session) {
                        return Err(error);
                    }
                }
            }
        }
        self.next_page(source).await
    }

    pub(crate) async fn next_page(&self, source: &Shared) -> Result<Vec<Track>, ApiError> {
        source.lock().await.next(self).await
    }

    fn stale(&self, seed: &Track, session: u64) -> bool {
        let live = self.pilot().session;
        live != session || self.read(|state| state.current_urn() != Some(seed.urn.as_str()))
    }

    pub(crate) fn set_source(&self, source: Option<Source>) -> Option<Shared> {
        let shared = source.map(|source| Arc::new(AsyncMutex::new(source)));
        self.pilot().source = shared.clone();
        shared
    }

    pub(crate) fn drop_source(&self, source: &Shared) {
        let mut pilot = self.pilot();
        if holds(&pilot, source) {
            pilot.source = None;
        }
    }

    pub(crate) fn is_source(&self, source: &Shared) -> bool {
        holds(&self.pilot(), source)
    }

    pub(crate) fn queued(&self, urn: &str) -> bool {
        self.read(|state| state.queue.contains(urn))
    }

    pub(crate) fn unqueued(&self, tracks: Vec<Track>) -> Vec<Track> {
        let known: HashSet<String> = self.read(|state| {
            state
                .queue
                .tracks
                .iter()
                .map(|track| track.urn.clone())
                .collect()
        });
        let mut seen = HashSet::new();
        tracks
            .into_iter()
            .filter(|track| !known.contains(&track.urn) && seen.insert(track.urn.clone()))
            .collect()
    }

    pub(crate) fn shown(&self, tracks: Vec<Track>) -> Vec<Track> {
        let inputs = self.inputs();
        tracks
            .into_iter()
            .filter(|track| inputs.shown(track))
            .collect()
    }
}

fn holds(pilot: &Pilot, source: &Shared) -> bool {
    pilot
        .source
        .as_ref()
        .is_some_and(|known| Arc::ptr_eq(known, source))
}

pub(crate) fn is_local(urn: &str) -> bool {
    urn.starts_with(LOCAL_PREFIX)
}

async fn continue_from(weak: &PlayerWeak, seed: &Arc<Track>, session: u64) -> Option<EndReason> {
    let player = weak.upgrade()?;
    if player.inputs().director.is_some()
        || player.play_context(seed, session).await
        || player.stale(seed, session)
    {
        return None;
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
    if player.inputs().director.is_some() || player.stale(seed, session) {
        return None;
    }
    if fresh.is_empty() {
        return Some(EndReason::NoContinuation);
    }
    player.add(fresh, Some(QueueOrigin::Auto));
    if player.step_on() {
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
    player.unqueued(player.shown(related))
}
