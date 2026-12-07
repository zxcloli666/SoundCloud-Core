use sc_chat::{ChatError, UploadState};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatFailureAction {
    Retry,
    Storage,
    Star,
    Wait,
    None,
}

pub(crate) fn failure_action(
    error: Option<&ChatError>,
    state: UploadState,
) -> Option<ChatFailureAction> {
    if !matches!(
        state,
        UploadState::Failed | UploadState::Queued | UploadState::Reserved
    ) {
        return None;
    }
    if state != UploadState::Failed && error.is_none() {
        return None;
    }
    let Some(error) = error else {
        return Some(ChatFailureAction::Retry);
    };
    Some(match error {
        ChatError::QuotaExceeded { .. } => ChatFailureAction::Storage,
        ChatError::MediaStarRequired => ChatFailureAction::Star,
        ChatError::MediaUploadsPaused
        | ChatError::SendLimited
        | ChatError::RequestLimit
        | ChatError::ReadLimited
        | ChatError::Busy { .. }
        | ChatError::BackdropCooldown { .. }
        | ChatError::SendPaused
        | ChatError::SlowMode { .. } => ChatFailureAction::Wait,
        ChatError::RoomStarRequired
        | ChatError::Unavailable
        | ChatError::NotMember
        | ChatError::Disabled
        | ChatError::Muted { .. } => ChatFailureAction::None,
        _ => ChatFailureAction::Retry,
    })
}
