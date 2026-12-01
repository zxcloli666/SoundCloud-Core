use crate::fail::KeychainReason;
use crate::login::{LoginErrorKind, LoginStage};
use crate::phone::PhonePhase;
use crate::qr::{ApproveErrorKind, QrErrorKind};

impl LoginStage {
    pub fn text_key(self) -> &'static str {
        match self {
            Self::Token => "link.login_step_token",
            Self::Extract => "link.login_step_profile",
            Self::Finalizing => "link.login_step_session",
        }
    }
}

impl LoginErrorKind {
    pub fn text_keys(self) -> (&'static str, &'static str) {
        match self {
            Self::Unreachable => (
                "link.login_error_server_title",
                "link.login_error_server_desc",
            ),
            Self::Limited => (
                "link.login_error_limited_title",
                "link.login_error_limited_desc",
            ),
            Self::Expired => (
                "link.login_error_expired_title",
                "link.login_error_expired_desc",
            ),
            Self::Failed => (
                "link.login_error_failed_title",
                "link.login_error_failed_desc",
            ),
        }
    }
}

impl QrErrorKind {
    pub fn text_key(self) -> &'static str {
        match self {
            Self::Failed => "link.qr_failed",
            Self::SignInRequired => "link.qr_sign_in_required",
            Self::Unreachable => "link.login_error_server_desc",
            Self::Limited => "link.login_error_limited_desc",
        }
    }
}

impl ApproveErrorKind {
    pub fn text_key(self) -> &'static str {
        match self {
            Self::Invalid => "link.approve_error_invalid",
            Self::Expired => "link.approve_error_expired",
            Self::Reauth => "link.approve_error_reauth",
            Self::SignInRequired => "link.approve_error_sign_in",
            Self::Limited => "link.approve_error_limited",
            Self::Unreachable => "link.approve_error_unreachable",
            Self::Failed => "link.approve_error_failed",
        }
    }
}

impl PhonePhase {
    pub fn text_key(self) -> &'static str {
        match self {
            Self::Starting => "link.phone_phase_starting",
            Self::Waiting => "link.phone_phase_waiting",
            Self::Received => "link.phone_phase_received",
            Self::Completed => "link.phone_phase_completed",
            Self::Mismatch => "link.phone_phase_mismatch",
            Self::Failed => "link.phone_phase_failed",
            Self::Expired => "link.phone_phase_expired",
        }
    }
}

impl KeychainReason {
    pub fn text_key(self) -> &'static str {
        match self {
            Self::Denied => "link.keychain_denied",
            Self::Unavailable => "link.keychain_unavailable",
        }
    }
}
