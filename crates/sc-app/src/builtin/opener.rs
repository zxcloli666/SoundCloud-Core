use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::App;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct OpenUrl {
    pub url: String,
}

pub async fn open_url(app: App, args: OpenUrl) -> Result<(), RpcError> {
    if !opens(&args.url) {
        return Err(RpcError::new(
            "bad_url",
            format!("only web and contact links open: {}", args.url),
        ));
    }
    Ok(app.ports().opener.open_url(&args.url)?)
}

fn opens(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => rest.starts_with("//") && rest.len() > 2,
        "mailto" | "tel" => !rest.is_empty(),
        _ => false,
    }
}
