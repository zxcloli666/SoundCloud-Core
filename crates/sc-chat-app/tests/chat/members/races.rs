use super::*;

async fn opened_group() -> Rig {
    let band = ConversationSummary {
        role: MemberRole::Owner,
        ..group(1, "Band")
    };
    let rig = Rig::seeded(Seed {
        convs: vec![band],
        users: vec![user(PEER, "Peer")],
        ..Seed::default()
    })
    .await;
    let conv = id(1);
    rig.server.json(
        "GET",
        &format!("/chat/conversations/{conv}/members"),
        json!([member(ME, "owner"), member(PEER, "member")]),
    );
    rig.server.json(
        "GET",
        &format!("/chat/users/{PEER}/card"),
        card(PEER, "Peer"),
    );
    rig.open(conv).await;
    rig.until(&format!("chat_members:{conv}"), "the group", |v: &Value| {
        listed(v).len() == 2
    })
    .await;
    rig
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn late_role_cannot_restore_a_removed_member() {
    let rig = opened_group().await;
    let conv = id(1);
    let path = format!("/chat/conversations/{conv}/members");
    let one = format!("{path}/{PEER}");
    let (gate, release) =
        crate::support::delayed(json!([member(ME, "owner"), member(PEER, "admin")]));
    let taken = rig.script("PUT", &one, gate);
    rig.server.on("DELETE", &one, Step::Empty(204, Vec::new()));
    rig.server.json("GET", &path, json!([member(ME, "owner")]));
    let app = rig.app.clone();
    let role = tokio::spawn(async move {
        app.dispatch(
            "chat.member_role",
            json!({"conv":conv, "user_id":PEER, "role":"admin"}),
        )
        .await
    });
    rig.taken(taken).await;
    rig.call("chat.member_remove", json!({"conv":conv, "user_id":PEER}))
        .await;
    release.send(()).unwrap();
    role.await.unwrap().unwrap();
    let view: Value = rig.slice(&format!("chat_members:{conv}")).unwrap();
    assert_eq!(listed(&view), [pair(ME, "owner")]);
    assert_eq!(rig.server.calls_to("GET", &path).len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn late_removal_cannot_drop_a_readded_member() {
    let rig = opened_group().await;
    let conv = id(1);
    let path = format!("/chat/conversations/{conv}/members");
    let (gate, release) = crate::support::delayed(Value::Null);
    let taken = rig.script("DELETE", &format!("{path}/{PEER}"), gate);
    rig.server.json("POST", &path, json!([PEER]));
    let members = json!([member(ME, "owner"), member(PEER, "member")]);
    rig.server.json("GET", &path, members.clone());
    rig.server.json("GET", &path, members);
    let app = rig.app.clone();
    let removal = tokio::spawn(async move {
        app.dispatch("chat.member_remove", json!({"conv":conv,"user_id":PEER}))
            .await
    });
    rig.taken(taken).await;
    rig.call("chat.member_add", json!({"conv":conv,"users":[PEER]}))
        .await;
    release.send(()).unwrap();
    removal.await.unwrap().unwrap();
    let view: Value = rig.slice(&format!("chat_members:{conv}")).unwrap();
    assert_eq!(listed(&view), [pair(ME, "owner"), pair(PEER, "member")]);
    assert_eq!(rig.server.calls_to("GET", &path).len(), 3);
}
