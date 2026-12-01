use sc_chat::api::wire::ConfigView;
use sc_chat::{Access, ChatConfig, ChatLimits, MediaConfig};

use crate::Inner;

impl Inner {
    pub(crate) fn adopt_config(&self, view: ConfigView) -> ChatConfig {
        let config = config_of(view);
        self.api.channel().use_ock(config.ock_current);
        self.api.channel().note_server_now(config.server_now);
        self.status.update(|status| {
            status.chat.send_paused = config.send_paused;
            status.config = Some(config.clone());
        });
        config
    }

    pub(crate) fn config(&self) -> Option<ChatConfig> {
        self.status.read(|status| status.config.clone())
    }
}

pub fn config_of(view: ConfigView) -> ChatConfig {
    ChatConfig {
        enabled: view.enabled,
        access: if view.access == "all" {
            Access::All
        } else {
            Access::Beta
        },
        send_paused: view.send_paused,
        hold_max_ms: view.hold_max_ms,
        server_now: view.server_now,
        incarnation: view.incarnation,
        ock_current: view.ock_current,
        limits: ChatLimits {
            text_max: view.limits.text_max,
            embeds_max: view.limits.embeds_max,
            group_members_max: view.limits.group_members_max,
            devices_max: view.limits.devices_max,
            envelope_max: view.limits.envelope_max,
            disappearing_ttls: view.limits.disappearing_ttls,
        },
        media: MediaConfig::from(&view.media),
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
