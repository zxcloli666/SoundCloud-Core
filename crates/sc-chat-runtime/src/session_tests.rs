use sc_chat::ChatPhase;
use tokio::sync::watch;

use super::{AuthMove, Session, auth_move};

fn session(dir: &std::path::Path) -> (Session, watch::Sender<Option<String>>) {
    let (token, receiver) = watch::channel(Some("session".to_owned()));
    (Session::stored_in(dir, receiver), token)
}

#[test]
fn a_wipe_between_a_log_out_and_the_same_login_still_changes_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _token) = session(dir.path());
    let before = session.seen();
    session.log_out();
    session.wiped();
    session.log_in();
    assert!(session.seen() != before);
}

#[test]
fn the_snapshot_follows_the_token_watch() {
    let dir = tempfile::tempdir().unwrap();
    let (session, token) = session(dir.path());
    let before = session.seen();
    assert_eq!(before.token.as_deref(), Some("session"));
    token.send_replace(None);
    assert!(session.seen() != before);
    assert_eq!(session.seen().token, None);
}

#[test]
fn the_first_token_counts_as_seen() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _token) = session(dir.path());
    assert_eq!(session.moved(Some("session")), (true, false));
    assert_eq!(session.moved(Some("other")), (true, true));
    assert_eq!(session.moved(None), (true, true));
    assert_eq!(session.moved(None), (false, false));
}

#[test]
fn a_chat_sign_out_survives_a_restart_until_the_next_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("chat");
    let (session, _token) = session(&nested);
    assert!(!session.logged_out());
    session.log_out();
    assert!(session.logged_out());
    assert!(self::session(&nested).0.logged_out());
    session.log_in();
    assert!(!session.logged_out());
    assert!(!self::session(&nested).0.logged_out());
    session.log_in();
}

#[test]
fn a_sign_out_is_kept_for_the_session_it_was_made_under() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _token) = session(dir.path());
    session.log_out();
    let restored = self::session(dir.path()).0;
    assert!(restored.kept_out(Some("session")));
    assert!(!restored.kept_out(Some("other")));
    assert!(!restored.kept_out(None));
    restored.log_in();
    assert!(!restored.kept_out(Some("session")));
}

#[test]
fn signing_out_of_soundcloud_drops_the_chat_device() {
    for phase in [ChatPhase::Ready, ChatPhase::Off, ChatPhase::Starting] {
        assert_eq!(auth_move(true, false, true, phase), AuthMove::DropDevice);
    }
    assert_eq!(
        auth_move(false, false, false, ChatPhase::SignedOut),
        AuthMove::Stay
    );
}

#[test]
fn a_new_session_follows_and_a_relogin_from_a_stuck_phase_restarts() {
    assert_eq!(
        auth_move(false, true, true, ChatPhase::SignedOut),
        AuthMove::Follow
    );
    assert_eq!(
        auth_move(true, true, true, ChatPhase::Ready),
        AuthMove::Follow
    );
    for stuck in [
        ChatPhase::Unbound,
        ChatPhase::BoundOther,
        ChatPhase::Revoked,
    ] {
        assert_eq!(auth_move(true, true, false, stuck), AuthMove::Restart);
        assert_eq!(auth_move(false, true, true, stuck), AuthMove::Restart);
    }
    assert_eq!(
        auth_move(true, true, false, ChatPhase::Ready),
        AuthMove::Stay
    );
    assert_eq!(auth_move(true, true, false, ChatPhase::Off), AuthMove::Stay);
}
