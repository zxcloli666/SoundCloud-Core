use serde::{Deserialize, Serialize};

pub(crate) const SEEN_DOC: &str = "star-moments";
const SEEN_CAP: usize = 50;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Seen {
    #[serde(default)]
    pub seen: Vec<String>,
}

impl Seen {
    pub fn mark(&mut self, key: &str) -> bool {
        if self.seen.iter().any(|seen| seen == key) {
            return false;
        }
        self.seen.push(key.to_string());
        let extra = self.seen.len().saturating_sub(SEEN_CAP);
        self.seen.drain(..extra);
        true
    }
}
