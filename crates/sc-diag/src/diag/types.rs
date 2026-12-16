use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

pub const CONTRACT_VERSION: u32 = 1;
pub const CONTRACT_PATH: &str = "contract/diag-contract.json";
pub const BUNDLE_KIND: &str = "scd-diagnostics";
pub const BUNDLE_VERSION: u8 = 1;
pub const MAX_BUNDLE_BYTES: usize = 256 * 1024;
pub const MAX_ATTEMPTS: usize = 300;
pub const MAX_ERRORS: usize = 50;
pub const MAX_LOG_LINES: usize = 150;
pub const MAX_EVENTS: usize = 50;
pub const MAX_CONTEXT_KEYS: usize = 10;

pub const MAX_SHORT_CHARS: usize = 64;
pub const MAX_MESSAGE_CHARS: usize = 2000;
pub const MAX_STACK_CHARS: usize = 8000;
pub const MAX_COMPONENT_STACK_CHARS: usize = 4000;
pub const MAX_PATH_CHARS: usize = 1000;
pub const MAX_ERROR_CHARS: usize = 1000;
pub const MAX_LOG_LINE_CHARS: usize = 500;
pub const MAX_NETCHECK_CHARS: usize = 8192;
pub const MAX_CONTEXT_VALUE_CHARS: usize = 300;

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    #[schemars(extend("const" = "scd-diagnostics"), length(max = 32))]
    pub kind: String,
    #[schemars(extend("const" = 1))]
    pub v: u8,
    #[schemars(length(max = 64), extend("format" = "date-time"))]
    pub at: String,
    pub app: App,
    pub session: Session,
    pub trigger: Trigger,
    #[schemars(length(max = 300))]
    pub attempts: Vec<Attempt>,
    #[schemars(length(max = 50))]
    pub errors: Vec<ErrorEntry>,
    #[schemars(length(max = 8192))]
    pub netcheck: Option<String>,
    #[schemars(length(max = 150), inner(length(max = 500)))]
    pub log_tail: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventsBody {
    pub app: App,
    #[schemars(length(min = 1, max = 50))]
    pub events: Vec<ErrorEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct App {
    #[schemars(length(max = 64))]
    pub version: String,
    #[schemars(length(max = 64))]
    pub os: String,
    #[schemars(length(max = 64))]
    pub os_version: String,
    #[schemars(length(max = 64))]
    pub arch: String,
    #[schemars(length(max = 64))]
    pub install: String,
    #[schemars(length(max = 64))]
    pub locale: String,
    #[schemars(pattern("^[0-9a-f]{12}$"))]
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub uptime_s: u64,
    pub logged_in: bool,
    pub premium: bool,
    #[schemars(length(max = 64))]
    pub quality: String,
    #[schemars(schema_with = "route_schema")]
    pub route: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    Manual,
    Render,
    Netcheck,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub kind: TriggerKind,
    pub error: Option<u32>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Api,
    Stream,
    Storage,
    Pay,
    Images,
    Other,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    #[schemars(length(max = 64), extend("format" = "date-time"))]
    pub at: String,
    #[schemars(pattern("^[0-9a-f]{32}$"))]
    pub trace: String,
    #[schemars(pattern("^[0-9a-f]{16}$"))]
    pub span: String,
    pub debug: bool,
    pub service: Service,
    #[schemars(extend("enum" = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]))]
    pub method: String,
    #[schemars(length(max = 1000))]
    pub path: String,
    #[schemars(pattern("^(direct|relay|pro|r[0-9]+|p[0-9]+)$"))]
    pub hop: String,
    pub status: u16,
    pub ms: u64,
    #[schemars(length(max = 1000))]
    pub error: Option<String>,
    pub bytes: u64,
}

impl Service {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Stream => "stream",
            Self::Storage => "storage",
            Self::Pay => "pay",
            Self::Images => "images",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Render,
    Unhandled,
    Rejection,
    Panic,
    Playback,
    Request,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Render => "render",
            Self::Unhandled => "unhandled",
            Self::Rejection => "rejection",
            Self::Panic => "panic",
            Self::Playback => "playback",
            Self::Request => "request",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ErrorEntry {
    #[schemars(length(max = 64), extend("format" = "date-time"))]
    pub at: String,
    pub kind: ErrorKind,
    #[schemars(length(max = 2000))]
    pub message: String,
    #[schemars(length(max = 8000))]
    pub stack: Option<String>,
    #[schemars(length(max = 4000))]
    pub component_stack: Option<String>,
    #[schemars(pattern("^[0-9a-f]{32}$"))]
    pub trace: Option<String>,
    #[schemars(pattern("^[0-9a-f]{16}$"))]
    pub fingerprint: String,
    pub count: u32,
    #[schemars(schema_with = "context_schema")]
    pub context: BTreeMap<String, String>,
}

fn route_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "object",
        "maxProperties": 4,
        "propertyNames": { "maxLength": 64 },
        "additionalProperties": { "type": "string", "maxLength": 64 }
    })
}

fn context_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "object",
        "maxProperties": 10,
        "propertyNames": { "maxLength": 64 },
        "additionalProperties": { "type": "string", "maxLength": 300 }
    })
}
