use uuid::Uuid;

use super::local::Local;
use super::summary::{self, Facts};
use super::{SyncEngine, fatal, system, transient};
use crate::api::wire::{CardView, ConversationView, MessageView, SyncConversation};
use crate::contracts::{
    ChatError, ChatResult, ConvId, ConversationKind, ConversationMeta, ConversationSummary,
    CoreEvent, HistoryQuery, Seq, SyncEvent, SystemKind, UserId, UserRef,
};
use crate::embeds::clean;
use crate::envelope::attachments;

pub const RENDER_MAX: u32 = 200;

fn avatar_id(meta: &ConversationMeta) -> Option<Uuid> {
    let avatar = meta.avatar.as_ref()?;
    Uuid::parse_str(&avatar.media_id).ok()
}

fn structural(message: &MessageView) -> bool {
    match (message.class.as_str(), &message.body) {
        ("meta", _) => true,
        ("system", Some(body)) => !matches!(
            system::parse(body).kind,
            SystemKind::Deleted | SystemKind::Track | SystemKind::Suggest
        ),
        ("system", None) => true,
        _ => false,
    }
}

impl<L: Local> SyncEngine<L> {
    pub async fn refresh_conversation(&self, id: ConvId) -> ChatResult<ConversationSummary> {
        let view = self.api.conversation(id).await?;
        self.adopt(&view).await
    }

    pub async fn adopt(&self, view: &ConversationView) -> ChatResult<ConversationSummary> {
        self.note_view(view)?;
        let existing = self.store.conversation(view.id)?;
        let summary = self.summary_of(view, existing.as_ref()).await?;
        self.save(std::slice::from_ref(&summary))?;
        self.emit_summaries(vec![summary.clone()]);
        Ok(summary)
    }

    pub(super) async fn summary_for(
        &self,
        entry: &SyncConversation,
        existing: Option<ConversationSummary>,
        behind: bool,
    ) -> ChatResult<Option<ConversationSummary>> {
        let structural = entry.messages.iter().any(structural);
        let bump = entry.messages.is_empty()
            && entry.typing.is_empty()
            && !self.marks_moved(entry, existing.as_ref())?;
        let kind = existing.as_ref().map(|summary| summary.kind);
        let room = kind == Some(ConversationKind::Room);
        let aside = entry.rev.is_none()
            && kind == Some(ConversationKind::Public)
            && !self.watching(entry.id);
        let turned = self.view_turned(entry);
        let moved = structural || bump || behind || aside || turned;
        if existing.is_some() && (room || !moved) {
            return Ok(existing);
        }
        let view = match self.api.conversation(entry.id).await {
            Err(error) if transient(&error) => return Err(error),
            read => read.ok(),
        };
        if let Some(rev) = entry.rev {
            self.with(|state| state.view_revs.insert(entry.id, rev));
        }
        match view {
            Some(view) => {
                self.note_view(&view)?;
                Ok(Some(self.summary_of(&view, existing.as_ref()).await?))
            }
            None => Ok(existing),
        }
    }

    fn view_turned(&self, entry: &SyncConversation) -> bool {
        entry
            .rev
            .is_some_and(|rev| self.with(|state| state.view_revs.get(&entry.id) != Some(&rev)))
    }

    fn watching(&self, id: ConvId) -> bool {
        self.visible() && self.focus() == Some(id)
    }

    fn marks_moved(
        &self,
        entry: &SyncConversation,
        existing: Option<&ConversationSummary>,
    ) -> ChatResult<bool> {
        let me = self.with(|state| state.user.clone());
        let read = existing.map(|summary| summary.last_read_seq);
        let seen = self.store.marks(entry.id)?;
        Ok(entry.marks.iter().any(|mark| {
            if me.as_ref() == Some(&mark.user_id) {
                return read.is_none_or(|read| mark.read_seq > read);
            }
            !seen.iter().any(|known| {
                known.user_id == mark.user_id
                    && known.read_seq >= mark.read_seq
                    && known.delivered_seq >= mark.delivered_seq
            })
        }))
    }

