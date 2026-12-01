use sc_chat_runtime::ResetPlan;
use sc_rpc::RpcError;

use crate::chat::Chat;
use crate::error::rpc_error;

impl Chat {
    pub(crate) async fn reset_keys(&self, plan: ResetPlan) -> Result<(), RpcError> {
        let current = self.0.status.borrow().reset_plan;
        if plan != current {
            return Err(RpcError::new(
                "stale_plan",
                "the key reset plan changed, confirm it again",
            ));
        }
        self.0.runtime.reset_keys().await.map_err(rpc_error)
    }

    pub(crate) async fn logout(&self) -> Result<(), RpcError> {
        self.login_cancel();
        self.0.runtime.log_out().await.map_err(rpc_error)
    }
}
