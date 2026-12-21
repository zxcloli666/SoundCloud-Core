use sc_app::{App, Builder};
use sc_i18n::Lang;
use sc_rpc::RpcError;
use serde::Deserialize;
use serde_json::Value;
use ts_rs::TS;

use crate::NetCheck;
use crate::model::NetReport;

#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ReportTextArgs {
    pub lang: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct AutoCheckArgs {
    pub reason: String,
}

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("netcheck.run", run)
        .method("netcheck.last", last)
        .method("netcheck.report_text", report_text)
        .method("netcheck.auto", auto)
        .method("netcheck.verdict", verdict);
}

async fn run(app: App, _args: ()) -> Result<NetReport, RpcError> {
    app.state::<NetCheck>()
        .run()
        .await
        .map_err(|message| RpcError::new("netcheck", message))
}

async fn last(app: App, _args: ()) -> Result<Option<NetReport>, RpcError> {
    Ok(app.state::<NetCheck>().last())
}

async fn report_text(app: App, args: Option<ReportTextArgs>) -> Result<String, RpcError> {
    let lang = args
        .and_then(|args| args.lang)
        .map(|code| Lang::parse(&code))
        .unwrap_or(Lang::En);
    app.state::<NetCheck>()
        .report_text_in(lang)
        .ok_or_else(|| RpcError::new("no_report", "no network check yet"))
}

async fn auto(app: App, args: AutoCheckArgs) -> Result<(), RpcError> {
    app.state::<NetCheck>().auto(&args.reason);
    Ok(())
}

async fn verdict(app: App, _args: ()) -> Result<Option<Value>, RpcError> {
    Ok(app.state::<NetCheck>().verdict().await)
}
