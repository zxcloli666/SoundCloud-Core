mod client;
mod platform;
mod session;
mod types;

#[cfg(test)]
mod tests;

pub use client::RecognizeClient;
pub use platform::{RecognizeListener, RecognizeNetError, RecognizeTransport};
pub use session::RecognizeSession;
pub use types::{
    RecognizeClientConfig, RecognizeClientEvent, RecognizeClientMatch, RecognizeClientPhase,
    RecognizeClientState, RecognizeFfiError, RecognizeLevel, RecognizeProbe, RecognizeProbeRequest,
    RecognizeTransportResponse,
};

uniffi::setup_scaffolding!();

#[uniffi::export]
pub fn recognize_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
