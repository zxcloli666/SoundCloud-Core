use std::sync::{Arc, Mutex};

use sc_app::Slice;
use sc_net::Net;
use sc_player::Player;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::cache::{CACHE_LIMIT, Flight, SlotCache, lock, wait};
use crate::decode::{MAX_COVER_BYTES, decode_both, decode_cover_palette, decode_scene_palette};
use crate::types::{CoverPalette, CurrentPalette, ScenePalette, cover_src};

pub(crate) struct Inner {
    pub net: Net,
    pub player: Player,
    pub runtime: Handle,
    pub current: Slice<Option<CurrentPalette>>,
    pub current_tx: watch::Sender<Option<CurrentPalette>>,
    pub drawing: watch::Receiver<bool>,
    pub seq: Mutex<u64>,
    pub inflight: Mutex<Option<(u64, AbortHandle)>>,
    pub cover: SlotCache<CoverPalette>,
    pub scene: SlotCache<ScenePalette>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(mut inflight) = self.inflight.lock()
            && let Some((_, handle)) = inflight.take()
        {
            handle.abort();
        }
    }
}

#[derive(Clone)]
pub struct Palette(pub(crate) Arc<Inner>);

impl Palette {
    pub(crate) fn new(
        net: Net,
        player: Player,
        runtime: Handle,
        current: Slice<Option<CurrentPalette>>,
        drawing: watch::Receiver<bool>,
    ) -> Self {
        Self(Arc::new(Inner {
            net,
            player,
            runtime,
            current,
            current_tx: watch::Sender::new(None),
            drawing,
            seq: Mutex::new(0),
            inflight: Mutex::new(None),
            cover: SlotCache::new(CACHE_LIMIT),
            scene: SlotCache::new(CACHE_LIMIT),
        }))
    }

    pub fn current(&self) -> Option<CurrentPalette> {
        self.0.current.get()
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<CurrentPalette>> {
        self.0.current_tx.subscribe()
    }

    pub async fn cover(&self, url: &str) -> Option<CoverPalette> {
        let url = cover_src(Some(url))?;
        self.cover_exact(&url).await
    }

    pub async fn scene(&self, url: &str) -> Option<ScenePalette> {
        let url = url.trim();
        if url.is_empty() {
            return None;
        }
        self.scene_exact(url).await
    }

    pub(crate) async fn cover_exact(&self, url: &str) -> Option<CoverPalette> {
        let flight = self.0.cover.begin(url);
        self.resolve(url.to_owned(), flight, decode_cover_palette)
            .await
    }

    pub(crate) async fn scene_exact(&self, url: &str) -> Option<ScenePalette> {
        let flight = self.0.scene.begin(url);
        self.resolve(url.to_owned(), flight, decode_scene_palette)
            .await
    }

    pub(crate) async fn load_both(
        &self,
        url: &str,
    ) -> (Option<CoverPalette>, Option<ScenePalette>) {
        let cover = self.0.cover.begin(url);
        let scene = self.0.scene.begin(url);
        match (cover, scene) {
            (Flight::Leader(cover_guard, cover_rx), Flight::Leader(scene_guard, scene_rx)) => {
                let net = self.0.net.clone();
                let runtime = self.0.runtime.clone();
                let target = url.to_owned();
                self.0.runtime.spawn(async move {
                    let (cover_val, scene_val) = match fetch_bytes(&net, &target).await {
                        Some(bytes) => runtime
                            .spawn_blocking(move || decode_both(&bytes))
                            .await
                            .unwrap_or((None, None)),
                        None => (None, None),
                    };
                    cover_guard.finish(cover_val);
                    scene_guard.finish(scene_val);
                });
                tokio::join!(wait(cover_rx), wait(scene_rx))
            }
            (cover, scene) => tokio::join!(
                self.resolve(url.to_owned(), cover, decode_cover_palette),
                self.resolve(url.to_owned(), scene, decode_scene_palette),
            ),
        }
    }

    pub(crate) fn advance(&self, clear: bool) -> u64 {
        let mut seq = lock(&self.0.seq);
        *seq += 1;
        if let Some((_, prev)) = lock(&self.0.inflight).take() {
            prev.abort();
        }
        if clear {
            self.write_current(None);
        }
        *seq
    }

    pub(crate) fn track_inflight(&self, seq: u64, handle: AbortHandle) {
        let current = *lock(&self.0.seq);
        if current != seq {
            handle.abort();
            return;
        }
        if let Some((_, prev)) = lock(&self.0.inflight).replace((seq, handle)) {
            prev.abort();
        }
    }

    pub(crate) fn cancel_pending(&self) -> bool {
        let mut seq = lock(&self.0.seq);
        let cancelled = lock(&self.0.inflight).take();
        if let Some((_, handle)) = cancelled {
            *seq += 1;
            handle.abort();
            return true;
        }
        false
    }

    pub(crate) fn commit(&self, expected: u64, next: Option<CurrentPalette>) {
        let seq = lock(&self.0.seq);
        if *seq != expected {
            return;
        }
        let mut inflight = lock(&self.0.inflight);
        if inflight.as_ref().is_some_and(|(id, _)| *id == expected) {
            *inflight = None;
        }
        drop(inflight);
        if !*self.0.drawing.borrow() {
            return;
        }
        self.write_current(next);
    }

    fn write_current(&self, next: Option<CurrentPalette>) {
        let changed = self.0.current.read(|known| *known != next);
        if changed {
            self.0.current.set(next.clone());
            self.0.current_tx.send_replace(next);
        }
    }

    async fn resolve<T: Clone + Send + Sync + 'static>(
        &self,
        url: String,
        flight: Flight<T>,
        decode: fn(&[u8]) -> Option<T>,
    ) -> Option<T> {
        match flight {
            Flight::Hit(value) => Some(value),
            Flight::Join(rx) => wait(rx).await,
            Flight::Leader(guard, rx) => {
                let net = self.0.net.clone();
                let runtime = self.0.runtime.clone();
                self.0.runtime.spawn(async move {
                    let result = match fetch_bytes(&net, &url).await {
                        Some(bytes) => runtime
                            .spawn_blocking(move || decode(&bytes))
                            .await
                            .ok()
                            .flatten(),
                        None => None,
                    };
                    guard.finish(result);
                });
                wait(rx).await
            }
        }
    }
}

async fn fetch_bytes(net: &Net, url: &str) -> Option<Vec<u8>> {
    let image = net.fetch_image(url).await;
    if !(200..300).contains(&image.status) {
        tracing::debug!(status = image.status, url, "[Palette] cover fetch failed");
        return None;
    }
    if image.data.is_empty() || image.data.len() > MAX_COVER_BYTES {
        tracing::debug!(len = image.data.len(), url, "[Palette] cover size rejected");
        return None;
    }
    Some(image.data)
}
