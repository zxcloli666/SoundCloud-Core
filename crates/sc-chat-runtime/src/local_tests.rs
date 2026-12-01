use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use sc_chat::store::Store;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{ChatResult, KeyName, KeyStorage, KeyStore, Zeroizing};

use super::{database_path, remove_database};

#[derive(Default)]
struct Keys(Mutex<HashMap<KeyName, Vec<u8>>>);

impl KeyStore for Keys {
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

fn database_files(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("chat.db"))
        .collect();
    found.sort();
    found
}

#[test]
fn a_wipe_with_no_open_store_removes_the_database_and_the_orphans_of_older_keys() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_keyed(&database_path(dir.path()), &Keys::default()).unwrap();
    store
        .put_conversations(&[summary(uuid::Uuid::new_v4(), 3)])
        .unwrap();
    drop(store);
    let store = Store::open_keyed(&database_path(dir.path()), &Keys::default()).unwrap();
    store.set_me("200").unwrap();
    drop(store);
    fs::write(dir.path().join("chat.db-wal"), b"wal").unwrap();
    fs::write(dir.path().join("chat.db-shm"), b"shm").unwrap();
    fs::write(dir.path().join("signed-out"), b"").unwrap();
    let files = database_files(dir.path());
    assert!(
        files.iter().any(|name| name.starts_with("chat.db.orphan-")),
        "{files:?}"
    );

    remove_database(dir.path()).unwrap();
    assert!(database_files(dir.path()).is_empty());
    assert!(dir.path().join("signed-out").exists());
}

#[test]
fn a_wipe_with_no_database_is_fine() {
    let dir = tempfile::tempdir().unwrap();
    remove_database(dir.path()).unwrap();
    remove_database(&dir.path().join("gone")).unwrap();
}
