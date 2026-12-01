use sc_chat::ChatError;
use sc_rpc::RpcError;

pub(crate) fn rpc_error(error: ChatError) -> RpcError {
    let code = serde_json::to_value(&error)
        .ok()
        .and_then(|value| value.get("code")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "chat".to_owned());
    RpcError::new(code, error.to_string())
}
