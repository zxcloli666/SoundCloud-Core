use sc_chat::testkit::fixtures::card;
use sc_chat::testkit::{ME, PEER, Step};
use sc_chat::{ConversationSummary, MemberRole, STAR_CHAT_ID, STAR_CHAT_TITLE};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Rig, Seed, group, user};

fn member(user: &str, role: &str) -> Value {
    json!({
        "user_id": user,
        "role": role,
        "state": "active",
        "accepted": true,
        "joined_seq": 0,
        "invited_by": null,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn star_club_blocks_group_management_and_keeps_fixed_identity() {
    let mut star = ConversationSummary {
        id: STAR_CHAT_ID,
        role: MemberRole::Owner,
        title: None,
        avatar_media_id: Some(Uuid::from_u128(9)),
        ttl_s: Some(3600),
        ..group(1, "Ignored")
    };
    star.avatar_url = Some("https://example.invalid/avatar.jpg".into());

    let rig = Rig::seeded(Seed {
        convs: vec![star],
        users: vec![user(PEER, "Peer")],
        ..Seed::default()
    })
    .await;

    let path = format!("/chat/conversations/{STAR_CHAT_ID}/members");
    let members_key = format!("chat_members:{STAR_CHAT_ID}");
    let thread_key = format!("chat_thread:{STAR_CHAT_ID}");
    rig.server.json(
        "GET",
        &path,
        json!([member(ME, "owner"), member(PEER, "member")]),
    );
    rig.server.json(
        "GET",
        &format!("/chat/users/{PEER}/card"),
        card(PEER, "Peer"),
    );

    let conv: Value = rig
        .until(
            &format!("chat_conv:{STAR_CHAT_ID}"),
            "star club conv",
            |c: &Value| c["title"] == STAR_CHAT_TITLE,
        )
        .await;
    assert_eq!(conv["avatar"], Value::Null);
    assert_eq!(conv["ttl"], Value::Null);

    rig.open(STAR_CHAT_ID).await;
    let thread: Value = rig
        .until(&thread_key, "star club thread", |t: &Value| {
            t["load"] == "ready"
        })
        .await;
    assert_eq!(thread["has_timer"], false);
    assert_eq!(thread["can_set_timer"], false);
    assert_eq!(thread["ttl"], Value::Null);

    let members: Value = rig
        .until(&members_key, "star club members", |m: &Value| {
            m["list"].as_array().is_some_and(|list| list.len() == 2)
        })
        .await;
    assert_eq!(members["can_manage"], true);
    assert_eq!(members["can_invite"], false);
    assert_eq!(members["invites"], json!([]));

    rig.call("chat.set_filter", json!({"filter": "direct"}))
        .await;
    rig.listed("direct filter loaded", |list| {
        list["filter"] == "direct" && !list["loading"].as_bool().unwrap_or(true)
    })
    .await;
    assert_eq!(rig.conv(STAR_CHAT_ID).unwrap()["title"], STAR_CHAT_TITLE);

    let blocked = [
        ("chat.remove", json!({"conv": STAR_CHAT_ID, "scope": "me"})),
        (
            "chat.remove",
            json!({"conv": STAR_CHAT_ID, "scope": "everyone"}),
        ),
        ("chat.set_ttl", json!({"conv": STAR_CHAT_ID, "ttl": 3600})),
        (
            "chat.invite_create",
            json!({"conv": STAR_CHAT_ID, "options": {"expires_in_s": null, "uses": null}}),
        ),
        (
            "chat.member_add",
            json!({"conv": STAR_CHAT_ID, "users": ["300"]}),
        ),
        (
            "chat.member_remove",
            json!({"conv": STAR_CHAT_ID, "user_id": ME}),
        ),
        (
            "chat.member_role",
            json!({"conv": STAR_CHAT_ID, "user_id": PEER, "role": "owner"}),
        ),
        (
            "chat.update",
            json!({
                "conv": STAR_CHAT_ID,
                "patch": {
                    "meta": {"title": "Renamed", "avatar_url": null, "avatar_media_id": null, "avatar_key": null, "avatar_nonce": null, "avatar_sha256": null, "avatar_width": null, "avatar_height": null},
                    "avatar": null,
                    "me": null
                }
            }),
        ),
        (
            "chat.update",
            json!({
                "conv": STAR_CHAT_ID,
                "patch": {
                    "meta": null,
                    "avatar": null,
                    "me": {"mute": null, "notify": null, "pinned": null, "archived": true}
                }
            }),
        ),
        ("chat.avatar_clear", json!({"conv": STAR_CHAT_ID})),
    ];
    for (method, args) in blocked {
        let res = rig.app.dispatch(method, args).await;
        assert!(res.is_err(), "{method} must reject STAR Club");
    }

    let one = format!("{path}/{PEER}");
    rig.server.json(
        "PUT",
        &one,
        json!([member(ME, "owner"), member(PEER, "admin")]),
    );
    rig.call(
        "chat.member_role",
        json!({"conv": STAR_CHAT_ID, "user_id": PEER, "role": "admin"}),
    )
    .await;
    assert_eq!(rig.server.calls_to("PUT", &one).len(), 1);

    rig.server.on("DELETE", &one, Step::Empty(204, Vec::new()));
    rig.call(
        "chat.member_remove",
        json!({"conv": STAR_CHAT_ID, "user_id": PEER}),
    )
    .await;
    assert_eq!(rig.server.calls_to("DELETE", &one).len(), 1);
}
