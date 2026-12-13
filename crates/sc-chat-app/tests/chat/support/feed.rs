use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_chat::api::wire::b64;
use sc_chat::crypto::{Ck, MessageAt, seal_message};
use sc_chat::envelope::{self, Content, Post};
use sc_chat::sc_chat_wire::proto::Envelope;
use sc_chat::store::SyncState;
use sc_chat::testkit::fixtures::{answer, text};
use sc_chat::testkit::{PEER, PEER_DEVICE, START_MS, Step};
use sc_chat::{Clock, ConvId, MessageClass, RichText};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use super::{GONE, INC, Rig, Seed, WAIT, config, device_view};

pub const CK: [u8; 32] = [7; 32];

pub struct Taken(watch::Receiver<Option<Value>>);
const SYNC: &str = "/chat/sync";

#[derive(Default)]
pub struct Feed {
    on: AtomicBool,
    top: AtomicU64,
    next: watch::Sender<Option<Value>>,
    polls: watch::Sender<u64>,
    asked: Mutex<Vec<Value>>,
}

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

pub fn post_with(conv: ConvId, seq: i64, sender: &str, post: Post) -> Value {
    let envelope = envelope::encode(&Content::Post(post)).unwrap();
    sealed(conv, seq, MessageClass::Post, None, &envelope, sender)
}

pub fn said(body: &str) -> Post {
    Post {
        text: RichText {
            text: body.to_owned(),
            spans: Vec::new(),
        },
        reply_to: None,
        mentions: Vec::new(),
        embeds: Vec::new(),
        attachments: Vec::new(),
        forwarded_from: None,
        webhook: None,
    }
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

impl Feed {
    pub fn takes(&self, method: &str, path: &str) -> bool {
        self.on.load(Ordering::SeqCst) && method == "POST" && path == SYNC
    }

    pub async fn answer(&self, body: &[u8]) -> Vec<u8> {
        let asked: Value = serde_json::from_slice(body).unwrap();
        let pos = asked["pos"].clone();
        self.asked.lock().unwrap().push(asked);
        self.next.send_if_modified(|next| {
            let applied = next.as_ref().is_some_and(|answer| answer["pos"] == pos);
            if applied {
                *next = None;
            }
            applied
        });
        let offered = self.next.borrow().clone();
        if let Some(answer) = offered {
            return serde_json::to_vec(&answer).unwrap();
        }
        self.polls.send_modify(|polls| *polls += 1);
        std::future::pending().await
    }

    pub fn offer(&self, answer: Value) {
        let pos = answer["pos"].as_u64().unwrap();
        let top = self.top.fetch_max(pos, Ordering::SeqCst);
        assert!(top < pos, "pos moves forward: {top} then {pos}");
        self.on.store(true, Ordering::SeqCst);
        self.next.send_replace(Some(answer));
    }

    pub async fn applied(&self, what: &str) {
        let mut next = self.next.subscribe();
        tokio::time::timeout(WAIT, next.wait_for(Option::is_none))
            .await
            .unwrap_or_else(|_| panic!("{what}: the client still asks with the old pos"))
            .unwrap();
    }

    pub fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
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
        self.origin.feed.offer(answered);
    }

    pub async fn synced(&self) {
        self.origin.feed.applied("the first sync lands").await;
    }

    pub async fn deliver(&self, pos: u64, convs: Vec<Value>) {
        self.deliver_answer(answer(pos, INC, convs)).await;
    }

    pub async fn deliver_answer(&self, answered: Value) {
        self.origin.feed.offer(answered);
        self.chat().runtime().kick();
        self.origin.feed.applied("the answer is applied").await;
    }

    pub fn script(&self, method: &str, path: &str, step: Step) -> Taken {
        let taken = watch::Sender::new(None::<Value>);
        let seen = taken.subscribe();
        let server = Arc::downgrade(&self.server);
        let (called, at) = (method.to_owned(), path.to_owned());
        let hook = move || {
            let call = server
                .upgrade()
                .and_then(|server| server.calls_to(&called, &at).pop());
            taken.send_replace(call.map(|call| call.body));
        };
        self.server
            .on(method, path, Step::Run(Box::new(hook), Box::new(step)));
        Taken(seen)
    }

    pub async fn taken(&self, taken: Taken) {
        let Taken(mut seen) = taken;
        tokio::time::timeout(WAIT, seen.wait_for(Option::is_some))
            .await
            .expect("the scripted call is made")
            .unwrap();
    }

    pub async fn landed(&self, taken: Taken) {
        let Taken(mut seen) = taken;
        let deadline = Instant::now() + WAIT;
        let mut polls = self.origin.feed.polls.subscribe();
        while seen.borrow().is_none() {
            self.chat().runtime().kick();
            let moved = async {
                tokio::select! {
                    _ = polls.changed() => {}
                    _ = seen.changed() => {}
                    () = tokio::time::sleep(Duration::from_millis(200)) => {}
                }
            };
            tokio::time::timeout_at(deadline, moved)
                .await
                .expect("the scripted answer is taken");
        }
        let body = seen.borrow().clone().unwrap();
        let item: Uuid = serde_json::from_value(body["client_id"].clone()).unwrap();
        while self.due(item) {
            let moved = async {
                tokio::select! {
                    changed = polls.changed() => { changed.unwrap(); }
                    () = tokio::time::sleep(Duration::from_millis(200)) => {
                        self.chat().runtime().kick();
                    }
                }
            };
            tokio::time::timeout_at(deadline, moved)
                .await
                .expect("the scripted answer is applied");
        }
    }

    fn due(&self, item: Uuid) -> bool {
        let core = self.chat().runtime().core().expect("the chat core is open");
        let due = core.outbox.due(self.clock.now_ms(), 1_000).unwrap();
        due.iter().any(|found| found.client_id == item)
    }
}
