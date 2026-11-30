use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};

use crate::atomic;
use crate::error::Error;
use crate::format;
use crate::legacy;
use crate::migrate::Migrations;

pub const DEFAULT_THROTTLE: Duration = Duration::from_millis(500);

pub struct DocOptions {
    pub migrations: Migrations,
    pub throttle: Duration,
}

impl DocOptions {
    pub fn new(version: u32) -> Self {
        Self {
            migrations: Migrations::new(version),
            throttle: DEFAULT_THROTTLE,
        }
    }

    pub fn with_migrations(migrations: Migrations) -> Self {
        Self {
            migrations,
            throttle: DEFAULT_THROTTLE,
        }
    }

    pub fn throttle(mut self, throttle: Duration) -> Self {
        self.throttle = throttle;
        self
    }
}

impl Default for DocOptions {
    fn default() -> Self {
        Self::new(1)
    }
}

struct State<T> {
    value: T,
    dirty_gen: u64,
    written_gen: u64,
}

struct Shared<T> {
    path: PathBuf,
    version: u32,
    throttle: Duration,
    runtime: Handle,
    state: Mutex<State<T>>,
    io_lock: Mutex<()>,
    notify: Notify,
    write_seq: AtomicU64,
    writes: AtomicU64,
}

struct DocHandle<T: Serialize + Send + Sync + 'static> {
    shared: Arc<Shared<T>>,
    close_tx: watch::Sender<bool>,
}

impl<T: Serialize + Send + Sync + 'static> Drop for DocHandle<T> {
    fn drop(&mut self) {
        let _ = self.close_tx.send(true);
        self.shared.notify.notify_one();
        if let Err(err) = self.shared.flush_sync() {
            tracing::warn!(
                path = %self.shared.path.display(),
                %err,
                "failed to flush doc on drop"
            );
        }
    }
}

pub struct Doc<T: Serialize + Send + Sync + 'static> {
    handle: Arc<DocHandle<T>>,
}

impl<T: Serialize + Send + Sync + 'static> Clone for Doc<T> {
    fn clone(&self) -> Self {
        Self {
            handle: Arc::clone(&self.handle),
        }
    }
}

