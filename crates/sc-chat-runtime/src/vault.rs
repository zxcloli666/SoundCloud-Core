use sc_chat::{ChatResult, KeyStore};
use tokio::sync::Notify;

use crate::ResetPlan;

pub trait Vault: KeyStore {
    fn denied(&self) -> bool;

    fn allow(&self);

    fn refusals(&self) -> &Notify;

    fn may_fall_back(&self) -> bool;

    fn fall_back(&self) -> ChatResult<()>;

    fn sweep(&self) -> ChatResult<()>;

    fn wipe(&self) -> ChatResult<()>;

    fn reset(&self, plan: ResetPlan) -> ChatResult<()>;

    fn reset_lately(&self) -> bool;
}
