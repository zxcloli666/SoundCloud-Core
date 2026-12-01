use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

impl RpcError {
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const BAD_ARGS: &str = "bad_args";
    pub const INTERNAL: &str = "internal";
    pub const TOO_LARGE: &str = "too_large";

    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn unknown_method(name: &str) -> Self {
        Self::new(Self::UNKNOWN_METHOD, format!("no method {name}"))
    }

    pub fn bad_args(error: serde_json::Error) -> Self {
        Self::new(Self::BAD_ARGS, error.to_string())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(Self::INTERNAL, message)
    }

    pub fn too_large(limit: usize) -> Self {
        Self::new(Self::TOO_LARGE, format!("the body is over {limit} bytes"))
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}
