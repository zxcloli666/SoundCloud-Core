use sc_app::{App, Builder};
use sc_rpc::RpcError;
use serde::Deserialize;
use ts_rs::TS;

use crate::icon::AppIcon;
use crate::types::AppIconState;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct AppIconSet {
    pub id: String,
}

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("app_icon.set", set)
        .method("app_icon.pick", pick)
        .method("app_icon.reset", reset);
}

async fn set(app: App, args: AppIconSet) -> Result<AppIconState, RpcError> {
    let icon = app.state::<AppIcon>();
    icon.set(&args.id).await.map_err(|e| icon.rpc_error(e))
}

async fn pick(app: App, _: ()) -> Result<Option<AppIconState>, RpcError> {
    let icon = app.state::<AppIcon>();
    icon.pick().await.map_err(|e| icon.rpc_error(e))
}

async fn reset(app: App, _: ()) -> Result<AppIconState, RpcError> {
    let icon = app.state::<AppIcon>();
    icon.reset().await.map_err(|e| icon.rpc_error(e))
}
