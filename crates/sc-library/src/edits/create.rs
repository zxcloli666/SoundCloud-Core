use sc_api::Call;
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

use crate::edits::{FAILED, Visibility};
use crate::keys::ListKey;
use crate::library::Library;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Created {
    pub queued: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    status: Option<String>,
}

impl Library {
    pub async fn create_playlist(
        &self,
        title: &str,
        sharing: Visibility,
        tracks: &[String],
    ) -> Result<Created, RpcError> {
        let mut playlist = json!({ "title": title.trim(), "sharing": sharing.word() });
        if !tracks.is_empty() {
            playlist["tracks"] = tracks.iter().map(|urn| json!({ "urn": urn })).collect();
        }
        let call = Call::post("/playlists").json(&json!({ "playlist": playlist }));
        let answer: Option<Value> = self
            .0
            .api
            .call(call)
            .await
            .map_err(|error| RpcError::new(FAILED, error.to_string()))?;
        self.note_write("/playlists");
        let answer: Answer = answer
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        self.after_create();
        let queued = answer.status.as_deref() == Some("queued");
        if queued {
            for wait in self.0.timing.create_refresh.clone() {
                self.later(wait, |library| library.after_create());
            }
        }
        Ok(Created { queued })
    }

    fn after_create(&self) {
        self.invalidate(|key| matches!(key, ListKey::MyPlaylists | ListKey::PlaylistsWith { .. }));
    }
}
