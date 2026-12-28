use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::fail::KeychainReason;
use crate::login::LoginError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ProviderPhase {
    #[default]
    Idle,
    Starting,
    Waiting,
    MergePending,
    Conflict,
    Failed,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct MergePreviewView {
    pub sc_user_id: String,
    pub sc_username: String,
    pub sc_avatar_url: Option<String>,
    pub local_likes: i64,
    pub local_playlists: i64,
    pub local_followings: i64,
    pub local_comments: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ConflictPreviewView {
    pub provider: String,
    pub existing_owner_user_id: String,
    pub existing_username: Option<String>,
    pub existing_avatar_url: Option<String>,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ProviderAuthView {
    pub phase: ProviderPhase,
    pub provider: Option<String>,
    pub mode: Option<String>,
    pub url: Option<String>,
    pub login_request_id: Option<String>,
    pub browser_failed: bool,
    pub error: Option<String>,
    pub merge: Option<MergePreviewView>,
    pub conflict: Option<ConflictPreviewView>,
    pub sealed: bool,
    pub login_error: Option<LoginError>,
    pub keychain: Option<KeychainReason>,
    pub callback_slow: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct EnabledProvidersView {
    pub loaded: bool,
    pub providers: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct StartProviderArgs {
    pub provider: String,
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct CompleteMergeArgs {
    pub login_request_id: String,
    pub mode: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct CompleteMergeView {
    pub connected: bool,
    pub sc_user_id: String,
    pub enqueued_likes: i64,
    pub enqueued_playlists: i64,
    pub enqueued_followings: i64,
    pub enqueued_comments: i64,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ResolveConflictArgs {
    pub login_request_id: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ResolveConflictView {
    pub resolved: bool,
    pub switched_account: bool,
    pub username: Option<String>,
}
