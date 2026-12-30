use super::*;
use crate::thread::Thread;

#[test]
fn typing_without_a_programmatic_revision_survives_a_late_send() {
    let mut compose = Compose::default();
    compose.replace("sent".into(), vec![]);
    let sent = Submission::capture(1, &compose, None);
    compose.mode = ComposeMode::Reply;
    compose.text = "next".into();
    compose.turn += 1;
    sent.posted(&mut compose, None, None);
    assert_eq!(compose.text, "next");
    assert_eq!(compose.mode, ComposeMode::New);
    let next = Submission::capture(1, &compose, None);
    next.posted(&mut compose, None, None);
    assert!(compose.text.is_empty());
    assert!(compose.dirty_draft());
}

#[test]
fn only_a_confirmed_current_draft_can_be_discarded() {
    let mut compose = Compose::default();
    compose.replace("first".into(), vec![]);
    let pending = compose.text.clone();
    assert!(compose.dirty_draft());
    compose.replace("second".into(), vec![]);
    compose.saved.0 = pending;
    assert!(compose.dirty_draft());
    compose.saved.0.clone_from(&compose.text);
    assert!(!compose.dirty_draft());
}

#[test]
fn edit_keeps_the_unsaved_draft_including_mentions() {
    let mut compose = Compose::default();
    compose.replace(
        "@friend".into(),
        vec![super::super::MentionPick {
            name: "friend".into(),
            user_id: "one".into(),
        }],
    );
    compose.saved.0 = compose.text.clone();
    compose.stash = Some((compose.text.clone(), compose.picks.clone()));
    compose.mode = ComposeMode::Edit;
    compose.replace("edit".into(), vec![]);
    assert_eq!(compose.draft().0, "@friend");
    assert!(compose.dirty_draft());
    compose.saved = compose.stash.clone().unwrap();
    assert!(!compose.dirty_draft());
}

#[test]
fn delayed_send_clears_only_the_original_unchanged_composer() {
    let mut first = Thread::new(1);
    first.compose.replace("sent".into(), Vec::new());
    let sending = Submission::capture(first.opened, &first.compose, None);
    first.opened += 1;
    sending.posted(&mut first.compose, None, None);
    assert!(first.compose.text.is_empty());
    assert!(first.compose.pending_clear);

    let mut another = Thread::new(3);
    another.compose.replace("sent".into(), Vec::new());
    sending.posted(&mut another.compose, None, None);
    assert_eq!(another.compose.text, "sent");
    let later = Submission::capture(another.opened, &another.compose, None);
    another.opened += 1;
    another.compose.replace("next".into(), Vec::new());
    later.posted(&mut another.compose, None, None);
    assert_eq!(another.compose.text, "next");
}

#[test]
fn old_account_cannot_finish_a_post_or_unstage_an_album() {
    let mut compose = Compose::default();
    let album = Some(uuid::Uuid::new_v4());
    compose.replace("sent".into(), Vec::new());
    compose.album = album;
    compose.attached.push(uuid::Uuid::new_v4());
    let sending = Submission::capture(1, &compose, Some("first".into()));
    assert!(!sending.posted(&mut compose, Some("second"), album));
    assert_eq!(compose.text, "sent");
    assert_eq!(compose.album, album);
    assert_eq!(compose.attached.len(), 1);
    assert!(sending.posted(&mut compose, Some("first"), album));
    assert!(compose.text.is_empty());
    assert!(compose.attached.is_empty());
    assert!(compose.album.is_none());
}

#[test]
fn pending_post_locks_the_target_but_keeps_new_text() -> Result<(), sc_rpc::RpcError> {
    let mut compose = Compose::default();
    compose.replace("sent".into(), Vec::new());
    let post = compose.try_post()?;
    let sending = Submission::capture(1, &compose, None);
    assert!(compose.try_post().is_err());
    compose.replace("next".into(), Vec::new());
    assert!(sending.posted(&mut compose, None, None));
    drop(post);
    assert!(compose.try_post().is_ok());
    assert_eq!(compose.text, "next");
    Ok(())
}
