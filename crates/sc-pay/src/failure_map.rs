use crate::error::{
    ClientError, PayCardFailure, PayOrderFailure, PayRedeemFailure, PayRefFailure, PaySbpFailure,
    PaySharedFailure, PayTrialRefusal,
};

pub fn order_failure_of_reason(reason: Option<&str>) -> PayOrderFailure {
    match reason {
        Some("declined") => PayOrderFailure::Declined,
        Some("relink") => PayOrderFailure::Relink,
        Some("aborted") => PayOrderFailure::Aborted,
        Some("expired") => PayOrderFailure::Expired,
        Some("confirm_closed") => PayOrderFailure::ConfirmClosed,
        _ => PayOrderFailure::Generic,
    }
}

pub fn order_failure_of_client(error: &ClientError) -> PayOrderFailure {
    match error {
        ClientError::Shape => PayOrderFailure::Shape,
        ClientError::Network(_) => PayOrderFailure::Network,
        ClientError::Decode => PayOrderFailure::Generic,
        ClientError::Status { code, .. } => match code.as_deref() {
            Some("bind_needed") => PayOrderFailure::BindNeeded,
            Some("relink") => PayOrderFailure::Relink,
            Some("charge_in_progress") => PayOrderFailure::ChargeInProgress,
            Some("method_unavailable") => PayOrderFailure::MethodUnavailable,
            Some("member_of_plan") => PayOrderFailure::MemberOfPlan,
            Some("too_many_members") => PayOrderFailure::TooManyMembers,
            Some("offer_needs_bind") => PayOrderFailure::OfferNeedsBind,
            Some("offer_used") => PayOrderFailure::OfferUsed,
            Some("offer_device_used") => PayOrderFailure::OfferDeviceUsed,
            Some("offer_card_used") => PayOrderFailure::OfferCardUsed,
            Some("already_owned") => PayOrderFailure::AlreadyOwned,
            Some("out_of_stock") => PayOrderFailure::OutOfStock,
            Some(
                "sku_unavailable"
                | "sku_case_only"
                | "case_unavailable"
                | "case_pool_exhausted"
                | "custom_tag_disabled",
            ) => PayOrderFailure::ItemUnavailable,
            _ => PayOrderFailure::Generic,
        },
    }
}

pub fn card_failure_of_reason(reason: &str) -> PayCardFailure {
    match reason {
        "closed" | "aborted" => PayCardFailure::Closed,
        "capture_timeout" => PayCardFailure::Expired,
        "card_in_use" => PayCardFailure::InUse,
        "bad_page" => PayCardFailure::Page,
        "operation_rejected" | "suspected_fraud" => PayCardFailure::Rejected,
        _ => PayCardFailure::Declined,
    }
}

pub fn card_token_failure(error: &ClientError) -> PayCardFailure {
    match error {
        ClientError::Status {
            status: 409,
            code: Some(code),
        } if code == "card_token_taken" => PayCardFailure::InUse,
        _ => PayCardFailure::Network,
    }
}

pub fn card_start_failure(error: &ClientError) -> PayCardFailure {
    match error {
        ClientError::Status {
            status: 400,
            code: Some(code),
        } if code == "flow_unsupported" => PayCardFailure::Unavailable,
        ClientError::Status { status: 429, code } => {
            if code.as_deref() == Some("too_many_attempts") {
                PayCardFailure::Limit
            } else {
                PayCardFailure::Busy
            }
        }
        ClientError::Status {
            status: 501 | 503, ..
        } => PayCardFailure::Unavailable,
        _ => PayCardFailure::Network,
    }
}

pub fn sbp_start_failure(error: &ClientError) -> PaySbpFailure {
    match error {
        ClientError::Status {
            status: 400,
            code: Some(code),
        } if code == "flow_unsupported" => PaySbpFailure::Unavailable,
        ClientError::Status { status: 429, .. } => PaySbpFailure::Limit,
        ClientError::Status {
            status: 501 | 503, ..
        } => PaySbpFailure::Unavailable,
        _ => PaySbpFailure::Network,
    }
}

pub fn sbp_failure_of_reason(reason: Option<&str>) -> PaySbpFailure {
    match reason {
        Some("already_exists") => PaySbpFailure::Exists,
        Some("no_qr" | "channel") => PaySbpFailure::Qr,
        Some("ambiguous") => PaySbpFailure::Ambiguous,
        _ => PaySbpFailure::Other,
    }
}

pub fn trial_refusal_of_code(code: Option<&str>) -> Option<PayTrialRefusal> {
    match code? {
        "used" | "trial_used" => Some(PayTrialRefusal::Used),
        "has_star" | "trial_has_star" => Some(PayTrialRefusal::HasStar),
        "device_used" | "trial_device_used" => Some(PayTrialRefusal::DeviceUsed),
        "card_used" | "trial_card_used" => Some(PayTrialRefusal::CardUsed),
        "no_methods" => Some(PayTrialRefusal::NoMethods),
        _ => None,
    }
}

pub fn redeem_failure_of_client(error: &ClientError) -> PayRedeemFailure {
    match error.status() {
        Some(409) => PayRedeemFailure::Used,
        Some(404) => PayRedeemFailure::Unknown,
        Some(403) => PayRedeemFailure::Revoked,
        Some(400) => PayRedeemFailure::Expired,
        _ => PayRedeemFailure::Generic,
    }
}

pub fn shared_failure_of_client(error: &ClientError) -> PaySharedFailure {
    match error.code() {
        Some("invite_invalid") => PaySharedFailure::InviteInvalid,
        Some("plan_full") => PaySharedFailure::PlanFull,
        Some("plan_expired") => PaySharedFailure::PlanExpired,
        Some("own_plan") => PaySharedFailure::OwnPlan,
        Some("owner_of_plan") => PaySharedFailure::OwnerOfPlan,
        Some("already_member") => PaySharedFailure::AlreadyMember,
        Some("in_other_plan") => PaySharedFailure::InOtherPlan,
        Some("member_of_plan") => PaySharedFailure::MemberOfPlan,
        Some("too_many_members") => PaySharedFailure::TooManyMembers,
        Some("removal_limit") => PaySharedFailure::RemovalLimit,
        Some("not_a_member") => PaySharedFailure::NotAMember,
        _ => PaySharedFailure::Generic,
    }
}

pub fn ref_failure_of_client(error: &ClientError) -> PayRefFailure {
    match error.code() {
        Some("ref_unknown") => PayRefFailure::Unknown,
        Some("ref_own") => PayRefFailure::Own,
        Some("ref_not_first") => PayRefFailure::NotFirst,
        _ => PayRefFailure::Failed,
    }
}
