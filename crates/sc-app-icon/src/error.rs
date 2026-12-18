use std::fmt;

use sc_app::PickError;
use sc_i18n::{Lang, text};
use sc_rpc::RpcError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppIconError {
    Empty,
    TooLarge,
    UnsupportedFormat,
    InvalidImage(String),
    Io(String),
    Apply(String),
    CustomUnavailable,
    UnknownPreset,
    Pick(PickError),
}

impl AppIconError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::TooLarge => "too_large",
            Self::UnsupportedFormat => "unsupported_format",
            Self::InvalidImage(_) => "invalid_image",
            Self::Io(_) => "io",
            Self::Apply(_) => "apply_failed",
            Self::CustomUnavailable => "custom_unavailable",
            Self::UnknownPreset => "unknown_preset",
            Self::Pick(PickError::Busy) => PickError::BUSY,
            Self::Pick(PickError::Unavailable(_)) => PickError::UNAVAILABLE,
        }
    }

    pub fn into_rpc(self, lang: Lang) -> RpcError {
        let key = match &self {
            Self::Empty => "app_icon.err_empty",
            Self::TooLarge => "app_icon.err_too_large",
            Self::UnsupportedFormat => "app_icon.err_unsupported",
            Self::InvalidImage(_) => "app_icon.err_invalid",
            Self::Io(_) => "app_icon.err_io",
            Self::Apply(_) => "app_icon.err_apply",
            Self::CustomUnavailable => "app_icon.err_custom_unavailable",
            Self::UnknownPreset => "app_icon.err_unknown",
            Self::Pick(error) => return RpcError::from(error.clone()),
        };
        RpcError::new(self.code(), text(lang, key))
    }
}

impl fmt::Display for AppIconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("picture is empty"),
            Self::TooLarge => f.write_str("picture exceeds maximum allowed size"),
            Self::UnsupportedFormat => f.write_str("unsupported picture format"),
            Self::InvalidImage(message) => write!(f, "invalid picture: {message}"),
            Self::Io(message) => write!(f, "app icon io error: {message}"),
            Self::Apply(message) => write!(f, "app icon apply error: {message}"),
            Self::CustomUnavailable => f.write_str("custom pictures are not allowed here"),
            Self::UnknownPreset => f.write_str("unknown preset icon"),
            Self::Pick(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for AppIconError {}
