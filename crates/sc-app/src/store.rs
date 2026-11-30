use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::{Arc, PoisonError, RwLock};

use sc_rpc::{SliceMsg, is_family};
use serde_json::Value;

use crate::bus::{Bus, Change};

#[derive(Clone)]
pub struct Store {
    state: Arc<RwLock<State>>,
    bus: Bus,
}

#[derive(Default)]
struct State {
    version: u64,
    entries: BTreeMap<Arc<str>, SliceMsg>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub version: u64,
    pub slices: Vec<SliceMsg>,
}

impl Store {
    pub fn new(bus_capacity: usize) -> Self {
        Self {
            state: Arc::default(),
            bus: Bus::new(bus_capacity),
        }
    }

    pub fn bus(&self) -> &Bus {
        &self.bus
    }

    pub fn get(&self, key: &str) -> Option<SliceMsg> {
        let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
        state.entries.get(key).cloned()
    }

    pub fn snapshot(&self, keys: &[String]) -> Snapshot {
        let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
        let mut found = BTreeMap::new();
        for key in keys {
            if is_family(key) {
                let members = state
                    .entries
                    .range::<str, _>((Bound::Included(key.as_str()), Bound::Unbounded));
                for (member, slice) in
                    members.take_while(|(member, _)| member.starts_with(key.as_str()))
                {
                    found.insert(member.clone(), slice.clone());
                }
            } else if let Some((member, slice)) = state.entries.get_key_value(key.as_str()) {
                found.insert(member.clone(), slice.clone());
            }
        }
        Snapshot {
            version: state.version,
            slices: found.into_values().collect(),
        }
    }

    pub(crate) fn put(&self, key: &Arc<str>, value: Value) -> u64 {
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        state.version += 1;
        let slice = SliceMsg {
            key: key.clone(),
            version: state.version,
            value: Arc::new(value),
        };
        state.entries.insert(key.clone(), slice.clone());
        self.bus.send(Change::Slice(slice));
        state.version
    }

    pub(crate) fn remove(&self, key: &str) -> Option<u64> {
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        let (key, _) = state.entries.remove_entry(key)?;
        state.version += 1;
        self.bus.send(Change::Slice(SliceMsg {
            key,
            version: state.version,
            value: Arc::new(Value::Null),
        }));
        Some(state.version)
    }
}
