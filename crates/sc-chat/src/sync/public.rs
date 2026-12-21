use super::local::Local;
use super::{SyncEngine, summary};
use crate::api::wire::{MuteView, NewcomerView};
use crate::contracts::{
    ChatResult, CoreEvent, MessagesEvent, MessagesOrigin, ModeratorMute, Newcomer, PublicOpened,
};

impl<L: Local> SyncEngine<L> {
    pub async fn open_public(&self) -> ChatResult<PublicOpened> {
        let opened = self.api.open_public().await?;
        let mut conversation = self.adopt(&opened.conversation).await?;
        if conversation.last_seq < opened.conversation.last_seq
            && let Ok(messages) = self.catch_up(conversation.id, conversation.last_seq).await
            && !messages.is_empty()
        {
            summary::absorb(&mut conversation, &messages);
            self.recount(&mut conversation)?;
            self.save(std::slice::from_ref(&conversation))?;
            self.note_delivered(conversation.id, &messages);
            self.events.emit(CoreEvent::Messages(MessagesEvent {
                conversation_id: conversation.id,
                origin: MessagesOrigin::Sync,
                messages,
            }));
            self.emit_summaries(vec![conversation.clone()]);
        }
        Ok(PublicOpened {
            conversation,
            online: opened.online,
            mute: opened.mute.map(mute),
            newcomer: opened.newcomer.map(newcomer),
        })
    }
}

fn mute(view: MuteView) -> ModeratorMute {
    ModeratorMute {
        until: view.until,
        reason: view.reason,
    }
}

fn newcomer(view: NewcomerView) -> Newcomer {
    Newcomer {
        until: view.until,
        body_max: view.body_max,
    }
}
