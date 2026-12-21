use sc_app::WindowState;
use sc_chat::testkit::fixtures::{card, system, view};
use sc_chat::testkit::{ME, PEER, START_MS};
use sc_chat::{ConversationKind, ConversationMeta, ConversationSummary, NotifyLevel};
use sc_notify::SoundKind;
use serde_json::{Value, json};

use crate::support::{
    Rig, Seed, direct, entry_of, group, id, post_from, post_with, request, said, seqs, user,
};

const HOUR: i64 = 3_600_000;

fn muted(summary: ConversationSummary, for_ms: i64) -> ConversationSummary {
    ConversationSummary {
        muted_until: Some(START_MS + for_ms),
        ..summary
    }
}

fn seed() -> Seed {
    let peer = user(PEER, "Peer");
    Seed {
        convs: vec![
            direct(1, &peer),
            muted(direct(2, &peer), HOUR),
            muted(group(3, "Band"), HOUR),
            muted(group(4, "Choir"), 2 * 365 * 24 * HOUR),
            ConversationSummary {
                notify: NotifyLevel::Mentions,
                ..group(5, "Loud")
            },
            ConversationSummary {
                kind: ConversationKind::Saved,
                ..direct(6, &peer)
            },
            request(7, &peer),
            group(8, "Crew"),
            direct(9, &peer),
            direct(10, &peer),
        ],
        users: vec![peer],
        metas: vec![(
            id(8),
            ConversationMeta {
                title: "Crew".into(),
                description: String::new(),
                avatar: None,
                backdrop: None,
            },
        )],
        ..Seed::default()
    }
}

fn mention(n: u128, seq: i64) -> Value {
    let mut post = said("hey @loli");
    post.mentions = vec![ME.to_owned()];
    post_with(id(n), seq, PEER, post)
}

fn kicked(seq: i64) -> Value {
    system(seq, json!({"kind": "kicked", "actor": PEER, "target": ME}))
}

fn expect_kick(rig: &Rig, seq: i64) {
    let mut crew = view(id(8), seq);
    crew["kind"] = json!("group");
    crew["peer"] = Value::Null;
    rig.server
        .json("GET", &format!("/chat/conversations/{}", id(8)), crew);
    rig.server.json(
        "GET",
        &format!("/chat/users/{PEER}/card"),
        card(PEER, "Peer"),
    );
}

fn one(n: u128, seq: i64, message: Value) -> Value {
    entry_of(id(n), seq, vec![message])
}

fn round(seq: i64) -> Vec<Value> {
    vec![
        one(1, seq, post_from(id(1), seq, PEER, "hello there")),
        one(2, seq, mention(2, seq)),
        one(3, seq, mention(3, seq)),
        one(4, seq, mention(4, seq)),
        one(5, seq, post_from(id(5), seq, PEER, "plain post")),
        one(6, seq, post_from(id(6), seq, PEER, "note")),
        one(7, seq, post_from(id(7), seq, PEER, "hi")),
        one(8, seq, kicked(seq)),
    ]
}

fn focus(rig: &Rig, focused: bool) {
    rig.app.window().set(WindowState {
        visible: true,
        focused,
        fullscreen: false,
    });
}

fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids
}

fn chats(convs: &[u128]) -> Vec<String> {
    sorted(convs.iter().map(|n| format!("chat:{}", id(*n))).collect())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_rule_set_feeds_os_alerts_and_toasts() {
    let rig = Rig::seeded(seed()).await;

    expect_kick(&rig, 20);
    rig.deliver(2, round(20)).await;
    let alerts = rig.alerts.until("the first round alerts", 3).await;
    let shown = sorted(alerts.iter().map(|alert| alert.id.clone()).collect());
    assert_eq!(shown, chats(&[1, 3, 8]));
    let of = |n: u128| {
        let key = format!("chat:{}", id(n));
        alerts.iter().find(|alert| alert.id == key).unwrap().clone()
    };
    assert_eq!(of(1).title.as_deref(), Some("Peer"));
    assert_eq!(of(1).body, "hello there");
    assert_eq!(of(1).sound, SoundKind::Message);
    assert_eq!(of(3).title.as_deref(), Some("Band"));
    assert_eq!(of(3).body, "Peer: hey @loli");
    assert_eq!(of(8).title.as_deref(), Some("Crew"));
    assert_eq!(of(8).body, "You were kicked");

    rig.deliver(
        3,
        vec![
            one(1, 21, post_from(id(1), 21, PEER, "again")),
            one(9, 21, post_from(id(9), 21, PEER, "witness")),
        ],
    )
    .await;
    let alerts = rig.alerts.until("the throttled round", 4).await;
    assert_eq!(alerts[3].id, format!("chat:{}", id(9)));

    rig.clock.advance(120_000);
    rig.deliver(
        4,
        vec![
            one(10, 22, post_from(id(10), 22, PEER, "too old")),
            one(1, 200, post_from(id(1), 200, PEER, "fresh")),
        ],
    )
    .await;
    let alerts = rig.alerts.until("the freshness round", 5).await;
    assert_eq!(alerts[4].body, "fresh");

    focus(&rig, true);
    rig.status("focus soon after an alert opens its chat", |status| {
        status["nav"]["conv"] == id(1).to_string() && status["nav"]["view"] == "thread"
    })
    .await;

    expect_kick(&rig, 300);
    let mut busy = round(300);
    busy.push(one(9, 300, post_from(id(9), 300, PEER, "third")));
    rig.deliver(5, busy).await;
    let toasts: Vec<Value> = rig
        .until(
            "chat.toasts",
            "the same rules as toasts",
            |toasts: &Vec<Value>| toasts.len() == 3,
        )
        .await;
    assert_eq!(
        sorted(toasts.iter().map(conv_of).collect()),
        chats(&[3, 8, 9])
    );
    let band = toasts
        .iter()
        .find(|toast| toast["conv"] == id(3).to_string())
        .unwrap();
    assert_eq!(band["body"][0]["text"], "Peer: ");
    assert_eq!(band["mention"], true);

    rig.deliver(
        6,
        vec![one(10, 301, post_from(id(10), 301, PEER, "fourth"))],
    )
    .await;
    let toasts: Vec<Value> = rig
        .until("chat.toasts", "the newest toast", |toasts: &Vec<Value>| {
            toasts[0]["conv"] == id(10).to_string()
        })
        .await;
    assert_eq!(toasts.len(), 3);
    assert_eq!(rig.alerts.seen().len(), 5);

    rig.call("chat.toast_hold", json!({"conv": id(10), "held": true}))
        .await;
    rig.clock.pass_all("toasts expire", 6_500, 4).await;
    let toasts: Vec<Value> = rig
        .until(
            "chat.toasts",
            "only the held toast stays",
            |toasts: &Vec<Value>| toasts.len() == 1,
        )
        .await;
    assert_eq!(toasts[0]["conv"], id(10).to_string());
    rig.call("chat.toast_dismiss", json!({"conv": id(10)}))
        .await;
    rig.until(
        "chat.toasts",
        "the toast is dismissed",
        |toasts: &Vec<Value>| toasts.is_empty(),
    )
    .await;

    rig.alerts.click(&format!("chat:{}", id(3)));
    rig.status("the click opens the chat", |status| {
        status["nav"]["conv"] == id(3).to_string() && status["nav"]["view"] == "thread"
    })
    .await;
    rig.deliver(7, vec![one(3, 400, mention(3, 400))]).await;
    rig.deliver(8, vec![one(1, 400, post_from(id(1), 400, PEER, "later"))])
        .await;
    let toasts: Vec<Value> = rig
        .until(
            "chat.toasts",
            "a toast for the other chat",
            |toasts: &Vec<Value>| !toasts.is_empty(),
        )
        .await;
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0]["conv"], id(1).to_string());
    assert_eq!(rig.alerts.seen().len(), 5);
}

