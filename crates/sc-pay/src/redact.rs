use std::fmt;

use crate::link_views::{PayRedeemView, PaySbpLinkView};
use crate::shared_types::{PayGift, PaySharedOwner};
use crate::types::PayAltLink;
use crate::views::{PayOrderActionView, PayOrderSummary};

impl fmt::Debug for PayAltLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PayAltLink")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PayOrderActionView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Qr { .. } => f.write_str("Qr(..)"),
            Self::Open { alt, .. } => f
                .debug_struct("Open")
                .field("alt", &alt.len())
                .finish_non_exhaustive(),
            Self::Wait { charging } => f.debug_struct("Wait").field("charging", charging).finish(),
            Self::Confirm { state } => f.debug_struct("Confirm").field("state", state).finish(),
        }
    }
}

impl fmt::Debug for PayOrderSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PayOrderSummary")
            .field("order_id", &self.order_id)
            .field("status", &self.status)
            .field("method", &self.method)
            .field("plan_id", &self.plan_id)
            .field("gift", &self.gift)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PayRedeemView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PayRedeemView")
            .field("kind", &self.kind)
            .field("valid", &self.valid)
            .field("submitting", &self.submitting)
            .field("error", &self.error)
            .field("last_redeemed", &self.last_redeemed)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PaySbpLinkView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PaySbpLinkView")
            .field("phase", &self.phase)
            .field("method", &self.method)
            .field("trial", &self.trial)
            .field("for_checkout", &self.for_checkout)
            .field("failure", &self.failure)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PaySharedOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PaySharedOwner")
            .field("tier", &self.tier)
            .field("seats", &self.seats)
            .field("members", &self.members.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PayGift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PayGift")
            .field("order_id", &self.order_id)
            .field("plan_id", &self.plan_id)
            .field("redeemed", &self.redeemed)
            .finish_non_exhaustive()
    }
}
