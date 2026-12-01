use sc_chat::{ChatResult, Device, DeviceId};

use crate::Runtime;

impl Runtime {
    pub async fn devices(&self) -> ChatResult<Vec<Device>> {
        let devices = self.ready()?.sync.devices().await?;
        if let Some(me) = devices.iter().find(|device| device.current) {
            self.inner
                .status
                .update(|status| status.chat.device_id = Some(me.id));
        }
        Ok(devices)
    }

    pub async fn confirm_device(&self, device_id: DeviceId) -> ChatResult<()> {
        self.inner.api.confirm_device(device_id).await
    }

    pub async fn device_not_me(&self, device_id: DeviceId) -> ChatResult<()> {
        self.inner.api.device_not_me(device_id).await
    }

    pub async fn remove_device(&self, device_id: DeviceId) -> ChatResult<()> {
        let mine = self
            .inner
            .status
            .read(|status| status.chat.device_id == Some(device_id));
        if mine {
            return self.log_out().await;
        }
        self.inner.api.remove_device(device_id).await
    }
}
