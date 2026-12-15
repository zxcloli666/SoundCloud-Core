use sc_chat::outbox::OutboxEntry;
use sc_chat::{ChatResult, ClientId, ConvId};

use crate::Runtime;

impl Runtime {
    pub async fn outbox(&self, conversation_id: ConvId) -> ChatResult<Vec<OutboxEntry>> {
        self.inner
            .blocking(move |core| core.outbox.entries(conversation_id))
            .await
    }

    pub async fn retry(&self, client_id: ClientId) -> ChatResult<()> {
        let now = self.inner.clock.now_ms();
        self.inner
            .blocking(move |core| core.outbox.retry(client_id, now))
            .await?;
        self.kick_outbox();
        Ok(())
    }
}
