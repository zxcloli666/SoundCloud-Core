use sc_api::ApiError;
use sc_chat::{
    ChatError, ConversationKind, Embed, EmbedKind, Member, MemberRole, MemberState, SystemEvent,
    SystemKind, UserRef,
};
use sc_model::Track;

use crate::rules::{is_host, is_moderator, member_name, muted_until, room_title};
use crate::types::{RoomError, RoomNoticeKind};
use crate::wire::WireRoomView;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomChange {
    Handoff {
        host_id: String,
        name: String,
        mine: bool,
    },
    Muted {
        until: i64,
    },
    Unmuted,
    Moderator {
        on: bool,
    },
    Renamed {
        title: Option<String>,
    },
    Moved {
        code: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomRowKind {
    Track,
    Suggest,
    Moderator,
}

pub fn room_changes(
    previous: &WireRoomView,
    next: &WireRoomView,
    self_id: Option<&str>,
    now: i64,
) -> Vec<RoomChange> {
    let mut changes = Vec::new();
    if previous.code != next.code {
        changes.push(RoomChange::Moved {
            code: next.code.clone(),
        });
    }
    if previous.host_id != next.host_id {
        changes.push(RoomChange::Handoff {
            host_id: next.host_id.clone(),
            name: member_name(next, Some(&next.host_id))
                .unwrap_or_default()
                .to_owned(),
            mine: self_id == Some(next.host_id.as_str()),
        });
    }
    let before = muted_until(previous, self_id, now);
    let after = muted_until(next, self_id, now);
    if let Some(until) = after
        && after != before
    {
        changes.push(RoomChange::Muted { until });
    }
    if after.is_none() && before.is_some() {
        changes.push(RoomChange::Unmuted);
    }
    let was_mod = is_moderator(previous, self_id);
    let now_mod = is_moderator(next, self_id);
    if was_mod != now_mod && self_id != Some(next.host_id.as_str()) {
        changes.push(RoomChange::Moderator { on: now_mod });
    }
    let next_title = room_title(next);
    if room_title(previous) != next_title {
        changes.push(RoomChange::Renamed { title: next_title });
    }
    changes
}

pub fn room_row_kind(event: &SystemEvent) -> Option<RoomRowKind> {
    match event.kind {
        SystemKind::Track if event.track.is_some() => Some(RoomRowKind::Track),
        SystemKind::Suggest if event.track.is_some() => Some(RoomRowKind::Suggest),
        SystemKind::Moderator if event.target.is_some() => Some(RoomRowKind::Moderator),
        _ => None,
    }
}

pub fn can_forward_from(kind: ConversationKind) -> bool {
    !matches!(kind, ConversationKind::Room | ConversationKind::Public)
}

pub fn chat_members(view: &WireRoomView) -> Vec<Member> {
    view.members
        .iter()
        .map(|member| Member {
            user: UserRef {
                id: member.user_id.clone(),
                name: member.name.clone(),
                avatar_url: member.avatar_url.clone(),
                permalink: None,
            },
            role: if is_host(view, Some(&member.user_id)) {
                MemberRole::Owner
            } else if is_moderator(view, Some(&member.user_id)) {
                MemberRole::Admin
            } else {
                MemberRole::Member
            },
            state: MemberState::Active,
            accepted: true,
            joined_seq: 0,
            invited_by: None,
        })
        .collect()
}

pub fn strip_track(track: &Track) -> Track {
    let mut clean = track.clone();
    clean.enrichment = None;
    clean.description = None;
    clean.user.description = None;
    clean
}

pub fn track_embed(track: &Track) -> Option<Embed> {
    if track.urn.trim().is_empty() || track.title.trim().is_empty() {
        return None;
    }
    Some(Embed {
        kind: EmbedKind::Track,
        urn: track.urn.clone(),
        permalink: track.permalink_url.clone().unwrap_or_default(),
        secret_token: None,
        title: track.title.clone(),
        artist: (!track.user.username.trim().is_empty()).then(|| track.user.username.clone()),
        artwork_url: track
            .artwork_url
            .clone()
            .or_else(|| track.user.avatar_url.clone()),
        duration_ms: (track.duration > 0).then(|| u64::from(track.duration)),
        access: None,
        at_ms: None,
        tracks: Vec::new(),
        room: None,
    })
}

pub fn session_error(error: &ApiError) -> RoomError {
    if let Some(status) = error.status() {
        if error.code().as_deref() == Some("room_banned") {
            return RoomError::Banned;
        }
        return match status {
            404 => RoomError::NotFound,
            409 => RoomError::Full,
            401 => RoomError::SignIn,
            429 => RoomError::RequestLimit,
            503 => RoomError::Busy,
            _ => RoomError::Generic,
        };
    }
    RoomError::Generic
}

pub fn open_room_error(error: &ApiError) -> RoomError {
    if error.status() == Some(404) {
        return RoomError::Closed;
    }
    session_error(error)
}

pub fn chat_error_kind(error: &ChatError) -> RoomError {
    match error {
        ChatError::Muted { .. } => RoomError::Muted,
        ChatError::SlowMode { .. } => RoomError::SlowMode,
        ChatError::Unavailable => RoomError::Unavailable,
        ChatError::NotMember => RoomError::NotMember,
        ChatError::NotFound => RoomError::NotFound,
        ChatError::Busy { .. } => RoomError::Busy,
        ChatError::Offline => RoomError::Offline,
        ChatError::Disabled => RoomError::Disabled,
        ChatError::Invalid => RoomError::Invalid,
        ChatError::RoomStarRequired => RoomError::StarRequired,
        ChatError::MediaStarRequired => RoomError::MediaStarRequired,
        ChatError::BackdropStarRequired => RoomError::BackdropStarRequired,
        ChatError::MediaUploadsPaused => RoomError::MediaUploadsPaused,
        ChatError::QuotaExceeded { .. } => RoomError::QuotaExceeded,
        ChatError::MediaMissing { .. } => RoomError::MediaMissing,
        ChatError::BackdropCooldown { .. } => RoomError::BackdropCooldown,
        ChatError::NotReady => RoomError::NotReady,
        ChatError::RequestLimit => RoomError::RequestLimit,
        _ => RoomError::Generic,
    }
}

pub(crate) fn collect_member_notices(
    previous: &WireRoomView,
    next: &WireRoomView,
    self_id: Option<&str>,
    out: &mut Vec<RoomNoticeKind>,
) {
    let before: std::collections::HashSet<&str> = previous
        .members
        .iter()
        .map(|m| m.user_id.as_str())
        .collect();
    let after: std::collections::HashSet<&str> =
        next.members.iter().map(|m| m.user_id.as_str()).collect();
    for member in &next.members {
        if self_id != Some(member.user_id.as_str()) && !before.contains(member.user_id.as_str()) {
            out.push(RoomNoticeKind::MemberJoined {
                name: member.name.clone(),
            });
        }
    }
    for member in &previous.members {
        if self_id != Some(member.user_id.as_str()) && !after.contains(member.user_id.as_str()) {
            out.push(RoomNoticeKind::MemberLeft {
                name: member.name.clone(),
            });
        }
    }
}
