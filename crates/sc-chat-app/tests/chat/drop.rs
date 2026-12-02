use std::path::PathBuf;
use std::time::Duration;

use sc_app::Change;
use sc_chat::{ConversationKind, ConversationSummary};
use sc_chat_app::{
    ChatDropNotice, ChatDropNoticeKind, ChatSkipReason, DROP_EVENT, DROP_KEY, RoomAttachAccess,
    RoomAttachGate,
};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::support::{
    Rig, Seed, TestVault, WAIT, config, direct, entry_of, id, peer_seed, png, posts, user,
};

async fn next_notice(changes: &mut tokio::sync::broadcast::Receiver<Change>) -> ChatDropNotice {
    let deadline = Instant::now() + WAIT;
    loop {
        match tokio::time::timeout_at(deadline, changes.recv()).await {
            Ok(Ok(Change::Event(event))) if &*event.name == DROP_EVENT => {
                return serde_json::from_value((*event.payload).clone()).unwrap();
            }
            Ok(Ok(_)) => continue,
            other => panic!("timed out waiting for chat.drop_notice: {other:?}"),
        }
    }
}

fn write_files(root: &std::path::Path) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
    let image = root.join("shot.png");
    let image2 = root.join("shot2.PNG");
    let audio = root.join("song.wav");
    let list = root.join("tracks.txt");
    let bin = root.join("bad.bin");
    let noext = root.join("README");
    let bytes = png();
    std::fs::write(&image, &bytes).unwrap();
    std::fs::write(&image2, &bytes).unwrap();
    std::fs::write(&audio, b"RIFF").unwrap();
    std::fs::write(&list, b"artist - track\n").unwrap();
    std::fs::write(&bin, b"binary").unwrap();
    std::fs::write(&noext, b"no extension").unwrap();
    (image, image2, audio, list, bin, noext)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drops_hover_attach_skip_and_respect_caps_and_gates() {
    let rig = Rig::seeded(peer_seed()).await;
    let conv = id(1);
    rig.deliver(2, vec![entry_of(conv, 2, posts(conv, 2..=2))])
        .await;
    rig.open(conv).await;
    let (image, image2, audio, list, bin, noext) = write_files(rig.root());

    rig.chat()
        .drag_enter(&[image.clone(), rig.root().join("notes.pdf")]);
    let hover: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(hover["conv"], json!(conv));
    assert_eq!(hover["images"], 1);
    assert_eq!(hover["other"], 1);
    assert_eq!(hover["look"], "open");
    assert_eq!(hover["left"], 10);

    rig.chat().drag_enter(&[audio.clone(), list.clone()]);
    let non_image: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(non_image["look"], "none");
    assert_eq!(non_image["images"], 0);

    rig.chat().drag_enter(std::slice::from_ref(&image));
    rig.chat().drag_leave();
    let cleared: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(cleared["look"], "none");
    assert_eq!(cleared["images"], 0);

    let mut bus = rig.app.store().bus().subscribe();
    let audio_only = rig.chat().drop_paths(vec![audio.clone()]).await;
    assert!(audio_only.is_none());

    let notice = rig
        .chat()
        .drop_paths(vec![image.clone(), bin.clone(), noext.clone()])
        .await
        .unwrap();
    assert_eq!(notice.kind, ChatDropNoticeKind::Attached);
    assert_eq!(notice.conv, Some(conv));
    assert_eq!(notice.attached.added.len(), 1);
    assert_eq!(notice.attached.skipped.len(), 2);
    assert_eq!(notice.attached.skipped[0].name, "bad.bin");
    assert_eq!(notice.attached.skipped[0].reason, ChatSkipReason::Type);
    assert_eq!(notice.attached.skipped[1].name, "README");
    assert_eq!(notice.attached.skipped[1].reason, ChatSkipReason::Type);
    let emitted = next_notice(&mut bus).await;
    assert_eq!(emitted, notice);

    let compose = rig
        .compose_until(conv, "attachment appears", |c| {
            c["attachments"].as_array().unwrap().len() == 1
        })
        .await;
    assert_eq!(compose["attachments"][0], json!(notice.attached.added[0]));
    let uploads_dir = rig.root().join("chat").join("uploads");
    assert!(std::fs::read_dir(&uploads_dir).unwrap().next().is_some());

    let mixed = rig
        .chat()
        .drop_paths(vec![image2.clone(), audio.clone(), list.clone()])
        .await
        .unwrap();
    assert_eq!(mixed.kind, ChatDropNoticeKind::Attached);
    assert_eq!(mixed.attached.added.len(), 1);
    assert!(mixed.attached.skipped.is_empty());

    let many: Vec<PathBuf> = (0..10).map(|_| image.clone()).collect();
    let capped = rig.chat().drop_paths(many).await.unwrap();
    assert_eq!(capped.attached.added.len(), 8);
    assert_eq!(capped.attached.skipped.len(), 2);
    assert!(
        capped
            .attached
            .skipped
            .iter()
            .all(|s| s.reason == ChatSkipReason::Full)
    );

    rig.chat().drag_enter(std::slice::from_ref(&image));
    let full: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(full["look"], "full");
    assert_eq!(full["left"], 0);

    rig.call("chat.album_cancel", json!({"conv": conv})).await;
    rig.call(
        "chat.show",
        json!({"nav": {"dock": false, "view": "list", "conv": null}}),
    )
    .await;
    let outside = rig.chat().drop_paths(vec![image.clone()]).await.unwrap();
    assert_eq!(outside.kind, ChatDropNoticeKind::OutsideThread);
    assert_eq!(outside.conv, None);
    assert!(outside.attached.added.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drops_enforce_room_cap_room_policy_star_paused_and_no_media() {
    let rig = Rig::build(TestVault::default(), false).await;
    let mut no_star = config(true);
    no_star["media"]["star"] = json!(false);
    rig.server.json("GET", "/chat/config", no_star);
    let peer = user(sc_chat::testkit::PEER, "Peer");
    let room_conv = id(2);
    let room_summary = ConversationSummary {
        kind: ConversationKind::Room,
        room_code: Some("K7M2QX".into()),
        ..direct(2, &peer)
    };
    rig.seed(Seed {
        convs: vec![direct(1, &peer), room_summary],
        users: vec![peer],
        ..Seed::default()
    });
    rig.go().await;
    let conv = id(1);
    rig.open(conv).await;
    let image = rig.root().join("pic.png");
    std::fs::write(&image, png()).unwrap();

    rig.chat().drag_enter(std::slice::from_ref(&image));
    let locked: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(locked["look"], "locked");
    let blocked = rig.chat().drop_paths(vec![image.clone()]).await.unwrap();
    assert_eq!(blocked.kind, ChatDropNoticeKind::GateBlocked);
    assert_eq!(blocked.error, Some(sc_chat::ChatError::MediaStarRequired));

    let rig_paused = Rig::build(TestVault::default(), false).await;
    let mut paused_cfg = config(true);
    paused_cfg["media"]["uploads"] = json!(false);
    rig_paused.server.json("GET", "/chat/config", paused_cfg);
    rig_paused.seed(peer_seed());
    rig_paused.go().await;
    rig_paused.open(conv).await;
    let p_img = rig_paused.root().join("p.png");
    std::fs::write(&p_img, png()).unwrap();
    rig_paused.chat().drag_enter(std::slice::from_ref(&p_img));
    assert_eq!(
        rig_paused.slice::<Value>(DROP_KEY).unwrap()["look"],
        "closed"
    );
    let paused_notice = rig_paused.chat().drop_paths(vec![p_img]).await.unwrap();
    assert_eq!(paused_notice.kind, ChatDropNoticeKind::GateBlocked);
    assert_eq!(
        paused_notice.error,
        Some(sc_chat::ChatError::MediaUploadsPaused)
    );

    let rig_room = Rig::seeded(Seed {
        convs: vec![ConversationSummary {
            kind: ConversationKind::Room,
            room_code: Some("K7M2QX".into()),
            ..direct(2, &user(sc_chat::testkit::PEER, "Peer"))
        }],
        users: vec![user(sc_chat::testkit::PEER, "Peer")],
        ..Seed::default()
    })
    .await;
    rig_room.open(room_conv).await;
    let r_img = rig_room.root().join("r.png");
    std::fs::write(&r_img, png()).unwrap();
    rig_room.chat().sync_room(
        room_conv,
        None,
        None,
        RoomAttachGate {
            access: RoomAttachAccess::ModsOnly,
            muted_until: None,
        },
    );
    rig_room.chat().drag_enter(std::slice::from_ref(&r_img));
    assert_eq!(rig_room.slice::<Value>(DROP_KEY).unwrap()["look"], "closed");
    let denied = rig_room
        .chat()
        .drop_paths(vec![r_img.clone()])
        .await
        .unwrap();
    assert_eq!(denied.kind, ChatDropNoticeKind::GateBlocked);

    rig_room.chat().sync_room(
        room_conv,
        None,
        None,
        RoomAttachGate {
            access: RoomAttachAccess::Open,
            muted_until: None,
        },
    );
    let five = vec![r_img.clone(); 5];
    let room_attached = rig_room.chat().drop_paths(five).await.unwrap();
    assert_eq!(room_attached.kind, ChatDropNoticeKind::Attached);
    assert_eq!(room_attached.attached.added.len(), 4);
    assert_eq!(room_attached.attached.skipped.len(), 1);
    assert_eq!(
        room_attached.attached.skipped[0].reason,
        ChatSkipReason::Full
    );

    let cold = Rig::start().await;
    cold.phase("signed_out").await;
    let c_img = cold.root().join("c.png");
    std::fs::write(&c_img, png()).unwrap();
    let not_audio = cold.chat().drop_paths(vec![c_img]).await.unwrap();
    assert_eq!(not_audio.kind, ChatDropNoticeKind::NotAudio);
    assert_eq!(WAIT, Duration::from_secs(30));
}
