pub mod error;

#[cfg(feature = "uri")]
pub mod uri;

#[cfg(feature = "envelope")]
pub mod envelope;

#[cfg(feature = "transport")]
pub mod wire;

#[cfg(feature = "transport")]
pub mod reality;

#[cfg(feature = "transport")]
pub mod tls;

#[cfg(feature = "transport")]
pub mod vision;

#[cfg(feature = "transport")]
pub mod transport;

#[cfg(feature = "transport")]
pub mod stream;

#[cfg(feature = "client")]
pub mod dialer;

#[cfg(feature = "server")]
pub mod listener;

pub use error::VlessError;

#[cfg(feature = "uri")]
pub use uri::{
    Fingerprint, Flow, RealityConfig, Security, TlsConfig, Transport, TransportConfig,
    VlessEndpoint, VlessEndpointMeta, XhttpMode,
};

#[cfg(feature = "envelope")]
pub use envelope::{
    EphemeralKeypair, SigningKeyRing, VerifyKeyRing, VpnBundle, VpnProfileRecord, VpnServerRecord,
    VpnTier, hash_user_id, open_bundle, open_local_cache, parse_signing_keys, parse_verify_keys,
    seal_bundle, seal_local_cache,
};

#[cfg(feature = "transport")]
pub use stream::VlessStream;

#[cfg(feature = "transport")]
pub use wire::{TargetAddr, VlessRequest};

#[cfg(feature = "client")]
pub use dialer::VlessDialer;

#[cfg(feature = "server")]
pub use listener::{
    AuthenticatedPeer, ServerAcceptOutcome, ServerSecurity, ServerTransport, VlessServer,
    VlessServerConfig,
};
