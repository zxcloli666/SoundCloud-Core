use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use sc_app::{Opener, PortError, Window};
use sc_pay_card::{Bundle, CONTRACT, CONTRACT_V3, Fetch, Flow, Request, Response, SERIAL_FLOOR};

use super::{KEY_SEED, START_SECS};

pub fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&KEY_SEED)
}

pub fn bundle_keys_csv() -> String {
    let vk = signing_key().verifying_key();
    format!("k1:{}", STANDARD.encode(vk.as_bytes()))
}

pub fn sign_bundle(
    entry: &str,
    flow: Flow,
    allowed_hosts: &[&str],
    page_hosts: &[&str],
    script: &str,
) -> Bundle {
    let mut bundle = Bundle {
        contract: CONTRACT,
        serial: SERIAL_FLOOR + 100,
        not_after: START_SECS + 86_400,
        kid: "k1".to_string(),
        entry: entry.to_string(),
        flow,
        allowed_hosts: allowed_hosts.iter().map(|s| (*s).to_string()).collect(),
        page_hosts: page_hosts.iter().map(|s| (*s).to_string()).collect(),
        qr_hosts: Vec::new(),
        script: script.to_string(),
        sig: String::new(),
    };
    let sig = signing_key().sign(&bundle.signing_input());
    bundle.sig = STANDARD.encode(sig.to_bytes());
    bundle
}

pub fn sign_bundle_v3(
    entry: &str,
    allowed_hosts: &[&str],
    page_hosts: &[&str],
    qr_hosts: &[&str],
    script: &str,
) -> Bundle {
    let mut bundle = Bundle {
        contract: CONTRACT_V3,
        serial: SERIAL_FLOOR + 200,
        not_after: START_SECS + 86_400,
        kid: "k1".to_string(),
        entry: entry.to_string(),
        flow: Flow::Order,
        allowed_hosts: allowed_hosts.iter().map(|s| (*s).to_string()).collect(),
        page_hosts: page_hosts.iter().map(|s| (*s).to_string()).collect(),
        qr_hosts: qr_hosts.iter().map(|s| (*s).to_string()).collect(),
        script: script.to_string(),
        sig: String::new(),
    };
    let sig = signing_key().sign(&bundle.signing_input());
    bundle.sig = STANDARD.encode(sig.to_bytes());
    bundle
}

pub struct RecordingOpener {
    urls: Mutex<Vec<String>>,
}

impl RecordingOpener {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            urls: Mutex::new(Vec::new()),
        })
    }

    pub fn urls(&self) -> Vec<String> {
        self.urls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Opener for RecordingOpener {
    fn open_url(&self, url: &str) -> Result<(), PortError> {
        self.urls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_string());
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

pub struct NoWindow;

impl Window for NoWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn set_fullscreen(&self, _fullscreen: bool) -> Result<(), PortError> {
        Ok(())
    }
    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

type FetchFn = dyn Fn(&Request) -> Response + Send + Sync;

pub struct ScriptedFetch {
    seen: Mutex<Vec<String>>,
    bodies: Mutex<Vec<String>>,
    handler: Arc<FetchFn>,
}

impl ScriptedFetch {
    pub fn new(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            seen: Mutex::new(Vec::new()),
            bodies: Mutex::new(Vec::new()),
            handler: Arc::new(handler),
        })
    }

    pub fn bodies(&self) -> Vec<String> {
        self.bodies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn urls(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Fetch for ScriptedFetch {
    fn call(&self, request: Request) -> Response {
        self.bodies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(String::from_utf8_lossy(&request.body).into_owned());
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.url.clone());
        (self.handler)(&request)
    }
}
