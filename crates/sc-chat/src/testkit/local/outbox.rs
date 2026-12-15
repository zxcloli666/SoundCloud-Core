use crate::outbox::OutboxItem;
use crate::store::{StoredContent, StoredMessage};
use crate::{ClientId, ConvId, DeviceId, Message, MessageClass, Millis, Seq};

use super::MemoryLocal;

impl MemoryLocal {
    pub(super) fn due(&self, now: Millis, limit: usize) -> Vec<OutboxItem> {
        let data = self.data.lock().unwrap();
        data.outbox
            .iter()
            .filter(|(item, failed)| !failed && item.next_at <= now)
            .take(limit)
            .map(|(item, _)| item.clone())
            .collect()
    }

    pub(super) fn next_at(&self) -> Option<Millis> {
        self.data
            .lock()
            .unwrap()
            .outbox
            .iter()
            .filter(|(_, failed)| !failed)
            .map(|(item, _)| item.next_at)
            .min()
    }

    pub(super) fn sent(
        &self,
        client_id: ClientId,
        seq: Seq,
        ts: Millis,
        expires_at: Option<Millis>,
        epoch: u32,
        sender_device: Option<DeviceId>,
    ) {
        let mut data = self.data.lock().unwrap();
        let Some(at) = data
            .outbox
            .iter()
            .position(|(item, _)| item.client_id == client_id)
        else {
            return;
        };
        let (item, _) = data.outbox.remove(at);
        if data.conversations.contains_key(&item.conversation_id) {
            let entry = data.epochs.entry(item.conversation_id).or_default();
            *entry = (*entry).max(epoch);
        }
        let message = StoredMessage {
            conversation_id: item.conversation_id,
            seq,
            client_id,
            sender: self.me.clone(),
            sender_device,
            class: item.class,
            epoch,
            target_seq: item.target_seq,
            ts,
            expires_at,
            local_only: false,
            content: StoredContent::Open(item.envelope),
        };
        data.messages
            .entry((message.conversation_id, seq))
            .or_insert(message);
    }

    pub(super) fn failed(&self, client_id: ClientId, retry_at: Option<Millis>) {
        let mut data = self.data.lock().unwrap();
        for (item, failed) in data.outbox.iter_mut() {
            if item.client_id == client_id {
                item.attempts += 1;
                match retry_at {
                    Some(at) => item.next_at = at,
                    None => *failed = true,
                }
            }
        }
    }

    pub(super) fn holds_meta(&self, id: ConvId) -> bool {
        let data = self.data.lock().unwrap();
        data.outbox.iter().any(|(item, failed)| {
            item.conversation_id == id && item.class == MessageClass::Meta && !failed
        })
    }

    pub(super) fn pending_of(&self, id: ConvId) -> Vec<Message> {
        let data = self.data.lock().unwrap();
        data.outbox
            .iter()
            .filter(|(item, _)| item.conversation_id == id)
            .map(|(item, failed)| self.pending(item, *failed))
            .collect()
    }
}
