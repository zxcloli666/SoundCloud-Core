use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

const SOUNDCLOUD_DOWN: [&str; 3] = [
    "soundcloud_temporarily_unavailable",
    "soundcloud_refresh_timed_out",
    "soundcloud_refresh_rate_limited",
];
const REAUTHORIZE: &str = "soundcloud_reauthorization_required";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FailureKind {
    File,
    Network,
    Server,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UploadFailure {
    pub kind: FailureKind,
    pub status: Option<u16>,
    pub code: Option<String>,
    pub message: Option<String>,
    pub retry_after: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum UploadProblem {
    TooLarge,
    Format,
    Artwork,
    InProgress,
    Busy,
    Invalid,
    SignIn,
    FileUnreadable,
    ArtworkTooLarge,
    Network,
    NetworkAfterSend,
    SoundcloudDownFor,
    SoundcloudDown,
    Session,
    Rejected,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum UploadAction {
    SignIn,
    Retry,
    Restart,
}

impl UploadFailure {
    pub fn of(kind: FailureKind) -> Self {
        Self {
            kind,
            status: None,
            code: None,
            message: None,
            retry_after: None,
        }
    }

    pub fn file(code: &str) -> Self {
        Self {
            code: Some(code.to_string()),
            ..Self::of(FailureKind::File)
        }
    }

    pub fn server(status: u16, body: &Value, retry_after: Option<u64>) -> Self {
        Self {
            status: Some(status),
            code: body.get("code").and_then(Value::as_str).map(str::to_string),
            message: server_message(body),
            retry_after,
            ..Self::of(FailureKind::Server)
        }
    }

    fn code(&self) -> &str {
        self.code.as_deref().unwrap_or_default()
    }

    pub fn problem(&self, sending: bool) -> UploadProblem {
        match self.kind {
            FailureKind::Network if sending => UploadProblem::Network,
            FailureKind::Network => UploadProblem::NetworkAfterSend,
            FailureKind::File => match self.code() {
                "artwork_unreadable" | "artwork_unsupported" => UploadProblem::Artwork,
                "artwork_too_large" => UploadProblem::ArtworkTooLarge,
                _ => UploadProblem::FileUnreadable,
            },
            FailureKind::Server => self.server_problem(),
        }
    }

    fn server_problem(&self) -> UploadProblem {
        if SOUNDCLOUD_DOWN.contains(&self.code()) {
            return if self.retry_after.is_some_and(|wait| wait > 0) {
                UploadProblem::SoundcloudDownFor
            } else {
                UploadProblem::SoundcloudDown
            };
        }
        match self.code() {
            "upload_too_large" => return UploadProblem::TooLarge,
            "upload_format_unsupported" => return UploadProblem::Format,
            "upload_artwork_unsupported" => return UploadProblem::Artwork,
            "upload_in_progress" => return UploadProblem::InProgress,
            "uploads_busy" => return UploadProblem::Busy,
            "upload_invalid" => return UploadProblem::Invalid,
            REAUTHORIZE => return UploadProblem::SignIn,
            _ => {}
        }
        match self.status {
            Some(401) => UploadProblem::Session,
            Some(403 | 422) => UploadProblem::Rejected,
            _ => UploadProblem::Failed,
        }
    }

    pub fn action(&self, sending: bool) -> UploadAction {
        match self.kind {
            FailureKind::File => UploadAction::Restart,
            FailureKind::Network if sending => UploadAction::Retry,
            FailureKind::Network => UploadAction::Restart,
            FailureKind::Server if self.code() == REAUTHORIZE || self.status == Some(401) => {
                UploadAction::SignIn
            }
            FailureKind::Server => {
                let retry = SOUNDCLOUD_DOWN.contains(&self.code())
                    || matches!(self.code(), "uploads_busy" | "upload_in_progress");
                if retry {
                    UploadAction::Retry
                } else {
                    UploadAction::Restart
                }
            }
        }
    }

    pub fn reason(&self) -> Option<String> {
        if self.code() == REAUTHORIZE || SOUNDCLOUD_DOWN.contains(&self.code()) {
            return None;
        }
        self.message.clone()
    }
}

fn server_message(body: &Value) -> Option<String> {
    body.pointer("/errors/0/error_message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn soundcloud_rejections_keep_their_reason() {
        let soundcloud = json!({"errors": [{"error_message": "Upload limit reached"}]});
        assert_eq!(
            server_message(&soundcloud).as_deref(),
            Some("Upload limit reached")
        );
        let ours = json!({"code": "upload_too_large", "message": "Too large"});
        assert_eq!(server_message(&ours).as_deref(), Some("Too large"));
        assert_eq!(server_message(&json!(null)), None);
    }

    #[test]
    fn a_failure_names_the_problem_and_the_next_step() {
        let network = UploadFailure::of(FailureKind::Network);
        assert_eq!(network.problem(true), UploadProblem::Network);
        assert_eq!(network.problem(false), UploadProblem::NetworkAfterSend);
        assert_eq!(network.action(true), UploadAction::Retry);
        assert_eq!(network.action(false), UploadAction::Restart);
        let down = UploadFailure::server(
            503,
            &json!({"code": "soundcloud_temporarily_unavailable", "message": "x"}),
            Some(30),
        );
        assert_eq!(down.problem(false), UploadProblem::SoundcloudDownFor);
        assert_eq!(down.action(false), UploadAction::Retry);
        assert_eq!(down.reason(), None);
        let session = UploadFailure::server(401, &json!({}), None);
        assert_eq!(session.problem(false), UploadProblem::Session);
        assert_eq!(session.action(false), UploadAction::SignIn);
        let refused = UploadFailure::server(422, &json!({"message": "no"}), None);
        assert_eq!(refused.problem(false), UploadProblem::Rejected);
        assert_eq!(refused.action(false), UploadAction::Restart);
        assert_eq!(refused.reason().as_deref(), Some("no"));
        let artwork = UploadFailure::file("artwork_too_large");
        assert_eq!(artwork.problem(true), UploadProblem::ArtworkTooLarge);
        assert_eq!(artwork.action(true), UploadAction::Restart);
    }
}
