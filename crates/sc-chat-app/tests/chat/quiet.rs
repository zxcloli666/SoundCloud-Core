use sc_app::WindowState;
use sc_chat::api::wire::MUTE_FOREVER_MS;
use sc_chat::testkit::PEER;
use serde_json::{Value, json};

use crate::support::{Rig, Seed, direct, group, id, ids, user, view_of};

const KEYS: [&str; 4] = ["chat.status", "chat.config", "chat.badge", "chat.list"];

fn versions(rig: &Rig) -> Vec<Option<u64>> {
    let mut found: Vec<Option<u64>> = KEYS.iter().map(|key| rig.version(key)).collect();
    for n in [0x1, 0x2] {
        found.push(rig.version(&format!("chat_conv:{}", id(n))));
    }
    found
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slices_stay_put_when_nothing_they_show_changed() {
    let peer = user(PEER, "peer");
    let rig = Rig::seeded(Seed {
        convs: vec![group(0x1, "Band"), direct(0x2, &peer), direct(0x3, &peer)],
        users: vec![peer],
        ..Seed::default()
    })
    .await;
    rig.listed("the list fills", |list| ids(list).len() == 3)
        .await;
    let before = versions(&rig);
    assert!(before.iter().all(Option::is_some), "{before:?}");

    rig.call("chat.set_filter", json!({"filter": "all"})).await;
    rig.call(
        "chat.show",
        json!({"nav": {"dock": false, "view": "hidden", "conv": null}}),
    )
    .await;
    rig.app.window().set(WindowState {
        visible: true,
        focused: true,
        fullscreen: false,
    });
    let me = format!("/chat/conversations/{}/me", id(0x2));
    rig.server.json("PUT", &me, view_of(0x2, None));
    rig.call(
        "chat.mute",
        json!({"conv": id(0x2), "until": {"kind": "off"}}),
    )
    .await;
    let forever = format!("/chat/conversations/{}/me", id(0x3));
    rig.server
        .json("PUT", &forever, view_of(0x3, Some(MUTE_FOREVER_MS)));
    rig.call(
        "chat.mute",
        json!({"conv": id(0x3), "until": {"kind": "forever"}}),
    )
    .await;
    let muted: Value = rig
        .until(
            &format!("chat_conv:{}", id(0x3)),
            "muted for good",
            |conv: &Value| conv["muted"] == true,
        )
        .await;

    assert_eq!(muted["muted_until"], Value::Null);
    assert_eq!(rig.server.calls_to("PUT", &me).len(), 1);
    assert_eq!(versions(&rig), before);
}
