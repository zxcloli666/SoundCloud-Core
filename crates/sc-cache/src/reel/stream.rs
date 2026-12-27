use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::state::AudioReel;
use crate::meta::{DownloadSource, PlaybackQuality};
use crate::types::TrackCacheEntry;

pub struct AudioStream {
    pub(crate) reel: Arc<AudioReel>,
    _guard: ReaderGuard,
    file: std::fs::File,
    quality: PlaybackQuality,
    source: DownloadSource,
    expected_duration_ms: Option<u64>,
}

pub type LiveTrack = AudioStream;

#[derive(Debug)]
pub enum PlaybackSource {
    Cached(TrackCacheEntry),
    Live(AudioStream),
}

impl fmt::Debug for AudioStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioStream")
            .field("urn", &self.reel.urn)
            .field("quality", &self.quality)
            .field("source", &self.source)
            .field("total_len", &self.total_len())
            .field("supports_range", &self.supports_range())
            .finish()
    }
}

impl AudioStream {
    pub fn urn(&self) -> &str {
        &self.reel.urn
    }

    pub fn total_len(&self) -> Option<u64> {
        self.reel.total()
    }

    pub fn supports_range(&self) -> bool {
        self.reel.supports_range()
    }

    pub fn read_at(&self, offset: u64, buf: &mut [u8], cancel: &AtomicBool) -> io::Result<usize> {
        self.reel.read_at_file(offset, buf, &self.file, cancel)
    }

    pub fn expected_duration(&self) -> Option<Duration> {
        self.expected_duration_ms.map(Duration::from_millis)
    }

    pub fn expected_duration_ms(&self) -> Option<u64> {
        self.expected_duration_ms
    }

    pub async fn on_complete(&self) -> Result<PathBuf, String> {
        self.reel.on_complete().await
    }

    pub fn quality(&self) -> PlaybackQuality {
        self.quality
    }

    pub fn source(&self) -> DownloadSource {
        self.source
    }

    pub fn bytes_downloaded(&self) -> u64 {
        self.reel.bytes_downloaded()
    }

    pub fn range_requests(&self) -> u64 {
        self.reel.range_requests.load(Ordering::Relaxed)
    }

    pub fn last_speed_bps(&self) -> u64 {
        self.reel.speed_bps.load(Ordering::Relaxed)
    }

    pub fn is_complete(&self) -> bool {
        self.reel.is_complete()
    }
}

pub(crate) struct ReaderGuard {
    reel: Arc<AudioReel>,
}

impl Drop for ReaderGuard {
    fn drop(&mut self) {
        let (deferred_commit, abort) = {
            let mut state = self.reel.state();
            state.readers = state.readers.saturating_sub(1);
            let commit_len = if cfg!(windows)
                && state.readers == 0
                && state.complete
                && !state.committing
                && !state.committed
                && state.failed.is_none()
            {
                state.committing = true;
                Some(state.total.unwrap_or_else(|| state.have.downloaded()))
            } else {
                None
            };
            let abort = state.should_abort();
            (commit_len, abort)
        };
        if abort {
            self.reel.poke.notify_one();
        }
        if let Some(len) = deferred_commit {
            let reel = self.reel.clone();
            self.reel.runtime.spawn(async move {
                reel.commit_file(len).await;
            });
        }
    }
}

pub(crate) struct PinGuard {
    reel: Arc<AudioReel>,
}

impl Drop for PinGuard {
    fn drop(&mut self) {
        let abort = {
            let mut state = self.reel.state();
            state.pinned_waiter = state.pinned_waiter.saturating_sub(1);
            state.should_abort()
        };
        if abort {
            self.reel.poke.notify_one();
        }
    }
}

pub(crate) struct UnclaimedReel {
    reel: Option<Arc<AudioReel>>,
    guard: Option<ReaderGuard>,
}

impl UnclaimedReel {
    pub(crate) fn new(reel: Arc<AudioReel>) -> Self {
        let guard = reel.attach_reader();
        Self {
            reel: Some(reel),
            guard,
        }
    }

    pub(crate) fn into_stream(mut self) -> Result<AudioStream, String> {
        let reel = self
            .reel
            .take()
            .ok_or_else(|| "reel already claimed".to_string())?;
        let guard = self
            .guard
            .take()
            .ok_or_else(|| "reel already closed".to_string())?;
        reel.build_stream(guard)
    }
}

impl Drop for UnclaimedReel {
    fn drop(&mut self) {
        let _ = self.guard.take();
        if let Some(reel) = self.reel.take() {
            reel.cancel_now("cancelled".into());
        }
    }
}

impl AudioReel {
    pub(crate) fn attach_reader(self: &Arc<Self>) -> Option<ReaderGuard> {
        let mut state = self.state();
        if state.committed || state.failed.is_some() {
            return None;
        }
        state.readers += 1;
        Some(ReaderGuard { reel: self.clone() })
    }

    pub(crate) fn attach_stream(self: &Arc<Self>) -> Option<AudioStream> {
        let guard = self.attach_reader()?;
        self.build_stream(guard).ok()
    }

    pub(crate) fn pin_waiter(self: &Arc<Self>) -> Option<PinGuard> {
        let mut state = self.state();
        if state.failed.is_some() {
            return None;
        }
        state.pinned_waiter += 1;
        Some(PinGuard { reel: self.clone() })
    }

    fn build_stream(self: &Arc<Self>, guard: ReaderGuard) -> Result<AudioStream, String> {
        let file = std::fs::File::open(&self.part_path)
            .or_else(|_| std::fs::File::open(&self.target_path))
            .map_err(|err| format!("open stream file: {err}"))?;
        Ok(AudioStream {
            quality: self.quality(),
            source: self.source,
            expected_duration_ms: self.expected_duration_ms,
            reel: self.clone(),
            _guard: guard,
            file,
        })
    }
}
