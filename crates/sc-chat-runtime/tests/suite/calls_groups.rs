use crate::support;

use sc_chat::testkit::fixtures::{card, summary, view};
use sc_chat::testkit::{PEER, Step};
use sc_chat::{
    ChatError, ConversationKind, ConversationPatch, CreateConversation, DeleteScope, InviteOptions,
    MemberRole, MetaPatch, MyPatch,
};
use serde_json::{Value, json};
use support::Kit;
use uuid::Uuid;

const CHAT: Uuid = Uuid::from_u128(0xc);
const GROUP: Uuid = Uuid::from_u128(0x6a);

fn conversation(id: Uuid) -> String {
    format!("/chat/conversations/{id}")
}

fn group_view(id: Uuid) -> Value {
    let mut group = view(id, 1);
    group["kind"] = json!("group");
    group["peer"] = Value::Null;
    group["member_count"] = json!(3);
    group
}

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

async fn ready_with(seats: &[sc_chat::ConversationSummary]) -> (Kit, sc_chat_runtime::Runtime) {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    runtime
        .core()
        .unwrap()
        .store
        .put_conversations(seats)
        .unwrap();
    (kit, runtime)
}

fn with_peer(kit: &Kit) {
    for _ in 0..3 {
        kit.server.json(
            "GET",
            &format!("/chat/users/{PEER}/card"),
            card(PEER, "peer"),
        );
    }
}

fn group_seat() -> sc_chat::ConversationSummary {
    let mut seat = summary(GROUP, 1);
    seat.kind = ConversationKind::Group;
    seat.title = Some("Crew".into());
    seat
}

