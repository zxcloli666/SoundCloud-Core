use std::collections::BTreeMap;

use sc_app::{App, Builder};
use sc_diag::diag::{ErrorKind, TriggerKind};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::errors::{ErrorInput, is_noise};
use crate::handle::DiagHandle;

pub const INFO_KEY: &str = "diag.info";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DiagInfo {
    pub log_dir: String,
    pub log_file: String,
    pub last_saved_file: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum DiagLogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl DiagLogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DiagLogArgs {
    pub level: DiagLogLevel,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum DiagErrorKind {
    Render,
    Unhandled,
    Rejection,
    Panic,
    Playback,
    Request,
}

impl From<DiagErrorKind> for ErrorKind {
    fn from(kind: DiagErrorKind) -> Self {
        match kind {
            DiagErrorKind::Render => Self::Render,
            DiagErrorKind::Unhandled => Self::Unhandled,
            DiagErrorKind::Rejection => Self::Rejection,
            DiagErrorKind::Panic => Self::Panic,
            DiagErrorKind::Playback => Self::Playback,
            DiagErrorKind::Request => Self::Request,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DiagErrorArgs {
    pub kind: DiagErrorKind,
    pub message: String,
    #[serde(default)]
    pub stack: Option<String>,
    #[serde(default)]
    pub component_stack: Option<String>,
    #[serde(default)]
    pub trace: Option<String>,
    #[serde(default)]
    pub context: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum DiagTrigger {
    Manual,
    Render,
    Netcheck,
}

impl From<DiagTrigger> for TriggerKind {
    fn from(trigger: DiagTrigger) -> Self {
        match trigger {
            DiagTrigger::Manual => Self::Manual,
            DiagTrigger::Render => Self::Render,
            DiagTrigger::Netcheck => Self::Netcheck,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DiagSendArgs {
    pub trigger: DiagTrigger,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind", rename_all = "snake_case")]
pub enum DiagReportResult {
    Code { code: String },
    File { file: String },
}

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("diag.log", log)
        .method("diag.report_error", report_error)
        .method("diag.send_report", send_report);
}

async fn log(app: App, args: DiagLogArgs) -> Result<(), RpcError> {
    app.state::<DiagHandle>()
        .log_rpc(args.level, &args.message)
        .map_err(|message| RpcError::new("diag_log", message))
}

async fn report_error(app: App, args: DiagErrorArgs) -> Result<(), RpcError> {
    if is_noise(&args.message) {
        return Ok(());
    }
    app.state::<DiagHandle>().report_error(ErrorInput {
        kind: args.kind.into(),
        message: args.message,
        stack: args.stack,
        component_stack: args.component_stack,
        trace: args.trace,
        context: args.context,
    });
    Ok(())
}

async fn send_report(app: App, args: DiagSendArgs) -> Result<DiagReportResult, RpcError> {
    app.state::<DiagHandle>()
        .send_report(args.trigger.into())
        .await
        .map_err(|message| RpcError::new("diag_report", message))
}
