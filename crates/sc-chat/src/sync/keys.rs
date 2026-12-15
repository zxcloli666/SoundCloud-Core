use std::collections::BTreeSet;

use super::local::Local;
use super::{SyncEngine, fatal, rows, transient};
use crate::contracts::{ChatError, ChatResult, ConvId, CoreEvent, MessagesEvent, MessagesOrigin};
use crate::crypto::Ck;

pub const KEYS_PAGE_MAX: usize = 64;
pub const KEYS_PAGES_MAX: usize = 16;

impl<L: Local> SyncEngine<L> {
    pub(super) async fn key(&self, conversation_id: ConvId, epoch: u32) -> ChatResult<Option<Ck>> {
        if let Some(ck) = self.store.ck(conversation_id, epoch)? {
            return Ok(Some(ck));
        }
        if self.with(|state| state.locked_keys.contains(&(conversation_id, epoch))) {
            return Ok(None);
        }
        match self.fetch_keys(conversation_id, epoch).await {
            Ok(_) => {}
            Err(error) if transient(&error) => return Err(error),
            Err(_) => return Ok(None),
        }
        let ck = self.store.ck(conversation_id, epoch)?;
        if ck.is_none() {
            self.with(|state| state.locked_keys.insert((conversation_id, epoch)));
        }
        Ok(ck)
    }

    pub async fn fetch_keys(
        &self,
        conversation_id: ConvId,
        from_epoch: u32,
    ) -> ChatResult<Vec<u32>> {
        let mut opened = Vec::new();
        let fetched = self
            .key_pages(conversation_id, from_epoch, &mut opened)
            .await;
        let installed = self.install_keys(conversation_id, &opened)?;
        fetched.map(|()| installed)
    }

    async fn key_pages(
        &self,
        conversation_id: ConvId,
        from_epoch: u32,
        opened: &mut Vec<(u32, Ck)>,
    ) -> ChatResult<()> {
        let mut from = from_epoch;
        for _ in 0..KEYS_PAGES_MAX {
            let page = self.api.keys(conversation_id, Some(from)).await?;
            for key in &page {
                let Ok(epoch) = u32::try_from(key.epoch) else {
                    continue;
                };
                if let Ok(ck) = self.cipher.open_ck(conversation_id, epoch, &key.sealed) {
                    opened.push((epoch, ck));
                }
            }
            let newest = page
                .iter()
                .filter_map(|key| u32::try_from(key.epoch).ok())
                .max();
            match newest {
                Some(newest) if page.len() >= KEYS_PAGE_MAX && newest >= from => from = newest + 1,
                _ => break,
            }
        }
        Ok(())
    }

    fn install_keys(&self, conversation_id: ConvId, opened: &[(u32, Ck)]) -> ChatResult<Vec<u32>> {
        let mut installed = BTreeSet::new();
        let mut done = Ok(());
        for (epoch, ck) in opened {
            match self.store.put_ck(conversation_id, *epoch, ck) {
                Ok(()) => {
                    installed.insert(*epoch);
                }
                Err(error) => done = done.and(Err(error)),
            }
        }
        if let Some(newest) = installed.last() {
            let now = self.now();
            done = done.and(self.note_epoch(conversation_id, *newest));
            self.with(|state| {
                for epoch in &installed {
                    state.locked_keys.remove(&(conversation_id, *epoch));
                }
                let locked = state.room_meta_locked.get(&conversation_id).copied();
                if locked.is_some_and(|epoch| installed.contains(&epoch)) {
                    state.room_meta_locked.remove(&conversation_id);
                    state.room_meta_due.insert(conversation_id, now);
                }
            });
        }
        for epoch in &installed {
            let reopened = self.reopen(conversation_id, *epoch);
            done = done.and(reopened);
        }
        done.map(|()| installed.into_iter().collect())
    }

    pub async fn refresh_keys(&self, conversation_id: ConvId) -> ChatResult<Vec<u32>> {
        self.fetch_keys(conversation_id, 0).await
    }

    pub async fn recover_sealed(&self, conversation_id: ConvId) -> ChatResult<()> {
        if self.history_locked() {
            return Ok(());
        }
        if self.store.sealed_min_epoch(conversation_id)?.is_none() {
            return Ok(());
        }
        if let Some(from) = self.reopen_local_or_missing(conversation_id)? {
            self.fetch_keys(conversation_id, from).await?;
        }
        self.clear_history_locked(conversation_id)?;
        Ok(())
    }

