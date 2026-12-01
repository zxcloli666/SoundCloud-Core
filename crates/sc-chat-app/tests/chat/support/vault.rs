use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use sc_chat::{ChatError, ChatResult, KeyName, KeyStorage, KeyStore, Zeroizing};
use sc_chat_runtime::{ResetPlan, Vault};
use tokio::sync::Notify;

#[derive(Default)]
struct State {
    keys: HashMap<KeyName, Vec<u8>>,
    denies: bool,
    denied: bool,
    asks: usize,
}

#[derive(Default)]
pub struct TestVault {
    state: Mutex<State>,
    refusals: Notify,
}

impl TestVault {
    pub fn denying() -> Self {
        let vault = Self::default();
        vault.state().denies = true;
        vault
    }

    pub fn grant(&self) {
        self.state().denies = false;
    }

    pub fn asks(&self) -> usize {
        self.state().asks
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn ask<T>(&self, op: impl FnOnce(&mut HashMap<KeyName, Vec<u8>>) -> T) -> ChatResult<T> {
        let mut state = self.state();
        if state.denied {
            return Err(ChatError::KeychainDenied);
        }
        state.asks += 1;
        if state.denies {
            state.denied = true;
            self.refusals.notify_one();
            return Err(ChatError::KeychainDenied);
        }
        Ok(op(&mut state.keys))
    }
}

impl KeyStore for TestVault {
    fn storage(&self) -> KeyStorage {
        KeyStorage::Os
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
        self.state().denied
    }

    fn allow(&self) {
        self.state().denied = false;
    }

    fn refusals(&self) -> &Notify {
        &self.refusals
    }

    fn may_fall_back(&self) -> bool {
        false
    }

    fn fall_back(&self) -> ChatResult<()> {
        Ok(())
    }

    fn sweep(&self) -> ChatResult<()> {
        Ok(())
    }

    fn wipe(&self) -> ChatResult<()> {
        self.state().keys.clear();
        Ok(())
    }

    fn reset(&self, _plan: ResetPlan) -> ChatResult<()> {
        let mut state = self.state();
        state.keys.clear();
        state.denied = false;
        Ok(())
    }

    fn reset_lately(&self) -> bool {
        false
    }
}
