use std::sync::atomic::{AtomicBool, Ordering};

use sc_chat::crypto::DeviceKeys;
use sc_chat::{ChatError, ChatResult, KeyName, KeyStorage, KeyStore, Zeroizing};
use tokio::sync::Notify;

use crate::{ResetPlan, Vault};

pub struct PlainVault<K> {
    keys: K,
    denied: AtomicBool,
    refusals: Notify,
}

impl<K: KeyStore> PlainVault<K> {
    pub fn new(keys: K) -> Self {
        Self {
            keys,
            denied: AtomicBool::new(false),
            refusals: Notify::new(),
        }
    }

    fn ask<T>(&self, op: impl FnOnce(&K) -> ChatResult<T>) -> ChatResult<T> {
        if self.denied.load(Ordering::SeqCst) {
            return Err(ChatError::KeychainDenied);
        }
        let done = op(&self.keys);
        if matches!(done, Err(ChatError::KeychainDenied))
            && !self.denied.swap(true, Ordering::SeqCst)
        {
            tracing::warn!("chat keys were refused, waiting for the user");
            self.refusals.notify_one();
        }
        done
    }
}

impl<K: KeyStore> KeyStore for PlainVault<K> {
    fn storage(&self) -> KeyStorage {
        self.keys.storage()
    }

    fn load(&self, name: KeyName) -> ChatResult<Option<Zeroizing<Vec<u8>>>> {
        self.ask(|keys| keys.load(name))
    }

    fn save(&self, name: KeyName, secret: &[u8]) -> ChatResult<()> {
        self.ask(|keys| keys.save(name, secret))
    }

    fn delete(&self, name: KeyName) -> ChatResult<()> {
        self.ask(|keys| keys.delete(name))
    }
}

impl<K: KeyStore> Vault for PlainVault<K> {
    fn denied(&self) -> bool {
        self.denied.load(Ordering::SeqCst)
    }

    fn allow(&self) {
        self.denied.store(false, Ordering::SeqCst);
    }

    fn refusals(&self) -> &Notify {
        &self.refusals
    }

    fn may_fall_back(&self) -> bool {
        false
    }

    fn fall_back(&self) -> ChatResult<()> {
        Err(ChatError::Keychain)
    }

    fn sweep(&self) -> ChatResult<()> {
        Ok(())
    }

    fn wipe(&self) -> ChatResult<()> {
        let _one_at_a_time = DeviceKeys::exclusive();
        KeyName::ALL
            .into_iter()
            .map(|name| self.delete(name))
            .fold(Ok(()), ChatResult::and)
    }

    fn reset(&self, _plan: ResetPlan) -> ChatResult<()> {
        self.wipe()
    }

    fn reset_lately(&self) -> bool {
        false
    }
}

#[cfg(test)]
#[path = "plain_tests.rs"]
mod tests;