    pub(super) async fn recover_sealed_unseen(&self, conversation_id: ConvId) -> ChatResult<()> {
        if self.history_locked() {
            return Ok(());
        }
        if self.store.sealed_min_epoch(conversation_id)?.is_none() {
            return Ok(());
        }
        let missing = self.reopen_local_or_unseen_missing(conversation_id)?;
        if let Some(from) = missing {
            self.fetch_keys(conversation_id, from).await?;
            self.clear_history_locked(conversation_id)?;
        } else if self.store.sealed_min_epoch(conversation_id)?.is_none() {
            self.clear_history_locked(conversation_id)?;
        }
        Ok(())
    }

    pub(super) fn reopen_local_or_missing(
        &self,
        conversation_id: ConvId,
    ) -> ChatResult<Option<u32>> {
        let epochs = self.store.sealed_epochs(conversation_id)?;
        let mut missing = None;
        for epoch in epochs {
            if self.store.ck(conversation_id, epoch)?.is_some() {
                self.reopen(conversation_id, epoch)?;
            } else if missing.is_none() {
                missing = Some(epoch);
            }
        }
        Ok(missing)
    }

    fn reopen_local_or_unseen_missing(&self, conversation_id: ConvId) -> ChatResult<Option<u32>> {
        let epochs = self.store.sealed_epochs(conversation_id)?;
        let mut missing = None;
        for epoch in epochs {
            if self.store.ck(conversation_id, epoch)?.is_some() {
                self.reopen(conversation_id, epoch)?;
            } else if missing.is_none()
                && !self.with(|state| state.locked_keys.contains(&(conversation_id, epoch)))
            {
                missing = Some(epoch);
            }
        }
        Ok(missing)
    }

    pub(super) async fn send_key(
        &self,
        conversation_id: ConvId,
        stale: bool,
    ) -> ChatResult<(u32, Ck)> {
        let known = self.with(|state| state.epochs.get(&conversation_id).copied());
        if !stale
            && let Some(epoch) = known
            && let Some(ck) = self.store.ck(conversation_id, epoch)?
        {
            if !self.history_locked()
                && let Some(min_sealed) = self.reopen_local_or_unseen_missing(conversation_id)?
            {
                match self.fetch_keys(conversation_id, min_sealed).await {
                    Ok(_) => {
                        if self.store.ck(conversation_id, min_sealed)?.is_none() {
                            self.with(|state| {
                                state.locked_keys.insert((conversation_id, min_sealed))
                            });
                        }
                        self.clear_history_locked(conversation_id)?;
                    }
                    Err(error) if fatal(&error) => return Err(error),
                    Err(_) => {}
                }
            }
            if let Some(newest) = self.with(|state| state.epochs.get(&conversation_id).copied())
                && newest != epoch
                && let Some(fresh) = self.store.ck(conversation_id, newest)?
            {
                return Ok((newest, fresh));
            }
            return Ok((epoch, ck));
        }
        let missing_sealed =
            if !self.history_locked() && self.store.sealed_min_epoch(conversation_id)?.is_some() {
                self.reopen_local_or_unseen_missing(conversation_id)?
            } else {
                None
            };
        let mut from = match (known, stale) {
            (Some(epoch), true) => epoch + 1,
            (Some(epoch), false) => epoch,
            (None, _) => 0,
        };
        if let Some(min_sealed) = missing_sealed {
            from = from.min(min_sealed);
        }
        self.fetch_keys(conversation_id, from).await?;
        if let Some(min_sealed) = missing_sealed
            && self.store.ck(conversation_id, min_sealed)?.is_none()
        {
            self.with(|state| state.locked_keys.insert((conversation_id, min_sealed)));
        }
        let newest = self
            .with(|state| state.epochs.get(&conversation_id).copied())
            .ok_or(ChatError::Crypto)?;
        let ck = self
            .store
            .ck(conversation_id, newest)?
            .ok_or(ChatError::Crypto)?;
        Ok((newest, ck))
    }

    fn reopen(&self, conversation_id: ConvId, epoch: u32) -> ChatResult<()> {
        let sealed = self.store.sealed_messages(conversation_id, epoch)?;
        if sealed.is_empty() {
            return Ok(());
        }
        let Some(ck) = self.store.ck(conversation_id, epoch)? else {
            return Ok(());
        };
        let opened: Vec<_> = sealed
            .into_iter()
            .map(|message| rows::opened(message, &ck, self.cipher.as_ref()))
            .collect();
        self.store.put_messages(&opened)?;
        self.refresh_preview(conversation_id)?;
        let messages = self.rendered(conversation_id, &opened)?;
        if !messages.is_empty() {
            self.events.emit(CoreEvent::Messages(MessagesEvent {
                conversation_id,
                origin: MessagesOrigin::History,
                messages,
            }));
        }
        Ok(())
    }
}
