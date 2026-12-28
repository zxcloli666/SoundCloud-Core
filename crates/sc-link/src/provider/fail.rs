use super::view::ProviderAuthView;
use super::view::ProviderPhase;
use crate::fail::Fail;
use crate::login::{LoginError, LoginErrorKind};

pub(super) fn apply_fail(view: &mut ProviderAuthView, fail: Fail) {
    view.phase = ProviderPhase::Failed;
    let error = match fail {
        Fail::Keychain(reason) => {
            view.keychain = Some(reason);
            view.error = Some("Keychain is not available".to_owned());
            return;
        }
        Fail::Limited(retry) => LoginError {
            retry_after_s: retry,
            ..LoginError::of(LoginErrorKind::Limited)
        },
        Fail::Unreachable | Fail::Disabled => LoginError::of(LoginErrorKind::Unreachable),
        Fail::Rejected { message, .. } => LoginError {
            message: Some(message).filter(|text| !text.is_empty()),
            ..LoginError::of(LoginErrorKind::Failed)
        },
    };
    view.error = Some(
        error
            .message
            .clone()
            .unwrap_or_else(|| "Sign-in failed".to_owned()),
    );
    view.login_error = Some(error);
}

pub(super) fn fail_kind(
    view: &mut ProviderAuthView,
    kind: LoginErrorKind,
    message: Option<String>,
) {
    view.phase = ProviderPhase::Failed;
    view.error = Some(
        message
            .clone()
            .unwrap_or_else(|| "Sign-in failed".to_owned()),
    );
    view.login_error = Some(LoginError {
        message,
        ..LoginError::of(kind)
    });
}