impl<T: Serialize + Send + Sync + 'static> Doc<T> {
    pub fn open(root: impl AsRef<Path>, name: &str, runtime: Handle) -> Result<Self, Error>
    where
        T: Default + DeserializeOwned,
    {
        Self::open_with(root, name, DocOptions::default(), runtime)
    }

    pub fn open_with(
        root: impl AsRef<Path>,
        name: &str,
        options: DocOptions,
        runtime: Handle,
    ) -> Result<Self, Error>
    where
        T: Default + DeserializeOwned,
    {
        let file_name = atomic::doc_file_name(name)?;
        let path = root.as_ref().join(file_name);
        let version = options.migrations.version();
        let (value, needs_save) = load_initial(&path, &options.migrations);
        let mut dirty_gen = 0u64;
        let mut write_seq = 0u64;
        if needs_save {
            match format::encode(version, &value).and_then(|bytes| atomic::write(&path, &bytes, 0))
            {
                Ok(()) => {
                    write_seq = 1;
                }
                Err(err) => {
                    tracing::warn!(
                        path = %path.display(),
                        %err,
                        "failed to persist migrated doc on open"
                    );
                    dirty_gen = 1;
                }
            }
        }
        let shared = Arc::new(Shared {
            path,
            version,
            throttle: options.throttle,
            runtime: runtime.clone(),
            state: Mutex::new(State {
                value,
                dirty_gen,
                written_gen: 0,
            }),
            io_lock: Mutex::new(()),
            notify: Notify::new(),
            write_seq: AtomicU64::new(write_seq),
            writes: AtomicU64::new(0),
        });
        let (close_tx, close_rx) = watch::channel(false);
        runtime.spawn(writer_loop(Arc::clone(&shared), close_rx));
        Ok(Self {
            handle: Arc::new(DocHandle { shared, close_tx }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.handle.shared.path
    }

    pub fn broken_path(&self) -> PathBuf {
        atomic::broken_path(&self.handle.shared.path)
    }

    pub fn version(&self) -> u32 {
        self.handle.shared.version
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        let state = self
            .handle
            .shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.value.clone()
    }

    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let state = self
            .handle
            .shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        f(&state.value)
    }

    pub fn set(&self, value: T) {
        self.update(|slot| {
            *slot = value;
        });
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        self.mutate_if(|value| (f(value), true))
    }

    pub(crate) fn mutate_if<R>(&self, f: impl FnOnce(&mut T) -> (R, bool)) -> R {
        let (out, changed) = {
            let mut state = self
                .handle
                .shared
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let (out, changed) = f(&mut state.value);
            if changed {
                state.dirty_gen += 1;
            }
            (out, changed)
        };
        if changed {
            self.handle.shared.notify.notify_one();
        }
        out
    }

    pub fn is_dirty(&self) -> bool {
        self.handle.shared.is_dirty()
    }

    pub async fn flush(&self) -> Result<(), Error> {
        let shared = Arc::clone(&self.handle.shared);
        self.handle
            .shared
            .runtime
            .spawn_blocking(move || shared.flush_sync())
            .await
            .map_err(|err| Error::Io(std::io::Error::other(err)))?
    }

    #[cfg(test)]
    pub(crate) fn write_count(&self) -> u64 {
        self.handle.shared.writes.load(Ordering::Relaxed)
    }
}

impl<T: Serialize> Shared<T> {
    fn is_dirty(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.dirty_gen != state.written_gen
    }

    fn flush_sync(&self) -> Result<(), Error> {
        let _io = self.io_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let (target_gen, bytes) = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.dirty_gen == state.written_gen {
                return Ok(());
            }
            let bytes = format::encode(self.version, &state.value)?;
            (state.dirty_gen, bytes)
        };
        let seq = self.write_seq.fetch_add(1, Ordering::Relaxed);
        atomic::write(&self.path, &bytes, seq)?;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.written_gen < target_gen {
            state.written_gen = target_gen;
        }
        self.writes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

async fn writer_loop<T>(shared: Arc<Shared<T>>, mut close_rx: watch::Receiver<bool>)
where
    T: Serialize + Send + Sync + 'static,
{
    let retry_backoff = shared.throttle.max(Duration::from_millis(200));
    loop {
        if *close_rx.borrow() {
            return;
        }
        if !shared.is_dirty() {
            let notified = shared.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if *close_rx.borrow() {
                return;
            }
            if !shared.is_dirty() {
                tokio::select! {
                    _ = notified => {}
                    _ = close_rx.wait_for(|&closed| closed) => return,
                }
                continue;
            }
        }
        if !shared.throttle.is_zero() {
            tokio::select! {
                _ = tokio::time::sleep(shared.throttle) => {}
                _ = close_rx.wait_for(|&closed| closed) => return,
            }
        }
        if *close_rx.borrow() {
            return;
        }
        if !shared.is_dirty() {
            continue;
        }
        let shared_clone = Arc::clone(&shared);
        let res = shared
            .runtime
            .spawn_blocking(move || shared_clone.flush_sync())
            .await;
        match res {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                tracing::warn!(path = %shared.path.display(), %err, "failed to save doc");
                tokio::select! {
                    _ = tokio::time::sleep(retry_backoff) => {}
                    _ = close_rx.wait_for(|&closed| closed) => return,
                }
            }
            Err(err) => {
                tracing::warn!(path = %shared.path.display(), %err, "doc save task failed");
                return;
            }
        }
    }
}

fn load_initial<T: Default + DeserializeOwned>(path: &Path, migrations: &Migrations) -> (T, bool) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return (T::default(), false),
        Err(err) => {
            tracing::warn!(path = %path.display(), %err, "failed to read doc, loading defaults");
            return (T::default(), false);
        }
    };
    match decode_document(&bytes, migrations) {
        Ok(loaded) => loaded,
        Err(err) => {
            tracing::warn!(path = %path.display(), %err, "broken doc, loading defaults");
            atomic::keep_aside_broken(path);
            (T::default(), false)
        }
    }
}

fn decode_document<T: DeserializeOwned>(
    bytes: &[u8],
    migrations: &Migrations,
) -> Result<(T, bool), Error> {
    match format::decode_raw(bytes) {
        Ok(env) => {
            let (migrated, changed) = migrations.apply(env.version, env.value)?;
            let value = serde_json::from_value(migrated)?;
            Ok((value, changed))
        }
        Err(primary_err) => match legacy::parse_zustand(bytes) {
            Ok(zustand) => {
                let (migrated, _) = migrations.apply(zustand.version, zustand.state)?;
                let value = serde_json::from_value(migrated)?;
                Ok((value, true))
            }
            Err(_) => Err(primary_err),
        },
    }
}
