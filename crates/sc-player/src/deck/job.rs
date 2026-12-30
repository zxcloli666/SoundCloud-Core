use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sc_audio::{Crossfade, Engine, Error as AudioError, Input, LoadOptions};
use sc_cache::{
    Cache, CacheWeak, DownloadSource, PlaybackQuality, PlaybackSource, TrackCacheEntry,
};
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
    pub source: PlaybackSource,
    pub hit: bool,
}

pub(crate) struct LoadedMeta {
    pub file: Arc<Track>,
    pub quality: Option<PlaybackQuality>,
    pub source: Option<DownloadSource>,
    pub accepted_short: bool,
    pub hit: bool,
}

pub(crate) struct Loaded {
    pub meta: LoadedMeta,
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
        let (meta, loaded) = self.load_source(job, fetched).await?;
        self.pass_gate(job).await?;
        Ok(Loaded {
            meta,
            duration: loaded.duration,
        })
    }

    async fn load_source(
        &self,
        job: &Job,
        fetched: Fetched,
    ) -> Result<(LoadedMeta, sc_audio::Loaded), String> {
        match fetched.source {
            PlaybackSource::Cached(entry) => {
                self.load_cached(job, fetched.file, entry, fetched.hit, true)
                    .await
            }
            PlaybackSource::Live(stream) => self.load_live(job, fetched.file, stream).await,
        }
    }

    async fn load_cached(
        &self,
        job: &Job,
        file: Arc<Track>,
        entry: TrackCacheEntry,
        hit: bool,
        allow_retry: bool,
    ) -> Result<(LoadedMeta, sc_audio::Loaded), String> {
        let crossfade = job.crossfade.filter(|_| hit);
        let options = LoadOptions {
            start_paused: job.paused,
            cache_key: Some(file.urn.clone()),
            crossfade,
        };
        let load_res = if job.start > 0.0 && crossfade.is_some() {
            self.engine
                .load_at(
                    path_of(&entry),
                    options,
                    sc_audio::StartAt::BestEffort(std::time::Duration::from_secs_f64(job.start)),
                )
                .await
        } else {
            self.engine.load(path_of(&entry), options).await
        };
        match load_res {
            Ok(loaded) => {
                if crossfade.is_none() {
                    self.start_at(job);
                }
                let meta = LoadedMeta {
                    file,
                    quality: entry.quality,
                    source: entry.source,
                    accepted_short: entry.accepted_short,
                    hit,
                };
                Ok((meta, loaded))
            }
            Err(AudioError::Read { .. }) if allow_retry => {
                tracing::warn!(urn = %file.urn, "[Deck] cached file vanished, asking the cache again");
                let source = self.open_playback(&file).await?;
                if !self.current(job.epoch) {
                    return Err(SUPERSEDED.into());
                }
                match source {
                    PlaybackSource::Cached(entry) => {
                        Box::pin(self.load_cached(job, file, entry, false, false)).await
                    }
                    PlaybackSource::Live(stream) => self.load_live(job, file, stream).await,
                }
            }
            Err(error) => Err(self.decode_error(&file.urn, error)),
        }
    }

    pub(crate) fn decode_error(&self, urn: &str, error: AudioError) -> String {
        if matches!(error, AudioError::Decode(_)) {
            tracing::warn!(urn = %urn, "[Deck] the cached file does not decode, dropping it");
            if let Some(cache) = self.cache.upgrade() {
                cache.remove_cached(urn);
            }
        }
        error.to_string()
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
        {
            let engine = self.engine.clone();
            match tokio::task::spawn_blocking(move || engine.seek(pos)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::warn!("[Deck] gated seek to {pos:.1}s failed: {error}"),
                Err(error) => tracing::warn!("[Deck] gated seek task failed: {error}"),
            }
        }
        Ok(())
    }

    async fn fetch(&self, job: &Job) -> Result<Fetched, String> {
        if let Some(cache) = self.cache.upgrade()
            && let Some(entry) = cache.get_cache_entry(&job.file.urn)
        {
            return Ok(Fetched {
                file: job.file.clone(),
                source: PlaybackSource::Cached(entry),
                hit: true,
            });
        }
        self.send(Msg::Downloading { epoch: job.epoch });
        match &job.race {
            Some(race) => self.race(job, race).await,
            None => Ok(Fetched {
                file: job.file.clone(),
                source: self.open_playback(&job.file).await?,
                hit: false,
            }),
        }
    }

    pub(crate) async fn open_playback(&self, file: &Track) -> Result<PlaybackSource, String> {
        self.spawn_open_playback(file)
            .await
            .map_err(|error| error.to_string())?
    }

    pub(crate) fn spawn_open_playback(
        &self,
        file: &Track,
    ) -> tokio::task::JoinHandle<Result<PlaybackSource, String>> {
        let cache = self.cache.clone();
        let urn = file.urn.clone();
        let ask = ask_of(file);
        tokio::spawn(async move {
            let Some(cache) = cache.upgrade() else {
                return Err(SUPERSEDED.into());
            };
            cache.open_playback(&urn, &ask).await
        })
    }
}

fn path_of(entry: &TrackCacheEntry) -> Input {
    Input::Path(PathBuf::from(&entry.path))
}
