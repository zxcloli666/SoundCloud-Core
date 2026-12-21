use std::time::Duration;

use sc_app::Change;
use sc_chat::testkit::fixtures::view;
use sc_chat::testkit::{PEER, START_MS, Step};
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

use crate::send::{acked, write};
use crate::support::{Rig, Seed, client, direct, entry_of, id, post_from, posts, rows, seqs, user};

fn collect_thread_slices(bus: &mut Receiver<Change>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(change) = bus.try_recv() {
        if let Change::Slice(slice) = change
            && (slice.key.starts_with("chat_thread:")
                || slice.key.starts_with("chat_msg:")
                || slice.key.starts_with("chat_compose:")
                || slice.key.starts_with("chat_typing:")
                || slice.key.starts_with("chat_members:")
                || slice.key.starts_with("chat_embeds:")
                || &*slice.key == "chat.public")
        {
            out.push(slice.key.to_string());
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hidden_window_publishes_zero_thread_slices_and_matches_rows_on_show() {
    let rig = Rig::talking(4).await;
    let conv = id(1);
    rig.open(conv).await;

    rig.app.set_surface("main", false);
    assert!(!rig.app.drawing());
    let mut core = rig.chat().subscribe_core();
    let mut bus = rig.app.store().bus().subscribe();

    rig.deliver(3, vec![entry_of(conv, 6, posts(conv, 5..=6))])
        .await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while let Ok(event) = core.recv().await {
            if matches!(event, sc_chat::CoreEvent::Sync(_)) {
                break;
            }
        }
    })
    .await
    .expect("sync event processed while hidden");
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(
        collect_thread_slices(&mut bus).is_empty(),
        "hidden surface must publish 0 thread slices"
    );

    rig.app.set_surface("main", true);
    let shown = rig
        .thread_until(conv, "rows reconcile on show", |t| {
            seqs(t) == [2, 3, 4, 5, 6]
        })
        .await;
    assert_eq!(rows(&shown).len(), 5);
    let published = collect_thread_slices(&mut bus);
    let thread_key = format!("chat_thread:{conv}");
    assert_eq!(published.iter().filter(|k| *k == &thread_key).count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn segments_detect_invite_links_bare_urls_and_soundcloud_links() {
    let rig = Rig::talking(2).await;
    let conv = id(1);
    rig.open(conv).await;

    let body = "join scd://invite?token=AbCdEfGh1234567890 and https://example.com/a plus https://soundcloud.com/loli/night-drive?si=1";
    rig.deliver(
        3,
        vec![entry_of(conv, 3, vec![post_from(conv, 3, PEER, body)])],
    )
    .await;
    let msg = rig
        .msg_until(conv, client(3), "rich links", |m| {
            m["parts"].as_array().is_some_and(|p| p.len() >= 5)
        })
        .await;
    let parts = msg["parts"].as_array().unwrap();
    assert!(
        parts
            .iter()
            .any(|p| p["invite_token"] == "AbCdEfGh1234567890")
    );
    assert!(
        parts
            .iter()
            .any(|p| p["link"] == "https://example.com/a" && p["sc_link"] == false)
    );
    assert!(parts.iter().any(|p| {
        p["link"] == "https://soundcloud.com/loli/night-drive?si=1" && p["sc_link"] == true
    }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compose_embeds_share_and_unchanged_edit_work() {
    let peer = user(PEER, "Peer");
    let peer2 = user("peer-2", "Peer Two");
    let rig = Rig::seeded(Seed {
        convs: vec![direct(1, &peer), direct(2, &peer2)],
        users: vec![peer, peer2],
        ..Seed::default()
    })
    .await;
    let (conv1, conv2) = (id(1), id(2));
    rig.deliver(
        2,
        vec![
            entry_of(conv1, 3, posts(conv1, 2..=3)),
            entry_of(conv2, 3, posts(conv2, 2..=3)),
        ],
    )
    .await;
    rig.open(conv1).await;

    let embed = json!({
        "kind": "track",
        "urn": "soundcloud:tracks:7",
        "permalink": "https://soundcloud.com/loli/night-drive",
        "secret_token": null,
        "title": "Night Drive",
        "artist": "loli",
        "artwork_url": "https://i1.sndcdn.com/artworks-7-large.jpg",
        "duration_ms": 185000,
        "access": "playable",
        "at_ms": 12000,
        "tracks": [],
        "room": null
    });
    rig.call(
        "chat.compose_attach_embed",
        json!({"conv": conv1, "embed": embed}),
    )
    .await;
    let compose = rig
        .compose_until(conv1, "attached embed", |c| {
            c["attached_embeds"]
                .as_array()
                .is_some_and(|a| a.len() == 1)
                && c["can_send"] == true
        })
        .await;
    assert_eq!(compose["attached_embeds"][0]["urn"], "soundcloud:tracks:7");

    rig.call(
        "chat.compose_remove_embed",
        json!({"conv": conv1, "urn": "soundcloud:tracks:7"}),
    )
    .await;
    rig.compose_until(conv1, "removed embed", |c| {
        c["attached_embeds"]
            .as_array()
            .is_some_and(|a| a.is_empty())
            && c["can_send"] == false
    })
    .await;

    let ack1 = rig.script("POST", &rig.messages(conv1), acked(4));
    let ack2 = rig.script("POST", &rig.messages(conv2), acked(4));
    let shared = rig
        .call(
            "chat.share_embed",
            json!({"convs": [conv1, conv2], "embed": embed, "comment": "listen"}),
        )
        .await;
    rig.landed(ack1).await;
    rig.landed(ack2).await;
    assert_eq!(shared["sent"], json!([conv1, conv2]));
    assert_eq!(shared["failed"], json!([]));

    let mine_id = *rows(
        &rig.thread_until(conv1, "shared msg", |t| rows(t).len() == 3)
            .await,
    )
    .last()
    .unwrap();
    rig.msg_until(conv1, mine_id, "acked", |m| m["tick"] == "sent")
        .await;
    rig.call(
        "chat.compose_edit",
        json!({"conv": conv1, "client_id": mine_id}),
    )
    .await;
    rig.compose_until(conv1, "edit mode", |c| c["mode"] == "edit")
        .await;
    rig.call("chat.compose_send", json!({"conv": conv1})).await;
    rig.compose_until(conv1, "unchanged edit closes", |c| c["mode"] == "new")
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_staff_slow_mode_exemption_sanctions_and_gate() {
    let rig = Rig::seeded_on(Seed::default(), false).await;
    rig.server.on(
        "POST",
        "/chat/public/open",
        Step::Json(
            403,
            json!({"error": "chat_muted", "until": START_MS + 120_000}),
        ),
    );
    assert!(
        rig.app
            .dispatch("chat.public_open", Value::Null)
            .await
            .is_err()
    );
    let gated: Value = rig
        .until("chat.public", "muted gate", |p: &Value| {
            p["gate"]["kind"] == "muted"
        })
        .await;
    assert_eq!(gated["gate"]["until"], START_MS + 120_000);

    let room = id(0x9c);
    let mut conversation = view(room, 0);
    conversation["kind"] = json!("public");
    conversation["peer"] = Value::Null;
    conversation["key_epoch"] = json!(1);
    conversation["me"]["role"] = json!("owner");
    conversation["settings"] = json!({"slow_mode_s": 30});
    rig.server.json(
        "POST",
        "/chat/public/open",
        json!({
            "conversation": conversation,
            "online": 15,
            "mute": null,
            "newcomer": null,
        }),
    );
    rig.call("chat.public_open", Value::Null).await;
    rig.chat()
        .runtime()
        .core()
        .unwrap()
        .store
        .put_ck(room, 1, &sc_chat::crypto::Ck::from_bytes([7; 32]))
        .unwrap();
    rig.until("chat.public", "gate cleared", |p: &Value| {
        p["id"] == json!(room) && p["gate"].is_null() && p["slow_mode_s"] == 30
    })
    .await;
    rig.thread_until(room, "public thread ready", |t| t["load"] == "ready")
        .await;

    write(&rig, room, "owner announcement").await;
    let ack = rig.script("POST", &rig.messages(room), acked(1));
    rig.call("chat.compose_send", json!({"conv": room})).await;
    rig.landed(ack).await;
    let public: Value = rig.slice("chat.public").unwrap();
    assert_eq!(public["next_send_at"], Value::Null);

    rig.server.json(
        "PUT",
        &format!("/chat/public/mutes/{PEER}"),
        json!({"until": START_MS + 600_000}),
    );
    rig.call(
        "chat.public_moderate",
        json!({"user_id": PEER, "action": {"kind": "mute", "seconds": 600, "reason": "spam"}}),
    )
    .await;
    let public: Value = rig
        .until("chat.public", "sanction tracked", |p: &Value| {
            p["sanctions"][PEER]["muted_until"] == json!(START_MS + 600_000)
        })
        .await;
    assert_eq!(public["sanctions"][PEER]["banned"], false);
}
