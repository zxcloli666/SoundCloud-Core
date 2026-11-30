use std::env::consts::{ARCH, OS};

use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::App;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct AppInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
}

pub async fn info(app: App, _: ()) -> Result<AppInfo, RpcError> {
    Ok(AppInfo {
        version: app.config().version.clone(),
        os: OS.to_owned(),
        arch: ARCH.to_owned(),
    })
}
