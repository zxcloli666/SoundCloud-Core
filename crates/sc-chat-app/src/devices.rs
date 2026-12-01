use std::collections::HashMap;

use sc_chat::{ChatResult, DEVICE_AGE_RULE_MS, Device, DeviceId, DeviceStatus, Millis};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;

const REMIND_EVERY_MS: Millis = 24 * 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatAlertKind {
    Added,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatDeviceAlert {
    pub id: DeviceId,
    pub kind: ChatAlertKind,
    pub at: Millis,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatDevices {
    pub list: Vec<Device>,
    pub alerts: Vec<ChatDeviceAlert>,
}

#[derive(Debug, Default)]
pub(crate) struct Alerts {
    shown: Vec<Device>,
    quiet: HashMap<DeviceId, Millis>,
    turn: u64,
}

fn waiting(device: &Device, now: Millis) -> bool {
    device.status == DeviceStatus::Active
        && !device.history_unlocked
        && !device.current
        && now < device.created_at + DEVICE_AGE_RULE_MS
}

impl Chat {
    pub(crate) async fn load_devices(&self) -> ChatResult<()> {
        let list = self.0.runtime.devices().await?;
        let now = self.0.clock.now_ms();
        {
            let mut state = self.state();
            let alerts = &mut state.alerts;
            alerts.shown = alerts
                .shown
                .iter()
                .filter_map(|shown| list.iter().find(|device| device.id == shown.id))
                .filter(|device| waiting(device, now))
                .cloned()
                .collect();
        }
        let slice = &self.0.slices.devices;
        if slice.read(|current| current.list != list) {
            slice.update(|devices| devices.list = list);
        }
        self.publish_alerts();
        Ok(())
    }

    pub(crate) fn device_added(&self, device: Device) {
        let now = self.0.clock.now_ms();
        let wake = {
            let mut state = self.state();
            let alerts = &mut state.alerts;
            alerts.shown.retain(|shown| shown.id != device.id);
            let quiet = alerts.quiet.get(&device.id).copied().unwrap_or(0);
            if !waiting(&device, now) {
                None
            } else if quiet <= now {
                alerts.shown.push(device);
                None
            } else {
                (quiet < device.created_at + DEVICE_AGE_RULE_MS).then_some((device, quiet))
            }
        };
        if let Some((device, at)) = wake {
            self.wake_alert(device, at);
        }
        self.publish_alerts();
    }

    pub(crate) fn alert_seen(&self, id: DeviceId, later: bool) {
        let now = self.0.clock.now_ms();
        let wake = {
            let mut state = self.state();
            let alerts = &mut state.alerts;
            let Some(at) = alerts.shown.iter().position(|device| device.id == id) else {
                return;
            };
            let device = alerts.shown.remove(at);
            let days = (now - device.created_at) / REMIND_EVERY_MS + 1;
            let next = device.created_at + days * REMIND_EVERY_MS;
            let end = device.created_at + DEVICE_AGE_RULE_MS;
            let until = if later && next < end { next } else { end };
            alerts.quiet.insert(id, until);
            (later && next < end).then_some((device, next))
        };
        if let Some((device, at)) = wake {
            self.wake_alert(device, at);
        }
        self.publish_alerts();
    }

    fn wake_alert(&self, device: Device, at: Millis) {
        let turn = {
            let mut state = self.state();
            state.alerts.turn += 1;
            state.alerts.turn
        };
        let weak = self.weak();
        let clock = self.0.clock.clone();
        let wait = u64::try_from(at - clock.now_ms()).unwrap_or(0);
        self.0.handle.spawn(async move {
            clock.sleep(wait).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            if chat.state().alerts.turn != turn {
                return;
            }
            chat.device_added(device);
        });
    }

    fn publish_alerts(&self) {
        let alerts: Vec<ChatDeviceAlert> = self
            .state()
            .alerts
            .shown
            .iter()
            .map(|device| ChatDeviceAlert {
                id: device.id,
                kind: ChatAlertKind::Added,
                at: device.created_at,
            })
            .collect();
        let slice = &self.0.slices.devices;
        if slice.read(|current| current.alerts != alerts) {
            slice.update(|devices| devices.alerts = alerts);
        }
    }

    pub(crate) async fn device_action(&self, id: DeviceId, action: DeviceAction) -> ChatResult<()> {
        let runtime = &self.0.runtime;
        match action {
            DeviceAction::Confirm => runtime.confirm_device(id).await?,
            DeviceAction::NotMe => runtime.device_not_me(id).await?,
            DeviceAction::Remove => runtime.remove_device(id).await?,
        }
        {
            let mut state = self.state();
            state.alerts.shown.retain(|device| device.id != id);
        }
        self.publish_alerts();
        if action != DeviceAction::Remove || self.0.runtime.core().is_some() {
            let _ = self.load_devices().await;
        }
        Ok(())
    }

    pub(crate) fn forget_devices(&self) {
        self.state().alerts = Alerts::default();
        let slice = &self.0.slices.devices;
        if slice.read(|current| *current != ChatDevices::default()) {
            slice.set(ChatDevices::default());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceAction {
    Confirm,
    NotMe,
    Remove,
}
