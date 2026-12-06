use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use sc_net::Net;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::desk::Desk;
use crate::fetch::FetchTiming;
use crate::loader;
use crate::lru;
use crate::reel::{CommitHook, Reel};
use crate::source::{SourceRule, file_name};

pub struct VideoCache {
    pub(crate) dir: PathBuf,
    pub(crate) net: Net,
    source: SourceRule,
    pub(crate) timing: FetchTiming,
    runtime: Handle,
    desk: Mutex<Desk>,
    pub(crate) poke: watch::Sender<u64>,
    pub(crate) shutdown: watch::Sender<bool>,
    pub(crate) filling: watch::Sender<bool>,
    clear_lock: tokio::sync::Mutex<()>,
    commits: watch::Sender<u64>,
    readers: AtomicU64,
    on_commit: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl VideoCache {
    pub fn init(
        dir: PathBuf,
        net: Net,
        source: SourceRule,
        timing: FetchTiming,
        runtime: Handle,
    ) -> Arc<Self> {
        std::fs::create_dir_all(&dir).ok();
        lru::sweep_parts(&dir);
        let cached = lru::list_video_names(&dir);
        Arc::new(Self {
            dir,
            net,
            source,
            timing,
            runtime,
            desk: Mutex::new(Desk::with_cached(cached)),
            poke: watch::Sender::new(0),
            shutdown: watch::Sender::new(false),
            filling: watch::Sender::new(false),
            clear_lock: tokio::sync::Mutex::new(()),
            commits: watch::Sender::new(0),
            readers: AtomicU64::new(0),
            on_commit: Mutex::new(None),
        })
    }

    pub fn set_on_commit(&self, callback: Arc<dyn Fn() + Send + Sync>) {
        *self
            .on_commit
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(callback);
    }

    pub fn start(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let poked = self.poke.subscribe();
        let stop = self.shutdown.subscribe();
        self.runtime.spawn(loader::work(weak, poked, stop));
    }

    pub fn shutdown(&self) {
        self.shutdown.send_replace(true);
        self.desk().clear();
        self.bump_poke();
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn source(&self) -> &SourceRule {
        &self.source
    }

    pub fn commits(&self) -> watch::Receiver<u64> {
        self.commits.subscribe()
    }

    pub fn cached_name(&self, url: &str) -> Option<String> {
        let url = self.source.check(url).ok()?;
        let name = file_name(url.as_str());
        self.desk().is_cached(&name).then_some(name)
    }

    pub fn touch_cached(&self, name: &str) {
        lru::touch_async(&self.runtime, self.dir.join(name));
    }

    pub async fn open(self: &Arc<Self>, url: &str) -> Result<String, String> {
        let (name, reel) = self.acquire_reel(url).await?;
        if let Some(reel) = reel {
            self.bring_front(&reel);
            reel.opened().await?;
        }
        Ok(name)
    }

    pub fn load_front(self: &Arc<Self>, url: &str) -> Result<(), String> {
        self.load_slot(url, true)
    }

    pub fn load_ahead(self: &Arc<Self>, url: &str) -> Result<(), String> {
        self.load_slot(url, false)
    }

    fn load_slot(self: &Arc<Self>, url: &str, front: bool) -> Result<(), String> {
        let url = self.source.check(url)?;
        let name = file_name(url.as_str());
        let (on_cached, on_commit) = self.hooks();
        let reel = self.desk().take(
            &self.dir,
            &name,
            url.as_str(),
            &self.runtime,
            Some(on_cached),
            Some(on_commit),
        );
        if let Some(reel) = reel {
            if front {
                self.bring_front(&reel);
            } else {
                self.desk().put_ahead(&reel);
                self.bump_poke();
            }
        }
        Ok(())
    }

    pub fn reel(&self, name: &str) -> Option<Arc<Reel>> {
        self.desk().named(name)
    }

    pub fn front_name(&self) -> Option<String> {
        self.desk().front_name()
    }

    pub async fn ready(&self, reel: &Arc<Reel>, reader: u64, at: u64) -> Result<u64, String> {
        reel.ready(reader, at, || self.bring_front(reel)).await
    }

    pub fn new_reader(&self) -> u64 {
        self.readers.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub async fn size(&self) -> Result<u64, String> {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || lru::size(&dir))
            .await
            .map_err(|err| err.to_string())
    }

    pub async fn clear(&self) -> Result<u32, String> {
        let _guard = self.clear_lock.lock().await;
        self.desk().clear();
        self.bump_poke();
        let mut filling = self.filling.subscribe();
        while *filling.borrow_and_update() {
            if filling.changed().await.is_err() {
                break;
            }
        }
        let live = self.desk().live_file_names();
        let dir = self.dir.clone();
        let (removed, names) = tokio::task::spawn_blocking(move || lru::clear_except(&dir, &live))
            .await
            .map_err(|err| err.to_string())?;
        self.desk().unmark_cached(&names);
        self.commits.send_modify(|n| *n += 1);
        Ok(removed)
    }

    pub async fn enforce_limit(&self, limit_mb: u64, keep: Option<String>) -> Result<u64, String> {
        let dir = self.dir.clone();
        let (freed, removed) = tokio::task::spawn_blocking(move || {
            lru::enforce_limit(&dir, limit_mb, keep.as_deref())
        })
        .await
        .map_err(|err| err.to_string())?;
        self.desk().unmark_cached(&removed);
        self.commits.send_modify(|n| *n += 1);
        Ok(freed)
    }

    pub async fn enforce_limit_bytes(
        &self,
        limit_bytes: u64,
        keep: Option<String>,
    ) -> Result<u64, String> {
        let dir = self.dir.clone();
        let (freed, removed) = tokio::task::spawn_blocking(move || {
            lru::enforce_limit_bytes(&dir, limit_bytes, keep.as_deref())
        })
        .await
        .map_err(|err| err.to_string())?;
        self.desk().unmark_cached(&removed);
        self.commits.send_modify(|n| *n += 1);
        Ok(freed)
    }

    async fn acquire_reel(
        self: &Arc<Self>,
        raw: &str,
    ) -> Result<(String, Option<Arc<Reel>>), String> {
        let url = self.source.check(raw)?;
        let name = file_name(url.as_str());
        let path = self.dir.join(&name);

        let (was_cached, seq) = {
            let desk = self.desk();
            if let Some(reel) = desk.named(&name) {
                return Ok((name, Some(reel)));
            }
            (desk.is_cached(&name), desk.commit_seq())
        };
        let on_disk = tokio::fs::try_exists(&path).await.unwrap_or(false);
        if on_disk {
            self.desk().mark_cached(name.clone());
            lru::touch_async(&self.runtime, path);
            return Ok((name, None));
        }
        let (on_cached, on_commit) = self.hooks();
        let reel = {
            let mut desk = self.desk();
            if was_cached && desk.commit_seq() == seq {
                desk.unmark_cached(std::slice::from_ref(&name));
            }
            desk.take(
                &self.dir,
                &name,
                url.as_str(),
                &self.runtime,
                Some(on_cached),
                Some(on_commit),
            )
        };
        if reel.is_none() {
            lru::touch_async(&self.runtime, path);
        }
        Ok((name, reel))
    }

    fn hooks(self: &Arc<Self>) -> (CommitHook, CommitHook) {
        let weak = Arc::downgrade(self);
        let on_cached: CommitHook = Arc::new(move |name| {
            if let Some(cache) = weak.upgrade() {
                cache.desk().mark_cached(name.to_owned());
            }
        });
        let weak = Arc::downgrade(self);
        let on_commit: CommitHook = Arc::new(move |_| {
            if let Some(cache) = weak.upgrade() {
                cache.commits.send_modify(|n| *n += 1);
                let cb = cache
                    .on_commit
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .clone();
                if let Some(cb) = cb {
                    cb();
                }
            }
        });
        (on_cached, on_commit)
    }

    fn bring_front(&self, reel: &Arc<Reel>) {
        self.desk().bring_front(reel);
        self.bump_poke();
    }

    fn bump_poke(&self) {
        self.poke.send_modify(|n| *n += 1);
    }

    pub(crate) fn desk(&self) -> MutexGuard<'_, Desk> {
        match self.desk.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        }
    }
}
