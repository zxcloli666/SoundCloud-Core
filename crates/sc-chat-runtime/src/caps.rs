use sc_chat::api::wire::RegisterDevice;
use sc_chat::caps_with_public_chat;

use crate::Inner;

impl Inner {
    pub(crate) fn registration(&self) -> RegisterDevice {
        RegisterDevice {
            caps: caps_with_public_chat(self.device.caps.clone()),
            ..self.device.clone()
        }
    }

    pub(crate) async fn refresh_caps(&self, registration: &RegisterDevice) {
        let refreshed = self
            .api
            .refresh_device(&registration.app_version, &registration.caps)
            .await;
        if let Err(error) = refreshed {
            tracing::warn!(%error, "chat device refresh failed");
        }
    }
}
