use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use crate::store::Store;

pub struct Slice<T> {
    key: Arc<str>,
    value: Arc<Mutex<T>>,
    store: Store,
}

impl<T: Serialize> Slice<T> {
    pub(crate) fn new(key: &str, value: T, store: Store) -> Self {
        let slice = Self {
            key: key.into(),
            value: Arc::new(Mutex::new(value)),
            store,
        };
        slice.update(|_| {});
        slice
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.read(T::clone)
    }

    pub fn read<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.value.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn set(&self, value: T) -> u64 {
        self.update(|current| *current = value)
    }

    pub fn set_if_changed(&self, value: T) -> Option<u64>
    where
        T: PartialEq,
    {
        let mut current = self.value.lock().unwrap_or_else(PoisonError::into_inner);
        if *current == value {
            return None;
        }
        *current = value;
        let json = serde_json::to_value(&*current).expect("slice value serializes to json");
        Some(self.store.put(&self.key, json))
    }

    pub fn update(&self, change: impl FnOnce(&mut T)) -> u64 {
        let mut value = self.value.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut value);
        let json = serde_json::to_value(&*value).expect("slice value serializes to json");
        self.store.put(&self.key, json)
    }
}

impl<T> Clone for Slice<T> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            value: self.value.clone(),
            store: self.store.clone(),
        }
    }
}
