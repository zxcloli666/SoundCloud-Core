use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_chat::outbox::{Outbox, OutboxItem};
use sc_chat::sc_chat_wire::prost::Message as _;
use sc_chat::sc_chat_wire::proto::Envelope;
use sc_chat::store::MediaUpload;
use sc_chat::{ChatError, Millis, RichText, SendInput};
use sc_net::wreq::Client;
use sc_net::{Edge, Hop, Tier};
use uuid::Uuid;

use super::{Path, Rig};
use crate::testing::net::pro;
use crate::testing::png;
use crate::upload::UploadChange;
use crate::wire::{Routes, Wire};

const WAIT: Duration = Duration::from_secs(60);

impl Rig {
    pub fn now(&self) -> Millis {
        use sc_chat::Clock;
        self.clock.now_ms()
    }

    pub fn advance(&self, ms: Millis) {
        self.clock.advance(ms as u64);
    }

    pub fn image(&self, seed: u64) -> String {
        let path = self.dir.join(format!("source-{seed}.png"));
        std::fs::write(&path, png::noisy(720, 540, seed)).unwrap();
        path.to_string_lossy().into_owned()
    }

    pub fn uploads(&self) -> Vec<MediaUpload> {
        self.store().uploads().unwrap()
    }

    pub fn upload_files(&self) -> Vec<PathBuf> {
        let kept = [
            crate::upload::delete_queue::DELETES,
            crate::upload::state::ERRORS,
        ];
        std::fs::read_dir(self.dir.join("uploads"))
            .map(|entries| {
                entries
                    .filter_map(|entry| Some(entry.ok()?.path()))
                    .filter(|path| {
                        !kept.contains(&path.file_name().unwrap().to_string_lossy().as_ref())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn post(&self, text: &str) -> SendInput {
        SendInput {
            conversation_id: self.conversation,
            client_id: None,
            text: RichText {
                text: text.into(),
                spans: Vec::new(),
            },
            reply_to: None,
            embeds: Vec::new(),
            forward: None,
        }
    }

    pub fn outbox(&self) -> Vec<OutboxItem> {
        Outbox::new(self.store()).due(Millis::MAX, 100).unwrap()
    }

    pub fn due(&self) -> Vec<OutboxItem> {
        Outbox::new(self.store()).due(self.now(), 100).unwrap()
    }

    pub async fn until(&self, what: &str, done: impl Fn(&Rig) -> bool) {
        let mut pulse = self.pulse.subscribe();
        let mut idle = self.uploads.idle();
        let mut changes = self.uploads.states().subscribe();
        let waiting = async {
            loop {
                if done(self) {
                    return;
                }
                tokio::select! {
                    _ = pulse.changed() => {}
                    _ = idle.changed() => {}
                    _ = changes.recv() => {}
                }
            }
        };
        if tokio::time::timeout(WAIT, waiting).await.is_err() {
            let calls = self.world.with(|state| state.calls.clone());
            panic!(
                "timed out waiting for {what}: {:?} {calls:?} {:?}",
                self.uploads(),
                self.reported()
            );
        }
    }

    pub async fn until_task(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let waiting = async {
            while !done(self) {
                tokio::task::yield_now().await;
            }
        };
        if tokio::time::timeout(WAIT, waiting).await.is_err() {
            panic!("timed out waiting for {what}");
        }
    }

    pub async fn settled(&self) {
        let mut idle = self.uploads.idle();
        for _ in 0..2 {
            idle.borrow_and_update();
            self.uploads.kick();
            tokio::time::timeout(WAIT, idle.changed())
                .await
                .unwrap()
                .unwrap();
        }
    }

    fn reported(&self) -> Vec<(Uuid, ChatError)> {
        let mut changes = self.changes.lock().unwrap();
        let mut errors = self.errors.lock().unwrap();
        while let Ok(change) = changes.try_recv() {
            if let UploadChange::Set { status } = change
                && let Some(error) = status.error
                && errors.last() != Some(&(status.id, error.clone()))
            {
                errors.push((status.id, error));
            }
        }
        errors.clone()
    }

    pub fn no_errors(&self) -> bool {
        self.reported().is_empty()
    }

    pub async fn errors(&self, count: usize) -> Vec<(Uuid, ChatError)> {
        self.until(&format!("{count} reported errors"), |rig| {
            rig.reported().len() >= count
        })
        .await;
        self.reported()
    }
}

pub fn envelope(item: &OutboxItem) -> Envelope {
    Envelope::decode(item.envelope.as_slice()).unwrap()
}

pub(super) fn wire(paths: Arc<Mutex<Vec<Path>>>) -> Wire {
    let http = Client::builder().no_proxy().build().unwrap();
    let nowhere: Routes = Arc::new(|_| Vec::new());
    Wire::routed(Edge::default(), pro(), http, routes(paths), nowhere)
}

fn routes(paths: Arc<Mutex<Vec<Path>>>) -> Routes {
    Arc::new(move |url: &str| {
        paths
            .lock()
            .unwrap()
            .iter()
            .map(|path| match path {
                Path::Relay(via) => Hop {
                    url: via_s3(url, via),
                    tier: Tier::Relay,
                    origin: String::new(),
                },
                Path::Pro(node) => Hop {
                    url: node.clone(),
                    tier: Tier::Pro,
                    origin: String::new(),
                },
            })
            .collect()
    })
}

fn via_s3(url: &str, via: &str) -> String {
    let (_, rest) = url.split_once("://").unwrap_or(("", url));
    let (_, path) = rest.split_once('/').unwrap_or((rest, ""));
    format!("{via}/{path}")
}
