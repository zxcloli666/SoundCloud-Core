use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_chat::api::wire::b64;
use sc_chat::crypto::{Ck, MessageAt, seal_message};
use sc_chat::envelope::{self, Content};
use sc_chat::sc_chat_wire::proto::Envelope;
use sc_chat::store::SyncState;
use sc_chat::testkit::fixtures::{answer, text};
use sc_chat::testkit::{PEER, PEER_DEVICE, START_MS, Server, Step};
use sc_chat::{ConvId, MessageClass, RichText};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use super::{GONE, INC, Rig, Seed, config, device_view};

pub const CK: [u8; 32] = [7; 32];

pub struct Taken(watch::Receiver<Option<u64>>);
const SYNC: &str = "/chat/sync";

pub fn client(seq: i64) -> Uuid {
    Uuid::from_u128(0x1000 + seq as u128)
}

fn sealed(
    conv: ConvId,
    seq: i64,
    class: MessageClass,
    target: Option<i64>,
    body: &Envelope,
    sender: &str,
) -> Value {
    let at = MessageAt {
        conversation_id: conv,
        epoch: 1,
        sender_device: PEER_DEVICE,
        client_id: client(seq),
        class,
    };
    let sealed = seal_message(&Ck::from_bytes(CK), &at, body).unwrap();
    json!({
        "seq": seq,
        "client_id": client(seq),
        "sender": sender,
        "sender_device": PEER_DEVICE,
        "class": class.as_str(),
        "epoch": 1,
        "target_seq": target,
        "body": b64::encode(&sealed),
        "ts": START_MS + seq * 1000,
        "expires_at": null,
    })
}

pub fn post_from(conv: ConvId, seq: i64, sender: &str, body: &str) -> Value {
    sealed(conv, seq, MessageClass::Post, None, &text(body), sender)
}

pub fn edit_from(conv: ConvId, seq: i64, target: i64, body: &str) -> Value {
    let content = Content::Edit {
        target,
        text: RichText {
            text: body.to_owned(),
            spans: Vec::new(),
        },
    };
    let envelope = envelope::encode(&content).unwrap();
    sealed(conv, seq, MessageClass::Edit, Some(target), &envelope, PEER)
}

pub fn posts(conv: ConvId, seqs: std::ops::RangeInclusive<i64>) -> Vec<Value> {
    seqs.map(|seq| post_from(conv, seq, PEER, &format!("message {seq}")))
        .collect()
}

pub fn entry_of(conv: ConvId, last_seq: i64, messages: Vec<Value>) -> Value {
    json!({
        "id": conv,
        "last_seq": last_seq,
        "key_epoch": 1,
        "messages": messages,
        "more": false,
        "marks": [],
        "typing": [],
    })
}

fn stall(
    server: Weak<Server>,
    synced: Arc<watch::Sender<bool>>,
    polls: Arc<watch::Sender<u64>>,
) -> Step {
    Step::Stall(Box::new(move || {
        synced.send_replace(true);
        polls.send_modify(|polls| *polls += 1);
        if let Some(found) = server.upgrade() {
            let next = stall(server.clone(), synced.clone(), polls.clone());
            found.on("POST", SYNC, next);
        }
    }))
}

impl Rig {
    pub fn seed(&self, seed: Seed) {
        let requests = seed.requests;
        let app = self.app.clone();
        let hook = move || {
            let core = app
                .state::<sc_chat_app::Chat>()
                .runtime()
                .core()
                .expect("the chat core is open");
            core.store
                .set_sync_state(SyncState {
                    pos: 0,
                    inc: Some(INC),
                })
                .unwrap();
            core.store.put_users(&seed.users).unwrap();
            core.store.put_conversations(&seed.convs).unwrap();
            for summary in &seed.convs {
                core.store
                    .put_ck(summary.id, 1, &Ck::from_bytes(CK))
                    .unwrap();
            }
            for (id, meta) in &seed.metas {
                core.store.put_group_meta(*id, meta).unwrap();
            }
            core.sync.load_tally().unwrap();
        };
        self.server.json("GET", "/chat/config", config(true));
        self.server.on(
            "POST",
            "/chat/devices",
            Step::Run(Box::new(hook), Box::new(Step::Json(200, device_view()))),
        );
        self.server.json("PUT", "/chat/devices/me", device_view());
        let mut answered = answer(1, INC, Vec::new());
        answered["gone"] = json!([GONE]);
        answered["requests_count"] = json!(requests);
        self.server.json("POST", SYNC, answered);
        let next = stall(
            Arc::downgrade(&self.server),
            self.synced.clone(),
            self.polls.clone(),
        );
        self.server.on("POST", SYNC, next);
    }

    pub async fn synced(&self) {
        let mut synced = self.synced.subscribe();
        tokio::time::timeout(Duration::from_secs(10), synced.wait_for(|landed| *landed))
            .await
            .expect("the first sync lands")
            .unwrap();
    }

    pub async fn deliver(&self, pos: u64, convs: Vec<Value>) {
        self.deliver_answer(answer(pos, INC, convs)).await;
    }

    pub async fn deliver_answer(&self, answered: Value) {
        let taken = self.script("POST", SYNC, Step::Json(200, answered));
        self.landed(taken).await;
    }

    pub fn script(&self, method: &str, path: &str, step: Step) -> Taken {
        let taken = watch::Sender::new(None::<u64>);
        let seen = taken.subscribe();
        let counted = self.polls.clone();
        let hook = move || {
            taken.send_replace(Some(*counted.borrow()));
        };
        self.server
            .on(method, path, Step::Run(Box::new(hook), Box::new(step)));
        Taken(seen)
    }

    pub async fn taken(&self, taken: Taken) {
        let Taken(mut seen) = taken;
        tokio::time::timeout(Duration::from_secs(10), seen.wait_for(Option::is_some))
            .await
            .expect("the scripted call is made")
            .unwrap();
    }

    pub async fn landed(&self, taken: Taken) {
        let Taken(mut seen) = taken;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut polls = self.polls.subscribe();
        while seen.borrow().is_none() {
            self.chat().runtime().kick();
            let moved = async {
                tokio::select! {
                    _ = polls.changed() => {}
                    _ = seen.changed() => {}
                }
            };
            tokio::time::timeout_at(deadline, moved)
                .await
                .expect("the scripted answer is taken");
        }
        let before = seen.borrow().unwrap();
        tokio::time::timeout_at(deadline, polls.wait_for(|now| *now > before))
            .await
            .expect("the scripted answer is applied")
            .unwrap();
    }
}
