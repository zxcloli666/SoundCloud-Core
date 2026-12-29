mod worker;

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use sc_audio_diag::{AudioStats, AudioTraceRing, TraceKind};
use sc_byte_stream::ByteStream;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use self::worker::{finalize_range, run_range_loop};
use crate::cache::DiskCache;
use crate::error::{Result, StreamError};
use crate::fetcher::SegmentFetcher;
use crate::part::PartFile;
use crate::range_set::RangeSet;

const DEFAULT_CHUNK_SIZE: u64 = 256 * 1024;
const WAIT_SLICE: Duration = Duration::from_millis(25);

#[derive(Clone)]
pub struct RangeConfig {
    pub chunk_size: u64,
    pub cache: Option<(Arc<DiskCache>, String)>,
    pub stats: Option<Arc<AudioStats>>,
    pub trace: Option<Arc<AudioTraceRing>>,
}

impl Default for RangeConfig {
    fn default() -> Self {
        Self {
            chunk_size: DEFAULT_CHUNK_SIZE,
            cache: None,
            stats: None,
            trace: None,
        }
    }
}

pub(super) struct RangeState {
    pub ranges: RangeSet,
    pub active: Vec<(u64, u64)>,
    pub priority_offset: Option<u64>,
    pub finished: bool,
    pub error: Option<String>,
}

pub(super) struct Shared {
    pub part: PartFile,
    pub total_len: u64,
    pub supports_range: bool,
    pub state: Mutex<RangeState>,
    pub ready: Condvar,
    pub wake_bg: Notify,
    pub complete_tx: watch::Sender<Option<std::result::Result<PathBuf, String>>>,
    pub cache: Option<(Arc<DiskCache>, String)>,
    pub stats: Option<Arc<AudioStats>>,
    pub trace: Option<Arc<AudioTraceRing>>,
}

pub struct RangeStream {
    shared: Arc<Shared>,
    complete_rx: watch::Receiver<Option<std::result::Result<PathBuf, String>>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl RangeStream {
    pub async fn open(
        fetcher: Arc<dyn SegmentFetcher>,
        url: &str,
        config: RangeConfig,
    ) -> Result<Self> {
        let started = Instant::now();
        let chunk_size = config.chunk_size.max(1024);
        let first = fetcher
            .fetch(url, Some((0, Some(chunk_size - 1))))
            .await?
            .ensure_success(url)?;

        let (total_len, supports_range) = if first.status == 206 {
            let total = first.total_len.ok_or_else(|| {
                StreamError::Transport("206 response missing Content-Range total length".into())
            })?;
            (total, true)
        } else {
            (first.data.len() as u64, false)
        };

        let part = match &config.cache {
            Some((cache, key)) => PartFile::create_at(cache.part_path(key))?,
            None => PartFile::create_temp("range")?,
        };
        if total_len > 0 {
            part.set_len(total_len)?;
        }
        if !first.data.is_empty() {
            let write_len = (first.data.len() as u64).min(total_len) as usize;
            part.write_at(0, &first.data[..write_len])?;
        }

        let mut ranges = RangeSet::new();
        ranges.insert(0, (first.data.len() as u64).min(total_len));
        let already_complete = !supports_range || ranges.is_complete(total_len);

        if let Some(stats) = &config.stats {
            stats.set_ttfa_ms(started.elapsed().as_millis() as u64);
        }

        let (complete_tx, complete_rx) = watch::channel(None);
        let shared = Arc::new(Shared {
            part,
            total_len,
            supports_range,
            state: Mutex::new(RangeState {
                ranges,
                active: Vec::new(),
                priority_offset: None,
                finished: already_complete,
                error: None,
            }),
            ready: Condvar::new(),
            wake_bg: Notify::new(),
            complete_tx,
            cache: config.cache,
            stats: config.stats,
            trace: config.trace,
        });

        let task = if already_complete {
            finalize_range(&shared);
            None
        } else {
            let shared_bg = Arc::clone(&shared);
            let url_owned = url.to_owned();
            Some(tokio::spawn(async move {
                run_range_loop(shared_bg, fetcher, url_owned, chunk_size).await;
            }))
        };

        Ok(Self {
            shared,
            complete_rx,
            task: Mutex::new(task),
        })
    }
}

impl Drop for RangeStream {
    fn drop(&mut self) {
        if let Some(handle) = self.task.lock().unwrap().take() {
            handle.abort();
        }
    }
}

impl ByteStream for RangeStream {
    fn total_len(&self) -> Option<u64> {
        Some(self.shared.total_len)
    }

    fn supports_range(&self) -> bool {
        self.shared.supports_range
    }

    fn read_at(&self, offset: u64, buf: &mut [u8], cancel: &AtomicBool) -> io::Result<usize> {
        if buf.is_empty() || offset >= self.shared.total_len {
            return Ok(0);
        }
        let mut rebuffered = false;
        let mut state = self.shared.state.lock().unwrap();
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "stream cancelled",
                ));
            }
            let avail = state.ranges.available_from(offset);
            if avail > 0 {
                let to_read = avail.min(buf.len() as u64) as usize;
                drop(state);
                return self.shared.part.read_at(offset, &mut buf[..to_read]);
            }
            if let Some(err) = &state.error {
                return Err(io::Error::other(err.clone()));
            }
            if state.finished {
                return Ok(0);
            }
            let in_flight = state.active.iter().any(|&(s, e)| offset >= s && offset < e);
            if !in_flight && state.priority_offset != Some(offset) {
                state.priority_offset = Some(offset);
                self.shared.wake_bg.notify_one();
            }
            if !rebuffered {
                rebuffered = true;
                if let Some(stats) = &self.shared.stats {
                    stats.record_rebuffer();
                }
                if let Some(trace) = &self.shared.trace {
                    trace.push(TraceKind::Rebuffer, offset, 0);
                }
            }
            let (guard, _) = self.shared.ready.wait_timeout(state, WAIT_SLICE).unwrap();
            state = guard;
        }
    }

    fn on_complete(&self) -> Option<watch::Receiver<Option<std::result::Result<PathBuf, String>>>> {
        Some(self.complete_rx.clone())
    }
}
