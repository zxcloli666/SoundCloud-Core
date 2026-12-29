mod worker;

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use sc_audio_diag::{AudioStats, AudioTraceRing, TraceKind};
use sc_byte_stream::ByteStream;
use sc_cenc::CencSession;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::task::JoinHandle;

use self::worker::{SegmentCtx, fetch_segment, finalize_success, run_prefetch};
use crate::cache::DiskCache;
use crate::error::Result;
use crate::fetcher::SegmentFetcher;
use crate::m3u8::parse_m3u8;
use crate::part::PartFile;

const WAIT_SLICE: Duration = Duration::from_millis(25);

#[derive(Clone)]
pub struct HlsConfig {
    pub prefetch_concurrency: usize,
    pub cenc_key: Option<[u8; 16]>,
    pub cache: Option<(Arc<DiskCache>, String)>,
    pub stats: Option<Arc<AudioStats>>,
    pub trace: Option<Arc<AudioTraceRing>>,
}

impl Default for HlsConfig {
    fn default() -> Self {
        Self {
            prefetch_concurrency: 3,
            cenc_key: None,
            cache: None,
            stats: None,
            trace: None,
        }
    }
}

pub(super) struct HlsState {
    pub written: u64,
    pub finished: bool,
    pub error: Option<String>,
}

pub(super) struct Shared {
    pub part: PartFile,
    pub state: Mutex<HlsState>,
    pub ready: Condvar,
    pub complete_tx: watch::Sender<Option<std::result::Result<PathBuf, String>>>,
    pub cache: Option<(Arc<DiskCache>, String)>,
    pub stats: Option<Arc<AudioStats>>,
    pub trace: Option<Arc<AudioTraceRing>>,
}

pub struct HlsStream {
    shared: Arc<Shared>,
    expected_duration: Option<Duration>,
    complete_rx: watch::Receiver<Option<std::result::Result<PathBuf, String>>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl HlsStream {
    pub async fn open(
        fetcher: Arc<dyn SegmentFetcher>,
        playlist_url: &str,
        config: HlsConfig,
    ) -> Result<Self> {
        let started = Instant::now();
        let playlist_chunk = fetcher
            .fetch(playlist_url, None)
            .await?
            .ensure_success(playlist_url)?;
        let body = String::from_utf8_lossy(&playlist_chunk.data);
        let playlist = parse_m3u8(&body, playlist_url)?;

        let part = match &config.cache {
            Some((cache, key)) => PartFile::create_at(cache.part_path(key))?,
            None => PartFile::create_temp("hls")?,
        };

        let mut written = 0u64;
        let mut cenc = None;
        if let Some(init_uri) = &playlist.init_uri {
            let init_chunk = fetcher
                .fetch(init_uri, None)
                .await?
                .ensure_success(init_uri)?;
            let init_bytes: Vec<u8> = if let Some(key) = config.cenc_key {
                let session = CencSession::from_init(&init_chunk.data, key)?;
                let clear = session.clear_init().to_vec();
                cenc = Some(Arc::new(session));
                clear
            } else {
                init_chunk.data.to_vec()
            };
            part.write_at(written, &init_bytes)?;
            written += init_bytes.len() as u64;
        }

        let ctx = Arc::new(SegmentCtx {
            fetcher,
            cenc,
            keys: Arc::new(AsyncMutex::new(HashMap::new())),
            stats: config.stats.clone(),
            trace: config.trace.clone(),
        });

        let first = fetch_segment(&ctx, &playlist.segments[0], 0).await?;
        part.write_at(written, &first)?;
        written += first.len() as u64;

        if let Some(stats) = &config.stats {
            stats.set_ttfa_ms(started.elapsed().as_millis() as u64);
        }
        if let Some(trace) = &config.trace {
            trace.push(TraceKind::HlsSegment, 0, first.len() as u64);
        }

        let (complete_tx, complete_rx) = watch::channel(None);
        let single_segment = playlist.segments.len() == 1;
        let shared = Arc::new(Shared {
            part,
            state: Mutex::new(HlsState {
                written,
                finished: single_segment,
                error: None,
            }),
            ready: Condvar::new(),
            complete_tx,
            cache: config.cache,
            stats: config.stats,
            trace: config.trace,
        });

        let task = if single_segment {
            finalize_success(&shared);
            None
        } else {
            let shared_bg = Arc::clone(&shared);
            let segments = playlist.segments;
            let concurrency = config.prefetch_concurrency.max(1);
            Some(tokio::spawn(async move {
                run_prefetch(shared_bg, ctx, segments, concurrency, written).await;
            }))
        };

        let expected_duration =
            (!playlist.total_duration.is_zero()).then_some(playlist.total_duration);
        Ok(Self {
            shared,
            expected_duration,
            complete_rx,
            task: Mutex::new(task),
        })
    }
}

impl Drop for HlsStream {
    fn drop(&mut self) {
        if let Some(handle) = self.task.lock().unwrap().take() {
            handle.abort();
        }
    }
}

impl ByteStream for HlsStream {
    fn total_len(&self) -> Option<u64> {
        let state = self.shared.state.lock().unwrap();
        state.finished.then_some(state.written)
    }

    fn supports_range(&self) -> bool {
        self.shared.state.lock().unwrap().finished
    }

    fn read_at(&self, offset: u64, buf: &mut [u8], cancel: &AtomicBool) -> io::Result<usize> {
        if buf.is_empty() {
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
            if offset < state.written {
                let avail = (state.written - offset).min(buf.len() as u64) as usize;
                drop(state);
                return self.shared.part.read_at(offset, &mut buf[..avail]);
            }
            if let Some(err) = &state.error {
                return Err(io::Error::other(err.clone()));
            }
            if state.finished {
                return Ok(0);
            }
            if !rebuffered {
                rebuffered = true;
                if let Some(stats) = &self.shared.stats {
                    stats.record_rebuffer();
                }
                if let Some(trace) = &self.shared.trace {
                    trace.push(TraceKind::Rebuffer, offset, state.written);
                }
            }
            let (guard, _) = self.shared.ready.wait_timeout(state, WAIT_SLICE).unwrap();
            state = guard;
        }
    }

    fn expected_duration(&self) -> Option<Duration> {
        self.expected_duration
    }

    fn on_complete(&self) -> Option<watch::Receiver<Option<std::result::Result<PathBuf, String>>>> {
        Some(self.complete_rx.clone())
    }
}
