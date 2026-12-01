use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_chat::channel::{BUSY_RETRY_MS, Channel, InnerAnswer};
use sc_chat::crypto::DeviceKeys;
use sc_chat::sc_chat_wire::proto::Pow;
use sc_chat::{ChatError, ChatResult, Clock, KeyStore, Millis, Tier};

use super::exchange::{Call, Miss, Signer, attempt, over_tiers};
use super::node::{Node, Nodes};
use super::{pow, wire};

const HOLD_FOR_MS: Millis = 20 * 60_000;
const SOLVE_ROUNDS: usize = 3;

pub(crate) struct Lane {
    channel: Arc<Channel>,
    clock: Arc<dyn Clock>,
    last: Mutex<Option<Tier>>,
    held: Mutex<HashMap<String, Held>>,
    loading: tokio::sync::Mutex<()>,
    solving: Mutex<Arc<AtomicBool>>,
}

struct Held {
    signer: Arc<Signer>,
    node: Node,
    since: Millis,
}

impl Lane {
    pub(crate) fn new(channel: Arc<Channel>, clock: Arc<dyn Clock>) -> Self {
        Self {
            channel,
            clock,
            last: Mutex::new(None),
            held: Mutex::new(HashMap::new()),
            loading: tokio::sync::Mutex::new(()),
            solving: Mutex::new(Arc::new(AtomicBool::new(false))),
        }
    }

    pub(crate) async fn send(
        &self,
        nodes: &Nodes,
        order: &[Node],
        signer: &Signer,
        call: &Call,
        checking: &(dyn Fn(bool) + Sync),
    ) -> ChatResult<(Node, InnerAnswer)> {
        let mut missed = ChatError::Offline;
        for node in order {
            let transport = nodes.transport(*node);
            match self.ask(transport, signer, call, checking).await {
                Ok(answer) => return Ok((*node, answer)),
                Err(Miss::Fatal(error)) => return Err(error),
                Err(Miss::Tier(error)) => missed = error,
            }
        }
        Err(missed)
    }

    pub(crate) fn cancel(&self) {
        let mut solving = lock(&self.solving);
        solving.store(true, Ordering::Relaxed);
        *solving = Arc::new(AtomicBool::new(false));
    }

    async fn ask(
        &self,
        transport: &dyn sc_chat::Transport,
        signer: &Signer,
        call: &Call,
        checking: &(dyn Fn(bool) + Sync),
    ) -> Result<InnerAnswer, Miss> {
        let mut proof = None;
        let mut solved = 0;
        loop {
            let answer = self.round(transport, signer, call, proof.as_ref()).await?;
            let Some((seed, effort)) = wire::pow_ticket(&answer) else {
                return Ok(answer);
            };
            if solved == SOLVE_ROUNDS {
                return Err(Miss::Fatal(ChatError::Busy {
                    retry_ms: BUSY_RETRY_MS,
                }));
            }
            solved += 1;
            let cancel = lock(&self.solving).clone();
            checking(true);
            let found = pow::prove(signer, &call.inner.path, seed, effort, cancel).await;
            checking(false);
            proof = Some(found.map_err(Miss::Fatal)?);
        }
    }

    async fn round(
        &self,
        transport: &dyn sc_chat::Transport,
        signer: &Signer,
        call: &Call,
        proof: Option<&Pow>,
    ) -> Result<InnerAnswer, Miss> {
        let order = tier_order(transport.tiers(), *lock(&self.last));
        let (tier, answer) = over_tiers(order, |tier| {
            attempt(&self.channel, transport, signer, call, proof, tier)
        })
        .await?;
        *lock(&self.last) = Some(tier);
        Ok(answer)
    }

    pub(crate) async fn signer(&self, store: Arc<dyn KeyStore>) -> ChatResult<Arc<Signer>> {
        let _one_at_a_time = self.loading.lock().await;
        let (device_id, keys) =
            tokio::task::spawn_blocking(move || DeviceKeys::load_or_create(store.as_ref()))
                .await
                .map_err(|_| ChatError::Keychain)??;
        Ok(Arc::new(Signer {
            device_id,
            keys: Arc::new(keys),
        }))
    }

    pub(crate) fn hold(&self, request_id: &str, signer: Arc<Signer>, node: Node) {
        let now = self.clock.now_ms();
        let mut held = lock(&self.held);
        held.retain(|_, entry| now - entry.since < HOLD_FOR_MS);
        held.insert(
            request_id.to_owned(),
            Held {
                signer,
                node,
                since: now,
            },
        );
    }

    pub(crate) fn held(&self, request_id: &str) -> Option<(Arc<Signer>, Node)> {
        let now = self.clock.now_ms();
        lock(&self.held)
            .get(request_id)
            .filter(|entry| now - entry.since < HOLD_FOR_MS)
            .map(|entry| (entry.signer.clone(), entry.node))
    }

    pub(crate) fn release(&self, request_id: &str) {
        lock(&self.held).remove(request_id);
    }

    pub(crate) fn release_all(&self) {
        lock(&self.held).clear();
    }
}

pub(crate) fn tier_order(tiers: Vec<Tier>, last: Option<Tier>) -> Vec<Tier> {
    let mut order = tiers;
    if let Some(at) = last.and_then(|last| order.iter().position(|tier| *tier == last)) {
        order[..=at].rotate_right(1);
    }
    order
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
