mod fakes;

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

pub use self::fakes::{
    CANCELLED_BARE, CAPTURE_TIMEOUT, FAILED, FakeSg, FakeYuno, PENDING, REDIRECT, REDIRECT_GET,
    REDIRECT_POST, SUCCEEDED, sealing_key,
};
use crate::bundle::tests::{key, keys, sample, signed};
use crate::bundle::{Bundle, Keys};
use crate::card::Card;
use crate::fetch::Fetch;
use crate::serial::SerialStore;
use crate::session::{self, Env, Session};

pub const NUMBER: &str = "4242424242424242";
pub const CVV: &str = "737";
pub const NOW: i64 = 1_800_000_000;
pub const SG_HOSTS: [&str; 2] = ["proxy-ee.smart-glocal.com", "fp-gw.com"];

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(prefix: &str, name: &str) -> Self {
        let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("{prefix}-{name}-{}-{seq}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct TempSerials {
    store: SerialStore,
    path: PathBuf,
    _dir: TempDir,
}

impl TempSerials {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Deref for TempSerials {
    type Target = SerialStore;

    fn deref(&self) -> &SerialStore {
        &self.store
    }
}

pub fn serials(name: &str) -> TempSerials {
    let dir = TempDir::new("pay-card", name);
    let path = dir.path().join("serial");
    let store = SerialStore::at(path.clone());
    TempSerials {
        store,
        path,
        _dir: dir,
    }
}

pub fn real(entry: &str) -> Bundle {
    let text = match entry {
        "bind" => include_str!("../tests/fixtures/bind.json"),
        "token" => include_str!("../tests/fixtures/token.json"),
        "confirm" => include_str!("../tests/fixtures/confirm.json"),
        other => panic!("no fixture {other}"),
    };
    serde_json::from_str(text).unwrap()
}

pub fn real_keys() -> Keys {
    let public = STANDARD.encode(key(7).verifying_key().to_bytes());
    Keys::parse(&format!("test:{public}"))
}

pub fn env() -> Env {
    Env {
        language: "ru-RU".into(),
        tz_offset: -180,
    }
}

pub fn bind_params() -> Value {
    json!({"payment_id": 1, "public_token": "public-token", "widget_name": null})
}

pub fn yuno_params() -> Value {
    json!({"public_api_key": "pk-1", "checkout_session": "cs-1"})
}

pub fn open_real(entry: &str, params: Value, fetch: Arc<dyn Fetch>, name: &str) -> Session {
    session::open(
        real(entry),
        params,
        env(),
        &real_keys(),
        &serials(name),
        NOW,
        fetch,
    )
    .unwrap()
}

pub fn session_with(script: &str, fetch: Arc<dyn Fetch>, name: &str) -> Session {
    let bundle = signed(sample(script, &SG_HOSTS), &key(1));
    session::open(
        bundle,
        bind_params(),
        env(),
        &keys(1),
        &serials(name),
        1_000,
        fetch,
    )
    .unwrap()
}

pub fn card() -> Card {
    Card {
        number: NUMBER.into(),
        expiry: "12/28".into(),
        cvv: CVV.into(),
    }
}