#[tokio::test]
async fn a_new_direct_chat_is_adopted_from_the_server_answer() {
    let (kit, runtime) = ready_with(&[]).await;
    with_peer(&kit);
    kit.server
        .json("POST", "/chat/conversations", view(CHAT, 0));

    let created = runtime
        .create(CreateConversation {
            kind: ConversationKind::Direct,
            members: vec![PEER.into()],
            title: None,
        })
        .await
        .unwrap();

    assert_eq!(created.id, CHAT);
    assert!(
        runtime
            .core()
            .unwrap()
            .store
            .conversation(CHAT)
            .unwrap()
            .is_some()
    );
    assert!(
        runtime
            .core()
            .unwrap()
            .outbox
            .pending(CHAT)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_new_group_title_goes_out_as_a_queued_meta() {
    let (kit, runtime) = ready_with(&[]).await;
    kit.server
        .json("POST", "/chat/conversations", group_view(GROUP));

    let created = runtime
        .create(CreateConversation {
            kind: ConversationKind::Group,
            members: vec![PEER.into()],
            title: Some("Crew".into()),
        })
        .await
        .unwrap();

    assert_eq!(created.kind, ConversationKind::Group);
    let body = &kit.server.calls_to("POST", "/chat/conversations")[0].body;
    assert_eq!(body["kind"], "group");
}

#[tokio::test]
async fn a_blank_group_title_queues_nothing() {
    let (kit, runtime) = ready_with(&[]).await;
    kit.server
        .json("POST", "/chat/conversations", group_view(GROUP));

    runtime
        .create(CreateConversation {
            kind: ConversationKind::Group,
            members: vec![PEER.into()],
            title: Some("   ".into()),
        })
        .await
        .unwrap();

    assert_eq!(
        kit.calls("POST", &format!("{}/messages", conversation(GROUP))),
        0
    );
}

#[tokio::test]
async fn a_refused_create_leaves_no_row() {
    let (kit, runtime) = ready_with(&[]).await;
    kit.server.on(
        "POST",
        "/chat/conversations",
        Step::Fail(ChatError::NotMember),
    );

    let refused = runtime
        .create(CreateConversation {
            kind: ConversationKind::Direct,
            members: vec![PEER.into()],
            title: None,
        })
        .await;

    assert_eq!(refused.err(), Some(ChatError::NotMember));
    assert!(
        runtime
            .core()
            .unwrap()
            .store
            .conversation(CHAT)
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_group_rename_is_queued_and_refreshes_the_summary() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    kit.server
        .json("GET", &conversation(GROUP), group_view(GROUP));
    let patch = ConversationPatch {
        meta: Some(MetaPatch {
            title: Some("Renamed".into()),
            description: None,
        }),
        ..ConversationPatch::default()
    };

    let summary = runtime.update(GROUP, patch).await.unwrap();

    assert_eq!(summary.id, GROUP);
    assert_eq!(kit.calls("GET", &conversation(GROUP)), 1);
}

#[tokio::test]
async fn a_rename_of_a_direct_chat_is_refused() {
    let (_kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    let patch = ConversationPatch {
        meta: Some(MetaPatch {
            title: Some("Nope".into()),
            description: None,
        }),
        ..ConversationPatch::default()
    };

    assert_eq!(
        runtime.update(CHAT, patch).await.err(),
        Some(ChatError::Invalid)
    );
}

#[tokio::test]
async fn personal_flags_go_to_the_me_route() {
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    with_peer(&kit);
    kit.server
        .json("PUT", &format!("{}/me", conversation(CHAT)), view(CHAT, 1));
    let patch = ConversationPatch {
        me: Some(MyPatch {
            mute: None,
            notify: None,
            pinned: None,
            archived: Some(true),
        }),
        ..ConversationPatch::default()
    };

    runtime.update(CHAT, patch).await.unwrap();

    let calls = kit
        .server
        .calls_to("PUT", &format!("{}/me", conversation(CHAT)));
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].body["archived"], true);
}

#[tokio::test]
async fn deleting_a_conversation_purges_it_and_tells_the_host() {
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    kit.server
        .on("DELETE", &conversation(CHAT), Step::Empty(204, Vec::new()));

    runtime
        .delete_conversation(CHAT, DeleteScope::Everyone)
        .await
        .unwrap();

    let call = &kit.server.calls_to("DELETE", &conversation(CHAT))[0];
    assert_eq!(call.query, "for=everyone");
    assert!(
        runtime
            .core()
            .unwrap()
            .store
            .conversation(CHAT)
            .unwrap()
            .is_none()
    );
    assert!(
        kit.events
            .gone()
            .iter()
            .any(|gone| gone.conversations == [CHAT])
    );
}

#[tokio::test]
async fn a_failed_delete_keeps_the_conversation() {
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    kit.server.on(
        "DELETE",
        &conversation(CHAT),
        Step::Fail(ChatError::NotMember),
    );

    let refused = runtime.delete_conversation(CHAT, DeleteScope::Me).await;

    assert_eq!(refused.err(), Some(ChatError::NotMember));
    assert!(
        runtime
            .core()
            .unwrap()
            .store
            .conversation(CHAT)
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_ttl_must_be_one_of_the_disappearing_steps() {
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;

    assert_eq!(
        runtime.set_ttl(CHAT, Some(42)).await.err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(kit.calls("PUT", &format!("{}/ttl", conversation(CHAT))), 0);
}

#[tokio::test]
async fn a_valid_ttl_is_sent_and_the_summary_refreshed() {
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    with_peer(&kit);
    let ttl = format!("{}/ttl", conversation(CHAT));
    kit.server
        .json("PUT", &ttl, json!({"ttl_s": 3600, "seq": null}));
    let mut timed = view(CHAT, 1);
    timed["ttl_s"] = json!(3600);
    kit.server.json("GET", &conversation(CHAT), timed);

    let summary = runtime.set_ttl(CHAT, Some(3_600)).await.unwrap();

    assert_eq!(summary.ttl_s, Some(3_600));
    assert_eq!(kit.server.calls_to("PUT", &ttl)[0].body["ttl_s"], 3600);
}

#[tokio::test]
async fn turning_the_ttl_off_is_allowed() {
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    with_peer(&kit);
    let ttl = format!("{}/ttl", conversation(CHAT));
    kit.server
        .json("PUT", &ttl, json!({"ttl_s": null, "seq": null}));
    kit.server.json("GET", &conversation(CHAT), view(CHAT, 1));

    let summary = runtime.set_ttl(CHAT, None).await.unwrap();

    assert_eq!(summary.ttl_s, None);
}

#[tokio::test]
async fn accepting_refreshes_and_declining_purges() {
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    with_peer(&kit);
    kit.server.on(
        "POST",
        &format!("{}/accept", conversation(CHAT)),
        Step::Empty(204, Vec::new()),
    );
    kit.server.json("GET", &conversation(CHAT), view(CHAT, 1));
    kit.server.on(
        "POST",
        &format!("{}/decline", conversation(CHAT)),
        Step::Empty(204, Vec::new()),
    );

    let accepted = runtime.accept(CHAT).await.unwrap();
    runtime.decline(CHAT).await.unwrap();

    assert!(accepted.accepted);
    assert!(
        runtime
            .core()
            .unwrap()
            .store
            .conversation(CHAT)
            .unwrap()
            .is_none()
    );
    assert!(
        kit.events
            .gone()
            .iter()
            .any(|gone| gone.conversations == [CHAT])
    );
}

#[tokio::test]
async fn members_come_from_the_server_and_are_stored() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    kit.server.json(
        "GET",
        &format!("{}/members", conversation(GROUP)),
        json!([member("me", "owner"), member(PEER, "member")]),
    );

    let found = runtime.members(GROUP).await.unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(found[0].role, MemberRole::Owner);
    let stored = runtime.core().unwrap().store.members(GROUP).unwrap();
    assert_eq!(stored.len(), 2);
}

#[tokio::test]
async fn members_fall_back_to_the_store_offline() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    let path = format!("{}/members", conversation(GROUP));
    kit.server
        .json("GET", &path, json!([member("me", "owner")]));
    runtime.members(GROUP).await.unwrap();
    kit.server.on("GET", &path, Step::Fail(ChatError::Offline));

    let found = runtime.members(GROUP).await.unwrap();

    assert_eq!(found.len(), 1);
}

#[tokio::test]
async fn a_server_error_on_members_is_not_hidden_by_the_store() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    kit.server.on(
        "GET",
        &format!("{}/members", conversation(GROUP)),
        Step::Fail(ChatError::NotMember),
    );

    assert_eq!(
        runtime.members(GROUP).await.err(),
        Some(ChatError::NotMember)
    );
}

#[tokio::test]
async fn adding_members_posts_the_users_and_returns_the_new_list() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    let path = format!("{}/members", conversation(GROUP));
    kit.server.json("POST", &path, json!([PEER]));
    kit.server.json(
        "GET",
        &path,
        json!([member("me", "owner"), member(PEER, "member")]),
    );

    let found = runtime.add_members(GROUP, vec![PEER.into()]).await.unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(
        kit.server.calls_to("POST", &path)[0].body["users"],
        json!([PEER])
    );
}

#[tokio::test]
async fn an_empty_add_never_reaches_the_server() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;

    assert_eq!(
        runtime.add_members(GROUP, Vec::new()).await.err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(
        kit.calls("POST", &format!("{}/members", conversation(GROUP))),
        0
    );
}

#[tokio::test]
async fn removing_a_member_is_one_delete_without_a_ban() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    let path = format!("{}/members/{PEER}", conversation(GROUP));
    kit.server.on("DELETE", &path, Step::Empty(204, Vec::new()));

    runtime.remove_member(GROUP, PEER.into()).await.unwrap();

    let calls = kit.server.calls_to("DELETE", &path);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].query, "");
}

