use sc_chat_wire::proto::Attachment;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ids::{ConvId, Millis, Seq, UserId};
use super::media::AvatarChange;
use super::message::{Message, PeerMark, RichText};
use super::room::RoomBackdrop;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    Direct,
    Group,
    Room,
    #[serde(rename = "self")]
    Saved,
    Public,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    Owner,
    Admin,
    Member,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MemberState {
    Active,
    Invited,
    Left,
    Kicked,
    Banned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NotifyLevel {
    All,
    Mentions,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct UserRef {
    pub id: UserId,
    pub name: String,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
    pub permalink: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PreviewKind {
    Text,
    Embed,
    Image,
    System,
    Deleted,
    Locked,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MessagePreview {
    pub seq: Seq,
    pub sender: UserId,
    pub kind: PreviewKind,
    pub text: String,
    pub ts: Millis,
    #[serde(alias = "expiresAt")]
    pub expires_at: Option<Millis>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ConversationSummary {
    pub id: ConvId,
    pub kind: ConversationKind,
    pub title: Option<String>,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
    #[serde(alias = "avatarMediaId")]
    pub avatar_media_id: Option<Uuid>,
    pub peer: Option<UserRef>,
    pub role: MemberRole,
    pub state: MemberState,
    pub accepted: bool,
    #[serde(alias = "memberCount")]
    pub member_count: u32,
    #[serde(alias = "lastSeq")]
    pub last_seq: Seq,
    #[serde(alias = "lastAt")]
    pub last_at: Millis,
    #[serde(alias = "lastReadSeq")]
    pub last_read_seq: Seq,
    pub unread: u32,
    pub mentions: u32,
    pub preview: Option<MessagePreview>,
    #[serde(alias = "mutedUntil")]
    pub muted_until: Option<Millis>,
    pub notify: NotifyLevel,
    #[serde(alias = "pinnedAt")]
    pub pinned_at: Option<Millis>,
    pub archived: bool,
    #[serde(alias = "ttlS")]
    pub ttl_s: Option<u32>,
    #[serde(alias = "roomCode")]
    pub room_code: Option<String>,
    #[serde(alias = "historyLocked")]
    pub history_locked: bool,
    #[serde(alias = "hasDraft")]
    pub has_draft: bool,
    #[serde(default)]
    pub pinged: bool,
    #[serde(default)]
    #[serde(alias = "slowModeS")]
    pub slow_mode_s: u32,
    #[serde(default)]
    pub backdrop: Option<ConversationBackdrop>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ConversationBackdrop {
    #[serde(flatten)]
    pub look: RoomBackdrop,
    pub by: UserId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ListFilter {
    All,
    Direct,
    Groups,
    Unread,
    Requests,
    Archived,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ListQuery {
    pub filter: ListFilter,
    pub cursor: Option<String>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ConversationPage {
    pub items: Vec<ConversationSummary>,
    #[serde(alias = "nextCursor")]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct CreateConversation {
    pub kind: ConversationKind,
    pub members: Vec<UserId>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConversationMeta {
    pub title: String,
    pub description: String,
    pub avatar: Option<Attachment>,
    pub backdrop: Option<Attachment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MetaPatch {
    pub title: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Mute {
    Off,
    Until { at: Millis },
    Forever,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MyPatch {
    pub mute: Option<Mute>,
    pub notify: Option<NotifyLevel>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ConversationPatch {
    pub meta: Option<MetaPatch>,
    pub me: Option<MyPatch>,
    #[serde(default)]
    pub avatar: Option<AvatarChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DeleteScope {
    Me,
    Everyone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Member {
    pub user: UserRef,
    pub role: MemberRole,
    pub state: MemberState,
    pub accepted: bool,
    #[serde(alias = "joinedSeq")]
    pub joined_seq: Seq,
    #[serde(alias = "invitedBy")]
    pub invited_by: Option<UserId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ChatRequest {
    pub conversation: ConversationSummary,
    pub from: UserRef,
    pub messages: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct InviteOptions {
    #[serde(alias = "expiresInS")]
    pub expires_in_s: Option<u32>,
    pub uses: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Invite {
    pub token: String,
    pub url: String,
    #[serde(alias = "expiresAt")]
    pub expires_at: Millis,
    #[serde(alias = "usesLeft")]
    pub uses_left: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ThreadSnapshot {
    pub conversation: ConversationSummary,
    pub messages: Vec<Message>,
    #[serde(alias = "moreBefore")]
    pub more_before: bool,
    pub marks: Vec<PeerMark>,
    pub pins: Vec<Seq>,
    pub typing: Vec<UserId>,
    pub draft: Option<RichText>,
}
