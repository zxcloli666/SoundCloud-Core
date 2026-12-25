mod client;
mod flow;
mod pending;
mod rpc;
mod types;

pub(crate) use rpc::register;
pub use rpc::{PayAttachPartnerArgs, PayPartnerChoiceArgs, PayStagePendingRefArgs};
pub(crate) use types::{PENDING_REF_DOC, PendingPartnerStore};
pub use types::{
    PartnerAttachResult, PartnerAttributionView, PartnerBonusView, PendingPartnerRef,
    normalize_partner_slug,
};
