mod draft;
mod embeds;
mod links;
mod mention;
mod rich;
mod send;
mod target;
mod text;

use std::collections::{BTreeSet, HashSet};

use sc_chat::{
    ClientId, ConversationKind, ConversationSummary, Embed, MemberState, Millis, RichText, Seq,
    TEXT_MAX, UserId, envelope::post_body_len, outbox::OutboxEntry,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::attach::ChatSkip;
use crate::attach_gate::ChatAttachGate;
use crate::public::PublicRoom;
use rich::{MentionPick, compose_rich, composer_text, mention_picks};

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

const COUNTER_SHOW_PCT: u32 = 85;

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
    pub(crate) saved: String,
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
        if self.mode != ComposeMode::New || !self.text.is_empty() {
            return;
        }
        self.replace(composer_text(draft), mention_picks(draft));
        self.saved = self.text.clone();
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

    pub(crate) fn view(&self, gates: &Gates<'_>) -> ChatCompose {
        let rich = compose_rich(&self.text, &self.picks);
        let rich_len = rich.text.encode_utf16().count() as u32;
        let text_max = match gates.text_max {
            0 => TEXT_MAX as u32,
            n => n,
        };
        let newcomer = (self.mode != ComposeMode::Edit)
            .then(|| gates.public.and_then(|room| room.newcomer(gates.now)))
            .flatten();
        let newcomer_bytes = newcomer.as_ref().map(|_| post_body_len(&rich.text) as u32);
        let newcomer_max = newcomer.as_ref().map(|n| n.body_max);
        let newcomer_over = newcomer_bytes
            .zip(newcomer_max)
            .is_some_and(|(used, max)| used > max);
        let show_counter = text_max > 0 && rich_len >= (text_max * COUNTER_SHOW_PCT) / 100;
        let over_max = rich_len > text_max;
        let hint = self.hint(gates, &rich.text, rich_len, text_max);
        let sending = (self.item.is_some() && !self.failed) || self.preparing > 0;
        let has_content = !self.text.trim().is_empty()
            || (self.mode != ComposeMode::Edit
                && (!self.attached.is_empty() || !self.attached_embeds.is_empty()));
        ChatCompose {
            mode: self.mode,
            target: self.target,
            text: self.text.clone(),
            caret: self.caret,
            rev: self.rev,
            can_send: has_content && hint.is_none() && !sending,
            hint,
            sending,
            mention: self.mention.clone(),
            links: self.links.clone(),
            attached_embeds: self.attached_embeds.clone(),
            album: self.album,
            attachments: self.attached.clone(),
            skipped: self.skipped.clone(),
            preparing: self.preparing,
            attach_gate: gates.attach_gate,
            attach_max: gates.attach_max,
            attach_left: gates.attach_left,
            attach_full: gates.attach_full,
            room_host: gates.room_host,
            rich_len,
            text_max,
            show_counter,
            over_max,
            newcomer_bytes,
            newcomer_max,
            newcomer_over,
        }
    }

    fn hint(
        &self,
        gates: &Gates<'_>,
        rich_text: &str,
        rich_len: u32,
        text_max: u32,
    ) -> Option<SendHint> {
        if self.failed {
            return Some(SendHint::Failed);
        }
        if gates.paused {
            return Some(SendHint::Paused);
        }
        if let Some(summary) = gates.summary {
            if summary.state == MemberState::Invited {
                return Some(SendHint::Request);
            }
            if summary.state == MemberState::Banned {
                return Some(SendHint::Banned);
            }
            if summary.state != MemberState::Active {
                return Some(SendHint::NotMember);
            }
            if summary.kind == ConversationKind::Direct
                && summary
                    .peer
                    .as_ref()
                    .is_some_and(|peer| gates.blocked.contains(&peer.id))
            {
                return Some(SendHint::Blocked);
            }
        }
        if gates
            .room_muted_until
            .is_some_and(|until| until > gates.now)
        {
            return Some(SendHint::Muted);
        }
        if rich_len > text_max {
            return Some(SendHint::TooLong);
        }
        let public = gates.public?;
        if public.muted_until.is_some_and(|until| until > gates.now) {
            return Some(SendHint::Muted);
        }
        if self.mode != ComposeMode::Edit && public.next_send_at.is_some_and(|at| at > gates.now) {
            return Some(SendHint::SlowMode);
        }
        if self.mode != ComposeMode::Edit
            && public
                .newcomer(gates.now)
                .is_some_and(|n| !n.fits(rich_text))
        {
            return Some(SendHint::Newcomer);
        }
        None
    }
}
