use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sc_chat::{Clock, Millis, async_trait};
use tokio::sync::watch;

type Naps = Vec<(u64, u64)>;

pub struct HeldClock {
    now: watch::Sender<Millis>,
    naps: watch::Sender<Naps>,
    next: AtomicU64,
    passed: AtomicU64,
}

impl HeldClock {
    pub fn at(now: Millis) -> Self {
        Self {
            now: watch::Sender::new(now),
            naps: watch::Sender::new(Vec::new()),
            next: AtomicU64::new(0),
            passed: AtomicU64::new(0),
        }
    }

    pub fn advance(&self, ms: u64) {
        self.now.send_modify(|now| *now += ms as Millis);
    }

    pub fn naps(&self) -> Vec<u64> {
        self.naps.borrow().iter().map(|(_, ms)| *ms).collect()
    }

    pub async fn napping(&self, what: &str, matches: impl Fn(u64) -> bool) -> u64 {
        self.find(what, &matches).await.1
    }

    pub async fn pass(&self, what: &str, matches: impl Fn(u64) -> bool) -> u64 {
        let (id, ms) = self.find(what, &matches).await;
        self.now.send_modify(|now| *now += ms as Millis);
        self.wait(what, |naps| naps.iter().all(|(nap, _)| *nap != id))
            .await;
        self.passed.fetch_max(id + 1, Ordering::SeqCst);
        ms
    }

    pub async fn count(&self, what: &str, ms: u64, wanted: usize) {
        self.wait(what, |naps| {
            naps.iter().filter(|(_, nap)| *nap == ms).count() == wanted
        })
        .await;
    }

    pub async fn quiet(&self, what: &str, matches: impl Fn(u64) -> bool) {
        self.wait(what, |naps| naps.iter().all(|(_, ms)| !matches(*ms)))
            .await;
    }

    async fn find(&self, what: &str, matches: &impl Fn(u64) -> bool) -> (u64, u64) {
        let from = self.passed.load(Ordering::SeqCst);
        let pick = |naps: &Naps| {
            naps.iter()
                .copied()
                .find(|(id, ms)| *id >= from && matches(*ms))
        };
        self.wait(what, |naps| pick(naps).is_some()).await;
        pick(&self.naps.borrow()).unwrap()
    }

    async fn wait(&self, what: &str, done: impl FnMut(&Naps) -> bool) {
        let mut naps = self.naps.subscribe();
        tokio::time::timeout(Duration::from_secs(10), naps.wait_for(done))
            .await
            .unwrap_or_else(|_| panic!("{what}: naps {:?}", self.naps()))
            .unwrap();
    }
}

struct Awake<'a> {
    naps: &'a watch::Sender<Naps>,
    id: u64,
}

impl Drop for Awake<'_> {
    fn drop(&mut self) {
        self.naps
            .send_modify(|naps| naps.retain(|(id, _)| *id != self.id));
    }
}

#[async_trait]
impl Clock for HeldClock {
    fn now_ms(&self) -> Millis {
        *self.now.borrow()
    }

    async fn sleep(&self, ms: u64) {
        if ms == 0 {
            return;
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let until = self.now_ms() + ms as Millis;
        let mut now = self.now.subscribe();
        self.naps.send_modify(|naps| naps.push((id, ms)));
        let _awake = Awake {
            naps: &self.naps,
            id,
        };
        let _ = now.wait_for(|now| *now >= until).await;
    }
}
