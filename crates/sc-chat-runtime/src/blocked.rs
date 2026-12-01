use sc_chat::{ChatSettings, UserRef};

use crate::Inner;
use crate::session::Seen;

impl Inner {
    pub(crate) fn adopt_settings(&self, settings: ChatSettings) {
        self.status.update(|status| {
            status.blocked = settings
                .blocked
                .iter()
                .map(|user| user.id.clone())
                .collect();
            status.settings = Some(settings);
        });
    }

    pub(crate) fn set_blocked(&self, user: UserRef, on: bool) {
        self.status.update(|status| {
            if on {
                status.blocked.insert(user.id.clone());
            } else {
                status.blocked.remove(&user.id);
            }
            let Some(settings) = status.settings.as_mut() else {
                return;
            };
            let known = settings.blocked.iter().any(|known| known.id == user.id);
            if !on {
                settings.blocked.retain(|known| known.id != user.id);
            } else if !known {
                settings.blocked.push(user);
            }
        });
    }

    pub(crate) async fn refresh_settings(&self, seen: &Seen) {
        let view = match self.api.settings().await {
            Ok(view) => view,
            Err(error) => {
                tracing::info!(%error, "chat settings were not read");
                return;
            }
        };
        if self.current(seen).is_err() {
            return;
        }
        self.adopt_settings(ChatSettings::from(&view));
    }
}
