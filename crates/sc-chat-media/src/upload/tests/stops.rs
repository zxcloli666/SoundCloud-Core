use std::sync::atomic::Ordering;

use sc_chat::sc_chat_wire::proto::envelope::Body;
use sc_chat::{ConversationKind, UploadState};
use uuid::Uuid;

use super::albums::sources;
use super::rig::{Path, Rig, envelope};
use crate::upload::UploadChange;
use crate::upload::deletes::DELETE_CHUNK;

#[tokio::test(flavor = "multi_thread")]
async fn a_halt_mid_put_aborts_it_queues_the_server_row_and_starts_nothing_new() {
    let mut rig = Rig::new(ConversationKind::Group);
    let (slow, hits, _held) = rig.hanging(200);
    rig.route(vec![Path::Relay(slow)]);
    let views = rig
        .uploads
        .attach(rig.conversation, None, sources(vec![rig.image(81)]))
        .await
        .unwrap();
    let id = views[0].id;
    rig.run();
    rig.until("the put to start", |_| hits.load(Ordering::SeqCst) == 1)
        .await;
    rig.uploads.halt().await;
    let reserved = rig.world.reservation(id).unwrap();
    assert_eq!(rig.queued_deletes("100"), vec![reserved.image]);
    rig.uploads.wake_all();
    rig.settled().await;
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert_eq!(rig.world.with(|state| state.reserves.len()), 1);
    assert_ne!(rig.uploads()[0].state, UploadState::Uploaded);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_an_image_while_its_commit_is_in_flight_frees_it_and_sends_the_text() {
    let mut rig = Rig::new(ConversationKind::Group);
    rig.relays();
    let held = rig.world.hold("/commit");
    let views = rig
        .uploads
        .attach(rig.conversation, None, sources(vec![rig.image(82)]))
        .await
        .unwrap();
    let (album, id) = (views[0].album, views[0].id);
    rig.uploads
        .send_album(rig.post("just the words"), album)
        .await
        .unwrap();
    rig.run();
    rig.until("the commit to hang", |rig| {
        rig.world.with(|state| state.held == 1)
    })
    .await;
    rig.uploads.cancel(id).await.unwrap();
    held.open();
    assert!(rig.uploads().is_empty() && rig.upload_files().is_empty());
    let reserved = rig.world.reservation(id).unwrap();
    rig.until("the server row to be freed", |rig| {
        rig.world
            .with(|state| state.deleted.contains(&reserved.image))
    })
    .await;
    rig.settled().await;
    assert!(rig.uploads().is_empty());
    let due = rig.due();
    assert_eq!(due.len(), 1);
    let sent = envelope(&due[0]);
    assert!(sent.attachments.is_empty());
    assert!(matches!(sent.body, Some(Body::Text(ref text)) if text.text == "just the words"));
    assert!(rig.no_errors());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_delete_that_fails_offline_is_kept_on_disk_and_sent_again() {
    let mut rig = Rig::new(ConversationKind::Group);
    rig.relays();
    let views = rig
        .uploads
        .attach(rig.conversation, None, sources(vec![rig.image(83)]))
        .await
        .unwrap();
    let id = views[0].id;
    rig.run();
    rig.until("the image to land", |rig| {
        rig.uploads()
            .first()
            .is_some_and(|upload| upload.state == UploadState::Uploaded)
    })
    .await;
    rig.stop();
    rig.world.with(|state| state.offline_deletes = 1);
    rig.uploads.cancel_album(views[0].album).await.unwrap();
    let reserved = rig.world.reservation(id).unwrap();
    assert!(rig.world.with(|state| state.deleted.is_empty()));
    assert_eq!(rig.queued_deletes("100"), vec![reserved.image]);
    rig.run();
    rig.until("the delete to go again", |rig| {
        rig.world
            .with(|state| state.deleted.contains(&reserved.image))
    })
    .await;
    rig.until("the list to clear", |rig| {
        rig.queued_deletes("100").is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wipe_tells_the_app_every_upload_it_drops_and_clears_the_files() {
    let rig = Rig::new(ConversationKind::Group);
    let views = rig
        .uploads
        .attach(
            rig.conversation,
            None,
            sources(vec![rig.image(85), rig.image(86)]),
        )
        .await
        .unwrap();
    let mut changes = rig.uploads.states().subscribe();
    let mut attached: Vec<_> = views.iter().map(|view| view.id).collect();
    attached.sort();
    let listed: Vec<_> = rig
        .uploads
        .states()
        .list()
        .iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(listed, attached);
    rig.uploads.wipe().await;
    let mut removed = Vec::new();
    while removed.len() < 2 {
        if let UploadChange::Removed { id } = changes.recv().await.unwrap() {
            removed.push(id);
        }
    }
    removed.sort();
    assert_eq!(removed, attached);
    assert!(rig.uploads.states().list().is_empty());
    assert!(rig.upload_files().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_opened_store_tells_the_app_the_uploads_it_still_holds() {
    let rig = Rig::new(ConversationKind::Group);
    assert!(rig.uploads.states().list().is_empty());
    let views = rig
        .uploads
        .attach(rig.conversation, None, sources(vec![rig.image(87)]))
        .await
        .unwrap();
    let mut rig = rig.restart();
    assert!(rig.uploads.states().list().is_empty());
    rig.run();
    rig.until("the open to list the upload", |rig| {
        rig.uploads.states().list().len() == 1
    })
    .await;
    let listed = rig.uploads.states().list();
    assert_eq!(listed[0].id, views[0].id);
    assert_eq!(listed[0].preview_key, views[0].id);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_out_queues_its_deletes_and_only_that_account_sends_them() {
    let mut rig = Rig::new(ConversationKind::Group);
    let (slow, hits, _held) = rig.hanging(200);
    rig.route(vec![Path::Relay(slow)]);
    let views = rig
        .uploads
        .attach(rig.conversation, None, sources(vec![rig.image(84)]))
        .await
        .unwrap();
    let id = views[0].id;
    rig.run();
    rig.until("the put to start", |_| hits.load(Ordering::SeqCst) == 1)
        .await;
    rig.act_as("200");
    rig.uploads.halt().await;
    rig.stop();
    let reserved = rig.world.reservation(id).unwrap();
    rig.store().wipe().unwrap();
    std::fs::remove_dir_all(rig.dir.join("uploads")).unwrap();
    assert!(rig.world.with(|state| state.delete_batches.is_empty()));
    assert_eq!(rig.queued_deletes("100"), vec![reserved.image]);

    rig.sign_in("200");
    rig.run();
    rig.settled().await;
    rig.stop();
    assert!(rig.world.with(|state| state.delete_batches.is_empty()));
    assert_eq!(rig.queued_deletes("100"), vec![reserved.image]);

    rig.sign_in("100");
    rig.run();
    rig.until("the left delete to go", |rig| {
        rig.world
            .with(|state| state.deleted.contains(&reserved.image))
    })
    .await;
    rig.until("the queue to clear", |rig| {
        rig.queued_deletes("100").is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_delete_queue_goes_in_chunks_and_keeps_what_was_not_sent() {
    let mut rig = Rig::new(ConversationKind::Group);
    let media: Vec<Uuid> = (0..1201).map(|_| Uuid::new_v4()).collect();
    rig.queue_deletes("100", &media);
    rig.world
        .with(|state| state.deletes_before_offline = Some(1));
    rig.run();
    rig.until("the link to drop after the first chunk", |rig| {
        rig.world
            .with(|state| state.deletes_before_offline.is_none())
    })
    .await;
    rig.settled().await;
    assert_eq!(rig.world.with(|state| state.deleted.len()), DELETE_CHUNK);
    assert_eq!(rig.queued_deletes("100"), media[DELETE_CHUNK..].to_vec());

    rig.world.with(|state| state.offline_deletes = 0);
    rig.uploads.wake_all();
    rig.until("the queue to clear", |rig| {
        rig.queued_deletes("100").is_empty()
    })
    .await;
    let batches = rig.world.with(|state| state.delete_batches.clone());
    assert!(batches.iter().all(|batch| *batch <= DELETE_CHUNK));
    let mut deleted = rig.world.with(|state| state.deleted.clone());
    deleted.sort();
    let mut expected = media.clone();
    expected.sort();
    assert_eq!(deleted, expected);
}
