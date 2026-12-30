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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn late_invites_and_members_cannot_replace_the_reopened_thread() {
    let band = ConversationSummary {
        role: MemberRole::Owner,
        ..group(1, "Band")
    };
    let rig = Rig::seeded(Seed {
        convs: vec![band],
        ..Seed::default()
    })
    .await;
    let conv = id(1);
    let members = format!("/chat/conversations/{conv}/members");
    let invites = format!("/chat/conversations/{conv}/invites");
    let key = format!("chat_members:{conv}");
    let owner = json!([member(ME, "owner")]);
    rig.server.json("GET", &members, owner.clone());
    rig.open(conv).await;
    rig.until(&key, "the owner loads", |view: &Value| {
        listed(view).len() == 1
    })
    .await;
    for (method, path, body, rpc, args) in [
        (
            "POST",
            &invites,
            json!({"token":"old-invite", "conversation_id":conv, "expires_at":90000000,"uses_left":null}),
            "chat.invite_create",
            json!({"conv":conv,"options":{"expires_in_s":null,"uses":null}}),
        ),
        (
            "GET",
            &members,
            json!([member(ME, "owner"), member(PEER, "member")]),
            "chat.public_people",
            json!({"conv":conv}),
        ),
    ] {
        let (gate, release) = crate::support::delayed(body);
        let taken = rig.script(method, path, gate);
        rig.server.json("GET", &members, owner.clone());
        let reopen = async {
            rig.taken(taken).await;
            rig.call("chat.close", json!({"conv":conv})).await;
            rig.open(conv).await;
            release.send(()).unwrap();
        };
        tokio::join!(rig.call(rpc, args), reopen);
        let view: Value = rig
            .until(&key, "fresh members", |view: &Value| {
                !listed(view).is_empty()
            })
            .await;
        assert_eq!(listed(&view), [pair(ME, "owner")]);
        assert_eq!(view["invites"], json!([]));
    }
}

mod races;
