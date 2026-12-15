use std::collections::HashMap;

use super::local::Local;
use super::{SyncEngine, devices, transient};
use crate::api::wire::DeviceView;
use crate::contracts::{
    ChatError, ChatResult, ConvId, CoreEvent, Device, DeviceAddedEvent, HistoryGate, Millis,
};

pub const LOCAL_MAX: usize = 100_000;
const UNLOCK_RETRY_MS: Millis = 60_000;

fn retryable(error: &ChatError) -> bool {
    transient(error) || matches!(error, ChatError::ReadLimited | ChatError::RequestLimit)
}

impl<L: Local> SyncEngine<L> {
    pub(super) fn history_locked(&self) -> bool {
        self.with(|state| state.status.history.locked)
    }

    pub async fn devices(&self) -> ChatResult<Vec<Device>> {
        let views = self.api.devices().await?;
        self.devices_seen(&views).await?;
        Ok(devices::to_devices(&views, self.now()))
    }

    pub(super) async fn devices_seen(&self, views: &[DeviceView]) -> ChatResult<()> {
        let now = self.now();
        if let Some(me) = devices::current(views) {
            self.set_gate(devices::gate(me, now), me.created_at).await?;
        }
        self.with(|state| state.devices_retry = false);
        let waiting: Vec<_> = devices::awaiting_alert(views, now)
            .into_iter()
            .map(|view| view.id)
            .collect();
        let fresh: Vec<Device> = devices::to_devices(views, now)
            .into_iter()
            .filter(|device| waiting.contains(&device.id))
            .filter(|device| self.with(|state| state.alerted.insert(device.id)))
            .collect();
        for device in fresh {
            self.events
                .emit(CoreEvent::DeviceAdded(DeviceAddedEvent { device }));
        }
        Ok(())
    }

    pub(super) async fn tick_gate(&self) -> ChatResult<()> {
        let now = self.now();
        let (need_devices, run_unlock, created) = self.with(|state| {
            let ready = state.unlock_retry_at.is_none_or(|at| now >= at);
            let need_devices = state.devices_retry && state.status.online && ready;
            let gate = &state.status.history;
            let due = gate.locked && gate.unlocks_at.is_some_and(|at| now >= at) && ready;
            let retry = state.unlock_retry_at.is_some_and(|at| now >= at);
            (
                need_devices,
                due || retry,
                state.device_created_at.unwrap_or_default(),
            )
        });
        if need_devices {
            return match self.devices().await {
                Ok(_) => Ok(()),
                Err(error) if retryable(&error) => {
                    self.schedule_unlock_retry();
                    Err(error)
                }
                Err(error) => Err(error),
            };
        }
        if !run_unlock {
            return Ok(());
        }
        self.set_gate(HistoryGate::default(), created).await
    }

    async fn set_gate(&self, gate: HistoryGate, created_at: Millis) -> ChatResult<()> {
        let locked = gate.locked;
        let opened = self.with(|state| {
            state.device_created_at = Some(created_at);
            if locked {
                state.unlock_retry_at = None;
            }
            state.status.history.locked && !locked
        });
        if locked {
            self.update_status(|status| status.history = gate);
            return Ok(());
        }
        let sealed = self.store.sealed_conversations()?;
        let locked_convs = self.store.locked_conversations()?;
        if opened || !sealed.is_empty() || !locked_convs.is_empty() {
            self.unlock_history(sealed, locked_convs).await?;
        }
        self.with(|state| state.unlock_retry_at = None);
        self.update_status(|status| status.history = gate);
        Ok(())
    }

    pub(super) fn clear_history_locked(&self, conversation_id: ConvId) -> ChatResult<()> {
        if let Some(mut summary) = self.store.conversation(conversation_id)?
            && summary.history_locked
        {
            summary.history_locked = false;
            self.save(std::slice::from_ref(&summary))?;
            self.emit_summaries(vec![summary]);
        }
        Ok(())
    }

    fn schedule_unlock_retry(&self) {
        let at = self.now().saturating_add(UNLOCK_RETRY_MS);
        self.with(|state| state.unlock_retry_at = Some(at));
    }

    async fn unlock_history(
        &self,
        sealed: Vec<(ConvId, u32)>,
        locked: Vec<ConvId>,
    ) -> ChatResult<()> {
        self.with(|state| state.locked_keys.clear());
        let mut targets: HashMap<ConvId, (Option<u32>, bool)> = HashMap::new();
        for (id, min_epoch) in sealed {
            targets.insert(id, (Some(min_epoch), false));
        }
        for id in locked {
            targets
                .entry(id)
                .and_modify(|entry| entry.1 = true)
                .or_insert((None, true));
        }
        let local = self.store.known(LOCAL_MAX)?;
        let mut ordered = Vec::with_capacity(targets.len());
        for (id, _) in local {
            if let Some(target) = targets.remove(&id) {
                ordered.push((id, target));
            }
        }
        ordered.extend(targets);
        for (id, (min_sealed, was_locked)) in ordered {
            let missing = match min_sealed {
                Some(_) => self.reopen_local_or_missing(id)?,
                None => None,
            };
            let fetch_from = if was_locked { Some(0) } else { missing };
            let fetched = match fetch_from {
                Some(from) => self.fetch_keys(id, from).await.map(|_| ()),
                None => Ok(()),
            };
            match fetched {
                Ok(()) => {
                    if was_locked {
                        self.clear_history_locked(id)?;
                    }
                }
                Err(error) if retryable(&error) => {
                    self.schedule_unlock_retry();
                    return Err(error);
                }
                Err(_) => {}
            }
        }
        Ok(())
    }
}
