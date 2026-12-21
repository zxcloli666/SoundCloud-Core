use sc_chat::testkit::fixtures::card;
use sc_chat::testkit::{ME, PEER, Step};
use sc_chat::{ConversationSummary, MemberRole};
use serde_json::{Value, json};

use crate::support::{Rig, Seed, group, id, user};

const THIRD: &str = "300";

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

fn listed(members: &Value) -> Vec<(String, String)> {
    members["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| {
            let id = member["user_id"].as_str().unwrap().to_owned();
            (id, member["role"].as_str().unwrap().to_owned())
        })
        .collect()
}

fn pair(user: &str, role: &str) -> (String, String) {
    (user.to_owned(), role.to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn members_and_roles_follow_the_server() {
    let band = ConversationSummary {
        role: MemberRole::Owner,
        ..group(1, "Band")
    };
    let rig = Rig::seeded(Seed {
        convs: vec![band],
        users: vec![user(PEER, "Peer"), user(THIRD, "Third")],
        ..Seed::default()
    })
    .await;
    let conv = id(1);
    let path = format!("/chat/conversations/{conv}/members");
    let key = format!("chat_members:{conv}");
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

    rig.open(conv).await;
    let members: Value = rig
        .until(&key, "the members", |members: &Value| {
            listed(members).len() == 2
        })
        .await;
    assert_eq!(members["can_manage"], true);
    assert_eq!(members["can_invite"], true);
    assert_eq!(listed(&members)[1], pair(PEER, "member"));
    rig.until(&format!("chat_user:{PEER}"), "the peer", |known: &Value| {
        known["name"] == "Peer"
    })
    .await;

    rig.server.json("POST", &path, json!([THIRD]));
    let all = json!([
        member(ME, "owner"),
        member(PEER, "member"),
        member(THIRD, "member")
    ]);
    rig.server.json("GET", &path, all);
    rig.server.json(
        "GET",
        &format!("/chat/users/{THIRD}/card"),
        card(THIRD, "Third"),
    );
    rig.call("chat.member_add", json!({"conv": conv, "users": [THIRD]}))
        .await;
    rig.until(&key, "three members", |members: &Value| {
        listed(members).len() == 3
    })
    .await;
    assert_eq!(
        rig.server.calls_to("POST", &path)[0].body,
        json!({"users": [THIRD]})
    );
    rig.until(
        &format!("chat_user:{THIRD}"),
        "the new member",
        |known: &Value| known["name"] == "Third",
    )
    .await;

    let one = format!("{path}/{PEER}");
    let changed = json!([
        member(ME, "owner"),
        member(PEER, "admin"),
        member(THIRD, "member")
    ]);
    rig.server.json("PUT", &one, changed);
    rig.call(
        "chat.member_role",
        json!({"conv": conv, "user_id": PEER, "role": "admin"}),
    )
    .await;
    rig.until(&key, "the new admin", |members: &Value| {
        listed(members)[1] == pair(PEER, "admin")
    })
    .await;
    assert_eq!(rig.server.calls_to("PUT", &one)[0].body["role"], "admin");

    let gone = format!("{path}/{THIRD}");
    rig.server.on("DELETE", &gone, Step::Empty(204, Vec::new()));
    rig.call(
        "chat.member_remove",
        json!({"conv": conv, "user_id": THIRD}),
    )
    .await;
    let members: Value = rig
        .until(&key, "two members left", |members: &Value| {
            listed(members).len() == 2
        })
        .await;
    assert_eq!(listed(&members), [pair(ME, "owner"), pair(PEER, "admin")]);
    assert_eq!(rig.server.calls_to("DELETE", &gone).len(), 1);
}
