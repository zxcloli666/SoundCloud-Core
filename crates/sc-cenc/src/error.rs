use std::fmt;

use thiserror::Error;

pub type Result<T> = std::result::Result<T, CencError>;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CencError {
    #[error("invalid ISO-BMFF box: {0}")]
    InvalidBox(&'static str),
    #[error("missing required box: {0}")]
    MissingBox(&'static str),
    #[error("unsupported protection scheme: {}", FourCc(*.0))]
    UnsupportedScheme([u8; 4]),
    #[error("invalid encryption info: {0}")]
    InvalidEncryptionInfo(&'static str),
    #[error("segment data truncated")]
    SegmentTruncated,
    #[error("invalid AES-128-CBC input length: {0}")]
    InvalidInputLen(usize),
    #[error("invalid PKCS#7 padding")]
    InvalidPadding,
}

struct FourCc([u8; 4]);

impl fmt::Display for FourCc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            if byte.is_ascii_graphic() {
                write!(f, "{}", byte as char)?;
            } else {
                write!(f, "\\x{byte:02x}")?;
            }
        }
        Ok(())
    }
}
