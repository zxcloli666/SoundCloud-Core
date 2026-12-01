use std::path::PathBuf;
use std::sync::{Arc, Weak};

use sc_chat::api::Api;
use sc_chat::{ChatPhase, Clock, MediaUploadsEvent, async_trait};
use sc_chat_runtime::{BeforeWipe, Runtime, SystemClock};
use sc_net::Net;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::cache::MediaCache;
use crate::chat::Chat;
use crate::download::Downloads;
use crate::upload::Uploads;
use crate::wire::Wire;

pub struct Parts {
    pub runtime: Handle,
    pub dir: PathBuf,
    pub api: Arc<Api>,
    pub chat: Arc<dyn Chat>,
    pub clock: Arc<dyn Clock>,
    pub wire: Wire,
}

pub struct ChatMedia {
    uploads: Arc<Uploads>,
    downloads: Arc<Downloads>,
    cache: Arc<MediaCache>,
    tasks: Vec<JoinHandle<()>>,
}

struct Wiper {
    uploads: Weak<Uploads>,
    downloads: Weak<Downloads>,
    cache: Arc<MediaCache>,
}

impl ChatMedia {
    pub fn start(parts: Parts) -> Self {
        let cache = Arc::new(MediaCache::open(&parts.dir));
        let uploads = Arc::new(Uploads::new(
            parts.api.clone(),
            parts.chat.clone(),
            parts.clock,
            parts.wire.clone(),
            cache.clone(),
        ));
        let downloads = Arc::new(Downloads::new(
            parts.api,
            parts.chat,
            cache.clone(),
            parts.wire,
        ));
        let driver = parts.runtime.spawn(uploads.clone().run());
        Self {
            uploads,
            downloads,
            cache,
            tasks: vec![driver],
        }
    }

    pub fn on_runtime(runtime: &Arc<Runtime>, net: &Net, handle: Handle, dir: PathBuf) -> Self {
        Self::on_wire(runtime, Wire::of(net), handle, dir)
    }

    pub fn on_wire(runtime: &Arc<Runtime>, wire: Wire, handle: Handle, dir: PathBuf) -> Self {
        let mut media = Self::start(Parts {
            runtime: handle.clone(),
            dir,
            api: runtime.api().clone(),
            chat: runtime.clone(),
            clock: Arc::new(SystemClock),
            wire,
        });
        runtime.before_wipe(media.wiper());
        media
            .tasks
            .push(handle.spawn(wake_when_up(runtime.clone(), media.uploads.clone())));
        media
    }

    pub fn uploads(&self) -> &Arc<Uploads> {
        &self.uploads
    }

    pub fn downloads(&self) -> &Arc<Downloads> {
        &self.downloads
    }

    pub fn cache(&self) -> &Arc<MediaCache> {
        &self.cache
    }

    pub fn note_uploads(&self, event: &MediaUploadsEvent) {
        self.uploads.states().apply(event);
    }

    pub fn wiper(&self) -> Arc<dyn BeforeWipe> {
        Arc::new(Wiper {
            uploads: Arc::downgrade(&self.uploads),
            downloads: Arc::downgrade(&self.downloads),
            cache: self.cache.clone(),
        })
    }
}

impl Drop for ChatMedia {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

#[async_trait]
impl BeforeWipe for Wiper {
    async fn before_wipe(&self) {
        if let Some(uploads) = self.uploads.upgrade() {
            uploads.wipe().await;
        }
        if let Some(downloads) = self.downloads.upgrade() {
            downloads.halt().await;
        }
        let cache = self.cache.clone();
        let cleared = tokio::task::spawn_blocking(move || cache.clear()).await;
        if !matches!(cleared, Ok(Ok(_))) {
            tracing::warn!("the chat media cache was not cleared");
        }
    }
}

async fn wake_when_up(runtime: Arc<Runtime>, uploads: Arc<Uploads>) {
    let mut status = runtime.status();
    let mut was_up = false;
    loop {
        let up = {
            let status = status.borrow_and_update();
            status.chat.phase == ChatPhase::Ready && status.chat.online
        };
        if up && !was_up {
            uploads.wake_all();
        }
        was_up = up;
        if status.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
