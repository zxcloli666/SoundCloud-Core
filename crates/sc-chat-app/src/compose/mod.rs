mod draft;
mod embeds;
mod links;
mod mention;
mod rich;
mod send;
mod share;
mod target;
mod text;
mod view;

use std::collections::{BTreeSet, HashSet};

use sc_chat::{
    ClientId, ConversationSummary, Embed, Millis, RichText, Seq, UserId, outbox::OutboxEntry,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::attach::ChatSkip;
use crate::attach_gate::ChatAttachGate;
use crate::public::PublicRoom;
use rich::{MentionPick, composer_text, mention_picks};

pub use links::ChatLink;
pub use mention::ChatMention;
pub(crate) use text::closed;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ComposeMode {
    #[default]
    New,
    Reply,
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SendHint {
    TooLong,
    Paused,
    Request,
    Banned,
    NotMember,
    Blocked,
    Muted,
    SlowMode,
    Newcomer,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatCompose {
    pub mode: ComposeMode,
    pub target: Option<ClientId>,
    pub text: String,
    pub caret: u32,
    pub rev: u64,
    pub can_send: bool,
    pub hint: Option<SendHint>,
    pub sending: bool,
    pub mention: Option<ChatMention>,
    pub links: Vec<ChatLink>,
    pub attached_embeds: Vec<Embed>,
    pub album: Option<Uuid>,
    pub attachments: Vec<Uuid>,
    #[serde(default)]
    pub skipped: Vec<ChatSkip>,
    pub preparing: u32,
    pub attach_gate: ChatAttachGate,
    pub attach_max: u32,
    pub attach_left: u32,
    pub attach_full: bool,
    pub room_host: bool,
    pub rich_len: u32,
    pub text_max: u32,
    pub show_counter: bool,
    pub over_max: bool,
    pub newcomer_bytes: Option<u32>,
    pub newcomer_max: Option<u32>,
    pub newcomer_over: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Compose {
    pub(crate) mode: ComposeMode,
    pub(crate) target: Option<ClientId>,
    pub(crate) target_seq: Option<Seq>,
    pub(crate) edit_original: Option<RichText>,
    pub(crate) text: String,
    pub(crate) caret: u32,
    pub(crate) rev: u64,
    pub(crate) picks: Vec<MentionPick>,
    pub(crate) stash: Option<(String, Vec<MentionPick>)>,
    pub(crate) item: Option<ClientId>,
    pub(crate) failed: bool,
    pub(crate) turn: u64,
    pub(crate) saved: (String, Vec<MentionPick>),
    pub(crate) pending_clear: bool,
    pub(crate) post: std::sync::Arc<tokio::sync::Mutex<()>>,
    pub(crate) draft_write: std::sync::Arc<tokio::sync::Mutex<()>>,
    pub(crate) mention: Option<ChatMention>,
    pub(crate) links: Vec<ChatLink>,
    pub(crate) dismissed_links: HashSet<String>,
    pub(crate) attached_embeds: Vec<Embed>,
    pub(crate) album: Option<Uuid>,
    pub(crate) attached: Vec<Uuid>,
    pub(crate) skipped: Vec<ChatSkip>,
    pub(crate) preparing: u32,
}

pub(crate) struct Gates<'a> {
    pub(crate) summary: Option<&'a ConversationSummary>,
    pub(crate) paused: bool,
    pub(crate) blocked: &'a BTreeSet<UserId>,
    pub(crate) public: Option<&'a PublicRoom>,
    pub(crate) room_muted_until: Option<Millis>,
    pub(crate) text_max: u32,
    pub(crate) now: Millis,
    pub(crate) attach_gate: ChatAttachGate,
    pub(crate) attach_max: u32,
    pub(crate) attach_left: u32,
    pub(crate) attach_full: bool,
    pub(crate) room_host: bool,
}

impl Compose {
    pub(crate) fn seed_draft(&mut self, draft: &RichText) {
        if self.mode != ComposeMode::New || !self.text.is_empty() || self.turn != 0 || self.rev != 0
        {
            return;
        }
        self.replace(composer_text(draft), mention_picks(draft));
        self.saved = (self.text.clone(), self.picks.clone());
    }

    pub(crate) fn replace(&mut self, text: String, picks: Vec<MentionPick>) {
        self.caret = text.encode_utf16().count() as u32;
        self.text = text;
        self.picks = picks;
        self.rev += 1;
        self.mention = None;
        self.links.clear();
        if self.text.trim().is_empty() {
            self.dismissed_links.clear();
        }
    }

    pub(crate) fn settle(&mut self, outbox: &[OutboxEntry]) -> bool {
        let Some(item) = self.item else {
            return false;
        };
        match outbox.iter().find(|entry| entry.client_id == item) {
            None => {
                self.finish_edit();
                true
            }
            Some(entry) => {
                self.failed = entry.failed;
                false
            }
        }
    }

    pub(crate) fn finish_edit(&mut self) {
        let (text, picks) = self.stash.take().unwrap_or_default();
        self.item = None;
        self.failed = false;
        self.mode = ComposeMode::New;
        self.target = None;
        self.target_seq = None;
        self.edit_original = None;
        self.replace(text, picks);
    }
}
