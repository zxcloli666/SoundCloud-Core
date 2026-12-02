use std::sync::Arc;
use std::time::{Duration, Instant};

use sc_net::Net;
use tokio::runtime::Handle;

use crate::cache::{CACHE_LIMIT, CACHE_TTL, Entry, Flight, WaveformCache, wait};
use crate::downsample::{downsample, window_slice};
use crate::fetch::fetch_raw;
use crate::types::{MAX_BARS, RawWaveform, WaveformBars};
use crate::url::normalize_url;

struct Inner {
    net: Net,
    runtime: Handle,
    cache: WaveformCache,
}

#[derive(Clone)]
pub struct Waveform(Arc<Inner>);

impl Waveform {
    pub fn new(net: Net, runtime: Handle) -> Self {
        Self::with_cache(net, runtime, CACHE_LIMIT, CACHE_TTL)
    }

    pub fn with_cache(net: Net, runtime: Handle, cap: usize, ttl: Duration) -> Self {
        Self(Arc::new(Inner {
            net,
            runtime,
            cache: WaveformCache::new(cap, ttl),
        }))
    }

    pub async fn raw(&self, raw_url: &str) -> Option<Arc<RawWaveform>> {
        let url = normalize_url(raw_url)?;
        match self.0.cache.begin(&url, Instant::now()) {
            Flight::Hit(Entry::Ready(raw)) => Some(raw),
            Flight::Hit(Entry::Empty) => None,
            Flight::Join(rx) => wait(rx).await,
            Flight::Leader(guard, rx) => {
                let net = self.0.net.clone();
                self.0.runtime.spawn(async move {
                    let outcome = fetch_raw(&net, &url).await;
                    guard.finish(outcome, Instant::now());
                });
                wait(rx).await
            }
        }
    }

    pub async fn bars(&self, raw_url: &str, count: usize) -> Option<WaveformBars> {
        let count = count.min(MAX_BARS);
        if count == 0 {
            return None;
        }
        let raw = self.raw(raw_url).await?;
        Some(WaveformBars {
            bars: downsample(&raw.samples, raw.height, count),
        })
    }

    pub async fn bars_window(
        &self,
        raw_url: &str,
        count: usize,
        start_ms: u32,
        length_ms: u32,
        duration_ms: u32,
    ) -> Option<WaveformBars> {
        let count = count.min(MAX_BARS);
        if count == 0 {
            return None;
        }
        let raw = self.raw(raw_url).await?;
        let slice = window_slice(&raw.samples, start_ms, length_ms, duration_ms);
        if slice.is_empty() {
            return None;
        }
        Some(WaveformBars {
            bars: downsample(slice, raw.height, count),
        })
    }
}
