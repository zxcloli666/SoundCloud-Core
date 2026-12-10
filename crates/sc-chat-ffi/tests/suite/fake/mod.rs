#![allow(dead_code, unused_imports)]

mod clock;
mod origin;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sc_chat::channel::Channel;
use sc_chat::testkit::fixtures::device;
use sc_chat::testkit::{DEVICE, ME, START_MS, Server, TestClock};
use sc_chat::{ChatPhase, ChatStatus, CoreEvent, Tier};
use sc_chat_ffi::{ChatClient, ChatListener, ChatSetup, ChatTransport, Seams};
use serde_json::{Value, json};
use tokio::sync::watch;

pub use clock::HeldClock;
pub use origin::{Origin, REQUEST, Reply, begun, required};

use crate::support::MemoryKeys;

pub const TOKEN: &str = "session";

pub struct Phases(watch::Sender<ChatStatus>);

impl Phases {
    pub async fn status(&self, what: &str, done: impl FnMut(&ChatStatus) -> bool) -> ChatStatus {
        let mut status = self.0.subscribe();
        let last = status.borrow().clone();
        tokio::time::timeout(Duration::from_secs(10), status.wait_for(done))
            .await
            .unwrap_or_else(|_| panic!("{what}, last status {last:?}"))
            .unwrap()
            .clone()
    }

    pub async fn phase(&self, phase: ChatPhase) -> ChatStatus {
        self.status(&format!("phase {phase:?}"), |now| now.phase == phase)
            .await
    }
}

impl ChatListener for Phases {
    fn on_event(&self, event: CoreEvent) {
        if let CoreEvent::Status(status) = event {
            self.0.send_replace(status);
        }
    }
}

pub struct World {
    pub dir: PathBuf,
    pub keys: Arc<MemoryKeys>,
    pub server: Arc<Server>,
    pub origin: Arc<Origin>,
    pub clock: Arc<HeldClock>,
}

pub struct Phone {
    pub client: Arc<ChatClient>,
    pub phases: Arc<Phases>,
}

impl Phone {
    pub async fn sign_in(&self, token: &str) {
        self.phases.phase(ChatPhase::SignedOut).await;
        self.client.set_session(Some(token.into()));
    }
}

impl World {
    pub fn new(origin: Vec<Reply>) -> Self {
        Self {
            dir: std::env::temp_dir().join(format!("sc-chat-ffi-{}", uuid::Uuid::new_v4())),
            keys: Arc::new(MemoryKeys::default()),
            server: Arc::new(Server::new(
                &[Tier::Direct],
                Arc::new(TestClock::at(START_MS)),
            )),
            origin: Origin::new(origin),
            clock: Arc::new(HeldClock::at(START_MS)),
        }
    }

    pub fn phone(&self) -> Phone {
        self.phone_as("0.0.0")
    }

    pub fn phone_as(&self, app_version: &str) -> Phone {
        self.phone_with(app_version, None)
    }

    pub fn phone_with(&self, app_version: &str, star: Option<Arc<Origin>>) -> Phone {
        let phases = Arc::new(Phases(watch::Sender::new(ChatStatus::off())));
        let setup = ChatSetup {
            data_dir: self.dir.to_string_lossy().into_owned(),
            platform: "android".into(),
            device_name: "Test phone".into(),
            app_version: app_version.into(),
        };
        let seams = Seams {
            clock: Some(self.clock.clone()),
            channel: Some(Arc::new(Channel::with_pins(
                self.clock.clone(),
                self.origin.pins(),
            ))),
            exchange: Some(self.server.clone()),
            star: star.map(|star| star as Arc<dyn ChatTransport>),
        };
        let client = ChatClient::with_seams(
            setup,
            self.keys.clone(),
            self.origin.clone(),
            phases.clone(),
            seams,
        )
        .unwrap();
        Phone { client, phases }
    }

    pub fn script_config(&self) {
        self.server.json("GET", "/chat/config", config());
    }

    pub fn script_ready(&self) {
        self.script_config();
        self.server.json("POST", "/chat/devices", device_view());
        self.server.json("PUT", "/chat/devices/me", device_view());
    }

    pub fn calls(&self, method: &str, path: &str) -> usize {
        self.server.calls_to(method, path).len()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn device_view() -> Value {
    device(DEVICE, START_MS, true, true)
}

fn config() -> Value {
    json!({
        "enabled": true,
        "access": "all",
        "send_paused": false,
        "hold_max_ms": 20_000,
        "server_now": START_MS,
        "incarnation": "00000000-0000-0000-0000-000000000000",
        "ock_current": 1,
        "limits": {
            "text_max": 4096,
            "embeds_max": 3,
            "group_members_max": 200,
            "devices_max": 10,
            "envelope_max": 65_536,
            "disappearing_ttls": [3_600],
        },
        "user_id": ME,
        "media": {
            "uploads": true,
            "star": true,
            "quota": 1_073_741_824,
            "used": 1_024,
            "limits": {"album_max": 10, "room_album_max": 4},
        },
    })
}
