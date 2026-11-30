use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use crate::store::Store;

pub struct Family<T> {
    prefix: Arc<str>,
    members: Arc<Mutex<HashMap<String, T>>>,
    store: Store,
}

impl<T: Serialize> Family<T> {
    pub(crate) fn new(prefix: &str, store: Store) -> Self {
        Self {
            prefix: prefix.into(),
            members: Arc::default(),
            store,
        }
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn key(&self, id: &str) -> String {
        format!("{}{id}", self.prefix)
    }

    pub fn get(&self, id: &str) -> Option<T>
    where
        T: Clone,
    {
        self.read(id, T::clone)
    }

    pub fn read<R>(&self, id: &str, read: impl FnOnce(&T) -> R) -> Option<R> {
        let members = self.members.lock().unwrap_or_else(PoisonError::into_inner);
        members.get(id).map(read)
    }

    pub fn set(&self, id: &str, value: T) -> u64 {
        let mut members = self.members.lock().unwrap_or_else(PoisonError::into_inner);
        let json = serde_json::to_value(&value).expect("family value serializes to json");
        members.insert(id.to_owned(), value);
        self.store.put(&self.key(id).into(), json)
    }

    pub fn update(&self, id: &str, change: impl FnOnce(&mut T)) -> Option<u64> {
        let mut members = self.members.lock().unwrap_or_else(PoisonError::into_inner);
        let value = members.get_mut(id)?;
        change(value);
        let json = serde_json::to_value(&*value).expect("family value serializes to json");
        Some(self.store.put(&self.key(id).into(), json))
    }

    pub fn remove(&self, id: &str) -> Option<u64> {
        let mut members = self.members.lock().unwrap_or_else(PoisonError::into_inner);
        members.remove(id)?;
        self.store.remove(&self.key(id))
    }

    pub fn ids(&self) -> Vec<String> {
        let members = self.members.lock().unwrap_or_else(PoisonError::into_inner);
        members.keys().cloned().collect()
    }
}

impl<T> Clone for Family<T> {
    fn clone(&self) -> Self {
        Self {
            prefix: self.prefix.clone(),
            members: self.members.clone(),
            store: self.store.clone(),
        }
    }
}
