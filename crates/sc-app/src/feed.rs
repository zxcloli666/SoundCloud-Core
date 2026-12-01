use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sc_rpc::{ServerMsg, SliceMsg, SnapshotMsg, family_of, is_family};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use crate::bus::Change;
use crate::scope::{self, Scope};
use crate::store::Store;

pub struct Feed {
    store: Store,
    scope: Scope,
    shares: Arc<HashSet<String>>,
    changes: Receiver<Change>,
    keys: HashMap<String, u64>,
    families: HashMap<String, u64>,
}

impl Feed {
    pub(crate) fn new(store: Store, scope: Scope, shares: Arc<HashSet<String>>) -> Self {
        Self {
            changes: store.bus().subscribe(),
            store,
            scope,
            shares,
            keys: HashMap::new(),
            families: HashMap::new(),
        }
    }

    pub fn subscribe(&mut self, keys: Vec<String>) -> ServerMsg {
        let keys: Vec<String> = keys
            .into_iter()
            .filter(|key| scope::allows(&self.shares, self.scope, key))
            .collect();
        let snapshot = self.store.snapshot(&keys);
        for key in &keys {
            let floors = if is_family(key) {
                &mut self.families
            } else {
                &mut self.keys
            };
            floors.insert(key.clone(), snapshot.version);
        }
        ServerMsg::Snapshot(SnapshotMsg {
            keys,
            slices: snapshot.slices,
        })
    }

    pub fn unsubscribe(&mut self, keys: &[String]) {
        for key in keys {
            self.keys.remove(key);
            self.families.remove(key);
        }
    }

    pub async fn next(&mut self) -> Option<ServerMsg> {
        loop {
            match self.changes.recv().await {
                Ok(Change::Slice(slice)) if self.is_new(&slice) => {
                    return Some(ServerMsg::Slice(slice));
                }
                Ok(Change::Event(event)) if self.keys.contains_key(&*event.name) => {
                    return Some(ServerMsg::Event(event));
                }
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => return Some(self.resync()),
                Err(RecvError::Closed) => return None,
            }
        }
    }

    fn is_new(&self, slice: &SliceMsg) -> bool {
        let exact = self.keys.get(&*slice.key);
        let family = family_of(&slice.key).and_then(|prefix| self.families.get(prefix));
        exact
            .max(family)
            .is_some_and(|floor| slice.version > *floor)
    }

    fn resync(&mut self) -> ServerMsg {
        let keys = self
            .keys
            .keys()
            .chain(self.families.keys())
            .cloned()
            .collect();
        self.subscribe(keys)
    }
}