    pub(super) async fn summary_of(
        &self,
        view: &ConversationView,
        existing: Option<&ConversationSummary>,
    ) -> ChatResult<ConversationSummary> {
        let read = self.read_meta(view).await?;
        let mine = self.store.outbox_holds_meta(view.id)?;
        let meta = match view.kind {
            ConversationKind::Room => {
                self.keep_room_meta(view.id, read)?;
                None
            }
            _ if mine => None,
            _ => read.opened().map(attachments::group_meta),
        };
        if let Some(meta) = &meta {
            self.store.put_group_meta(view.id, meta)?;
        }
        let peer = match &view.peer {
            Some(peer) => Some(self.user_ref(peer).await?),
            None => None,
        };
        let history_locked = view.kind != ConversationKind::Public
            && self.with(|state| {
                state.status.history.locked
                    && state
                        .device_created_at
                        .is_some_and(|created| view.created_at < created)
            });
        let facts = Facts {
            title: meta
                .as_ref()
                .and_then(|meta| clean::optional_text(Some(&meta.title), clean::TEXT_MAX)),
            avatar_media_id: match view.kind {
                ConversationKind::Room => Some(None),
                _ => meta.as_ref().map(avatar_id),
            },
            peer,
            history_locked,
        };
        Ok(summary::from_view(view, existing, facts))
    }

    pub(super) fn note_epoch(&self, conversation_id: ConvId, epoch: u32) -> ChatResult<()> {
        let newest = self.with(|state| {
            state.note_epoch(conversation_id, epoch);
            state.epochs.get(&conversation_id).copied()
        });
        if let Some(epoch) = newest {
            self.store.set_key_epoch(conversation_id, epoch)?;
        }
        Ok(())
    }

    pub(super) fn note_view(&self, view: &ConversationView) -> ChatResult<()> {
        if let Ok(epoch) = u32::try_from(view.key_epoch) {
            self.note_epoch(view.id, epoch)?;
        }
        Ok(())
    }

    async fn user_ref(&self, user_id: &UserId) -> ChatResult<UserRef> {
        if sc_chat_wire::msg::is_webhook_user(user_id) {
            return Ok(UserRef {
                id: user_id.clone(),
                name: String::new(),
                avatar_url: None,
                permalink: None,
            });
        }
        if let Some(found) = self.store.users(std::slice::from_ref(user_id))?.pop() {
            return Ok(found);
        }
        match self.api.user_card(user_id).await {
            Ok(card) => {
                let user = user_of(card);
                self.store.put_users(std::slice::from_ref(&user))?;
                Ok(user)
            }
            Err(error) if fatal(&error) || error == ChatError::Offline => Err(error),
            Err(_) => Ok(UserRef {
                id: user_id.clone(),
                name: String::new(),
                avatar_url: None,
                permalink: None,
            }),
        }
    }

    pub(super) fn read_locally(&self, conversation_id: ConvId, seq: Seq) {
        let Ok(Some(mut summary)) = self.store.conversation(conversation_id) else {
            return;
        };
        if seq <= summary.last_read_seq {
            return;
        }
        summary.last_read_seq = seq;
        if self.recount(&mut summary).is_ok() && self.save(std::slice::from_ref(&summary)).is_ok() {
            self.emit_summaries(vec![summary]);
        }
    }

    pub(super) fn recount(&self, summary: &mut ConversationSummary) -> ChatResult<()> {
        if summary.last_read_seq >= summary.last_seq {
            summary.unread = 0;
            summary.mentions = 0;
            return Ok(());
        }
        let query = HistoryQuery {
            before: None,
            after: Some(summary.last_read_seq),
            limit: RENDER_MAX,
        };
        let unread = self.store.messages(summary.id, &query)?.messages;
        summary::recount(summary, &unread);
        Ok(())
    }

    pub(super) fn refresh_preview(&self, conversation_id: ConvId) -> ChatResult<()> {
        let Some(mut summary) = self.store.conversation(conversation_id)? else {
            return Ok(());
        };
        let newest = HistoryQuery {
            before: None,
            after: None,
            limit: 1,
        };
        let latest = self.store.messages(conversation_id, &newest)?.messages;
        summary.preview = latest
            .last()
            .and_then(|message| Some(summary::preview(message, message.seq?)));
        self.recount(&mut summary)?;
        self.save(std::slice::from_ref(&summary))?;
        self.emit_summaries(vec![summary]);
        Ok(())
    }

    pub(super) fn emit_summaries(&self, conversations: Vec<ConversationSummary>) {
        let requests = self.with(|state| state.status.requests);
        self.events.emit(CoreEvent::Sync(SyncEvent {
            reset: false,
            conversations,
            marks: Vec::new(),
            requests,
        }));
    }
}

fn user_of(card: CardView) -> UserRef {
    UserRef {
        name: card.username.unwrap_or_default(),
        id: card.user_id,
        avatar_url: card.avatar_url,
        permalink: card.permalink_url,
    }
}
