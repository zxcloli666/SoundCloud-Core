use serde::{Deserialize, Serialize};

pub(crate) const PENDING_CAP: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_lrc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_words: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lrclib_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pending {
    pub user: String,
    pub urn: String,
    pub input: OwnInput,
    pub at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct OwnDoc {
    pub pending: Vec<Pending>,
}

impl OwnDoc {
    pub fn find(&self, user: &str, urn: &str) -> Option<&Pending> {
        self.pending
            .iter()
            .find(|entry| entry.user == user && entry.urn == urn)
    }

    pub fn keep(&mut self, entry: Pending) {
        self.pending
            .retain(|known| !(known.user == entry.user && known.urn == entry.urn));
        self.pending.push(entry);
        let extra = self.pending.len().saturating_sub(PENDING_CAP);
        self.pending.drain(..extra);
    }

    pub fn drop_entry(&mut self, entry: &Pending) -> bool {
        let before = self.pending.len();
        self.pending.retain(|known| {
            !(known.user == entry.user && known.urn == entry.urn && known.at == entry.at)
        });
        self.pending.len() != before
    }

    pub fn of_user(&self, user: &str) -> Vec<Pending> {
        let mut own: Vec<Pending> = self
            .pending
            .iter()
            .filter(|entry| entry.user == user)
            .cloned()
            .collect();
        own.sort_by_key(|entry| entry.at);
        own
    }
}
