use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ids::{ConvId, Millis};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MediaConfig {
    pub uploads: bool,
    pub star: bool,
    pub quota: u64,
    pub used: u64,
    pub limits: MediaLimits,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MediaLimits {
    #[serde(alias = "imageMaxBytes")]
    pub image_max_bytes: u32,
    #[serde(alias = "thumbMaxBytes")]
    pub thumb_max_bytes: u32,
    #[serde(alias = "avatarMaxBytes")]
    pub avatar_max_bytes: u32,
    #[serde(alias = "albumMax")]
    pub album_max: u32,
    #[serde(alias = "roomAlbumMax")]
    pub room_album_max: u32,
    #[serde(alias = "restoreWindowS")]
    pub restore_window_s: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MineOrder {
    #[default]
    New,
    Old,
    Big,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MineQuery {
    #[serde(default)]
    pub order: MineOrder,
    #[serde(default)]
    #[serde(alias = "conversationId")]
    pub conversation_id: Option<ConvId>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Avatar,
    Backdrop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MessageAttachment {
    #[serde(alias = "mediaId")]
    pub media_id: Uuid,
    pub kind: AttachmentKind,
    pub size: u64,
    pub w: u32,
    pub h: u32,
    pub thumbhash: Vec<u8>,
    #[serde(default)]
    pub motion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum AvatarChange {
    Set {
        #[serde(alias = "uploadId")]
        upload_id: Uuid,
    },
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum BackdropChange {
    Set {
        #[serde(alias = "uploadId")]
        upload_id: Uuid,
    },
    Reuse {
        source: ConvId,
        #[serde(alias = "mediaId")]
        media_id: Uuid,
    },
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UploadState {
    Queued,
    Reserved,
    Uploading,
    Uploaded,
    Committed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UploadObject {
    Image,
    Thumb,
    Motion,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MediaUploadView {
    pub id: Uuid,
    pub album: Uuid,
    pub position: u32,
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    pub kind: MediaKind,
    pub state: UploadState,
    pub object: UploadObject,
    #[serde(alias = "partsSent")]
    pub parts_sent: u32,
    #[serde(alias = "imageBytes")]
    pub image_bytes: u64,
    #[serde(alias = "thumbBytes")]
    pub thumb_bytes: u64,
    #[serde(default)]
    #[serde(alias = "motionBytes")]
    pub motion_bytes: u64,
    pub attempts: u32,
    #[serde(alias = "updatedAt")]
    pub updated_at: Millis,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MediaUploadsEvent {
    pub uploads: Vec<MediaUploadView>,
    pub removed: Vec<Uuid>,
}
