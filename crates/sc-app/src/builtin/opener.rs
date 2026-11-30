use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::App;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct OpenUrl {
    pub url: String,
}

pub async fn open_url(app: App, args: OpenUrl) -> Result<(), RpcError> {
    let scheme = args
        .url
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    if !matches!(scheme.as_deref(), Some("http" | "https")) {
        return Err(RpcError::new(
            "bad_url",
            format!("only http and https urls open: {}", args.url),
        ));
    }
    Ok(app.ports().opener.open_url(&args.url)?)
}
