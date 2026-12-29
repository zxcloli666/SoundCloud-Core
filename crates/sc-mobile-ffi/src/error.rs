#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MobileError {
    #[error("invalid argument: {reason}")]
    InvalidArg { reason: String },
    #[error("premium required")]
    PremiumRequired,
    #[error("feature disabled: {feature}")]
    FeatureDisabled { feature: String },
    #[error("io error: {reason}")]
    Io { reason: String },
    #[error("crypto error: {reason}")]
    Crypto { reason: String },
    #[error("stream error: {reason}")]
    Stream { reason: String },
    #[error("internal error: {reason}")]
    Internal { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for MobileError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Internal {
            reason: error.reason,
        }
    }
}
