mod draft;
mod failure;
mod send;
mod stream;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Notify;
use ts_rs::TS;

use crate::edits::Visibility;
use crate::edits::tags::format_tags;
use crate::keys::ListKey;
use crate::library::{Library, now_ms};
use crate::notice::LibraryNotice;

pub use draft::{UPLOAD_DRAFT_KEY, UploadDraft};
pub use failure::{UploadAction, UploadProblem};

pub const UPLOAD_FAMILY: &str = "upload:";
pub const UPLOADS_KEY: &str = "library.uploads";
pub const AUDIO_EXTENSIONS: [&str; 9] = [
    "wav", "flac", "aiff", "aif", "mp3", "m4a", "aac", "ogg", "wma",
];
pub const ARTWORK_EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum UploadPhase {
    Sending,
    Processing,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct Upload {
    pub phase: UploadPhase,
    pub title: String,
    pub sent: u64,
    pub total: u64,
    pub problem: Option<UploadProblem>,
    pub action: Option<UploadAction>,
    pub reason: Option<String>,
    pub retry_after: Option<u64>,
    pub failed_at: Option<u64>,
    pub track_urn: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadRequest {
    pub path: PathBuf,
    pub artwork: Option<PathBuf>,
    pub fields: UploadFields,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct UploadFields {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sharing: Visibility,
}

#[derive(Default)]
pub(crate) struct Uploads {
    running: Option<(String, Arc<Notify>)>,
    requests: HashMap<String, UploadRequest>,
    seq: u64,
    draft: draft::Draft,
}

impl UploadFields {
    fn parts(&self) -> Vec<(&'static str, String)> {
        [
            ("title", self.title.trim().to_string()),
            ("description", self.description.trim().to_string()),
            ("genre", self.genre.trim().to_string()),
            ("tag_list", format_tags(&self.tags)),
            ("sharing", self.sharing.word().to_string()),
        ]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect()
    }
}

impl Library {
    pub fn start_upload(&self, request: UploadRequest) -> Result<String, RpcError> {
        let cancel = Arc::new(Notify::new());
        let id = {
            let mut uploads = self.uploads();
            if uploads.running.is_some() {
                return Err(RpcError::new(
                    "upload_running",
                    "an upload is already running",
                ));
            }
            uploads.seq += 1;
            let id = format!("{}-{}", now_ms(), uploads.seq);
            uploads.running = Some((id.clone(), cancel.clone()));
            uploads.requests.insert(id.clone(), request.clone());
            id
        };
        self.0.uploads.set(
            &id,
            Upload {
                phase: UploadPhase::Sending,
                title: request.fields.title.trim().to_string(),
                sent: 0,
                total: 0,
                problem: None,
                action: None,
                reason: None,
                retry_after: None,
                failed_at: None,
                track_urn: None,
            },
        );
        self.0.upload_ids.update(|ids| {
            if !ids.contains(&id) {
                ids.push(id.clone());
            }
        });
        let library = self.clone();
        let running = id.clone();
        self.0
            .runtime
            .spawn(async move { library.run_upload(running, request, cancel).await });
        Ok(id)
    }

    pub fn cancel_upload(&self, id: &str) {
        let uploads = self.uploads();
        if let Some((_, cancel)) = uploads.running.as_ref().filter(|(known, _)| known == id) {
            cancel.notify_one();
        }
    }

    pub fn retry_upload(&self, id: &str) -> Result<String, RpcError> {
        let failed = self
            .0
            .uploads
            .read(id, |upload| upload.phase == UploadPhase::Failed)
            .unwrap_or(false);
        let request = self.uploads().requests.get(id).cloned();
        match request.filter(|_| failed) {
            Some(request) => {
                self.reset_upload(id);
                self.start_upload(request)
            }
            None => Err(RpcError::new("no_upload", "nothing to retry")),
        }
    }

    pub fn reset_upload(&self, id: &str) {
        {
            let mut uploads = self.uploads();
            if uploads
                .running
                .as_ref()
                .is_some_and(|(known, _)| known == id)
            {
                return;
            }
            uploads.requests.remove(id);
        }
        self.0.uploads.remove(id);
        self.0
            .upload_ids
            .update(|ids| ids.retain(|known| known != id));
    }

    pub(crate) fn upload_progress(&self, id: &str, sent: u64, total: u64) {
        self.0.uploads.update(id, |upload| {
            if !matches!(upload.phase, UploadPhase::Sending | UploadPhase::Processing) {
                return;
            }
            upload.sent = sent;
            upload.total = total;
            upload.phase = if total > 0 && sent >= total {
                UploadPhase::Processing
            } else {
                UploadPhase::Sending
            };
        });
    }

    async fn run_upload(self, id: String, request: UploadRequest, cancel: Arc<Notify>) {
        let outcome = tokio::select! {
            outcome = self.send_upload(&id, &request) => Some(outcome),
            () = cancel.notified() => None,
        };
        {
            let mut uploads = self.uploads();
            if uploads
                .running
                .as_ref()
                .is_some_and(|(known, _)| *known == id)
            {
                uploads.running = None;
            }
        }
        match outcome {
            None => {
                self.reset_upload(&id);
                self.0.notice.emit(&LibraryNotice::UploadCancelled);
            }
            Some(Ok(answer)) => {
                let urn = answer
                    .get("urn")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                self.0.uploads.update(&id, |upload| {
                    upload.phase = UploadPhase::Done;
                    upload.track_urn = urn;
                });
                self.invalidate(|key| {
                    matches!(
                        key,
                        ListKey::UserTracks { .. } | ListKey::UserPopular { .. }
                    )
                });
            }
            Some(Err(failure)) => {
                tracing::warn!(upload = %id, "[Library] track upload failed: {failure:?}");
                self.0.uploads.update(&id, |upload| {
                    let sending = upload.phase == UploadPhase::Sending;
                    upload.phase = UploadPhase::Failed;
                    upload.problem = Some(failure.problem(sending));
                    upload.action = Some(failure.action(sending));
                    upload.reason = failure.reason();
                    upload.retry_after = failure.retry_after;
                    upload.failed_at = Some(now_ms());
                });
            }
        }
    }
}

pub fn title_from_file(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    stem.split('_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_comes_from_the_file_name() {
        assert_eq!(
            title_from_file("/music/Night__Drive_v2.flac"),
            "Night Drive v2"
        );
        assert_eq!(title_from_file("C:\\tunes\\.hidden"), ".hidden");
        assert_eq!(title_from_file("plain"), "plain");
    }

    #[test]
    fn empty_fields_are_not_sent() {
        let fields = UploadFields {
            title: " Song ".into(),
            tags: vec!["deep house".into()],
            ..UploadFields::default()
        };
        assert_eq!(
            fields.parts(),
            vec![
                ("title", "Song".to_string()),
                ("tag_list", "\"deep house\"".to_string()),
                ("sharing", "public".to_string()),
            ]
        );
    }
}
