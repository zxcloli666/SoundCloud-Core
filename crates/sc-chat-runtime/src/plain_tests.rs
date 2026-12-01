use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sc_chat::{ChatError, ChatResult, KeyName, KeyStorage, KeyStore, Zeroizing};

use super::PlainVault;
use crate::{ResetPlan, Vault};

#[derive(Default)]
struct Phone {
    keys: Mutex<HashMap<KeyName, Vec<u8>>>,
    deny: AtomicBool,
    asked: AtomicUsize,
}

impl Phone {
    fn ask(&self) -> ChatResult<()> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.deny.load(Ordering::SeqCst) {
            Err(ChatError::KeychainDenied)
        } else {
            Ok(())
        }
    }
}

impl KeyStore for Phone {
    fn storage(&self) -> KeyStorage {
        KeyStorage::Os
    }

    fn load(&self, name: KeyName) -> ChatResult<Option<Zeroizing<Vec<u8>>>> {
        self.ask()?;
        Ok(self
            .keys
            .lock()
            .unwrap()
            .get(&name)
            .cloned()
            .map(Zeroizing::new))
    }

    fn save(&self, name: KeyName, secret: &[u8]) -> ChatResult<()> {
        self.ask()?;
        self.keys.lock().unwrap().insert(name, secret.to_vec());
        Ok(())
    }

    fn delete(&self, name: KeyName) -> ChatResult<()> {
        self.ask()?;
        self.keys.lock().unwrap().remove(&name);
        Ok(())
    }
}

#[test]
fn a_refusal_is_reported_once_and_the_os_is_not_asked_again_until_allowed() {
    let vault = PlainVault::new(Phone::default());
    vault.keys.deny.store(true, Ordering::SeqCst);
    assert_eq!(
        vault.load(KeyName::Database),
        Err(ChatError::KeychainDenied)
    );
    assert!(vault.denied());
    assert_eq!(
        vault.load(KeyName::Database),
        Err(ChatError::KeychainDenied)
    );
    assert_eq!(vault.keys.asked.load(Ordering::SeqCst), 1);

    vault.keys.deny.store(false, Ordering::SeqCst);
    vault.allow();
    assert!(!vault.denied());
    assert_eq!(vault.load(KeyName::Database), Ok(None));
    assert_eq!(vault.keys.asked.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_refusal_wakes_the_refusal_watcher() {
    let vault = PlainVault::new(Phone::default());
    vault.keys.deny.store(true, Ordering::SeqCst);
    let _ = vault.save(KeyName::Database, &[1]);
    vault.refusals().notified().await;
}

#[test]
fn a_phone_vault_never_falls_back_and_a_reset_empties_it() {
    let vault = PlainVault::new(Phone::default());
    for name in KeyName::ALL {
        vault.save(name, &[7]).unwrap();
    }
    assert!(!vault.may_fall_back());
    assert_eq!(vault.fall_back(), Err(ChatError::Keychain));
    assert!(!vault.reset_lately());
    vault.reset(ResetPlan::InPlace).unwrap();
    assert!(vault.keys.keys.lock().unwrap().is_empty());
}

#[test]
fn a_refused_wipe_fails_and_a_wipe_after_the_retry_clears_every_key() {
    let vault = PlainVault::new(Phone::default());
    vault.save(KeyName::DeviceBox, &[7]).unwrap();
    vault.keys.deny.store(true, Ordering::SeqCst);
    assert_eq!(vault.wipe(), Err(ChatError::KeychainDenied));
    vault.keys.deny.store(false, Ordering::SeqCst);
    vault.allow();
    vault.wipe().unwrap();
    assert!(vault.keys.keys.lock().unwrap().is_empty());
}
