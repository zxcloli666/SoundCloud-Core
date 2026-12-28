use sc_chat::{ConvId, ConversationPatch, DeleteScope, ListFilter, Mute};
use sc_chat_runtime::ResetPlan;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::nav::ChatNav;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatResetArg {
    pub plan: ResetPlan,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatLoginBeginArg {
    #[serde(default)]
    pub provider: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatShowArg {
    pub nav: ChatNav,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatFilterArg {
    pub filter: ListFilter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatConvArg {
    pub conv: ConvId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatUpdateArg {
    pub conv: ConvId,
    pub patch: ConversationPatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatRemoveArg {
    pub conv: ConvId,
    pub scope: DeleteScope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ChatMuteArg {
    pub conv: ConvId,
    pub until: Mute,
}
