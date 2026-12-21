use crate::error::{
    PayCardFailure, PayCodeError, PayOrderFailure, PayRedeemFailure, PayRefFailure, PaySbpFailure,
    PaySharedFailure, PayTrialRefusal,
};
use crate::link_views::PayNotice;
use crate::types::PayMethodId;
use crate::views::PayConfirmState;

impl PayOrderFailure {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Declined => "pay.order_reason_declined",
            Self::Relink => "pay.order_reason_relink",
            Self::Aborted => "pay.order_reason_aborted",
            Self::Expired => "pay.order_reason_expired",
            Self::ConfirmClosed => "pay.order_reason_confirm_closed",
            Self::BindNeeded => "pay.shared_error_bind_needed",
            Self::ChargeInProgress => "pay.shared_error_charge_in_progress",
            Self::MethodUnavailable => "pay.shared_error_method_unavailable",
            Self::MemberOfPlan => "pay.shared_error_member_of_plan",
            Self::TooManyMembers => "pay.shared_error_too_many_members",
            Self::OfferNeedsBind => "pay.shared_error_offer_needs_bind",
            Self::OfferUsed => "pay.shared_error_offer_used",
            Self::OfferDeviceUsed => "pay.shared_error_offer_device_used",
            Self::OfferCardUsed => "pay.shared_error_offer_card_used",
            Self::AlreadyOwned | Self::OutOfStock | Self::ItemUnavailable => "pay.checkout_error",
            Self::Shape => "pay.order_reason_shape",
            Self::Network => "pay.order_reason_network",
            Self::Generic => "pay.checkout_error",
        }
    }
}

impl PayCardFailure {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Busy => "pay.card_fail_busy",
            Self::Limit => "pay.card_fail_limit",
            Self::Unavailable => "pay.card_fail_unavailable",
            Self::Bundle => "pay.card_fail_bundle",
            Self::Declined => "pay.card_fail_declined",
            Self::Rejected => "pay.card_fail_rejected",
            Self::Closed => "pay.card_fail_closed",
            Self::Expired => "pay.card_fail_expired",
            Self::InUse => "pay.card_fail_in_use",
            Self::Page => "pay.card_fail_page",
            Self::Timeout => "pay.card_fail_timeout",
            Self::Network => "pay.card_fail_network",
        }
    }
}

impl PaySbpFailure {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Exists => "pay.bind_sbp_fail_exists",
            Self::Qr => "pay.bind_sbp_fail_qr",
            Self::Ambiguous => "pay.bind_sbp_fail_ambiguous",
            Self::Other => "pay.bind_sbp_fail_other",
            Self::Limit => "pay.bind_sbp_fail_limit",
            Self::Unavailable => "pay.bind_sbp_fail_unavailable",
            Self::Network => "pay.bind_sbp_fail_network",
        }
    }
}

impl PayTrialRefusal {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Used => "pay.trial_refused_used",
            Self::HasStar => "pay.trial_refused_has_star",
            Self::DeviceUsed => "pay.trial_refused_device_used",
            Self::CardUsed => "pay.trial_refused_card_used",
            Self::NoMethods => "pay.trial_refused_no_methods",
            Self::Failed => "pay.trial_refused_failed",
        }
    }
}

impl PayRedeemFailure {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Used => "pay.redeem_err_used",
            Self::Unknown => "pay.redeem_err_unknown",
            Self::Revoked => "pay.redeem_err_revoked",
            Self::Expired => "pay.redeem_err_expired",
            Self::Generic => "pay.redeem_err_generic",
        }
    }
}

impl PaySharedFailure {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::InviteInvalid => "pay.shared_error_invite_invalid",
            Self::PlanFull => "pay.shared_error_plan_full",
            Self::PlanExpired => "pay.shared_error_plan_expired",
            Self::OwnPlan => "pay.shared_error_own_plan",
            Self::OwnerOfPlan => "pay.shared_error_owner_of_plan",
            Self::AlreadyMember => "pay.shared_error_already_member",
            Self::InOtherPlan => "pay.shared_error_in_other_plan",
            Self::MemberOfPlan => "pay.shared_error_member_of_plan",
            Self::TooManyMembers => "pay.shared_error_too_many_members",
            Self::RemovalLimit => "pay.shared_error_removal_limit",
            Self::NotAMember => "pay.shared_error_not_a_member",
            Self::Generic => "pay.shared_error_generic",
        }
    }
}

impl PayRefFailure {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Unknown => "pay.ref_unknown",
            Self::Own => "pay.ref_own",
            Self::NotFirst => "pay.ref_not_first",
            Self::Failed => "pay.ref_failed",
        }
    }
}

impl PayCodeError {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Redeem(err) => err.text_key(),
            Self::Shared(err) => err.text_key(),
        }
    }
}

impl PayConfirmState {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Opening => "pay.confirm_opening",
            Self::Open => "pay.confirm_open",
            Self::Closed => "pay.confirm_closed",
            Self::Failed => "pay.confirm_failed",
        }
    }
}

impl PayMethodId {
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Sbp => "pay.method_sbp_title",
            Self::CardRu => "pay.method_card_ru_title",
            Self::CardIntl => "pay.method_card_intl_title",
            Self::Crypto => "pay.method_crypto_title",
            Self::CryptoTg => "pay.method_crypto_tg_title",
            Self::Stars => "pay.method_tg_stars_title",
        }
    }
}

