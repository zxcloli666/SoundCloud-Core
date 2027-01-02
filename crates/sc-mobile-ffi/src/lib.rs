#[cfg(feature = "cenc")]
mod cenc;
mod diag;
mod dsp;
mod error;
#[cfg(feature = "stream")]
mod hls_manifest;
mod logging;
mod pcm_abi;
#[cfg(feature = "sound")]
mod sound;
#[cfg(feature = "sound")]
mod sound_types;
#[cfg(feature = "stream")]
mod stream;
#[cfg(feature = "vpn")]
mod vpn;

#[cfg(feature = "cenc")]
pub use cenc::{MobileCencSession, decrypt_hls_aes128};
pub use dsp::MobileDsp;
pub use error::MobileError;
#[cfg(feature = "stream")]
pub use hls_manifest::parse_hls_manifest_json;
pub use logging::{MobileLogLevel, MobileLogSink, init_mobile_logging, set_mobile_log_level};
pub use pcm_abi::{sc_dsp_is_bypassed, sc_dsp_process_interleaved_f32};
#[cfg(feature = "sound")]
pub use sound::MobileSound;
#[cfg(feature = "sound")]
pub use sound_types::{MobileEqPointerResult, MobileSoundSnapshot};
#[cfg(feature = "stream")]
pub use stream::{MobileDiskCache, MobileFetchResponse, MobileSegmentFetcher};
#[cfg(feature = "vpn")]
pub use vpn::{
    MobileVpnAccountSnapshot, MobileVpnBridge, MobileVpnConfig, MobileVpnKeyProvider,
    MobileVpnStatus, MobileVpnStorage,
};

uniffi::setup_scaffolding!();

#[uniffi::export]
pub fn mobile_ffi_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[uniffi::export]
pub fn mobile_ffi_features() -> Vec<String> {
    let mut out = Vec::new();
    if cfg!(feature = "dsp-eq") {
        out.push("dsp-eq".into());
    }
    if cfg!(feature = "dsp-fx") {
        out.push("dsp-fx".into());
    }
    if cfg!(feature = "dsp-limiter") {
        out.push("dsp-limiter".into());
    }
    if cfg!(feature = "dsp-pitch") {
        out.push("dsp-pitch".into());
    }
    if cfg!(feature = "dsp-resample") {
        out.push("dsp-resample".into());
    }
    if cfg!(feature = "dsp-analyser") {
        out.push("dsp-analyser".into());
    }
    if cfg!(feature = "sound") {
        out.push("sound".into());
    }
    if cfg!(feature = "diag") {
        out.push("diag".into());
    }
    if cfg!(feature = "cenc") {
        out.push("cenc".into());
    }
    if cfg!(feature = "stream") {
        out.push("stream".into());
    }
    if cfg!(feature = "vpn") {
        out.push("vpn".into());
    }
    out
}
