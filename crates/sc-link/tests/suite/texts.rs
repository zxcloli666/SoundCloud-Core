use crate::common;

use sc_i18n::Lang;
use sc_link::{
    ApproveErrorKind, KeychainReason, LoginErrorKind, LoginStage, PhonePhase, QrErrorKind,
};

#[test]
fn every_key_the_views_point_at_exists_in_all_languages() {
    let mut keys: Vec<&str> = vec![];
    keys.extend([
        LoginStage::Token.text_key(),
        LoginStage::Extract.text_key(),
        LoginStage::Finalizing.text_key(),
    ]);
    for kind in [
        LoginErrorKind::Failed,
        LoginErrorKind::Expired,
        LoginErrorKind::Unreachable,
        LoginErrorKind::Limited,
    ] {
        let (title, desc) = kind.text_keys();
        keys.extend([title, desc]);
    }
    for kind in [
        QrErrorKind::Failed,
        QrErrorKind::SignInRequired,
        QrErrorKind::Unreachable,
        QrErrorKind::Limited,
    ] {
        keys.push(kind.text_key());
    }
    for kind in [
        ApproveErrorKind::Invalid,
        ApproveErrorKind::Expired,
        ApproveErrorKind::Reauth,
        ApproveErrorKind::SignInRequired,
        ApproveErrorKind::Limited,
        ApproveErrorKind::Unreachable,
        ApproveErrorKind::Failed,
    ] {
        keys.push(kind.text_key());
    }
    for phase in [
        PhonePhase::Starting,
        PhonePhase::Waiting,
        PhonePhase::Received,
        PhonePhase::Completed,
        PhonePhase::Mismatch,
        PhonePhase::Failed,
        PhonePhase::Expired,
    ] {
        keys.push(phase.text_key());
    }
    keys.extend([
        KeychainReason::Denied.text_key(),
        KeychainReason::Unavailable.text_key(),
    ]);
    for lang in Lang::ALL {
        for key in &keys {
            assert_ne!(&sc_i18n::text(lang, key), key, "{key} in {lang:?}");
        }
    }
}

#[tokio::test]
async fn the_types_export_without_name_clashes() {
    let rig = common::rig().await;
    let typescript = rig.app.typescript();
    for name in [
        "LoginView",
        "QrView",
        "ApproveView",
        "PhoneView",
        "MobileView",
        "LinkIntent",
        "QrMatrix",
        "PhoneDone",
    ] {
        assert!(typescript.contains(name), "{name} is missing");
    }
    for key in [
        "login.state",
        "link.qr",
        "link.approve",
        "link.phone",
        "link.mobile",
    ] {
        assert!(
            typescript.contains(&format!("\"{key}\"")),
            "{key} is missing"
        );
    }
    for method in [
        "login.start",
        "link.qr_start",
        "link.incoming",
        "link.phone_paste",
    ] {
        assert!(
            typescript.contains(&format!("\"{method}\"")),
            "{method} is missing"
        );
    }
}
