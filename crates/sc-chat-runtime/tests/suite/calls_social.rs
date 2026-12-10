use crate::support;

use sc_chat::testkit::Step;
use sc_chat::testkit::fixtures::{card, device};
use sc_chat::{ChatError, ReportInput, ReportReason};
use sc_chat_runtime::{CARDS_MAX, COMMENT_MAX, LOG_MAX, PEOPLE_MAX};
use serde_json::json;
use support::Kit;
use uuid::Uuid;

fn report(comment: Option<String>) -> ReportInput {
    ReportInput {
        conversation_id: Uuid::from_u128(0xc),
        seq_from: 1,
        seq_to: 3,
        reason: ReportReason::Spam,
        comment,
    }
}

fn settings(blocked: &[&str]) -> serde_json::Value {
    let blocked: Vec<_> = blocked
        .iter()
        .map(|id| json!({"user_id": id, "username": null, "avatar_url": null, "at": 1}))
        .collect();
    json!({
        "dm_policy": "everyone",
        "read_receipts": true,
        "typing": true,
        "presence_share": true,
        "restricted_until": null,
        "restriction_scope": [],
        "blocked": blocked,
    })
}

#[tokio::test]
async fn the_log_limit_is_clamped_to_the_cap() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    for _ in 0..3 {
        kit.server.json(
            "GET",
            "/chat/public/log",
            json!({"entries": [], "next": null}),
        );
    }

    runtime.public_log(None, Some(LOG_MAX + 500)).await.unwrap();
    runtime.public_log(None, Some(0)).await.unwrap();
    runtime.public_log(None, None).await.unwrap();

    let queries: Vec<String> = kit
        .server
        .calls_to("GET", "/chat/public/log")
        .into_iter()
        .map(|call| call.query)
        .collect();
    assert_eq!(queries[0], format!("limit={LOG_MAX}"));
    assert_eq!(queries[1], "limit=1");
    assert_eq!(queries[2], "");
}

#[tokio::test]
async fn people_are_deduplicated_and_capped() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let ids: Vec<String> = (0..PEOPLE_MAX + 50).map(|n| format!("{n:05}")).collect();
    let mut asked = ids.clone();
    asked.extend(ids.iter().take(10).cloned());

    let found = runtime.people(asked).await.unwrap();

    assert_eq!(found.len(), PEOPLE_MAX);
}

#[tokio::test]
async fn unknown_people_fetch_at_most_the_card_cap() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let ids: Vec<String> = (0..CARDS_MAX + 10).map(|n| format!("{n:05}")).collect();
    for id in &ids {
        kit.server.json(
            "GET",
            &format!("/chat/users/{id}/card"),
            card(id, &format!("name{id}")),
        );
    }

    let found = runtime.people(ids.clone()).await.unwrap();

    let fetched = ids
        .iter()
        .filter(|id| kit.calls("GET", &format!("/chat/users/{id}/card")) == 1)
        .count();
    assert_eq!(fetched, CARDS_MAX);
    assert_eq!(
        found.iter().filter(|user| user.name != user.id).count(),
        CARDS_MAX
    );
}

#[tokio::test]
async fn a_fetched_card_is_remembered() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    kit.server
        .json("GET", "/chat/users/77/card", card("77", "kira"));

    runtime.people(vec!["77".into()]).await.unwrap();
    let again = runtime.people(vec!["77".into()]).await.unwrap();

    assert_eq!(again[0].name, "kira");
    assert_eq!(kit.calls("GET", "/chat/users/77/card"), 1);
}

#[tokio::test]
async fn a_report_comment_is_trimmed_and_capped() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    for _ in 0..2 {
        kit.server.json(
            "POST",
            "/chat/reports",
            json!({"id": Uuid::new_v4(), "state": "open"}),
        );
    }

    assert_eq!(
        runtime
            .report(report(Some("x".repeat(COMMENT_MAX + 1))))
            .await
            .err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(kit.calls("POST", "/chat/reports"), 0);
    runtime
        .report(report(Some("я".repeat(COMMENT_MAX))))
        .await
        .unwrap();
    runtime.report(report(Some("   ".into()))).await.unwrap();
    assert_eq!(kit.calls("POST", "/chat/reports"), 2);
}

#[tokio::test]
async fn a_backwards_report_range_is_refused() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let mut backwards = report(None);
    backwards.seq_from = 9;

    assert_eq!(
        runtime.report(backwards).await.err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(kit.calls("POST", "/chat/reports"), 0);
}

#[tokio::test]
async fn settings_and_blocks_update_the_status() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    kit.server
        .json("GET", "/chat/settings", settings(&["5", "6"]));

    runtime.settings().await.unwrap();

    let status = runtime.status().borrow().clone();
    assert_eq!(status.blocked.len(), 2);
    assert_eq!(status.settings.unwrap().blocked.len(), 2);
}

#[tokio::test]
async fn block_and_unblock_move_the_blocked_set() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    kit.server
        .on("PUT", "/chat/blocks/9", Step::Empty(204, vec![]));
    kit.server
        .on("DELETE", "/chat/blocks/9", Step::Empty(204, vec![]));

    runtime.block("9").await.unwrap();
    assert!(runtime.status().borrow().blocked.contains("9"));
    runtime.unblock("9").await.unwrap();
    assert!(!runtime.status().borrow().blocked.contains("9"));
}

#[tokio::test]
async fn the_device_list_adopts_the_current_device() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let mine = Uuid::from_u128(0xd1);
    kit.server.json(
        "GET",
        "/chat/devices",
        json!([
            device(Uuid::from_u128(0xd2), 1, true, false),
            device(mine, 2, true, true)
        ]),
    );

    let found = runtime.devices().await.unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(runtime.status().borrow().chat.device_id, Some(mine));
}

#[tokio::test]
async fn removing_another_device_stays_signed_in() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let other = Uuid::from_u128(0xd2);
    kit.server.on(
        "DELETE",
        &format!("/chat/devices/{other}"),
        Step::Empty(204, vec![]),
    );

    runtime.remove_device(other).await.unwrap();

    assert_eq!(kit.calls("DELETE", &format!("/chat/devices/{other}")), 1);
    assert!(runtime.core().is_some());
}

#[tokio::test]
async fn an_empty_member_list_is_refused() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;

    assert_eq!(
        runtime
            .add_members(Uuid::from_u128(0xc), Vec::new())
            .await
            .err(),
        Some(ChatError::Invalid)
    );
}
