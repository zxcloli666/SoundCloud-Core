mod engine;
mod flight;
mod get;
mod known;
mod load;
mod local;
mod object;
mod open;
mod original;
mod refused;
mod signed;
mod state;

use sc_chat::ConvId;
use uuid::Uuid;

pub use self::engine::Downloads;
pub use self::known::{KNOWN_MAX, MediaRef, keyed};
pub use self::state::{DownloadStates, MediaPhase, MediaStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Variant {
    Thumb,
    Image,
    Motion,
    Placeholder,
    UploadThumb,
    UploadImage,
    UploadMotion,
}

impl Variant {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "thumb" => Some(Self::Thumb),
            "image" => Some(Self::Image),
            "motion" => Some(Self::Motion),
            "placeholder" => Some(Self::Placeholder),
            "upload-thumb" => Some(Self::UploadThumb),
            "upload-image" => Some(Self::UploadImage),
            "upload-motion" => Some(Self::UploadMotion),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Thumb,
    Image,
    Motion,
}

impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Self::Thumb => "thumb",
            Self::Image => "image",
            Self::Motion => "motion",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MediaKey {
    pub conversation_id: ConvId,
    pub media_id: Uuid,
    pub variant: Variant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    Image(Picture),
    Deleted,
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    Deleted,
    Lost,
}

#[cfg(test)]
pub(crate) mod tests;
