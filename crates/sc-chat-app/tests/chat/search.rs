use sc_chat::testkit::PEER;
use serde_json::{Value, json};

use crate::support::{Rig, client, id, seqs};

fn hits(search: &Value) -> Vec<i64> {
    search["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["seq"].as_i64().unwrap())
        .collect()
}

fn snippet(hit: &Value) -> String {
    hit["snippet"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["text"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn search_pages_its_hits_and_jumps_to_one() {
    let rig = Rig::talking(121).await;
    let conv = id(1);

    rig.call("chat.search", json!({"query": "message"})).await;
    let asked: Value = rig
        .until("chat.search", "the search starts", |search: &Value| {
            search["state"] == "searching"
        })
        .await;
    assert_eq!(asked["hits"], json!([]));
    rig.clock.pass("the search debounce", 200).await;
    let found: Value = rig
        .until("chat.search", "the first page", |search: &Value| {
            search["state"] == "done"
        })
        .await;
    assert_eq!(hits(&found), (72..=121).rev().collect::<Vec<_>>());
    assert_eq!(found["more"], true);
    assert_eq!(found["hits"][0]["author"], PEER);
    assert_eq!(found["hits"][0]["conv"], json!(conv));
    assert_eq!(snippet(&found["hits"][0]), "message 121");

    rig.call("chat.search_more", Value::Null).await;
    let more: Value = rig
        .until("chat.search", "the second page", |search: &Value| {
            search["state"] == "done" && hits(search).len() == 100
        })
        .await;
    assert_eq!(hits(&more), (22..=121).rev().collect::<Vec<_>>());
    assert_eq!(more["more"], false);
    let at = rig.version("chat.search");
    rig.call("chat.search_more", Value::Null).await;
    assert_eq!(rig.version("chat.search"), at);

    rig.call("chat.search", json!({"query": "42", "conv": conv}))
        .await;
    rig.clock.pass("the search debounce", 200).await;
    let one: Value = rig
        .until("chat.search", "one hit", |search: &Value| {
            search["query"] == "42" && search["state"] == "done"
        })
        .await;
    assert_eq!(hits(&one), [42]);
    assert_eq!(one["more"], false);

    rig.open(conv).await;
    rig.call("chat.jump", json!({"conv": conv, "seq": 42}))
        .await;
    let thread = rig
        .thread_until(conv, "the hit in the thread", |thread| {
            thread["anchor"] == json!(client(42))
        })
        .await;
    assert!(seqs(&thread).contains(&42));

    rig.call("chat.search", json!({"query": "m"})).await;
    let short: Value = rig
        .until("chat.search", "a short query", |search: &Value| {
            search["query"] == "m"
        })
        .await;
    assert_eq!(short["state"], "idle");
    assert_eq!(short["hits"], json!([]));
}
