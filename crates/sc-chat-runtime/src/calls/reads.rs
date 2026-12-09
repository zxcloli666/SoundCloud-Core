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
        self.inner
            .blocking(move |core| snapshot(core, conversation_id, typing))
            .await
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
        let local = self
            .inner
            .blocking(move |core| core.store.messages(conversation_id, &query))
            .await?;
        let full = local.messages.len() >= query.limit as usize;
        let at_start = query.before.is_some() && !local.more;
        if query.after.is_some() || full || at_start {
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
