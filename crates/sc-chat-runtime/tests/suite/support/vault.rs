use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use sc_chat::{ChatError, ChatResult, KeyName, KeyStorage, KeyStore, Zeroizing};
use sc_chat_runtime::{ResetPlan, Vault};
use tokio::sync::{Notify, watch};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Works,
    Denies,
    Broken,
}

type Hook = Arc<dyn Fn() + Send + Sync>;
type Secrets = HashMap<KeyName, Vec<u8>>;

struct State {
    os: Secrets,
    file: Option<Secrets>,
    storage: KeyStorage,
    mode: Os,
    denied: bool,
    fallback: bool,
    asks: usize,
    fallback_asks: usize,
    allows: usize,
    sweeps: usize,
    resets: Vec<ResetPlan>,
}

pub struct TestVault {
    state: Mutex<State>,
    changes: watch::Sender<u64>,
    refusals: Notify,
    hook: Mutex<Option<Hook>>,
}

impl Default for TestVault {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                os: HashMap::new(),
                file: None,
                storage: KeyStorage::Os,
                mode: Os::Works,
                denied: false,
                fallback: false,
                asks: 0,
                fallback_asks: 0,
                allows: 0,
                sweeps: 0,
                resets: Vec::new(),
            }),
            changes: watch::Sender::new(0),
            refusals: Notify::new(),
            hook: Mutex::new(None),
        }
    }
}

impl TestVault {
    pub fn set_os(&self, mode: Os) {
        self.state().mode = mode;
        self.bump();
    }

    pub fn allow_fallback(&self, allowed: bool) {
        self.state().fallback = allowed;
    }

    pub fn on_ask(&self, hook: impl Fn() + Send + Sync + 'static) {
        *self.hook.lock().unwrap() = Some(Arc::new(hook));
    }

    pub fn names(&self) -> Vec<KeyName> {
        let state = self.state();
        let secrets = match state.storage {
            KeyStorage::Os => Some(&state.os),
            KeyStorage::File => state.file.as_ref(),
        };
        let mut names: Vec<KeyName> = secrets
            .into_iter()
            .flat_map(|keys| keys.keys().copied())
            .collect();
        names.sort_by_key(|name| name.as_str());
        names
    }

    pub fn file_names(&self) -> usize {
        self.state().file.as_ref().map_or(0, HashMap::len)
    }

    pub fn asks(&self) -> usize {
        self.state().asks
    }

    pub fn fallback_asks(&self) -> usize {
        self.state().fallback_asks
    }

    pub fn allows(&self) -> usize {
        self.state().allows
    }

    pub fn sweeps(&self) -> usize {
        self.state().sweeps
    }

    pub fn resets(&self) -> Vec<ResetPlan> {
        self.state().resets.clone()
    }

    pub async fn until(&self, what: &str, done: impl Fn(&TestVault) -> bool) {
        let mut changes = self.changes.subscribe();
        tokio::time::timeout(Duration::from_secs(10), changes.wait_for(|_| done(self)))
            .await
            .unwrap_or_else(|_| panic!("{what}"))
            .unwrap();
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn bump(&self) {
        self.changes.send_modify(|changes| *changes += 1);
    }

    fn ask<T>(&self, op: impl FnOnce(&mut Secrets) -> T) -> ChatResult<T> {
        {
            let mut state = self.state();
            if state.storage == KeyStorage::File {
                let done = op(state.file.get_or_insert_default());
                drop(state);
                self.bump();
                return Ok(done);
            }
            if state.denied {
                return Err(ChatError::KeychainDenied);
            }
            state.asks += 1;
        }
        let hook = self.hook.lock().unwrap().clone();
        if let Some(hook) = hook {
            hook();
        }
        let done = {
            let mut state = self.state();
            match state.mode {
                Os::Works => Ok(op(&mut state.os)),
                Os::Broken => Err(ChatError::Keychain),
                Os::Denies => {
                    if !state.denied {
                        state.denied = true;
                        self.refusals.notify_one();
                    }
                    Err(ChatError::KeychainDenied)
                }
            }
        };
        self.bump();
        done
    }
}

impl KeyStore for TestVault {
    fn storage(&self) -> KeyStorage {
        self.state().storage
    }

    fn load(&self, name: KeyName) -> ChatResult<Option<Zeroizing<Vec<u8>>>> {
        self.ask(|keys| keys.get(&name).cloned().map(Zeroizing::new))
    }

    fn save(&self, name: KeyName, secret: &[u8]) -> ChatResult<()> {
        self.ask(|keys| {
            keys.insert(name, secret.to_vec());
        })
    }

    fn delete(&self, name: KeyName) -> ChatResult<()> {
        self.ask(|keys| {
            keys.remove(&name);
        })
    }
}

impl Vault for TestVault {
    fn denied(&self) -> bool {
        let state = self.state();
        state.storage == KeyStorage::Os && state.denied
    }

    fn allow(&self) {
        let mut state = self.state();
        state.denied = false;
        state.allows += 1;
    }

    fn refusals(&self) -> &Notify {
        &self.refusals
    }

    fn may_fall_back(&self) -> bool {
        let mut state = self.state();
        state.fallback_asks += 1;
        state.storage == KeyStorage::Os && state.fallback
    }

    fn fall_back(&self) -> ChatResult<()> {
        {
            let mut state = self.state();
            state.file.get_or_insert_default();
            state.storage = KeyStorage::File;
            state.denied = false;
        }
        self.bump();
        Ok(())
    }

    fn sweep(&self) -> ChatResult<()> {
        self.state().sweeps += 1;
        Ok(())
    }

    fn wipe(&self) -> ChatResult<()> {
        self.ask(Secrets::clear)
    }

    fn reset(&self, plan: ResetPlan) -> ChatResult<()> {
        {
            let mut state = self.state();
            state.resets.push(plan);
            state.os.clear();
            state.denied = false;
            if plan == ResetPlan::File || !matches!(state.mode, Os::Works) {
                state.file = Some(HashMap::new());
                state.storage = KeyStorage::File;
            } else {
                state.file = None;
                state.storage = KeyStorage::Os;
            }
        }
        self.bump();
        Ok(())
    }

    fn reset_lately(&self) -> bool {
        false
    }
}
