use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::runtime::Handle;

use crate::doc::{DEFAULT_THROTTLE, Doc, DocOptions};
use crate::error::Error;
use crate::kv::Kv;
use crate::migrate::Migrations;

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
    runtime: Handle,
    throttle: Duration,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>, runtime: Handle) -> Self {
        Self {
            root: root.into(),
            runtime,
            throttle: DEFAULT_THROTTLE,
        }
    }

    pub fn with_throttle(mut self, throttle: Duration) -> Self {
        self.throttle = throttle;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn throttle(&self) -> Duration {
        self.throttle
    }

    pub fn doc<T>(&self, name: &str) -> Result<Doc<T>, Error>
    where
        T: Default + Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        let options = DocOptions::default().throttle(self.throttle);
        Doc::open_with(&self.root, name, options, self.runtime.clone())
    }

    pub fn doc_with<T>(&self, name: &str, migrations: Migrations) -> Result<Doc<T>, Error>
    where
        T: Default + Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        let options = DocOptions::with_migrations(migrations).throttle(self.throttle);
        Doc::open_with(&self.root, name, options, self.runtime.clone())
    }

    pub fn kv(&self, name: &str) -> Result<Kv, Error> {
        let options = DocOptions::default().throttle(self.throttle);
        Kv::open_with(&self.root, name, options, self.runtime.clone())
    }
}
