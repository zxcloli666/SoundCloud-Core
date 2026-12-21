use serde::{Deserialize, Serialize};

use super::conversation::MemberRole;
use super::embed::Embed;
use super::ids::{ClientId, ConvId, DeviceId, Millis, Seq, UserId};
use super::media::MessageAttachment;

pub const TEXT_MAX: usize = sc_chat_wire::msg::TEXT_MAX;
pub const EMBEDS_MAX: usize = sc_chat_wire::msg::EMBEDS_MAX;
pub const EDIT_WINDOW_MS: Millis = 48 * 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MessageClass {
    Post,
    Edit,
    React,
    Pin,
    Meta,
    System,
}

impl MessageClass {
    pub fn wire(self) -> sc_chat_wire::msg::Class {
        match self {
            MessageClass::Post => sc_chat_wire::msg::Class::Post,
            MessageClass::Edit => sc_chat_wire::msg::Class::Edit,
            MessageClass::React => sc_chat_wire::msg::Class::React,
            MessageClass::Pin => sc_chat_wire::msg::Class::Pin,
            MessageClass::Meta => sc_chat_wire::msg::Class::Meta,
            MessageClass::System => sc_chat_wire::msg::Class::System,
        }
    }

    pub fn as_str(self) -> &'static str {
        self.wire().as_str()
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Some(match sc_chat_wire::msg::Class::parse(raw)? {
            sc_chat_wire::msg::Class::Post => MessageClass::Post,
            sc_chat_wire::msg::Class::Edit => MessageClass::Edit,
            sc_chat_wire::msg::Class::React => MessageClass::React,
            sc_chat_wire::msg::Class::Pin => MessageClass::Pin,
            sc_chat_wire::msg::Class::Meta => MessageClass::Meta,
            sc_chat_wire::msg::Class::System => MessageClass::System,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Pending,
    Sent,
    Delivered,
    Read,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SpanKind {
    Bold,
    Italic,
    Code,
    Spoiler,
    Link,
    Mention,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Span {
    pub kind: SpanKind,
    pub start: u32,
    pub len: u32,
    pub url: Option<String>,
    #[serde(alias = "userId")]
    pub user_id: Option<UserId>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct RichText {
    pub text: String,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ReactionGroup {
    pub emoji: String,
    pub count: u32,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Forwarded {
    #[serde(alias = "userId")]
    pub user_id: UserId,
    pub name: String,
    #[serde(alias = "sentAtMs")]
    pub sent_at_ms: Millis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct WebhookAuthor {
    pub name: String,
    pub source: String,
    pub avatar: Option<MessageAttachment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SystemKind {
    Created,
    Joined,
    Left,
    Added,
    Removed,
    Kicked,
    Banned,
    Muted,
    Renamed,
    Handoff,
    Track,
    Ttl,
    Role,
    Deleted,
    Moderator,
    Suggest,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct SystemEvent {
    pub kind: SystemKind,
    pub actor: Option<UserId>,
    pub target: Option<UserId>,
    pub name: Option<String>,
    #[serde(alias = "ttlS")]
    pub ttl_s: Option<u32>,
    pub until: Option<Millis>,
    pub track: Option<Box<Embed>>,
    #[serde(default)]
    pub role: Option<MemberRole>,
    #[serde(default)]
    pub on: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MessageBody {
    Text(RichText),
    System(SystemEvent),
    Deleted,
    Locked,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Message {
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    pub seq: Option<Seq>,
    #[serde(alias = "clientId")]
    pub client_id: ClientId,
    pub sender: UserId,
    #[serde(alias = "senderDevice")]
    pub sender_device: Option<DeviceId>,
    pub mine: bool,
    pub ts: Millis,
    #[serde(alias = "editedAt")]
    pub edited_at: Option<Millis>,
    #[serde(alias = "expiresAt")]
    pub expires_at: Option<Millis>,
    pub state: DeliveryState,
    pub body: MessageBody,
    #[serde(alias = "replyTo")]
    pub reply_to: Option<Seq>,
    pub mentions: Vec<UserId>,
    #[serde(alias = "mentionsMe")]
    pub mentions_me: bool,
    pub embeds: Vec<Embed>,
    pub attachments: Vec<MessageAttachment>,
    #[serde(alias = "forwardedFrom")]
    pub forwarded_from: Option<Forwarded>,
    #[serde(default)]
    pub webhook: Option<WebhookAuthor>,
    pub reactions: Vec<ReactionGroup>,
    pub pinned: bool,
    #[serde(alias = "localOnly")]
    pub local_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MessageTarget {
    Seq(Seq),
    Pending(ClientId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MessageRef {
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    pub seq: Seq,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct SendInput {
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    #[serde(alias = "clientId")]
    pub client_id: Option<ClientId>,
    pub text: RichText,
    #[serde(alias = "replyTo")]
    pub reply_to: Option<Seq>,
    pub embeds: Vec<Embed>,
    pub forward: Option<MessageRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct HistoryQuery {
    pub before: Option<Seq>,
    pub after: Option<Seq>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct HistoryPage {
    pub messages: Vec<Message>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct PeerMark {
    #[serde(alias = "userId")]
    pub user_id: UserId,
    #[serde(alias = "readSeq")]
    pub read_seq: Seq,
    #[serde(alias = "deliveredSeq")]
    pub delivered_seq: Seq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct GoneMessage {
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    pub seq: Seq,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct SearchQuery {
    pub text: String,
    #[serde(alias = "conversationId")]
    pub conversation_id: Option<ConvId>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct SearchHit {
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    pub seq: Seq,
    pub ts: Millis,
    pub sender: UserId,
    pub snippet: String,
}
