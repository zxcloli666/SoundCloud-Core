use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use sc_rpc::RpcError;
use serde::Deserialize;
use ts_rs::TS;

pub type Picking<T> = Pin<Box<dyn Future<Output = Result<T, PickError>> + Send>>;

pub trait FilePicker: Send + Sync {
    fn open(&self, spec: OpenSpec) -> Picking<Vec<PathBuf>>;
    fn save(&self, spec: SaveSpec) -> Picking<Option<PathBuf>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    File,
    Files,
    Folder,
    Folders,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSpec {
    pub kind: PickKind,
    pub title: Option<String>,
    pub filter: Option<FileFilter>,
    pub directory: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSpec {
    pub title: Option<String>,
    pub name: String,
    pub filter: Option<FileFilter>,
    pub directory: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilter {
    pub label: Option<String>,
    pub extensions: Vec<String>,
}

impl FileFilter {
    pub fn new(label: Option<String>, extensions: &[&str]) -> Self {
        Self {
            label,
            extensions: extensions.iter().map(|ext| (*ext).to_owned()).collect(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PickText {
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub label: Option<String>,
}

pub struct NoPicker;

impl FilePicker for NoPicker {
    fn open(&self, _spec: OpenSpec) -> Picking<Vec<PathBuf>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn save(&self, _spec: SaveSpec) -> Picking<Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickError {
    Busy,
    Unavailable(String),
}

impl PickError {
    pub const BUSY: &str = "busy";
    pub const UNAVAILABLE: &str = "unavailable";
}

impl fmt::Display for PickError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("another file dialog is already open"),
            Self::Unavailable(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for PickError {}

impl From<PickError> for RpcError {
    fn from(error: PickError) -> Self {
        let code = match &error {
            PickError::Busy => PickError::BUSY,
            PickError::Unavailable(_) => PickError::UNAVAILABLE,
        };
        RpcError::new(code, error.to_string())
    }
}
