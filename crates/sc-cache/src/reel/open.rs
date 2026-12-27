use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use sc_net::trace::{new_trace, within};
use tokio::sync::{Mutex as AsyncMutex, Notify};

use super::ladder::LiveLadder;
use super::state::AudioReel;
use super::stream::PlaybackSource;
use crate::cache::{Cache, CacheEvent};
use crate::progress::{Reporter, Tracking};
use crate::request::{Ask, Priority, Request};
use crate::types::TrackCacheEntry;

type OpenSlot = Arc<AsyncMutex<Option<Result<Arc<AudioReel>, String>>>>;

pub(crate) enum LiveSlot {
    Opening {
        notify: Arc<Notify>,
        result: OpenSlot,
    },
    Active(Arc<AudioReel>),
}

impl Cache {
    pub async fn open_playback(&self, urn: &str, ask: &Ask) -> Result<PlaybackSource, String> {
        let req = self.request_for(urn, ask, Priority::Playback, false);
        self.open_playback_request(req).await
    }

    pub async fn open_playback_request(&self, req: Request) -> Result<PlaybackSource, String> {
        let trace = new_trace();
        let path = format!("/stream/{}", req.urn);
        let result = within(trace.clone(), self.open_playback_inner(req)).await;
        if let Err(message) = &result {
            tracing::warn!("[TrackCache] live playback chain failed: {message}");
            self.emit(CacheEvent::RequestFailed {
                service: "stream".to_string(),
                path,
                class: "download_chain".to_string(),
                message: message.clone(),
                trace,
            });
        }
        result
    }

    pub(crate) async fn remove_live_if(&self, urn: &str, reel: &Arc<AudioReel>) {
        let mut live = self.live.lock().await;
        let matches =
            matches!(live.get(urn), Some(LiveSlot::Active(cur)) if Arc::ptr_eq(cur, reel));
        if matches {
            live.remove(urn);
        }
    }

    pub(crate) async fn join_live_for_ensure(
        &self,
        urn: &str,
        expected: Option<u64>,
    ) -> Option<Result<TrackCacheEntry, String>> {
        let reel = {
            let live = self.live.lock().await;
            match live.get(urn) {
                Some(LiveSlot::Active(reel)) => reel.clone(),
                Some(LiveSlot::Opening { notify, result }) => {
                    let notify = notify.clone();
                    let result = result.clone();
                    drop(live);
                    wait_opening(notify, result).await.ok()?
                }
                None => return None,
            }
        };
        let pin = reel.pin_waiter()?;
        let res = reel.on_complete().await;
        drop(pin);
        Some(match res {
            Ok(path) => {
                self.stamp_expected_duration(urn, expected).await;
                Ok(self.current_entry(urn, path))
            }
            Err(err) => Err(err),
        })
    }

    async fn open_playback_inner(&self, req: Request) -> Result<PlaybackSource, String> {
        let urn = req.urn.as_str();
        let expected = req.expected_duration_ms.filter(|&ms| ms > 0);
        self.stamp_expected_duration(urn, expected).await;

        let (notify, slot) = loop {
            if let Some(entry) = self.get_cache_entry(urn) {
                return Ok(PlaybackSource::Cached(entry));
            }
            let mut live = self.live.lock().await;
            match live.get(urn) {
                Some(LiveSlot::Active(reel)) => {
                    if let Some(stream) = reel.attach_stream() {
                        return Ok(PlaybackSource::Live(stream));
                    }
                    let reel = reel.clone();
                    drop(live);
                    let _ = reel.on_complete().await;
                    continue;
                }
                Some(LiveSlot::Opening { notify, result }) => {
                    let notify = notify.clone();
                    let result = result.clone();
                    drop(live);
                    let reel = wait_opening(notify, result).await?;
                    if let Some(stream) = reel.attach_stream() {
                        return Ok(PlaybackSource::Live(stream));
                    }
                    let _ = reel.on_complete().await;
                    if let Some(entry) = self.get_cache_entry(urn) {
                        return Ok(PlaybackSource::Cached(entry));
                    }
                    continue;
                }
                None => {
                    let active = self.active.lock().await;
                    if let Some(existing) = active.get(urn) {
                        existing.playback_joined.notify_one();
                        let active_notify = existing.notify.clone();
                        let active_slot = existing.result.clone();
                        drop(active);
                        drop(live);
                        let entry = self
                            .join_download(urn, expected, active_notify, active_slot)
                            .await?;
                        return Ok(PlaybackSource::Cached(entry));
                    }
                    drop(active);
                    let notify = Arc::new(Notify::new());
                    let slot = Arc::new(AsyncMutex::new(None));
                    live.insert(
                        urn.to_string(),
                        LiveSlot::Opening {
                            notify: notify.clone(),
                            result: slot.clone(),
                        },
                    );
                    break (notify, slot);
                }
            }
        };

        let reporter = Reporter::new(self.downloads.clone(), urn);
        let tracking = Tracking::begin(reporter.clone());
        let session = self.session_token();
        let session_id = session.as_deref();
        let ladder = LiveLadder {
            target_dir: &self.roots.incoming,
            reporter: &reporter,
            urls: &req.urls,
            download_urls: &req.download_urls,
            storage_urls: &req.storage_urls,
            session_id,
            wanted: self.allowed_quality(req.quality, session_id),
            stored: req.storage_quality,
            expected_duration_ms: expected,
            liked: req.liked,
            candidates: Default::default(),
            receiving: Arc::new(AtomicBool::new(false)),
        };

        let opened = self.climb_live(&ladder).await;
        match opened {
            Ok(stream) => {
                stream.reel.attach_tracking(tracking);
                let mut live = self.live.lock().await;
                if stream.reel.is_done() {
                    live.remove(urn);
                } else {
                    live.insert(urn.to_string(), LiveSlot::Active(stream.reel.clone()));
                }
                drop(live);
                *slot.lock().await = Some(Ok(stream.reel.clone()));
                notify.notify_waiters();
                Ok(PlaybackSource::Live(stream))
            }
            Err(err) => {
                drop(tracking);
                self.live.lock().await.remove(urn);
                *slot.lock().await = Some(Err(err.clone()));
                notify.notify_waiters();
                Err(err)
            }
        }
    }
}

async fn wait_opening(notify: Arc<Notify>, slot: OpenSlot) -> Result<Arc<AudioReel>, String> {
    let notified = notify.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    let mut result = slot.lock().await.clone();
    if result.is_none() {
        notified.await;
        result = slot.lock().await.clone();
    }
    match result {
        Some(res) => res,
        None => Err("live open completed without result".into()),
    }
}
