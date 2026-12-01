use sc_api::ApiError;
use sc_chat::ChatError;
use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum KeychainReason {
    Denied,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fail {
    Keychain(KeychainReason),
    Limited(Option<u32>),
    Unreachable,
    Disabled,
    Rejected { status: u16, message: String },
}

impl From<ChatError> for Fail {
    fn from(error: ChatError) -> Self {
        match error {
            ChatError::Busy { retry_ms } => Self::Limited(Some(
                retry_ms.div_ceil(1_000).clamp(1, u32::MAX as u64) as u32,
            )),
            ChatError::RequestLimit | ChatError::ReadLimited | ChatError::SendLimited => {
                Self::Limited(None)
            }
            ChatError::Offline | ChatError::Internal | ChatError::Protocol => Self::Unreachable,
            ChatError::Disabled => Self::Disabled,
            ChatError::NotReady => Self::Rejected {
                status: 401,
                message: String::new(),
            },
            ChatError::Keychain => Self::Keychain(KeychainReason::Unavailable),
            ChatError::KeychainDenied => Self::Keychain(KeychainReason::Denied),
            _ => Self::Rejected {
                status: 0,
                message: String::new(),
            },
        }
    }
}

impl From<ApiError> for Fail {
    fn from(error: ApiError) -> Self {
        let Some(status) = error.status() else {
            return Self::Unreachable;
        };
        if status == 429 || status == 503 {
            return Self::Limited(
                error
                    .retry_after()
                    .map(|seconds| seconds.min(u32::MAX as u64) as u32),
            );
        }
        if status >= 500 {
            return Self::Unreachable;
        }
        Self::Rejected {
            status,
            message: message_of(&error, status),
        }
    }
}

fn message_of(error: &ApiError, status: u16) -> String {
    serde_json::from_str::<serde_json::Value>(error.body())
        .ok()
        .and_then(|body| body.get("message")?.as_str().map(str::to_owned))
        .filter(|message| !message.is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, body: &str, retry_after: Option<u64>) -> ApiError {
        ApiError::Status {
            status,
            body: body.to_string(),
            retry_after,
        }
    }

    #[test]
    fn the_old_error_ladder_is_kept() {
        assert_eq!(
            Fail::from(refused(429, "x", Some(30))),
            Fail::Limited(Some(30))
        );
        assert_eq!(Fail::from(refused(503, "x", None)), Fail::Limited(None));
        assert_eq!(Fail::from(refused(502, "x", None)), Fail::Unreachable);
        assert_eq!(
            Fail::from(refused(400, r#"{"message":"bad mode"}"#, None)),
            Fail::Rejected {
                status: 400,
                message: "bad mode".into()
            }
        );
        assert_eq!(
            Fail::from(refused(404, "<html>", None)),
            Fail::Rejected {
                status: 404,
                message: "HTTP 404".into()
            }
        );
    }

    #[test]
    fn chat_errors_map_to_the_same_kinds() {
        assert_eq!(
            Fail::from(ChatError::Busy { retry_ms: 1_500 }),
            Fail::Limited(Some(2))
        );
        assert_eq!(Fail::from(ChatError::Offline), Fail::Unreachable);
        assert_eq!(Fail::from(ChatError::Disabled), Fail::Disabled);
        assert_eq!(
            Fail::from(ChatError::KeychainDenied),
            Fail::Keychain(KeychainReason::Denied)
        );
        assert_eq!(
            Fail::from(ChatError::Keychain),
            Fail::Keychain(KeychainReason::Unavailable)
        );
    }
}
