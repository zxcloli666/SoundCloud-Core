use std::sync::Arc;

use sc_api::Api;
use sc_app::Builder;
use sc_auth::{Auth, AuthChange};
use sc_net::Net;
use sc_store::Store;
use tokio::sync::{broadcast, watch};

use crate::bases::Bases;
use crate::cache::{Cache, Parts};
use crate::maintenance;
use crate::offline::{self, Offline};
use crate::ports::{Decryptor, Transcoder};
use crate::prefs::Prefs;
use crate::roots::Roots;
use crate::rpc::register_methods;
use crate::types::{BulkView, DownloadProgress, Saved};

pub const SAVED_KEY: &str = "cache.saved";
pub const OFFLINE_KEY: &str = "cache.offline";
pub const BULK_KEY: &str = "cache.bulk";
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
    let bulk_view = app.slice(BULK_KEY, BulkView::default());
    let downloads = app.family::<DownloadProgress>(DOWNLOAD_PREFIX);
    let cache = Cache::new(Parts {
        roots,
        net: deps.net,
        api: deps.api,
        bases: deps.bases,
        transcoder: deps.transcoder,
        decryptor: deps.decryptor,
        prefs: deps.prefs,
        playing: deps.playing,
        saved,
        downloads,
        bulk_view,
        offline: Offline::new(doc, offline_slice),
    });
    cache.refresh_saved();
    app.provide(cache.clone());
    register_methods(app);
    let runtime = app.runtime().clone();
    runtime.spawn(watch_premium(cache.clone(), deps.auth.subscribe()));
    if let Some(transcoder) = cache.transcoder.clone() {
        runtime.spawn(watch_transcoder(cache.clone(), transcoder.state()));
    }
    maintenance::start(
        &cache,
        &runtime,
        app.window(),
        app.store().bus().subscribe(),
    );
    Ok(cache)
}

pub(crate) async fn watch_premium(cache: Cache, mut changes: broadcast::Receiver<AuthChange>) {
    loop {
        match changes.recv().await {
            Ok(AuthChange::Premium(_)) | Err(broadcast::error::RecvError::Lagged(_)) => {
                cache.forget_refusal();
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

async fn watch_transcoder(cache: Cache, mut state: watch::Receiver<crate::types::TranscoderState>) {
    loop {
        if *state.borrow_and_update() == crate::types::TranscoderState::Ready {
            cache.recover_incoming();
        }
        if state.changed().await.is_err() {
            return;
        }
    }
}
