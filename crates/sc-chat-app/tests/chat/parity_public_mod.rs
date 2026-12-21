use sc_chat::testkit::fixtures::{card, view};
use sc_chat::testkit::{ME, PEER, START_MS, Step};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::send::write;
use crate::support::{Rig, Seed, id};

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

fn public_conv(room: Uuid, slow_mode_s: u32) -> Value {
    let mut conv = view(room, 0);
    conv["kind"] = json!("public");
    conv["peer"] = Value::Null;
    conv["member_count"] = json!(10);
    conv["me"]["role"] = json!("owner");
    conv["settings"] = json!({"slow_mode_s": slow_mode_s});
    conv
}

async fn open_public(rig: &Rig, room: Uuid) {
    let opened = json!({
        "conversation": public_conv(room, 0),
        "online": 8,
        "mute": null,
        "newcomer": null,
    });
    rig.server.json("POST", "/chat/public/open", opened);
    rig.call("chat.public_open", Value::Null).await;
    rig.until("chat.public", "public room open", |p: &Value| {
        p["id"] == json!(room)
    })
    .await;
    rig.thread_until(room, "public thread ready", |t| t["load"] == "ready")
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_moderate_grants_and_revokes_moderator_and_reloads_members() {
    let rig = Rig::seeded(Seed::default()).await;
    let room = id(0x91);
    open_public(&rig, room).await;
    let members_path = format!("/chat/conversations/{room}/members");
    let members_key = format!("chat_members:{room}");
    let mod_path = format!("/chat/public/moderators/{PEER}");

    rig.server
        .on("PUT", &mod_path, Step::Empty(204, Vec::new()));
    rig.server.json(
        "GET",
        &members_path,
        json!([member(ME, "owner"), member(PEER, "admin")]),
    );
    rig.server.json(
        "GET",
        &format!("/chat/users/{PEER}/card"),
        card(PEER, "Mod"),
    );

    rig.call(
        "chat.public_moderate",
        json!({"user_id": PEER, "action": {"kind": "moderator", "on": true}}),
    )
    .await;

    rig.until(&members_key, "peer promoted", |m: &Value| {
        m["list"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["user_id"] == PEER && row["role"] == "admin")
    })
    .await;

    rig.server
        .on("PUT", &mod_path, Step::Empty(204, Vec::new()));
    rig.server.json(
        "GET",
        &members_path,
        json!([member(ME, "owner"), member(PEER, "member")]),
    );

    rig.call(
        "chat.public_moderate",
        json!({"user_id": PEER, "action": {"kind": "moderator", "on": false}}),
    )
    .await;

    rig.until(&members_key, "peer demoted", |m: &Value| {
        m["list"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["user_id"] == PEER && row["role"] == "member")
    })
    .await;

    let calls = rig.server.calls_to("PUT", &mod_path);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].body, json!({"on": true}));
    assert_eq!(calls[1].body, json!({"on": false}));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_moderate_mutes_unmutes_bans_unbans_and_updates_slow_mode() {
    let rig = Rig::seeded(Seed::default()).await;
    let room = id(0x92);
    open_public(&rig, room).await;

    let mute_path = format!("/chat/public/mutes/{PEER}");
    let until_ms = START_MS + 600_000;
    rig.server
        .json("PUT", &mute_path, json!({"until": until_ms}));
    rig.call(
        "chat.public_moderate",
        json!({"user_id": PEER, "action": {"kind": "mute", "seconds": 600, "reason": "noise"}}),
    )
    .await;
    let muted: Value = rig
        .until("chat.public", "peer muted in sanctions", |p: &Value| {
            p["sanctions"][PEER]["muted_until"] == json!(until_ms)
        })
        .await;
    assert_eq!(muted["sanctions"][PEER]["banned"], false);

    rig.server
        .on("DELETE", &mute_path, Step::Empty(204, Vec::new()));
    rig.call(
        "chat.public_moderate",
        json!({"user_id": PEER, "action": {"kind": "unmute"}}),
    )
    .await;
    rig.until("chat.public", "peer unmuted in sanctions", |p: &Value| {
        p["sanctions"].get(PEER).is_none()
    })
    .await;
    assert_eq!(rig.server.calls_to("DELETE", &mute_path).len(), 1);

    let ban_path = format!("/chat/public/bans/{PEER}");
    rig.server
        .on("PUT", &ban_path, Step::Empty(204, Vec::new()));
    rig.call(
        "chat.public_moderate",
        json!({"user_id": PEER, "action": {"kind": "ban", "reason": "raid"}}),
    )
    .await;
    rig.until("chat.public", "peer banned in sanctions", |p: &Value| {
        p["sanctions"][PEER]["banned"] == true
    })
    .await;
    assert_eq!(
        rig.server.calls_to("PUT", &ban_path)[0].body,
        json!({"reason": "raid"})
    );

    rig.server
        .on("DELETE", &ban_path, Step::Empty(204, Vec::new()));
    rig.call(
        "chat.public_moderate",
        json!({"user_id": PEER, "action": {"kind": "unban"}}),
    )
    .await;
    rig.until("chat.public", "peer unbanned in sanctions", |p: &Value| {
        p["sanctions"].get(PEER).is_none()
    })
    .await;
    assert_eq!(rig.server.calls_to("DELETE", &ban_path).len(), 1);

    let conv_path = format!("/chat/conversations/{room}");
    rig.server.on(
        "PUT",
        "/chat/public/slow-mode",
        Step::Empty(204, Vec::new()),
    );
    rig.server.json("GET", &conv_path, public_conv(room, 30));
    rig.call(
        "chat.public_moderate",
        json!({"user_id": "", "action": {"kind": "slow_mode", "seconds": 30}}),
    )
    .await;
    rig.until("chat.public", "slow mode 30s", |p: &Value| {
        p["slow_mode_s"] == 30
    })
    .await;
    assert_eq!(
        rig.server.calls_to("PUT", "/chat/public/slow-mode")[0].body,
        json!({"seconds": 30})
    );
    write(&rig, room, "hello").await;
    let compose = rig
        .compose_until(room, "composer ready after slow mode", |c| {
            c["can_send"] == true
        })
        .await;
    assert_eq!(compose["mode"], "new");
}
