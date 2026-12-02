use std::path::PathBuf;
use std::pin::Pin;

use sc_audio::{Error as AudioError, Input, LoadOptions};
use sc_cache::TrackCacheEntry;

use super::job::{Fetched, Job, Loaded, Loader, SUPERSEDED};

pub(crate) const MISSING: &str = "the local file is not on the disk";
const OFF: &str = "local files are not played by the deck yet";

pub trait LocalFiles: Send + Sync {
    fn path(&self, urn: &str) -> Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>>;

    fn missing(&self, urn: &str);

    fn duration(&self, urn: &str, seconds: f64);
}

impl Loader {
    pub(crate) async fn load_local(&self, job: &Job) -> Result<Loaded, String> {
        let Some(local) = self.local.clone() else {
            return Err(OFF.into());
        };
        let urn = &job.track.urn;
        let path = local.path(urn).await.ok_or(MISSING)?;
        if !self.current(job.epoch) {
            return Err(SUPERSEDED.into());
        }
        let options = LoadOptions {
            start_paused: job.paused,
            cache_key: Some(urn.clone()),
            crossfade: None,
        };
        let loaded = self
            .engine
            .load(Input::Path(path.clone()), options)
            .await
            .map_err(|error| match error {
                AudioError::Read { .. } => MISSING.to_string(),
                error => error.to_string(),
            })?;
        self.start_at(job);
        self.pass_gate(job).await?;
        let duration = loaded.duration.filter(|seconds| *seconds > 0.0);
        if let Some(seconds) = duration {
            local.duration(urn, seconds);
        }
        let entry = TrackCacheEntry {
            path: path.to_string_lossy().into_owned(),
            quality: None,
            source: None,
            accepted_short: false,
            pinned: false,
        };
        Ok(Loaded {
            fetched: Fetched {
                file: job.file.clone(),
                entry,
                hit: false,
            },
            duration,
        })
    }
}
