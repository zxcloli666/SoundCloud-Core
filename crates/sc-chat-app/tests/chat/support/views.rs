use std::time::Duration;

use sc_chat::ConvId;
use sc_chat::testkit::PEER;
use serde_json::{Value, json};
use tokio::time::Instant;
use uuid::Uuid;

use super::{Rig, Seed, direct, entry_of, id, posts, user};

impl Rig {
    pub async fn talking(last: i64) -> Self {
        let rig = Rig::seeded(peer_seed()).await;
        rig.posted(last).await;
        rig
    }

    pub async fn posted(&self, last: i64) {
        let conv = id(1);
        self.deliver(2, vec![entry_of(conv, last, posts(conv, 2..=last))])
            .await;
    }

    pub fn messages(&self, conv: ConvId) -> String {
        format!("/chat/conversations/{conv}/messages")
    }

    pub fn thread(&self, conv: ConvId) -> Option<Value> {
        self.slice(&format!("chat_thread:{conv}"))
    }

    pub fn msg(&self, conv: ConvId, client: Uuid) -> Option<Value> {
        self.slice(&format!("chat_msg:{conv}:{client}"))
    }

    pub async fn thread_until(
        &self,
        conv: ConvId,
        what: &str,
        done: impl Fn(&Value) -> bool,
    ) -> Value {
        self.until(&format!("chat_thread:{conv}"), what, done).await
    }

    pub async fn msg_until(
        &self,
        conv: ConvId,
        client: Uuid,
        what: &str,
        done: impl Fn(&Value) -> bool,
    ) -> Value {
        self.until(&format!("chat_msg:{conv}:{client}"), what, done)
            .await
    }

    pub async fn compose_until(
        &self,
        conv: ConvId,
        what: &str,
        done: impl Fn(&Value) -> bool,
    ) -> Value {
        self.until(&format!("chat_compose:{conv}"), what, done)
            .await
    }

    pub async fn absent(&self, key: &str, what: &str) {
        let mut changes = self.app.store().bus().subscribe();
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.app.store().get(key).is_some() {
            if tokio::time::timeout_at(deadline, changes.recv())
                .await
                .is_err()
            {
                panic!("{what}: {key} is still there");
            }
        }
    }

    pub async fn open(&self, conv: ConvId) -> Value {
        self.call("chat.open", json!({"conv": conv})).await;
        self.thread_until(conv, "the thread opens", |thread| thread["load"] == "ready")
            .await
    }
}

pub fn peer_seed() -> Seed {
    let peer = user(PEER, "Peer");
    Seed {
        convs: vec![direct(1, &peer)],
        users: vec![peer],
        ..Seed::default()
    }
}

pub fn rows(thread: &Value) -> Vec<Uuid> {
    thread["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row.as_str()?.strip_prefix("msg:")?.parse().ok())
        .collect()
}

pub fn seqs(thread: &Value) -> Vec<i64> {
    rows(thread)
        .iter()
        .map(|client| (client.as_u128() - 0x1000) as i64)
        .collect()
}

pub fn text(msg: &Value) -> String {
    msg["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["text"].as_str().unwrap().to_owned())
        .collect()
}
