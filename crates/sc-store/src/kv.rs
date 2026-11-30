use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::runtime::Handle;

use crate::doc::{Doc, DocOptions};
use crate::error::Error;
use crate::legacy;
use crate::migrate::Migrations;

#[derive(Clone)]
pub struct Kv {
    doc: Doc<BTreeMap<String, Value>>,
}

impl Kv {
    pub fn open(root: impl AsRef<Path>, name: &str, runtime: Handle) -> Result<Self, Error> {
        Self::open_with(root, name, DocOptions::default(), runtime)
    }

    pub fn open_with(
        root: impl AsRef<Path>,
        name: &str,
        options: DocOptions,
        runtime: Handle,
    ) -> Result<Self, Error> {
        Ok(Self {
            doc: Doc::open_with(root, name, options, runtime)?,
        })
    }

    pub fn path(&self) -> &Path {
        self.doc.path()
    }

    pub fn broken_path(&self) -> PathBuf {
        self.doc.broken_path()
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.doc.read(|map| map.get(key).cloned())
    }

    pub fn get_as<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, Error> {
        let Some(value) = self.get(key) else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_value(value)?))
    }

    pub fn set(&self, key: impl Into<String>, value: Value) {
        let key = key.into();
        self.doc.update(|map| {
            map.insert(key, value);
        });
    }

    pub fn set_as<T: Serialize>(&self, key: impl Into<String>, value: &T) -> Result<(), Error> {
        let json = serde_json::to_value(value)?;
        self.set(key, json);
        Ok(())
    }

    pub fn remove(&self, key: &str) -> Option<Value> {
        self.doc.mutate_if(|map| {
            let prev = map.remove(key);
            let changed = prev.is_some();
            (prev, changed)
        })
    }

    pub fn contains(&self, key: &str) -> bool {
        self.doc.read(|map| map.contains_key(key))
    }

    pub fn keys(&self) -> Vec<String> {
        self.doc.read(|map| map.keys().cloned().collect())
    }

    pub fn len(&self) -> usize {
        self.doc.read(BTreeMap::len)
    }

    pub fn is_empty(&self) -> bool {
        self.doc.read(BTreeMap::is_empty)
    }

    pub fn clear(&self) {
        self.doc.mutate_if(|map| {
            if map.is_empty() {
                ((), false)
            } else {
                map.clear();
                ((), true)
            }
        });
    }

    pub fn import_zustand_file(
        &self,
        key: impl Into<String>,
        path: &Path,
        migrations: &Migrations,
    ) -> Result<bool, Error> {
        let key = key.into();
        if self.contains(&key) {
            return Ok(false);
        }
        let Some(value) = legacy::load_zustand_file::<Value>(path, migrations)? else {
            return Ok(false);
        };
        let inserted = self.doc.mutate_if(|map| match map.entry(key) {
            Entry::Vacant(slot) => {
                slot.insert(value);
                (true, true)
            }
            Entry::Occupied(_) => (false, false),
        });
        Ok(inserted)
    }

    pub async fn flush(&self) -> Result<(), Error> {
        self.doc.flush().await
    }
}
