use thiserror::Error;

#[derive(Debug, Error)]
pub enum VlessError {
    #[error("invalid vless uri: {0}")]
    InvalidUri(String),
    #[error("insecure vless option rejected: {0}")]
    InsecureNotAllowed(&'static str),
    #[error("invalid vless wire frame: {0}")]
    InvalidWire(String),
    #[error("envelope error: {0}")]
    Envelope(String),
    #[error("invalid envelope signature")]
    InvalidSignature,
    #[error("unknown signing key id: {0}")]
    UnknownKeyId(String),
    #[error("vpn bundle expired")]
    Expired,
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("reality auth failed: {0}")]
    RealityAuth(String),
    #[error("tls error: {0}")]
    Tls(String),
    #[error("transport error: {0}")]
    Transport(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
