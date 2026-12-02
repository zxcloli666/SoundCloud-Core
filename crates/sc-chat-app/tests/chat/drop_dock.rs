use sc_chat::{ConversationKind, ConversationSummary};
use sc_chat_app::{
    ChatDropNoticeKind, ChatSkipReason, DROP_KEY, RoomAttachAccess, RoomAttachGate, STATUS_KEY,
};
use serde_json::{Value, json};

use crate::support::{Rig, Seed, direct, entry_of, group, id, png, posts, user};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drops_target_dock_threads_and_ignore_dock_list_or_hidden() {
    let peer = user(sc_chat::testkit::PEER, "Peer");
    let conv1 = id(1);
    let conv2 = id(2);
    let room_conv = id(3);
    let room = ConversationSummary {
        kind: ConversationKind::Room,
        room_code: Some("K7M2QX".into()),
        ..direct(3, &peer)
    };
    let rig = Rig::seeded(Seed {
        convs: vec![direct(1, &peer), group(2, "Crew"), room],
        users: vec![peer],
        ..Seed::default()
    })
    .await;
    rig.deliver(
        2,
        vec![
            entry_of(conv1, 2, posts(conv1, 2..=2)),
            entry_of(conv2, 2, posts(conv2, 2..=2)),
        ],
    )
    .await;

    let image = rig.root().join("dock.png");
    std::fs::write(&image, png()).unwrap();

    rig.open(conv1).await;
    rig.call(
        "chat.show",
        json!({"nav": {"dock": false, "view": "hidden", "conv": null}}),
    )
    .await;
    rig.chat().drag_enter(std::slice::from_ref(&image));
    assert_eq!(rig.slice::<Value>(DROP_KEY).unwrap()["look"], "none");
    let hidden = rig.chat().drop_paths(vec![image.clone()]).await.unwrap();
    assert_eq!(hidden.kind, ChatDropNoticeKind::OutsideThread);
    assert!(hidden.attached.added.is_empty());

    rig.call(
        "chat.show",
        json!({"nav": {"dock": true, "view": "list", "conv": null}}),
    )
    .await;
    rig.chat().drag_enter(std::slice::from_ref(&image));
    assert_eq!(rig.slice::<Value>(DROP_KEY).unwrap()["look"], "none");
    let on_list = rig.chat().drop_paths(vec![image.clone()]).await.unwrap();
    assert_eq!(on_list.kind, ChatDropNoticeKind::OutsideThread);

    rig.call(
        "chat.show",
        json!({"nav": {"dock": true, "view": "thread", "conv": conv1}}),
    )
    .await;
    rig.chat().drag_enter(std::slice::from_ref(&image));
    let hover: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(hover["conv"], json!(conv1));
    assert_eq!(hover["look"], "open");
    assert_eq!(hover["left"], 10);

    let first = rig.chat().drop_paths(vec![image.clone()]).await.unwrap();
    assert_eq!(first.kind, ChatDropNoticeKind::Attached);
    assert_eq!(first.conv, Some(conv1));
    assert_eq!(first.attached.added.len(), 1);
    rig.compose_until(conv1, "dock dm attachment appears", |c| {
        c["attachments"].as_array().unwrap().len() == 1
    })
    .await;

    rig.chat().drag_enter(std::slice::from_ref(&image));
    assert_eq!(rig.slice::<Value>(DROP_KEY).unwrap()["conv"], json!(conv1));
    rig.open(conv2).await;
    assert_eq!(rig.slice::<Value>(DROP_KEY).unwrap()["look"], "none");
    assert_eq!(rig.slice::<Value>(STATUS_KEY).unwrap()["nav"]["dock"], true);

    rig.chat().drag_enter(std::slice::from_ref(&image));
    let second_hover: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(second_hover["conv"], json!(conv2));
    assert_eq!(second_hover["look"], "open");
    let second = rig.chat().drop_paths(vec![image.clone()]).await.unwrap();
    assert_eq!(second.kind, ChatDropNoticeKind::Attached);
    assert_eq!(second.conv, Some(conv2));
    assert_eq!(second.attached.added.len(), 1);

    rig.chat().drag_enter(std::slice::from_ref(&image));
    rig.call(
        "chat.show",
        json!({"nav": {"dock": true, "view": "list", "conv": null}}),
    )
    .await;
    assert_eq!(rig.slice::<Value>(DROP_KEY).unwrap()["look"], "none");

    rig.open(room_conv).await;
    rig.call(
        "chat.show",
        json!({"nav": {"dock": true, "view": "thread", "conv": room_conv}}),
    )
    .await;
    rig.chat().sync_room(
        room_conv,
        None,
        None,
        RoomAttachGate {
            access: RoomAttachAccess::Open,
            muted_until: None,
        },
    );
    rig.chat().drag_enter(std::slice::from_ref(&image));
    let room_hover: Value = rig.slice(DROP_KEY).unwrap();
    assert_eq!(room_hover["conv"], json!(room_conv));
    assert_eq!(room_hover["look"], "open");
    assert_eq!(room_hover["left"], 4);

    let room_drop = rig.chat().drop_paths(vec![image.clone(); 5]).await.unwrap();
    assert_eq!(room_drop.kind, ChatDropNoticeKind::Attached);
    assert_eq!(room_drop.conv, Some(room_conv));
    assert_eq!(room_drop.attached.added.len(), 4);
    assert_eq!(room_drop.attached.skipped.len(), 1);
    assert_eq!(room_drop.attached.skipped[0].reason, ChatSkipReason::Full);

    rig.call(
        "chat.show",
        json!({"nav": {"dock": false, "view": "hidden", "conv": null}}),
    )
    .await;
    let closed = rig.chat().drop_paths(vec![image]).await.unwrap();
    assert_eq!(closed.kind, ChatDropNoticeKind::OutsideThread);
}
