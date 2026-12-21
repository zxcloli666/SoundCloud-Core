use sc_chat::ConversationSummary;
use sc_chat::testkit::{PEER, START_MS};
use sc_notify::BadgeState;
use serde_json::{Value, json};

use crate::support::{Rig, Seed, direct, id, user, view_of};

const AN_HOUR: u64 = 3_600_000;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mute_silences_the_badge_until_it_lapses() {
    let peer = user(PEER, "peer");
    let rig = Rig::seeded(Seed {
        convs: vec![ConversationSummary {
            unread: 2,
            ..direct(0x1, &peer)
        }],
        users: vec![peer],
        ..Seed::default()
    })
    .await;
    let loud = BadgeState {
        count: 1,
        mention: false,
    };
    rig.badge.until("one loud chat", loud).await;
    let until = START_MS + AN_HOUR as i64;
    let me = format!("/chat/conversations/{}/me", id(0x1));
    rig.server.json("PUT", &me, view_of(0x1, Some(until)));
    let key = format!("chat_conv:{}", id(0x1));

    rig.call(
        "chat.mute",
        json!({"conv": id(0x1), "until": {"kind": "until", "at": until}}),
    )
    .await;

    let muted: Value = rig
        .until(&key, "muted", |conv: &Value| conv["muted"] == true)
        .await;
    assert_eq!(muted["muted_until"], until);
    assert_eq!(muted["unread"], 2);
    rig.badge
        .until("the badge goes quiet", BadgeState::EMPTY)
        .await;
    assert_eq!(
        rig.server.calls_to("PUT", &me)[0].body["muted_until"],
        until
    );

    rig.clock.pass("the mute lapses", AN_HOUR).await;
    rig.until(&key, "loud again", |conv: &Value| conv["muted"] == false)
        .await;
    rig.badge.until("the badge is back", loud).await;
}
