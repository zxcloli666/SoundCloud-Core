use std::path::{Path, PathBuf};
use std::sync::Arc;

use sc_chat::api::Api;
use sc_chat::crypto::DeviceKeys;
use sc_chat::outbox::Outbox;
use sc_chat::search::Search;
use sc_chat::store::{Store, remove_orphans};
use sc_chat::sync::SyncEngine;
use sc_chat::{ChatError, ChatResult, DeviceId, Events, KeyStore};
use tokio::sync::watch;

pub const DATABASE: &str = "chat.db";

pub struct Core {
    pub device_id: DeviceId,
    pub keys: Arc<DeviceKeys>,
    pub store: Arc<Store>,
    pub outbox: Outbox,
    pub search: Search,
    pub sync: SyncEngine,
    released: Released,
}

struct Released(watch::Sender<bool>);

impl Drop for Released {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}

impl Core {
    pub(crate) fn open(
        dir: &Path,
        keys: &dyn KeyStore,
        api: Arc<Api>,
        events: Arc<dyn Events>,
    ) -> ChatResult<Self> {
        std::fs::create_dir_all(dir).map_err(|_| ChatError::Store)?;
        let (device_id, device) = DeviceKeys::load_or_create(keys)?;
        let store = Arc::new(Store::open_keyed(&database_path(dir), keys)?);
        Ok(Self {
            device_id,
            keys: Arc::new(device),
            outbox: Outbox::new(store.clone()),
            search: Search::new(store.clone()),
            sync: SyncEngine::new(api, store.clone(), events),
            store,
            released: Released(watch::Sender::new(false)),
        })
    }

    pub(crate) fn closed(&self) -> watch::Receiver<bool> {
        self.released.0.subscribe()
    }
}

pub fn database_path(dir: &Path) -> PathBuf {
    dir.join(DATABASE)
}

pub(crate) fn remove_database(dir: &Path) -> ChatResult<()> {
    let database = database_path(dir);
    let removed = sc_chat::store::remove_database(&database);
    removed.and(remove_orphans(&database))
}

pub(crate) fn wipe_store(store: &Store, dir: &Path) -> ChatResult<()> {
    let wiped = store.wipe();
    wiped.and(remove_orphans(&database_path(dir)))
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
