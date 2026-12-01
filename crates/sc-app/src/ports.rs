use std::fmt;
use std::path::Path;
use std::sync::Arc;

use sc_rpc::RpcError;

use crate::picker::FilePicker;

#[derive(Clone)]
pub struct Ports {
    pub window: Arc<dyn Window>,
    pub opener: Arc<dyn Opener>,
    pub picker: Arc<dyn FilePicker>,
}

pub trait Window: Send + Sync {
    fn minimize(&self) -> Result<(), PortError>;
    fn toggle_maximize(&self) -> Result<(), PortError>;
    fn close(&self) -> Result<(), PortError>;
    fn start_drag(&self) -> Result<(), PortError>;
    fn set_fullscreen(&self, fullscreen: bool) -> Result<(), PortError>;
    fn is_fullscreen(&self) -> Result<bool, PortError>;
}

pub trait Opener: Send + Sync {
    fn open_url(&self, url: &str) -> Result<(), PortError>;
    fn reveal_path(&self, path: &Path) -> Result<(), PortError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError {
    pub message: String,
}

impl PortError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PortError {}

impl From<PortError> for RpcError {
    fn from(error: PortError) -> Self {
        RpcError::new("port", error.message)
    }
}
