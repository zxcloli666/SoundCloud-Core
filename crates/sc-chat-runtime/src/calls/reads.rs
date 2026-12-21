use sc_chat::{
    ChatResult, ConvId, ConversationPage, EmbedPage, EmbedsQuery, HistoryPage, HistoryQuery,
    ListQuery, RichText, SearchHit, SearchQuery, Seq, ThreadSnapshot,
};

use super::snapshot::snapshot;
use crate::Runtime;
use crate::bounds::{EMBEDS_DEFAULT, EMBEDS_MAX, HISTORY_MAX, LIST_MAX, SEARCH_MAX};

impl Runtime {
    pub async fn conversations(&self, query: ListQuery) -> ChatResult<ConversationPage> {
        let query = ListQuery {
            limit: query.limit.clamp(1, LIST_MAX),
            ..query
        };
        self.inner
            .blocking(move |core| core.store.conversations(&query))
            .await
    }

    pub async fn open(&self, conversation_id: ConvId) -> ChatResult<ThreadSnapshot> {
        let typing = self
            .inner
            .status
            .read(|status| status.typing.get(&conversation_id).cloned())
            .unwrap_or_default();
        let typing_retry = typing.clone();
        let first = self
            .inner
            .blocking(move |core| {
                let snap = snapshot(core, conversation_id, typing)?;
                let has_sealed = core.store.sealed_min_epoch(conversation_id)?.is_some();
                Ok((snap, has_sealed))
            })
            .await;
        let (snap, has_sealed) = match first {
            Ok(found) => found,
            Err(sc_chat::ChatError::NotFound) => {
                if let Ok(core) = self.ready()
                    && core
                        .sync
                        .refresh_conversation(conversation_id)
                        .await
                        .is_ok()
                {
                    self.inner
                        .blocking(move |core| {
                            let snap = snapshot(core, conversation_id, typing_retry)?;
                            let has_sealed =
                                core.store.sealed_min_epoch(conversation_id)?.is_some();
                            Ok((snap, has_sealed))
                        })
                        .await?
                } else {
                    return Err(sc_chat::ChatError::NotFound);
                }
            }
            Err(error) => return Err(error),
        };
        if has_sealed
            && let Some(core) = self.core()
            && !core.sync.status().history.locked
        {
            self.inner.spawn(async move {
                let _ = core.sync.recover_sealed(conversation_id).await;
            });
        }
        Ok(snap)
    }

    pub async fn history(
        &self,
        conversation_id: ConvId,
        query: HistoryQuery,
    ) -> ChatResult<HistoryPage> {
        let query = HistoryQuery {
            limit: query.limit.clamp(1, HISTORY_MAX),
            ..query
        };
        let (local, has_sealed) = self
            .inner
            .blocking(move |core| {
                let page = core.store.messages(conversation_id, &query)?;
                let has_sealed = core.store.sealed_min_epoch(conversation_id)?.is_some();
                Ok((page, has_sealed))
            })
            .await?;
        let full = local.messages.len() >= query.limit as usize;
        let at_start = query.before.is_some() && !local.more;
        if query.after.is_some() || full || at_start {
            if has_sealed
                && let Some(core) = self.core()
                && !core.sync.status().history.locked
                && core.sync.recover_sealed(conversation_id).await.is_ok()
            {
                return self
                    .inner
                    .blocking(move |core| core.store.messages(conversation_id, &query))
                    .await;
            }
            return Ok(local);
        }
        let core = self.ready()?;
        match core.sync.fetch_history(conversation_id, &query).await {
            Ok(page) => Ok(page),
            Err(_) => Ok(local),
        }
    }

    pub async fn images_before(
        &self,
        conversation_id: ConvId,
        before: Option<Seq>,
        limit: u32,
    ) -> ChatResult<HistoryPage> {
        let limit = limit.clamp(1, HISTORY_MAX);
        self.inner
            .blocking(move |core| core.store.images_before(conversation_id, before, limit))
            .await
    }

    pub async fn save_draft(
        &self,
        conversation_id: ConvId,
        draft: Option<RichText>,
    ) -> ChatResult<()> {
        let draft = draft.filter(|draft| !draft.text.trim().is_empty());
        self.inner
            .blocking(move |core| core.store.save_draft(conversation_id, draft.as_ref()))
            .await
    }

    pub async fn search(&self, query: SearchQuery) -> ChatResult<Vec<SearchHit>> {
        if query.text.trim().is_empty() {
            return Ok(Vec::new());
        }
        let query = SearchQuery {
            limit: query.limit.clamp(1, SEARCH_MAX),
            ..query
        };
        self.inner
            .blocking(move |core| core.search.query(&query))
            .await
    }

    pub async fn embeds(
        &self,
        conversation_id: ConvId,
        query: EmbedsQuery,
    ) -> ChatResult<EmbedPage> {
        let query = EmbedsQuery {
            limit: match query.limit {
                0 => EMBEDS_DEFAULT,
                limit => limit.clamp(1, EMBEDS_MAX),
            },
            ..query
        };
        self.inner
            .blocking(move |core| core.store.embeds(conversation_id, &query))
            .await
    }
}
