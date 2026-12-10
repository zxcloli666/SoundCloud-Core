#![allow(dead_code, unused_imports)]

mod clock;
mod held;
mod origin;
mod seed;
mod vault;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sc_chat::api::wire::RegisterDevice;
use sc_chat::channel::Channel;
use sc_chat::testkit::fixtures::device;
use sc_chat::testkit::{DEVICE, ME, Recorder, START_MS, Server, TestClock};
use sc_chat::{ChatPhase, Tier, Transport};
use sc_chat_runtime::{Parts, Runtime, Status};
use serde_json::{Value, json};
use tokio::runtime::Handle;
use tokio::sync::watch;

pub use clock::HeldClock;
pub use held::{Gate, Held};
pub use origin::{
    Origin, REQUEST, Reply, SESSION, begun, clock as clock_answer, pending, required, switched_off,
};
pub use seed::{post, post_with_track};
pub use vault::{Os, TestVault};

pub const TOKEN: &str = "session";

pub struct Kit {
    pub server: Arc<Server>,
    pub held: Arc<Held>,
    pub vault: Arc<TestVault>,
    pub clock: Arc<HeldClock>,
    pub events: Arc<Recorder>,
    pub session: Arc<watch::Sender<Option<String>>>,
    pub foreground: watch::Sender<bool>,
    pub device: RegisterDevice,
    pub dir: PathBuf,
    _scratch: tempfile::TempDir,
}

impl Kit {
    pub fn new() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let server = Arc::new(Server::new(
            &[Tier::Direct],
            Arc::new(TestClock::at(START_MS)),
        ));
        Self {
            held: Arc::new(Held::new(server.clone())),
            server,
            vault: Arc::new(TestVault::default()),
            clock: Arc::new(HeldClock::at(START_MS)),
            events: Arc::new(Recorder::default()),
            session: Arc::new(watch::Sender::new(None)),
            foreground: watch::Sender::new(false),
            device: RegisterDevice {
                platform: "macos".into(),
                name: "macOS".into(),
                app_version: "1.0.0".into(),
                caps: Vec::new(),
            },
            dir: scratch.path().join("chat"),
            _scratch: scratch,
        }
    }

    pub fn signed_in() -> Self {
        let kit = Self::new();
        kit.sign_in(TOKEN);
        kit
    }

    pub fn sign_in(&self, token: &str) {
        self.session.send_replace(Some(token.to_owned()));
    }

    pub fn sign_out(&self) {
        self.session.send_replace(None);
    }

    pub fn start(&self) -> Runtime {
        self.start_as(self.device.clone())
    }

    pub fn start_as(&self, device: RegisterDevice) -> Runtime {
        self.run(device, self.server.clone(), None, None, false)
    }

    pub fn start_watching(&self) -> Runtime {
        self.run(self.device.clone(), self.server.clone(), None, None, true)
    }

    pub fn start_sealed(&self, main: &Arc<Origin>, star: Option<&Arc<Origin>>) -> Runtime {
        let channel = Arc::new(Channel::with_pins(self.clock.clone(), main.pins()));
        let star = star.map(|star| star.clone() as Arc<dyn Transport>);
        self.run(
            self.device.clone(),
            main.clone(),
            star,
            Some(channel),
            false,
        )
    }

    fn run(
        &self,
        device: RegisterDevice,
        transport: Arc<dyn Transport>,
        star: Option<Arc<dyn Transport>>,
        channel: Option<Arc<Channel>>,
        public_watch: bool,
    ) -> Runtime {
        Runtime::start(Parts {
            runtime: Handle::current(),
            dir: self.dir.clone(),
            device,
            wake: false,
            public_watch,
            clock: self.clock.clone(),
            transport,
            star,
            channel,
            exchange: Some(self.held.clone()),
            vault: self.vault.clone(),
            events: self.events.clone(),
            session: self.session.subscribe(),
            foreground: self.foreground.subscribe(),
        })
    }

    pub async fn ready(&self) -> Runtime {
        self.script_ready();
        let runtime = self.start();
        phase(&mut runtime.status(), ChatPhase::Ready).await;
        runtime
    }

    pub async fn ready_watching(&self) -> Runtime {
        self.script_ready();
        let runtime = self.start_watching();
        phase(&mut runtime.status(), ChatPhase::Ready).await;
        runtime
    }

    pub fn script_ready(&self) {
        self.script_ready_as(ME);
    }

    pub fn script_ready_as(&self, user: &str) {
        self.server
            .json("GET", "/chat/config", config(true, Some(user)));
        self.server.json("POST", "/chat/devices", device_view());
        self.server.json("PUT", "/chat/devices/me", device_view());
    }

    pub fn calls(&self, method: &str, path: &str) -> usize {
        self.server.calls_to(method, path).len()
    }

    pub fn database_files(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut found: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("chat.db"))
            .collect();
        found.sort();
        found
    }
}

pub async fn until(
    status: &mut watch::Receiver<Status>,
    what: &str,
    mut done: impl FnMut(&Status) -> bool,
) -> Status {
    let found = tokio::time::timeout(Duration::from_secs(10), status.wait_for(|now| done(now)))
        .await
        .map(|found| found.expect("the runtime is alive").clone());
    match found {
        Ok(found) => found,
        Err(_) => panic!("{what}, last status {:?}", status.borrow()),
    }
}

pub async fn phase(status: &mut watch::Receiver<Status>, phase: ChatPhase) -> Status {
    until(status, &format!("phase {phase:?}"), |now| {
        now.chat.phase == phase
    })
    .await
}

pub fn config(enabled: bool, user: Option<&str>) -> Value {
    json!({
        "enabled": enabled,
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
        "user_id": user,
        "media": {
            "uploads": true,
            "star": true,
            "quota": 1_073_741_824,
            "used": 1_024,
            "limits": {"album_max": 10, "room_album_max": 4},
        },
    })
}

pub fn device_view() -> Value {
    device(DEVICE, START_MS, true, true)
}

pub fn settings(blocked: &[&str]) -> Value {
    json!({
        "dm_policy": "everyone",
        "read_receipts": true,
        "typing": true,
        "presence_share": true,
        "restricted_until": null,
        "blocked": blocked
            .iter()
            .map(|user| json!({"user_id": user, "username": null, "avatar_url": null, "at": START_MS}))
            .collect::<Vec<_>>(),
    })
}