#[tokio::test]
async fn a_role_change_returns_the_updated_member() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    let path = format!("{}/members/{PEER}", conversation(GROUP));
    kit.server.json(
        "PUT",
        &path,
        json!([member("me", "owner"), member(PEER, "admin")]),
    );

    let changed = runtime
        .set_role(GROUP, PEER.into(), MemberRole::Admin)
        .await
        .unwrap();

    assert_eq!(changed.role, MemberRole::Admin);
    assert_eq!(kit.server.calls_to("PUT", &path)[0].body["role"], "admin");
}

#[tokio::test]
async fn a_role_change_for_a_user_missing_from_the_answer_is_not_found() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    let path = format!("{}/members/{PEER}", conversation(GROUP));
    kit.server
        .json("PUT", &path, json!([member("me", "owner")]));

    let missing = runtime
        .set_role(GROUP, PEER.into(), MemberRole::Admin)
        .await;

    assert_eq!(missing.err(), Some(ChatError::NotFound));
}

#[tokio::test]
async fn requests_list_only_the_pending_ones() {
    let unknown = Uuid::from_u128(0x77);
    let (kit, runtime) = ready_with(&[summary(CHAT, 1)]).await;
    let entry = |id: Uuid| {
        json!({
            "conversation_id": id,
            "kind": "direct",
            "from": PEER,
            "since": 1,
            "last_seq": 2,
            "last_at": 3,
            "member_count": 2,
            "meta_ct": null,
            "meta_epoch": null,
        })
    };
    kit.server.json(
        "GET",
        "/chat/requests",
        json!({"requests": [entry(CHAT), entry(unknown)], "count": 2}),
    );

    let found = runtime.requests().await.unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].conversation.id, unknown);
    assert_eq!(found[0].from.id, PEER);
}

