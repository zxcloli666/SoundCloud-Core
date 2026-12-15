use super::local::Local;
use super::{SyncEngine, fatal};
use crate::api::wire::MessagesPage;
use crate::contracts::{ChatResult, ConvId, HistoryPage, HistoryQuery};

impl<L: Local> SyncEngine<L> {
    pub async fn fetch_history(
        &self,
        conversation_id: ConvId,
        query: &HistoryQuery,
    ) -> ChatResult<HistoryPage> {
        let page = self.api.history(conversation_id, query).await?;
        if !self.history_locked() {
            self.with(|state| state.locked_keys.retain(|(id, _)| *id != conversation_id));
        }
        self.store_rows(conversation_id, &page.messages).await?;
        self.note_start(conversation_id, query, &page)?;
        if let Err(error) = self.recover_sealed_unseen(conversation_id).await
            && fatal(&error)
        {
            return Err(error);
        }
        let mut local = self.store.messages(conversation_id, query)?;
        local.more = page.more;
        Ok(local)
    }

    fn note_start(
        &self,
        conversation_id: ConvId,
        query: &HistoryQuery,
        page: &MessagesPage,
    ) -> ChatResult<()> {
        if query.after.is_some() || page.more {
            return Ok(());
        }
        let first = page
            .messages
            .iter()
            .map(|message| message.seq)
            .min()
            .or(query.before.filter(|before| *before > 0));
        match first {
            Some(first) => self.store.note_server_floor(conversation_id, first - 1),
            None => Ok(()),
        }
    }
}
