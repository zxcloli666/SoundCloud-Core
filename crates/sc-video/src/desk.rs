use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use tokio::runtime::Handle;

use crate::reel::{CommitHook, Reel};

const MOST_PARTS: usize = 6;

#[derive(Default)]
pub struct Desk {
    reels: Vec<Arc<Reel>>,
    front: Option<Arc<Reel>>,
    ahead: Option<Arc<Reel>>,
    cached: HashSet<String>,
    commit_seq: u64,
}

impl Desk {
    pub fn with_cached(cached: HashSet<String>) -> Self {
        Self {
            cached,
            ..Self::default()
        }
    }

    pub fn commit_seq(&self) -> u64 {
        self.commit_seq
    }

    pub fn is_cached(&self, name: &str) -> bool {
        self.cached.contains(name)
    }

    pub fn mark_cached(&mut self, name: String) {
        self.commit_seq += 1;
        self.cached.insert(name);
    }

    pub fn unmark_cached(&mut self, names: &[String]) {
        for name in names {
            self.cached.remove(name);
        }
    }

    pub fn named(&self, name: &str) -> Option<Arc<Reel>> {
        self.reels
            .iter()
            .find(|reel| reel.name == name && reel.alive())
            .cloned()
    }

    pub fn take(
        &mut self,
        dir: &Path,
        name: &str,
        url: &str,
        runtime: &Handle,
        on_cached: Option<CommitHook>,
        on_commit: Option<CommitHook>,
    ) -> Option<Arc<Reel>> {
        self.reels.retain(|reel| reel.alive());
        if let Some(reel) = self.named(name) {
            return Some(reel);
        }
        if self.cached.contains(name) {
            return None;
        }
        let reel = Arc::new(Reel::new(
            dir,
            name,
            url,
            runtime.clone(),
            on_cached,
            on_commit,
        ));
        self.reels.push(reel.clone());
        self.trim();
        Some(reel)
    }

    pub fn bring_front(&mut self, reel: &Arc<Reel>) {
        if self.is_ahead(reel) {
            self.ahead = None;
        }
        self.front = Some(reel.clone());
    }

    pub fn put_ahead(&mut self, reel: &Arc<Reel>) {
        if !self.is_front(reel) {
            self.ahead = Some(reel.clone());
        }
    }

    pub fn current(&self) -> Option<Arc<Reel>> {
        [&self.front, &self.ahead]
            .into_iter()
            .flatten()
            .find(|reel| reel.loading())
            .cloned()
    }

    pub fn front_name(&self) -> Option<String> {
        self.front.as_ref().map(|reel| reel.name.clone())
    }

    pub fn live_file_names(&self) -> HashSet<String> {
        let mut names = HashSet::new();
        for reel in &self.reels {
            if reel.alive() {
                names.insert(reel.name.clone());
                if let Some(part) = reel.part().file_name().and_then(|n| n.to_str()) {
                    names.insert(part.to_owned());
                }
            }
        }
        names
    }

    pub fn clear(&mut self) {
        self.front = None;
        self.ahead = None;
        self.cached.clear();
        for reel in self.reels.drain(..) {
            reel.fail("cache cleared".into());
        }
    }

    fn is_front(&self, reel: &Arc<Reel>) -> bool {
        self.front
            .as_ref()
            .is_some_and(|front| Arc::ptr_eq(front, reel))
    }

    fn is_ahead(&self, reel: &Arc<Reel>) -> bool {
        self.ahead
            .as_ref()
            .is_some_and(|ahead| Arc::ptr_eq(ahead, reel))
    }

    fn trim(&mut self) {
        while self.reels.len() > MOST_PARTS {
            let Some(oldest) = self
                .reels
                .iter()
                .position(|reel| !self.is_front(reel) && !self.is_ahead(reel) && reel.evictable())
            else {
                return;
            };
            self.reels.remove(oldest).fail("evicted from queue".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::runtime::Handle;

    use super::{Desk, MOST_PARTS};

    #[tokio::test]
    async fn trim_keeps_front_ahead_and_reels_with_readers() {
        let dir = tempfile::tempdir().unwrap();
        let rt = Handle::current();
        let mut desk = Desk::default();
        let front = desk
            .take(dir.path(), "front.mp4", "front", &rt, None, None)
            .unwrap();
        desk.bring_front(&front);
        let ahead = desk
            .take(dir.path(), "ahead.mp4", "ahead", &rt, None, None)
            .unwrap();
        desk.put_ahead(&ahead);
        let busy = desk
            .take(dir.path(), "busy.mp4", "busy", &rt, None, None)
            .unwrap();
        let _reader = busy.attach_reader().unwrap();
        let evictable = desk
            .take(dir.path(), "old.mp4", "old", &rt, None, None)
            .unwrap();
        for index in 0..MOST_PARTS {
            desk.take(dir.path(), &format!("{index}.mp4"), "url", &rt, None, None);
        }
        assert!(desk.named("front.mp4").is_some());
        assert!(desk.named("ahead.mp4").is_some());
        assert!(desk.named("busy.mp4").is_some());
        assert!(busy.alive());
        assert!(!evictable.alive());
    }

    #[tokio::test]
    async fn take_returns_none_when_marked_cached() {
        let dir = tempfile::tempdir().unwrap();
        let rt = Handle::current();
        let mut desk = Desk::default();
        desk.mark_cached("hit.mp4".into());
        assert!(
            desk.take(dir.path(), "hit.mp4", "url", &rt, None, None)
                .is_none()
        );
    }
}
