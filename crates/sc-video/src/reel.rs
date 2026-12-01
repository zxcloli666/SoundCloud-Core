use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::Instant;

pub use crate::waiters::Gap;
use crate::waiters::{NEAR, RUN_MIN, ReelState, Waiter};

pub type CommitHook = Arc<dyn Fn(&str) + Send + Sync>;

pub struct Reel {
    pub name: String,
    pub url: String,
    path: PathBuf,
    runtime: Handle,
    state: Mutex<ReelState>,
    changed: watch::Sender<()>,
    on_cached: Option<CommitHook>,
    on_commit: Option<CommitHook>,
}

pub struct ReaderGuard {
    reel: Arc<Reel>,
}

impl Drop for ReaderGuard {
    fn drop(&mut self) {
        let start = {
            let mut state = self.reel.state();
            state.readers = state.readers.saturating_sub(1);
            let ready =
                state.readers == 0 && state.complete && !state.committing && state.end.is_none();
            if ready {
                state.committing = true;
            }
            ready
        };
        if start {
            let reel = self.reel.clone();
            self.reel.runtime.spawn(async move {
                reel.commit_file().await;
            });
        }
    }
}

struct Waiting<'a> {
    reel: &'a Reel,
    reader: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let reader = self.reader;
        self.reel
            .state()
            .waiting
            .retain(|waiter| waiter.reader != reader);
    }
}

impl Reel {
    pub fn new(
        dir: &Path,
        name: &str,
        url: &str,
        runtime: Handle,
        on_cached: Option<CommitHook>,
        on_commit: Option<CommitHook>,
    ) -> Self {
        Self {
            name: name.to_string(),
            url: url.to_string(),
            path: dir.join(name),
            runtime,
            state: Mutex::default(),
            changed: watch::Sender::new(()),
            on_cached,
            on_commit,
        }
    }

    pub fn part(&self) -> PathBuf {
        self.path.with_extension("part")
    }

    pub fn total(&self) -> Option<u64> {
        self.state().total
    }

    pub fn loading(&self) -> bool {
        let state = self.state();
        !state.complete && !state.committing && state.end.is_none()
    }

    pub fn alive(&self) -> bool {
        self.state().end.is_none()
    }

    pub fn evictable(&self) -> bool {
        let state = self.state();
        !state.complete && !state.committing && state.readers == 0
    }

    pub fn attach_reader(self: &Arc<Self>) -> Option<ReaderGuard> {
        let mut state = self.state();
        if state.committing || state.end.is_some() {
            return None;
        }
        state.readers += 1;
        Some(ReaderGuard { reel: self.clone() })
    }

    pub async fn opened(&self) -> Result<(), String> {
        self.wait(|state| state.total.map(|_| ())).await
    }

    pub async fn wait_closed(&self) {
        let mut changed = self.changed.subscribe();
        loop {
            if self.state().end.is_some() {
                return;
            }
            if changed.changed().await.is_err() {
                return;
            }
        }
    }

    pub async fn ready(&self, reader: u64, at: u64, asked: impl Fn()) -> Result<u64, String> {
        let have = self.state().have.run_end(at);
        if let Some(end) = have {
            return Ok(end);
        }
        self.state().waiting.push(Waiter {
            reader,
            at,
            since: Instant::now(),
        });
        let _waiting = Waiting { reel: self, reader };
        asked();
        self.wait(|state| state.have.run_end(at)).await
    }

    pub fn asks_elsewhere(&self, gap: &Gap, at: u64) -> bool {
        let ran = at >= gap.start + RUN_MIN;
        self.state().unserved().any(|waiter| {
            let near = (at..at + NEAR).contains(&waiter.at);
            !near && (waiter.reader > gap.reader || ran && waiter.starved())
        })
    }

    pub fn gap(&self) -> Option<Gap> {
        let mut state = self.state();
        if state.complete || state.committing || state.end.is_some() {
            return None;
        }
        let next = state.next();
        let from = next.map_or(0, |waiter| state.lowest_near(waiter.at));
        state.served = next.map_or(0, |waiter| waiter.reader.max(state.served));
        let reader = state.served;
        let Some(total) = state.total else {
            return Some(Gap {
                start: 0,
                end: None,
                reader,
            });
        };
        state
            .have
            .gap(from, total)
            .or_else(|| state.have.gap(0, total))
            .map(|gap| Gap {
                start: gap.start,
                end: Some(gap.end),
                reader,
            })
    }

    pub fn learn(&self, total: u64) -> Result<(), String> {
        let known = *self.state().total.get_or_insert(total);
        if known != total {
            return Err("the size changed".into());
        }
        self.changed.send_replace(());
        Ok(())
    }

    pub fn landed(&self, part: Range<u64>) {
        self.state().have.add(part);
        self.changed.send_replace(());
    }

    pub fn begin_finish(&self) -> bool {
        let mut state = self.state();
        if state.end.is_some() || state.committing {
            return false;
        }
        state.complete = true;
        if state.readers == 0 {
            state.committing = true;
            return true;
        }
        self.changed.send_replace(());
        false
    }

    pub async fn finish(&self) {
        if self.begin_finish() {
            self.commit_file().await;
        }
    }

    pub fn fail(&self, err: String) {
        let should_remove = {
            let mut state = self.state();
            if state.end.is_some() {
                return;
            }
            state.committing = false;
            state.end = Some(Err(err));
            true
        };
        if should_remove {
            self.changed.send_replace(());
            let part = self.part();
            self.runtime.spawn(async move {
                let _ = tokio::fs::remove_file(part).await;
            });
        }
    }

    pub fn close_cached(&self) {
        {
            let mut state = self.state();
            if state.end.is_some() {
                return;
            }
            state.complete = true;
            state.committing = false;
            state.end = Some(Ok(()));
        }
        self.changed.send_replace(());
    }

    pub(crate) async fn commit_file(&self) {
        let end = tokio::fs::rename(self.part(), &self.path)
            .await
            .map_err(|e| e.to_string());
        let ok = end.is_ok();
        if ok && let Some(cb) = &self.on_cached {
            cb(&self.name);
        }
        {
            let mut state = self.state();
            state.committing = false;
            if state.end.is_none() {
                state.end = Some(end);
            }
        }
        self.changed.send_replace(());
        if ok && let Some(cb) = &self.on_commit {
            cb(&self.name);
        }
    }

    async fn wait<T>(&self, done: impl Fn(&ReelState) -> Option<T>) -> Result<T, String> {
        let mut changed = self.changed.subscribe();
        loop {
            {
                let state = self.state();
                if let Some(found) = done(&state) {
                    return Ok(found);
                }
                if let Some(Err(err)) = &state.end {
                    return Err(err.clone());
                }
            }
            changed.changed().await.map_err(|e| e.to_string())?;
        }
    }

    fn state(&self) -> MutexGuard<'_, ReelState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        }
    }
}
