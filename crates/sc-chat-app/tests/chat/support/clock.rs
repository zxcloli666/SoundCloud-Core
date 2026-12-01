use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sc_chat::{Clock, Millis, async_trait};
use tokio::sync::watch;

type Naps = Vec<(u64, u64)>;

pub struct HeldClock {
    now: watch::Sender<Millis>,
    naps: watch::Sender<Naps>,
    next: AtomicU64,
}

impl HeldClock {
    pub fn at(now: Millis) -> Self {
        Self {
            now: watch::Sender::new(now),
            naps: watch::Sender::new(Vec::new()),
            next: AtomicU64::new(0),
        }
    }

    pub fn advance(&self, ms: u64) {
        self.now.send_modify(|now| *now += ms as Millis);
    }

    pub async fn napping(&self, what: &str, ms: u64) {
        self.wait(what, |naps| naps.iter().any(|(_, nap)| *nap == ms))
            .await;
    }

    pub async fn pass(&self, what: &str, ms: u64) {
        let id = {
            self.napping(what, ms).await;
            let naps = self.naps.borrow();
            naps.iter().find(|(_, nap)| *nap == ms).unwrap().0
        };
        self.advance(ms);
        self.wait(what, |naps| naps.iter().all(|(nap, _)| *nap != id))
            .await;
    }

    pub async fn pass_all(&self, what: &str, ms: u64, count: usize) {
        self.wait(what, |naps| {
            naps.iter().filter(|(_, nap)| *nap == ms).count() >= count
        })
        .await;
        self.advance(ms);
        self.wait(what, |naps| naps.iter().all(|(_, nap)| *nap != ms))
            .await;
    }

    async fn wait(&self, what: &str, done: impl FnMut(&Naps) -> bool) {
        let mut naps = self.naps.subscribe();
        tokio::time::timeout(Duration::from_secs(10), naps.wait_for(done))
            .await
            .unwrap_or_else(|_| panic!("{what}: naps {:?}", *self.naps.borrow()))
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
