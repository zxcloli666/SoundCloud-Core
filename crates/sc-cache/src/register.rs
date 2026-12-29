use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_auth::{Auth, AuthChange};
use sc_net::Net;
use sc_store::Store;
use tokio::sync::{broadcast, watch};
use tokio::task::AbortHandle;

use crate::bases::Bases;
use crate::cache::{Cache, CacheWeak, Parts};
use crate::maintenance;
use crate::offline::{self, Offline};
use crate::ports::{CencDecryptor, Decryptor, Transcoder};
use crate::prefs::Prefs;
use crate::roots::Roots;
use crate::rpc::register_methods;
use crate::types::{BulkView, DownloadProgress, Saved, TranscodeStatus};

pub const SAVED_KEY: &str = "cache.saved";
pub const FORGE_KEY: &str = "cache.forge";
pub const OFFLINE_KEY: &str = "cache.offline";
pub const BULK_KEY: &str = "cache.bulk";
pub const BULK_FINISHED_EVENT: &str = "cache.bulk_finished";
pub const DOWNLOAD_PREFIX: &str = "download:";

pub struct Deps {
    pub net: Net,
    pub api: Api,
    pub auth: Auth,
    pub store: Store,
    pub bases: Bases,
    pub roots: Option<Roots>,
    pub transcoder: Option<Arc<dyn Transcoder>>,
    pub decryptor: Option<Arc<dyn Decryptor>>,
    pub prefs: watch::Receiver<Prefs>,
    pub playing: watch::Receiver<Option<String>>,
}

struct CacheTasks {
    tasks: Vec<AbortHandle>,
    preloads: Arc<Mutex<Vec<AbortHandle>>>,
}

impl Drop for CacheTasks {
    fn drop(&mut self) {
        for task in self.tasks.drain(..) {
            task.abort();
        }
        if let Ok(mut preloads) = self.preloads.lock() {
            for task in preloads.drain(..) {
                task.abort();
            }
        }
    }
}

pub fn register(app: &mut Builder, deps: Deps) -> Result<Cache, sc_store::Error> {
    let roots = deps
        .roots
        .unwrap_or_else(|| Roots::under(&app.config().cache_dir));
    if let Err(error) = roots.create() {
        tracing::warn!("[TrackCache] cannot create cache folders: {error}");
    }
    let doc = offline::open(&deps.store, &app.config().data_dir)?;
    let offline_slice = app.slice(OFFLINE_KEY, Offline::initial(&doc));
    let saved = app.slice(SAVED_KEY, Saved::default());
    let forge = app.slice(FORGE_KEY, TranscodeStatus::default());
    let bulk_view = app.slice(BULK_KEY, BulkView::default());
    let bulk_finished = app.event(BULK_FINISHED_EVENT);
    let downloads = app.family::<DownloadProgress>(DOWNLOAD_PREFIX);
    let cache = Cache::new(Parts {
        roots,
        net: deps.net,
        api: deps.api,
        bases: deps.bases,
        transcoder: deps.transcoder,
        decryptor: deps.decryptor.or_else(|| Some(Arc::new(CencDecryptor))),
        prefs: deps.prefs,
        playing: deps.playing,
        saved,
        forge,
        downloads,
        bulk_view,
        bulk_finished,
        offline: Offline::new(doc, offline_slice),
    });
    cache.refresh_saved();
    app.provide(cache.clone());
    register_methods(app);
    let runtime = app.runtime().clone();
    let mut tasks = vec![
        runtime
            .spawn(watch_premium(cache.downgrade(), deps.auth.subscribe()))
            .abort_handle(),
    ];
    if let Some(transcoder) = cache.transcoder.clone() {
        tasks.push(
            runtime
                .spawn(watch_transcoder(cache.downgrade(), transcoder.state()))
                .abort_handle(),
        );
    }
    tasks.extend(maintenance::start(&cache, &runtime, app.watch_drawing()));
    app.provide(CacheTasks {
        tasks,
        preloads: Arc::clone(&cache.preloads),
    });
    Ok(cache)
}

pub(crate) async fn watch_premium(
    cache: impl Into<CacheWeak>,
    mut changes: broadcast::Receiver<AuthChange>,
) {
    let weak = cache.into();
    loop {
        match changes.recv().await {
            Ok(AuthChange::Premium(_)) | Err(broadcast::error::RecvError::Lagged(_)) => {
                let Some(cache) = weak.upgrade() else {
                    return;
                };
                cache.forget_refusal();
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

async fn watch_transcoder(
    weak: CacheWeak,
    mut state: watch::Receiver<crate::types::TranscoderState>,
) {
    loop {
        let current = *state.borrow_and_update();
        let Some(cache) = weak.upgrade() else {
            return;
        };
        cache.refresh_forge();
        if current == crate::types::TranscoderState::Ready {
            cache.recover_incoming();
        }
        drop(cache);
        if state.changed().await.is_err() {
            return;
        }
    }
}
