use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sc_app::{FilePicker, OpenSpec, Opener, Picking, PortError, SaveSpec, Window};
use sc_chat::{ChatResult, KeyName, KeyStorage, KeyStore, Zeroizing};
use sc_notify::{Badge, BadgeState};

#[derive(Default)]
pub struct Picks {
    next: Mutex<VecDeque<Vec<PathBuf>>>,
    asked: Mutex<Vec<OpenSpec>>,
}

impl Picks {
    pub fn next(&self, paths: Vec<PathBuf>) {
        self.next.lock().unwrap().push_back(paths);
    }

    pub fn asked(&self) -> Vec<OpenSpec> {
        self.asked.lock().unwrap().clone()
    }
}

impl FilePicker for Picks {
    fn open(&self, spec: OpenSpec) -> Picking<Vec<PathBuf>> {
        self.asked.lock().unwrap().push(spec);
        let paths = self.next.lock().unwrap().pop_front().unwrap_or_default();
        Box::pin(async move { Ok(paths) })
    }

    fn save(&self, _spec: SaveSpec) -> Picking<Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Default)]
pub struct MemKeys(Mutex<HashMap<KeyName, Vec<u8>>>);

impl KeyStore for MemKeys {
    fn storage(&self) -> KeyStorage {
        KeyStorage::Os
    }

    fn load(&self, name: KeyName) -> ChatResult<Option<Zeroizing<Vec<u8>>>> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&name)
            .cloned()
            .map(Zeroizing::new))
    }

    fn save(&self, name: KeyName, secret: &[u8]) -> ChatResult<()> {
        self.0.lock().unwrap().insert(name, secret.to_vec());
        Ok(())
    }

    fn delete(&self, name: KeyName) -> ChatResult<()> {
        self.0.lock().unwrap().remove(&name);
        Ok(())
    }
}

pub struct NoopBadge;

impl Badge for NoopBadge {
    fn set(&self, _state: BadgeState) {}
}

pub struct NoOpener;

impl Opener for NoOpener {
    fn open_url(&self, _url: &str) -> Result<(), PortError> {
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