fn conv_of(toast: &Value) -> String {
    format!("chat:{}", toast["conv"].as_str().unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prefs_live_in_memory_and_on_disk() {
    let rig = Rig::seeded(seed()).await;
    let quiet = json!({"enabled": true, "preview": "hidden", "sound": false, "in_app_sound": false, "stream_mode": false});
    rig.call("chat.notify_put", json!({"prefs": quiet})).await;
    let saved = std::fs::read(rig.root().join("chat").join("notify.json")).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), quiet);
    assert_eq!(rig.slice::<Value>("chat.notify").unwrap(), quiet);

    rig.deliver(2, vec![one(1, 20, post_from(id(1), 20, PEER, "secret"))])
        .await;
    let alerts = rig.alerts.until("a hidden preview", 1).await;
    assert_eq!(alerts[0].title, None);
    assert_eq!(alerts[0].body, "New message");
    assert_eq!(alerts[0].sound, SoundKind::Silent);

    let streaming = json!({"enabled": true, "preview": "full", "sound": true, "in_app_sound": false, "stream_mode": true});
    rig.call("chat.notify_put", json!({"prefs": streaming}))
        .await;
    rig.chat().set_streaming(true);
    rig.deliver(3, vec![one(9, 21, post_from(id(9), 21, PEER, "on air"))])
        .await;
    let alerts = rig.alerts.until("a streaming alert", 2).await;
    assert_eq!(alerts[1].title.as_deref(), Some("Peer"));
    assert_eq!(alerts[1].body, "New message");
    assert_eq!(alerts[1].sound, SoundKind::Silent);

    let off = json!({"enabled": false, "preview": "full", "sound": true, "in_app_sound": false, "stream_mode": false});
    rig.call("chat.notify_put", json!({"prefs": off})).await;
    rig.open(id(1)).await;
    rig.deliver(4, vec![one(10, 22, post_from(id(10), 22, PEER, "unheard"))])
        .await;
    rig.deliver(5, vec![one(1, 23, post_from(id(1), 23, PEER, "barrier"))])
        .await;
    rig.thread_until(id(1), "the later message lands", |thread| {
        seqs(thread).contains(&23)
    })
    .await;
    assert_eq!(rig.alerts.seen().len(), 2);

    let rig = rig.restart().await;
    assert_eq!(rig.slice::<Value>("chat.notify").unwrap(), off);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_app_toast_sound_follows_prefs() {
    let rig = Rig::seeded(seed()).await;
    focus(&rig, true);

    rig.deliver(2, vec![one(1, 20, post_from(id(1), 20, PEER, "quiet"))])
        .await;
    rig.until("chat.toasts", "first toast", |toasts: &Vec<Value>| {
        toasts.len() == 1
    })
    .await;
    assert!(rig.alerts.sounds().is_empty());

    let loud = json!({"enabled": true, "preview": "full", "sound": true, "in_app_sound": true, "stream_mode": false});
    rig.call("chat.notify_put", json!({"prefs": loud})).await;
    rig.deliver(3, vec![one(1, 21, post_from(id(1), 21, PEER, "ping"))])
        .await;
    rig.until("chat.toasts", "second toast", |toasts: &Vec<Value>| {
        toasts.first().and_then(|t| t["count"].as_u64()) == Some(2)
    })
    .await;
    assert_eq!(rig.alerts.sounds(), vec![SoundKind::Message]);
}