#[tokio::test]
async fn an_invite_is_created_with_its_options_and_revoked_by_token() {
    let (kit, runtime) = ready_with(&[group_seat()]).await;
    let path = format!("{}/invites", conversation(GROUP));
    kit.server.json(
        "POST",
        &path,
        json!({"token": "tok1", "conversation_id": GROUP, "expires_at": 99, "uses_left": 5}),
    );
    kit.server
        .on("DELETE", "/chat/invites/tok1", Step::Empty(204, Vec::new()));

    let invite = runtime
        .invite_create(
            GROUP,
            InviteOptions {
                expires_in_s: Some(3_600),
                uses: Some(5),
            },
        )
        .await
        .unwrap();
    runtime.invite_revoke(&invite.token).await.unwrap();

    assert_eq!(invite.token, "tok1");
    assert_eq!(invite.uses_left, Some(5));
    let body = &kit.server.calls_to("POST", &path)[0].body;
    assert_eq!(
        (&body["expires_in_s"], &body["uses"]),
        (&json!(3600), &json!(5))
    );
    assert_eq!(kit.calls("DELETE", "/chat/invites/tok1"), 1);
}

#[tokio::test]
async fn joining_by_invite_adopts_the_conversation() {
    let (kit, runtime) = ready_with(&[]).await;
    kit.server.json(
        "POST",
        "/chat/invites/tok1/join",
        json!({"conversation_id": GROUP, "joined": true}),
    );
    kit.server
        .json("GET", &conversation(GROUP), group_view(GROUP));

    let joined = runtime.invite_join("tok1").await.unwrap();

    assert_eq!(joined.id, GROUP);
    assert!(
        runtime
            .core()
            .unwrap()
            .store
            .conversation(GROUP)
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_refused_invite_join_adopts_nothing() {
    let (kit, runtime) = ready_with(&[]).await;
    kit.server.on(
        "POST",
        "/chat/invites/bad/join",
        Step::Fail(ChatError::NotFound),
    );

    assert_eq!(
        runtime.invite_join("bad").await.err(),
        Some(ChatError::NotFound)
    );
    assert!(
        runtime
            .core()
            .unwrap()
            .store
            .conversation(GROUP)
            .unwrap()
            .is_none()
    );
}
