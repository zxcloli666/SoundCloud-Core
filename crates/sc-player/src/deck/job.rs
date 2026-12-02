use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sc_audio::{Crossfade, Engine, Error as AudioError, Input, LoadOptions};
use sc_cache::{Cache, CacheWeak, Priority, TrackCacheEntry};
use sc_model::Track;
use tokio::sync::mpsc::UnboundedSender;

use super::copy::Copies;
use super::local::LocalFiles;
use super::preload::ask_of;
use super::race::Race;
use super::run::Msg;
use crate::autopilot::is_local;
use crate::inputs::StartGate;
use crate::player::{Player, PlayerWeak};

pub(crate) const SUPERSEDED: &str = "a newer track replaced this load";

#[derive(Clone)]
pub(crate) struct Kit {
    pub player: Player,
    pub engine: Engine,
    pub cache: Cache,
    pub copies: Copies,
    pub local: Option<Arc<dyn LocalFiles>>,
    pub epoch: Arc<AtomicU64>,
    pub tx: UnboundedSender<Msg>,
}

#[derive(Clone)]
pub(crate) struct Loader {
    pub player: PlayerWeak,
    pub engine: Engine,
    pub cache: CacheWeak,
    pub copies: Copies,
    pub local: Option<Arc<dyn LocalFiles>>,
    pub epoch: Arc<AtomicU64>,
    pub tx: UnboundedSender<Msg>,
}

pub(crate) struct Job {
    pub epoch: u64,
    pub track: Arc<Track>,
    pub file: Arc<Track>,
    pub start: f64,
    pub paused: bool,
    pub crossfade: Option<Crossfade>,
    pub race: Option<Race>,
    pub gate: Option<StartGate>,
}

pub(crate) struct Fetched {
    pub file: Arc<Track>,
    pub entry: TrackCacheEntry,
    pub hit: bool,
}

pub(crate) struct Loaded {
    pub fetched: Fetched,
    pub duration: Option<f64>,
}

impl Kit {
    pub(crate) fn current(&self, epoch: u64) -> bool {
        self.epoch.load(Ordering::SeqCst) == epoch
    }

    pub(crate) fn loader(&self) -> Loader {
        Loader {
            player: self.player.downgrade(),
            engine: self.engine.clone(),
            cache: self.cache.downgrade(),
            copies: self.copies.clone(),
            local: self.local.clone(),
            epoch: self.epoch.clone(),
            tx: self.tx.clone(),
        }
    }
}

impl Loader {
    pub(crate) fn current(&self, epoch: u64) -> bool {
        self.epoch.load(Ordering::SeqCst) == epoch
    }

    pub(crate) fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
    }

    pub(crate) async fn run(self, job: Job) {
        let result = self.load(&job).await;
        self.send(Msg::Done {
            epoch: job.epoch,
            result,
        });
    }

    async fn load(&self, job: &Job) -> Result<Loaded, String> {
        if is_local(&job.track.urn) {
            return self.load_local(job).await;
        }
        let fetched = self.fetch(job).await?;
        if !self.current(job.epoch) {
            return Err(SUPERSEDED.into());
        }
        let options = LoadOptions {
            start_paused: job.paused,
            cache_key: Some(fetched.file.urn.clone()),
            crossfade: job.crossfade.filter(|_| fetched.hit),
        };
        let loaded = match self.engine.load(path_of(&fetched.entry), options).await {
            Err(AudioError::Read { .. }) => {
                tracing::warn!(urn = %fetched.file.urn, "[Deck] cached file vanished, asking the cache again");
                let entry = self.ensure(&fetched.file).await?;
                let options = LoadOptions {
                    start_paused: job.paused,
                    cache_key: Some(fetched.file.urn.clone()),
                    crossfade: None,
                };
                self.engine.load(path_of(&entry), options).await
            }
            loaded => loaded,
        }
        .map_err(|error| {
            if matches!(error, AudioError::Decode(_)) {
                tracing::warn!(urn = %fetched.file.urn, "[Deck] the cached file does not decode, dropping it");
                if let Some(cache) = self.cache.upgrade() {
                    cache.remove_cached(&fetched.file.urn);
                }
            }
            error.to_string()
        })?;
        self.start_at(job);
        self.pass_gate(job).await?;
        Ok(Loaded {
            fetched,
            duration: loaded.duration,
        })
    }

    pub(crate) fn start_at(&self, job: &Job) {
        if job.start > 0.0
            && let Err(error) = self.engine.seek(job.start)
        {
            tracing::warn!("[Deck] start at {:.1}s failed: {error}", job.start);
        }
    }

    pub(crate) async fn pass_gate(&self, job: &Job) -> Result<(), String> {
        let Some(gate) = &job.gate else {
            return Ok(());
        };
        self.send(Msg::Gating { epoch: job.epoch });
        let start_at = gate(job.track.urn.clone()).await;
        if !self.current(job.epoch) {
            return Err(SUPERSEDED.into());
        }
        if let Some(pos) = start_at
            && pos.is_finite()
            && pos >= 0.0
            && (pos - job.start).abs() >= 0.01
            && let Err(error) = self.engine.seek(pos)
        {
            tracing::warn!("[Deck] gated seek to {pos:.1}s failed: {error}");
        }
        Ok(())
    }

    async fn fetch(&self, job: &Job) -> Result<Fetched, String> {
        if let Some(cache) = self.cache.upgrade()
            && let Some(entry) = cache.get_cache_entry(&job.file.urn)
        {
            return Ok(Fetched {
                file: job.file.clone(),
                entry,
                hit: true,
            });
        }
        self.send(Msg::Downloading { epoch: job.epoch });
        match &job.race {
            Some(race) => self.race(job, race).await,
            None => Ok(Fetched {
                file: job.file.clone(),
                entry: self.ensure(&job.file).await?,
                hit: false,
            }),
        }
    }

    pub(crate) async fn ensure(&self, file: &Track) -> Result<TrackCacheEntry, String> {
        self.spawn_ensure(file)
            .await
            .map_err(|error| error.to_string())?
    }

    pub(crate) fn spawn_ensure(
        &self,
        file: &Track,
    ) -> tokio::task::JoinHandle<Result<TrackCacheEntry, String>> {
        let cache = self.cache.clone();
        let urn = file.urn.clone();
        let ask = ask_of(file);
        tokio::spawn(async move {
            let Some(cache) = cache.upgrade() else {
                return Err(SUPERSEDED.into());
            };
            cache.ensure(&urn, &ask, Priority::Playback).await
        })
    }
}

fn path_of(entry: &TrackCacheEntry) -> Input {
    Input::Path(PathBuf::from(&entry.path))
}
