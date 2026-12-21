use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use super::conversation::UserRef;
use super::embed::Embed;
use super::ids::UserId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct RoomPreview {
    pub code: String,
    pub title: Option<String>,
    pub host: UserRef,
    pub track: Option<Embed>,
    pub listeners: u32,
    pub capacity: u32,
    #[serde(alias = "starHost")]
    pub star_host: bool,
    pub cover: Option<RoomCover>,
    pub backdrop: Option<RoomBackdrop>,
    pub alive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RoomCover {
    pub url: String,
    pub accent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum RoomBackdrop {
    Preset {
        id: String,
    },
    Image {
        #[serde(alias = "mediaId")]
        media_id: Uuid,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RoomImages {
    Members,
    Mods,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum RoomModeration {
    Kick { user_id: UserId },
    Ban { user_id: UserId },
    Mute { user_id: UserId, seconds: u32 },
    Moderator { user_id: UserId, on: bool },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct RoomSettingsPatch {
    pub title: Option<String>,
    #[serde(alias = "slowModeS")]
    pub slow_mode_s: Option<u32>,
    #[serde(alias = "chatEnabled")]
    pub chat_enabled: Option<bool>,
    pub links: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cover: Option<Option<RoomCover>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(alias = "roomImages")]
    pub room_images: Option<RoomImages>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub backdrop: Option<Option<RoomBackdrop>>,
}

fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