impl PayNotice {
    pub const fn text_key(&self) -> &'static str {
        match self {
            Self::BindRemovedCard => "pay.bind_removed_card",
            Self::BindRemovedSbp => "pay.bind_sbp_removed",
            Self::BindRemoveFailed => "pay.bind_remove_error",
            Self::SubscriptionCanceled => "pay.manage_canceled",
            Self::SubscriptionCancelFailed => "pay.manage_cancel_error",
            Self::TrialCanceled => "pay.trial_canceled",
            Self::TrialCancelFailed => "pay.trial_cancel_error",
            Self::SeatRemoved => "pay.shared_seat_removed",
            Self::InviteRegenerated => "pay.shared_invite_regenerated",
            Self::LeftShared => "pay.shared_member_left",
            Self::SharedFailed { error } => error.text_key(),
            Self::CheckoutFailed { error } => error.text_key(),
        }
    }
}

#[cfg(test)]
mod tests {
    use sc_i18n::{Lang, text};

    use super::*;

    #[test]
    fn every_key_exists_in_all_seven_languages() {
        let keys: Vec<&'static str> = [
            PayOrderFailure::Declined.text_key(),
            PayOrderFailure::Relink.text_key(),
            PayOrderFailure::Aborted.text_key(),
            PayOrderFailure::Expired.text_key(),
            PayOrderFailure::ConfirmClosed.text_key(),
            PayOrderFailure::BindNeeded.text_key(),
            PayOrderFailure::ChargeInProgress.text_key(),
            PayOrderFailure::MethodUnavailable.text_key(),
            PayOrderFailure::MemberOfPlan.text_key(),
            PayOrderFailure::TooManyMembers.text_key(),
            PayOrderFailure::OfferNeedsBind.text_key(),
            PayOrderFailure::OfferUsed.text_key(),
            PayOrderFailure::OfferDeviceUsed.text_key(),
            PayOrderFailure::OfferCardUsed.text_key(),
            PayOrderFailure::Shape.text_key(),
            PayOrderFailure::Network.text_key(),
            PayOrderFailure::Generic.text_key(),
            PayCardFailure::Busy.text_key(),
            PayCardFailure::Limit.text_key(),
            PayCardFailure::Unavailable.text_key(),
            PayCardFailure::Bundle.text_key(),
            PayCardFailure::Declined.text_key(),
            PayCardFailure::Rejected.text_key(),
            PayCardFailure::Closed.text_key(),
            PayCardFailure::Expired.text_key(),
            PayCardFailure::InUse.text_key(),
            PayCardFailure::Page.text_key(),
            PayCardFailure::Timeout.text_key(),
            PayCardFailure::Network.text_key(),
            PaySbpFailure::Exists.text_key(),
            PaySbpFailure::Qr.text_key(),
            PaySbpFailure::Ambiguous.text_key(),
            PaySbpFailure::Other.text_key(),
            PaySbpFailure::Limit.text_key(),
            PaySbpFailure::Unavailable.text_key(),
            PaySbpFailure::Network.text_key(),
            PayTrialRefusal::Used.text_key(),
            PayTrialRefusal::HasStar.text_key(),
            PayTrialRefusal::DeviceUsed.text_key(),
            PayTrialRefusal::CardUsed.text_key(),
            PayTrialRefusal::NoMethods.text_key(),
            PayTrialRefusal::Failed.text_key(),
            PayRedeemFailure::Used.text_key(),
            PayRedeemFailure::Unknown.text_key(),
            PayRedeemFailure::Revoked.text_key(),
            PayRedeemFailure::Expired.text_key(),
            PayRedeemFailure::Generic.text_key(),
            PaySharedFailure::InviteInvalid.text_key(),
            PaySharedFailure::PlanFull.text_key(),
            PaySharedFailure::PlanExpired.text_key(),
            PaySharedFailure::OwnPlan.text_key(),
            PaySharedFailure::OwnerOfPlan.text_key(),
            PaySharedFailure::AlreadyMember.text_key(),
            PaySharedFailure::InOtherPlan.text_key(),
            PaySharedFailure::MemberOfPlan.text_key(),
            PaySharedFailure::TooManyMembers.text_key(),
            PaySharedFailure::RemovalLimit.text_key(),
            PaySharedFailure::NotAMember.text_key(),
            PaySharedFailure::Generic.text_key(),
            PayRefFailure::Unknown.text_key(),
            PayRefFailure::Own.text_key(),
            PayRefFailure::NotFirst.text_key(),
            PayRefFailure::Failed.text_key(),
            PayConfirmState::Opening.text_key(),
            PayConfirmState::Open.text_key(),
            PayConfirmState::Closed.text_key(),
            PayConfirmState::Failed.text_key(),
            PayMethodId::Sbp.title_key(),
            PayMethodId::CardRu.title_key(),
            PayMethodId::CardIntl.title_key(),
            PayMethodId::Crypto.title_key(),
            PayMethodId::CryptoTg.title_key(),
            PayMethodId::Stars.title_key(),
            PayNotice::BindRemovedCard.text_key(),
            PayNotice::BindRemovedSbp.text_key(),
            PayNotice::BindRemoveFailed.text_key(),
            PayNotice::SubscriptionCanceled.text_key(),
            PayNotice::SubscriptionCancelFailed.text_key(),
            PayNotice::TrialCanceled.text_key(),
            PayNotice::TrialCancelFailed.text_key(),
            PayNotice::SeatRemoved.text_key(),
            PayNotice::InviteRegenerated.text_key(),
            PayNotice::LeftShared.text_key(),
        ]
        .to_vec();

        for lang in Lang::ALL {
            for key in &keys {
                let value = text(lang, key);
                assert_ne!(value, *key, "missing {key} in {lang}");
            }
        }
    }
}
