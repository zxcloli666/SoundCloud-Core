use sc_chat::testkit::{PEER, Step};
use sc_notify::BadgeState;
use serde_json::{Value, json};

use crate::support::{Rig, Seed, direct, id, ids, request, user, view_of};

fn requests(list: &Value) -> Vec<uuid::Uuid> {
    serde_json::from_value(list["requests"].clone()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_can_be_accepted_or_declined() {
    let peer = user(PEER, "peer");
    let rig = Rig::seeded(Seed {
        convs: vec![direct(0x1, &peer), request(0x2, &peer), request(0x3, &peer)],
        users: vec![peer],
        requests: 2,
        ..Seed::default()
    })
    .await;

    let list = rig
        .listed("requests show apart", |list| requests(list).len() == 2)
        .await;
    assert_eq!(requests(&list), vec![id(0x3), id(0x2)]);
    assert_eq!(ids(&list), vec![id(0x1)]);
    assert_eq!(rig.conv(id(0x2)).unwrap()["request"], true);
    rig.badge
        .until(
            "requests count on the badge",
            BadgeState {
                count: 2,
                mention: false,
            },
        )
        .await;

    let accept = format!("/chat/conversations/{}/accept", id(0x2));
    rig.server.on("POST", &accept, Step::Empty(204, Vec::new()));
    rig.server.json(
        "GET",
        &format!("/chat/conversations/{}", id(0x2)),
        view_of(0x2, None),
    );
    rig.call("chat.accept", json!({"conv": id(0x2)})).await;
    let accepted = rig
        .listed("the accepted chat joins the list", |list| {
            ids(list).contains(&id(0x2)) && requests(list) == vec![id(0x3)]
        })
        .await;
    assert_eq!(ids(&accepted), vec![id(0x2), id(0x1)]);
    assert_eq!(rig.conv(id(0x2)).unwrap()["request"], false);

    let decline = format!("/chat/conversations/{}/decline", id(0x3));
    rig.server
        .on("POST", &decline, Step::Empty(204, Vec::new()));
    rig.call("chat.decline", json!({"conv": id(0x3)})).await;
    rig.listed("the declined request goes", |list| {
        requests(list).is_empty()
    })
    .await;
    assert_eq!(rig.conv(id(0x3)), None);
    assert_eq!(rig.server.calls_to("POST", &accept).len(), 1);
    assert_eq!(rig.server.calls_to("POST", &decline).len(), 1);
}
