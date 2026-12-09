use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::store::Store;
use sc_chat::{
    BackdropChange, ChatError, ChatResult, ConvId, ConversationKind, MediaKind, RoomBackdrop,
    UserId,
};
use uuid::Uuid;

use super::engine::Uploads;
use super::single::remove_pending;

impl Uploads {
    pub async fn reuse_chat_backdrop(
        &self,
        conversation_id: ConvId,
        source: ConvId,
        media_id: Uuid,
    ) -> ChatResult<()> {
        self.plain_chat(conversation_id).await?;
        let account = self.chat.account();
        let own = self
            .blocking(move |store| own_backdrop(store, conversation_id, source, media_id, account))
            .await?;
        if !own {
            return Err(ChatError::MediaMissing {
                ids: vec![media_id],
            });
        }
        self.turns.take(conversation_id);
        self.reuse(conversation_id, source, media_id).await
    }

    pub(super) async fn reused_same(
        &self,
        conversation_id: ConvId,
        turn: u64,
        prepared: &Attachment,
    ) -> ChatResult<bool> {
        let account = self.chat.account();
        let sha = prepared.sha256_plain.clone();
        let same = self
            .blocking(move |store| same_backdrop(store, conversation_id, &sha, account))
            .await?;
        let Some((source, media_id)) = same else {
            return Ok(false);
        };
        if !self.turns.holds(conversation_id, turn) {
            return Ok(true);
        }
        match self.reuse(conversation_id, source, media_id).await {
            Ok(()) => Ok(true),
            Err(ChatError::MediaMissing { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn reuse(
        &self,
        conversation_id: ConvId,
        source: ConvId,
        media_id: Uuid,
    ) -> ChatResult<()> {
        let albums = self.albums.lock().await;
        let removed = self
            .blocking(move |store| remove_pending(store, conversation_id, MediaKind::Backdrop))
            .await?;
        let change = BackdropChange::Reuse { source, media_id };
        let set = self.chat.set_backdrop(conversation_id, change).await;
        drop(albums);
        self.dropped(removed).await;
        set?;
        Ok(())
    }
}

fn same_backdrop(
    store: &Store,
    target: ConvId,
    sha: &[u8],
    account: Option<UserId>,
) -> ChatResult<Option<(ConvId, Uuid)>> {
    if sha.is_empty() || account.is_none() {
        return Ok(None);
    }
    for (source, image) in store.shared_backdrops()? {
        let Ok(media_id) = Uuid::parse_str(&image.media_id) else {
            continue;
        };
        if image.sha256_plain == sha
            && own_backdrop(store, target, source, media_id, account.clone())?
        {
            return Ok(Some((source, media_id)));
        }
    }
    Ok(None)
}

fn own_backdrop(
    store: &Store,
    target: ConvId,
    source: ConvId,
    media_id: Uuid,
    account: Option<UserId>,
) -> ChatResult<bool> {
    let (Some(account), Some(to), Some(from)) = (
        account,
        store.conversation(target)?,
        store.conversation(source)?,
    ) else {
        return Ok(false);
    };
    let shown = RoomBackdrop::Image { media_id };
    let mine = from
        .backdrop
        .is_some_and(|backdrop| backdrop.by == account && backdrop.look == shown);
    Ok(mine && shares_media(to.kind) && shares_media(from.kind))
}

fn shares_media(kind: ConversationKind) -> bool {
    matches!(
        kind,
        ConversationKind::Direct | ConversationKind::Group | ConversationKind::Saved
    )
}
