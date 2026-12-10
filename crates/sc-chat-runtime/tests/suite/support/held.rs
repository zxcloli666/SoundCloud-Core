use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_chat::api::{CallOptions, Exchange, Signer};
use sc_chat::channel::{InnerAnswer, InnerCall};
use sc_chat::testkit::Server;
use sc_chat::{ChatResult, Tier, async_trait};
use tokio::sync::{Semaphore, watch};

pub struct Gate {
    reached: watch::Sender<bool>,
    finished: watch::Sender<bool>,
    open: Semaphore,
}

impl Gate {
    pub async fn reached(&self) {
        let mut reached = self.reached.subscribe();
        tokio::time::timeout(
            Duration::from_secs(10),
            reached.wait_for(|reached| *reached),
        )
        .await
        .expect("the held call goes out")
        .unwrap();
    }

    pub async fn finished(&self) {
        let mut finished = self.finished.subscribe();
        tokio::time::timeout(
            Duration::from_secs(10),
            finished.wait_for(|finished| *finished),
        )
        .await
        .expect("the held call ends")
        .unwrap();
    }

    pub fn open(&self) {
        self.open.add_permits(1);
    }
}

pub struct Held {
    server: Arc<Server>,
    gates: Mutex<HashMap<String, VecDeque<Arc<Gate>>>>,
}

impl Held {
    pub fn new(server: Arc<Server>) -> Self {
        Self {
            server,
            gates: Mutex::new(HashMap::new()),
        }
    }

    pub fn hold(&self, method: &str, path: &str) -> Arc<Gate> {
        let gate = Arc::new(Gate {
            reached: watch::Sender::new(false),
            finished: watch::Sender::new(false),
            open: Semaphore::new(0),
        });
        self.gates
            .lock()
            .unwrap()
            .entry(format!("{method} {path}"))
            .or_default()
            .push_back(gate.clone());
        gate
    }
}

#[async_trait]
impl Exchange for Held {
    async fn exchange(
        &self,
        call: &InnerCall,
        signer: &Signer,
        tier: Tier,
        options: &CallOptions,
    ) -> ChatResult<InnerAnswer> {
        let gate = self
            .gates
            .lock()
            .unwrap()
            .get_mut(&format!("{} {}", call.method, call.path))
            .and_then(VecDeque::pop_front);
        if let Some(gate) = &gate {
            gate.reached.send_replace(true);
            if let Ok(permit) = gate.open.acquire().await {
                permit.forget();
            }
        }
        let held = gate;
        let answer = Exchange::exchange(self.server.as_ref(), call, signer, tier, options).await;
        if let Some(gate) = held {
            gate.finished.send_replace(true);
        }
        answer
    }
}
