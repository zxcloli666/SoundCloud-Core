use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::App;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SetFullscreen {
    pub fullscreen: bool,
}

pub async fn minimize(app: App, _: ()) -> Result<(), RpcError> {
    Ok(app.ports().window.minimize()?)
}

pub async fn toggle_maximize(app: App, _: ()) -> Result<(), RpcError> {
    Ok(app.ports().window.toggle_maximize()?)
}

pub async fn close(app: App, _: ()) -> Result<(), RpcError> {
    Ok(app.ports().window.close()?)
}

pub async fn start_drag(app: App, _: ()) -> Result<(), RpcError> {
    Ok(app.ports().window.start_drag()?)
}

pub async fn set_fullscreen(app: App, args: SetFullscreen) -> Result<(), RpcError> {
    Ok(app.ports().window.set_fullscreen(args.fullscreen)?)
}

pub async fn is_fullscreen(app: App, _: ()) -> Result<bool, RpcError> {
    Ok(app.ports().window.is_fullscreen()?)
}
