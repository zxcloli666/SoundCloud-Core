use async_trait::async_trait;

use crate::types::{RecognizeClientEvent, RecognizeProbeRequest, RecognizeTransportResponse};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum RecognizeNetError {
    #[error("request timed out")]
    Timeout,
    #[error("server unreachable")]
    Unreachable,
    #[error("request cancelled")]
    Cancelled,
    #[error("{reason}")]
    Other { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for RecognizeNetError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Other {
            reason: error.reason,
        }
    }
}

#[uniffi::export(with_foreign)]
#[async_trait]
pub trait RecognizeTransport: Send + Sync {
    async fn send_probe(
        &self,
        request: RecognizeProbeRequest,
    ) -> Result<RecognizeTransportResponse, RecognizeNetError>;
}

#[uniffi::export(with_foreign)]
pub trait RecognizeListener: Send + Sync {
    fn on_event(&self, event: RecognizeClientEvent);
}
