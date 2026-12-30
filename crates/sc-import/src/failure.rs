use sc_api::ApiError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportFailureCode {
    SessionExpired,
    YmTokenInvalid,
    YmUnavailable,
    SearchUnavailable,
    SourceUnavailable,
    SourceNotFound,
    SourceUnparsed,
    SourceEmpty,
    BadLink,
    BadFile,
    PlaylistNotSynced,
    SaveFailed,
    TargetMissing,
    NoPlaylistSelected,
    PremiumRequired,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportFailureAction {
    #[default]
    Retry,
    Reconnect,
    Signin,
    Change,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportFailure {
    pub code: ImportFailureCode,
    #[serde(default)]
    pub action: ImportFailureAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub status: Option<u16>,
}

impl ImportFailure {
    pub fn code(code: ImportFailureCode) -> Self {
        Self {
            code,
            action: code.action(),
            status: None,
        }
    }

    pub fn with_status(code: ImportFailureCode, status: Option<u16>) -> Self {
        Self {
            code,
            action: code.action(),
            status,
        }
    }

    pub fn from_api(error: &ApiError) -> Self {
        match error.status() {
            Some(401) => Self::code(ImportFailureCode::SessionExpired),
            Some(404) => Self::code(ImportFailureCode::TargetMissing),
            Some(409) => Self::code(ImportFailureCode::PlaylistNotSynced),
            status => Self::with_status(ImportFailureCode::SaveFailed, status),
        }
    }
}

impl ImportFailureCode {
    pub fn parse_legacy(raw: &str) -> Self {
        match raw {
            "session_expired" => Self::SessionExpired,
            "ym_token_invalid" => Self::YmTokenInvalid,
            "ym_unavailable" => Self::YmUnavailable,
            "search_unavailable" => Self::SearchUnavailable,
            "source_unavailable" => Self::SourceUnavailable,
            "source_not_found" => Self::SourceNotFound,
            "source_unparsed" => Self::SourceUnparsed,
            "source_empty" => Self::SourceEmpty,
            "bad_link" => Self::BadLink,
            "bad_file" => Self::BadFile,
            "playlist_not_synced" => Self::PlaylistNotSynced,
            "save_failed" => Self::SaveFailed,
            "target_missing" => Self::TargetMissing,
            "no_playlist_selected" => Self::NoPlaylistSelected,
            "premium_required" => Self::PremiumRequired,
            _ => Self::Unknown,
        }
    }

    pub const fn action(self) -> ImportFailureAction {
        match self {
            Self::SessionExpired => ImportFailureAction::Signin,
            Self::YmTokenInvalid => ImportFailureAction::Reconnect,
            Self::SourceNotFound | Self::SourceEmpty | Self::BadLink | Self::SourceUnparsed => {
                ImportFailureAction::Change
            }
            _ => ImportFailureAction::Retry,
        }
    }

    pub const fn is_halting(self) -> bool {
        matches!(self, Self::YmTokenInvalid | Self::TargetMissing)
    }
}

#[derive(Debug)]
pub(crate) struct Failure {
    pub code: ImportFailureCode,
    pub action: Option<ImportFailureAction>,
    pub status: Option<u16>,
    pub detail: String,
}

impl Failure {
    pub fn new(code: ImportFailureCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            action: None,
            status: None,
            detail: detail.into(),
        }
    }

    pub fn with_status(code: ImportFailureCode, status: u16, detail: impl Into<String>) -> Self {
        Self {
            code,
            action: None,
            status: Some(status),
            detail: detail.into(),
        }
    }

    pub fn token_invalid(status: u16, detail: impl Into<String>) -> Self {
        Self {
            code: ImportFailureCode::SourceUnavailable,
            action: Some(ImportFailureAction::Reconnect),
            status: Some(status),
            detail: detail.into(),
        }
    }

    pub fn unavailable(detail: impl ToString) -> Self {
        Self::new(ImportFailureCode::SourceUnavailable, detail.to_string())
    }

    pub fn from_api(error: &ApiError) -> Self {
        let failure = ImportFailure::from_api(error);
        Self {
            code: failure.code,
            action: Some(failure.action),
            status: failure.status,
            detail: error.to_string(),
        }
    }

    pub fn into_public(self) -> ImportFailure {
        ImportFailure {
            code: self.code,
            action: self.action.unwrap_or_else(|| self.code.action()),
            status: self.status,
        }
    }
}
