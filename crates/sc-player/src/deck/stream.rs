use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sc_audio::{ByteStream, Error as AudioError, Input, LoadOptions, StartAt};
use sc_cache::AudioStream;
use sc_model::Track;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use super::job::{Job, LoadedMeta, Loader};

pub(crate) struct CacheByteStream {
    stream: Arc<AudioStream>,
    complete: watch::Sender<Option<Result<PathBuf, String>>>,
    watcher: AbortHandle,
}

impl CacheByteStream {
    pub(crate) fn new(stream: AudioStream) -> Arc<Self> {
        let stream = Arc::new(stream);
        let (complete, _) = watch::channel(None);
        let watched = stream.clone();
        let tx = complete.clone();
        let watcher = tokio::spawn(async move {
            let result = watched.on_complete().await;
            let _ = tx.send_replace(Some(result));
        })
        .abort_handle();
        Arc::new(Self {
            stream,
            complete,
            watcher,
        })
    }

    pub(crate) fn will_commit(&self) -> bool {
        if self.stream.is_complete() {
            return true;
        }
        self.stream.total_len().is_some_and(|total| {
            total > 0 && self.stream.bytes_downloaded().saturating_mul(2) >= total
        })
    }

    pub(crate) async fn wait_complete(&self) {
        let mut rx = self.complete.subscribe();
        while rx.borrow_and_update().is_none() {
            if rx.changed().await.is_err() {
                break;
            }
        }
    }
}

impl Drop for CacheByteStream {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

impl ByteStream for CacheByteStream {
    fn total_len(&self) -> Option<u64> {
        self.stream.total_len()
    }

    fn supports_range(&self) -> bool {
        self.stream.supports_range()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8], cancel: &AtomicBool) -> io::Result<usize> {
        self.stream.read_at(offset, buf, cancel).map_err(|error| {
            if cancel.load(Ordering::Acquire) && error.kind() == io::ErrorKind::Interrupted {
                io::Error::new(io::ErrorKind::ConnectionAborted, "stream cancelled")
            } else {
                error
            }
        })
    }

    fn expected_duration(&self) -> Option<Duration> {
        self.stream.expected_duration()
    }

    fn on_complete(&self) -> Option<watch::Receiver<Option<Result<PathBuf, String>>>> {
        Some(self.complete.subscribe())
    }
}

impl Loader {
    pub(crate) async fn load_live(
        &self,
        job: &Job,
        file: Arc<Track>,
        stream: AudioStream,
    ) -> Result<(LoadedMeta, sc_audio::Loaded), String> {
        let meta = LoadedMeta {
            file: file.clone(),
            quality: Some(stream.quality()),
            source: Some(stream.source()),
            accepted_short: false,
            hit: false,
        };
        let options = LoadOptions {
            start_paused: job.paused,
            cache_key: Some(file.urn.clone()),
            crossfade: None,
        };
        let start_at = if job.start > 0.0 {
            StartAt::BestEffort(Duration::from_secs_f64(job.start))
        } else {
            StartAt::Zero
        };
        let stream_ref = CacheByteStream::new(stream);
        let loaded = match self
            .engine
            .load_at(Input::Stream(stream_ref.clone()), options, start_at)
            .await
        {
            Ok(loaded) => loaded,
            Err(error) => {
                if matches!(error, AudioError::Decode(_)) && stream_ref.will_commit() {
                    let _ =
                        tokio::time::timeout(Duration::from_secs(2), stream_ref.wait_complete())
                            .await;
                }
                drop(stream_ref);
                return Err(self.decode_error(&file.urn, error));
            }
        };
        Ok((meta, loaded))
    }
}
