use std::path::Path;

use serde::de::DeserializeOwned;

use crate::stored::Stored;
use old::{OldAccounts, OldQueue};

mod old;

const ACCOUNTS_FILE: &str = "scrobble_accounts.json";
const QUEUE_FILE: &str = "scrobble_queue.json";

fn read<T: DeserializeOwned + Default>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "old scrobble file is unreadable");
            None
        }
    }
}

pub fn import(data_dir: &Path) -> Option<Stored> {
    let accounts: Option<OldAccounts> = read(&data_dir.join(ACCOUNTS_FILE));
    let queue: Option<OldQueue> = read(&data_dir.join(QUEUE_FILE));
    if accounts.is_none() && queue.is_none() {
        return None;
    }
    Some(Stored {
        accounts: accounts.unwrap_or_default().into(),
        queue: queue.unwrap_or_default().into(),
    })
}
