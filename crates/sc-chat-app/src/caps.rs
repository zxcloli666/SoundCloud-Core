use sc_chat::{Access, ChatConfig};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::attach::album_cap;
use crate::storage::undo_window;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatCaps {
    pub enabled: bool,
    pub access: Access,
    pub send_paused: bool,
    pub text_max: u32,
    pub embeds_max: u32,
    pub group_members_max: u32,
    pub devices_max: u32,
    pub ttl_choices: Vec<u32>,
    pub media: ChatMediaCaps,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatMediaCaps {
    pub enabled: bool,
    pub star: bool,
    pub quota: u64,
    pub used: u64,
    pub image_max_bytes: u32,
    pub album_max: u32,
    pub room_album_max: u32,
    pub restore_window_s: u32,
}

impl ChatCaps {
    pub(crate) fn of(config: &ChatConfig) -> Self {
        let limits = &config.media.limits;
        Self {
            enabled: config.enabled,
            access: config.access,
            send_paused: config.send_paused,
            text_max: config.limits.text_max,
            embeds_max: config.limits.embeds_max,
            group_members_max: config.limits.group_members_max,
            devices_max: config.limits.devices_max,
            ttl_choices: config.limits.disappearing_ttls.clone(),
            media: ChatMediaCaps {
                enabled: config.media.uploads,
                star: config.media.star,
                quota: config.media.quota,
                used: config.media.used,
                image_max_bytes: limits.image_max_bytes,
                album_max: album_cap(limits.album_max, false),
                room_album_max: album_cap(limits.room_album_max, true),
                restore_window_s: undo_window(limits.restore_window_s),
            },
        }
    }
}
