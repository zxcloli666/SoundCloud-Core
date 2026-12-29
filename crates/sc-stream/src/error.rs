use thiserror::Error;

pub type Result<T> = std::result::Result<T, StreamError>;

#[derive(Debug, Error)]
pub enum StreamError {
    #[error("HTTP {status} for {url}")]
    Http { status: u16, url: String },
    #[error("transport error: {0}")]
    Transport(String),
    #[error("invalid playlist: {0}")]
    Playlist(String),
    #[error("decrypt error: {0}")]
    Crypto(#[from] sc_cenc::CencError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("cache error: {0}")]
    Cache(String),
    #[error("stream cancelled")]
    Cancelled,
}
