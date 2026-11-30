#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid document name: {0}")]
    InvalidName(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("migration failed from v{from} to v{to}: {message}")]
    Migration { from: u32, to: u32, message: String },
    #[error("document version {found} is newer than supported {supported}")]
    UnsupportedVersion { found: u32, supported: u32 },
}
