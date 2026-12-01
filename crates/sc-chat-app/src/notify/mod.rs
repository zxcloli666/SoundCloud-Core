mod alert;
mod clock;
mod device;
mod flow;
pub(crate) mod prefs;
mod toasts;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use sc_chat::{
    Clock, ConvId, ConversationKind, ConversationSummary, MemberState, Message, MessageBody,
    Millis, NotifyLevel, NotifyPrefs, Seq, SystemEvent, SystemKind, UserId,
};
use sc_i18n::Lang;
use sc_notify::History;

use crate::mute::FOREVER_AFTER_MS;

pub use flow::ChatOpened;
pub use toasts::ChatToast;
pub(crate) use toasts::Toasts;

pub(crate) const FRESH_MS: Millis = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    Post,
    Mention,
    Personal(SystemKind),
}

impl Reason {
    pub(crate) fn personal(self) -> bool {
        matches!(self, Self::Personal(_))
    }
}

pub(crate) struct Notes {
    pub(crate) since: Millis,
    pub(crate) seen: HashMap<ConvId, Seq>,
    pub(crate) history: History,
    pub(crate) prefs: NotifyPrefs,
    pub(crate) lang: Lang,
    pub(crate) obs: bool,
    pub(crate) focused: bool,
    pub(crate) toasts: Toasts,
}

impl Notes {
    pub(crate) fn new(clock: Arc<dyn Clock>, prefs: NotifyPrefs) -> Self {
        Self {
            since: clock.now_ms(),
            seen: HashMap::new(),
            history: History::with_clock(Arc::new(clock::Held(clock))),
            prefs,
            lang: Lang::En,
            obs: false,
            focused: false,
            toasts: Toasts::default(),
        }
    }

    pub(crate) fn streaming(&self, fullscreen: bool) -> bool {
        self.prefs.stream_mode && (self.obs || fullscreen)
    }
}

pub(crate) fn reason(message: &Message, me: &str) -> Option<Reason> {
    if message.mine || message.local_only {
        return None;
    }
    match &message.body {
        MessageBody::System(event) => about_me(event, me).map(Reason::Personal),
        MessageBody::Deleted => None,
        _ if message.mentions_me => Some(Reason::Mention),
        _ => Some(Reason::Post),
    }
}

pub(crate) fn allowed(reason: Reason, chat: &ConversationSummary, now: Millis) -> bool {
    match reason {
        Reason::Personal(_) => true,
        _ if silenced(chat, now) => false,
        Reason::Mention => chat.kind != ConversationKind::Direct || !muted(chat, now),
        Reason::Post => !quiet(chat, now),
    }
}

pub(crate) fn fresh(message: &Message, since: Millis, floor: Seq, now: Millis) -> bool {
    message.seq.is_some_and(|seq| seq > floor)
        && message.ts >= since
        && now - message.ts <= FRESH_MS
        && message.expires_at.is_none_or(|at| at > now)
}

pub(crate) fn pick<'a>(
    messages: &'a [Message],
    me: &str,
    blocked: &BTreeSet<UserId>,
    since: Millis,
    floor: Seq,
    now: Millis,
) -> Option<(&'a Message, Reason)> {
    let found: Vec<(&Message, Reason)> = messages
        .iter()
        .filter(|message| fresh(message, since, floor, now))
        .filter_map(|message| reason(message, me).map(|reason| (message, reason)))
        .filter(|(message, reason)| reason.personal() || !blocked.contains(&message.sender))
        .collect();
    found
        .iter()
        .rev()
        .find(|(_, reason)| reason.personal())
        .or_else(|| found.last())
        .copied()
}

fn about_me(event: &SystemEvent, me: &str) -> Option<SystemKind> {
    let personal = matches!(
        event.kind,
        SystemKind::Kicked
            | SystemKind::Removed
            | SystemKind::Banned
            | SystemKind::Muted
            | SystemKind::Handoff
    );
    (personal && event.target.as_deref() == Some(me)).then_some(event.kind)
}

fn silenced(chat: &ConversationSummary, now: Millis) -> bool {
    chat.kind == ConversationKind::Saved
        || chat.state != MemberState::Active
        || chat.notify == NotifyLevel::None
        || chat
            .muted_until
            .is_some_and(|until| until.saturating_sub(now) > FOREVER_AFTER_MS)
}

fn muted(chat: &ConversationSummary, now: Millis) -> bool {
    chat.muted_until.is_some_and(|until| until > now)
}

fn quiet(chat: &ConversationSummary, now: Millis) -> bool {
    chat.kind == ConversationKind::Room || chat.notify == NotifyLevel::Mentions || muted(chat, now)
}
