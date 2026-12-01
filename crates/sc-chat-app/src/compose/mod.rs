mod links;
mod mention;
mod rich;
mod send;
mod target;
mod text;

use std::collections::BTreeSet;

use sc_chat::outbox::OutboxEntry;
use sc_chat::{
    ClientId, ConversationKind, ConversationSummary, Embed, MemberState, Millis, RichText, Seq,
    TEXT_MAX, UserId,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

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
    NotMember,
    Blocked,
    Muted,
    SlowMode,
    Newcomer,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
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
    pub attachments: Vec<Uuid>,
}

#[derive(Debug, Default)]
pub(crate) struct Compose {
    pub(crate) mode: ComposeMode,
    pub(crate) target: Option<ClientId>,
    pub(crate) target_seq: Option<Seq>,
    pub(crate) text: String,
    pub(crate) caret: u32,
    pub(crate) rev: u64,
    pub(crate) picks: Vec<MentionPick>,
    pub(crate) stash: Option<(String, Vec<MentionPick>)>,
    pub(crate) item: Option<ClientId>,
    pub(crate) failed: bool,
    pub(crate) turn: u64,
    pub(crate) saved: String,
    pub(crate) mention: Option<ChatMention>,
    pub(crate) links: Vec<ChatLink>,
    pub(crate) album: Option<Uuid>,
    pub(crate) attached: Vec<Uuid>,
}

pub(crate) struct Gates<'a> {
    pub(crate) summary: Option<&'a ConversationSummary>,
    pub(crate) paused: bool,
    pub(crate) blocked: &'a BTreeSet<UserId>,
    pub(crate) public: Option<&'a PublicRoom>,
    pub(crate) now: Millis,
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
        self.replace(text, picks);
    }

    pub(crate) fn view(&self, gates: &Gates<'_>) -> ChatCompose {
        let hint = self.hint(gates);
        let sending = self.item.is_some() && !self.failed;
        ChatCompose {
            mode: self.mode,
            target: self.target,
            text: self.text.clone(),
            caret: self.caret,
            rev: self.rev,
            can_send: (!self.text.trim().is_empty() || !self.attached.is_empty())
                && hint.is_none()
                && !sending,
            hint,
            sending,
            mention: self.mention.clone(),
            links: self.links.clone(),
            attachments: self.attached.clone(),
        }
    }

    fn hint(&self, gates: &Gates<'_>) -> Option<SendHint> {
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
            if summary.state != MemberState::Active {
                return Some(SendHint::NotMember);
            }
            let blocked = summary.kind == ConversationKind::Direct
                && summary
                    .peer
                    .as_ref()
                    .is_some_and(|peer| gates.blocked.contains(&peer.id));
            if blocked {
                return Some(SendHint::Blocked);
            }
        }
        if self.text.trim().encode_utf16().count() > TEXT_MAX {
            return Some(SendHint::TooLong);
        }
        let public = gates.public?;
        if public.muted_until.is_some_and(|until| until > gates.now) {
            return Some(SendHint::Muted);
        }
        if self.mode != ComposeMode::Edit && public.next_send_at.is_some_and(|at| at > gates.now) {
            return Some(SendHint::SlowMode);
        }
        if public
            .newcomer(gates.now)
            .is_some_and(|newcomer| !newcomer.fits(self.text.trim()))
        {
            return Some(SendHint::Newcomer);
        }
        None
    }

    pub(crate) fn embeds(&self) -> Vec<Embed> {
        self.links
            .iter()
            .filter_map(|link| link.embed.clone())
            .collect()
    }
}
