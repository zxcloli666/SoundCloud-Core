use serde::{Deserialize, Serialize};

use crate::types::{ImportDestination, ImportKind, ImportRow};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub struct StoredSessionDoc {
    pub sessions: Vec<StoredSession>,
}

impl StoredSessionDoc {
    pub fn of(&self, owner: &str) -> Option<StoredSession> {
        self.sessions
            .iter()
            .find(|session| session.owner == owner)
            .cloned()
    }

    pub fn put(&mut self, session: StoredSession) {
        self.sessions.retain(|old| old.owner != session.owner);
        self.sessions.push(session);
    }

    pub fn remove(&mut self, owner: &str) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|session| session.owner != owner);
        self.sessions.len() != before
    }

    pub fn adopt(&mut self, owner: &str) {
        for session in &mut self.sessions {
            if session.owner.is_empty() {
                session.owner = owner.to_string();
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct StoredSession {
    #[serde(default)]
    pub owner: String,
    pub kind: ImportKind,
    pub title: String,
    pub rows: Vec<ImportRow>,
    pub destination: ImportDestination,
    pub total: usize,
    pub at: u64,
}
