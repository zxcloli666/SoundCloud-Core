use sc_app::{App, Builder};
use sc_rpc::RpcError;
use serde_json::Value;

use crate::handle::RecapHandle;
use crate::model::{
    RecapLoadArgs, RecapState, RecapTwinVisibilityArgs, RecapTwinVisibilityResponse,
};

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("recap.status", rpc_status);
    app.method("recap.load", rpc_load);
    app.method("recap.clear", rpc_clear);
    app.method("recap.set_twin_visibility", rpc_set_twin_visibility);
}

async fn rpc_status(app: App, _args: Value) -> Result<RecapState, RpcError> {
    let handle = app.state::<RecapHandle>();
    let _ = handle.refresh_window(&app).await;
    Ok(handle.state())
}

async fn rpc_load(app: App, args: RecapLoadArgs) -> Result<RecapState, RpcError> {
    Ok(app
        .state::<RecapHandle>()
        .load(&app, args.year, args.force)
        .await)
}

async fn rpc_clear(app: App, _args: Value) -> Result<RecapState, RpcError> {
    let handle = app.state::<RecapHandle>();
    handle.clear();
    Ok(handle.state())
}

async fn rpc_set_twin_visibility(
    app: App,
    args: RecapTwinVisibilityArgs,
) -> Result<RecapTwinVisibilityResponse, RpcError> {
    let visible = app
        .state::<RecapHandle>()
        .set_twin_visibility(args.visible)
        .await
        .map_err(|e| RpcError::internal(e.to_string()))?;
    Ok(RecapTwinVisibilityResponse { visible })
}
