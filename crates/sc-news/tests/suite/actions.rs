use crate::common;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use common::{
    DirectServer, NOW_MS, REV, Rig, TestClock, closed_base, make_index, make_item, wait_until,
};
use sc_app::{App, Change};
use sc_news::{NAVIGATE_EVENT, NewsActionKind};
use sc_rpc::RpcError;
use serde_json::{Value, json};
use tempfile::TempDir;

#[tokio::test]
async fn actions_validate_methods_gate_logged_out_and_dispatch_exact_rpcs() {
    let dir = TempDir::new().unwrap();
    let direct = DirectServer::start().await;
    let dead_mirror = closed_base();

    let mut item = make_item(
        "action-item",
        "chat",
        "2026-12-01T10:00:00Z",
        "act-v1",
        "Actions test",
        "Testing actions.",
    );
    item["actions"] = json!([
        {
            "id": "ext-link",
            "type": "link",
            "url": "https://getsoundcloud.app/news",
            "style": "primary",
            "label": { "en": "Open site" }
        },
        {
            "id": "theme-btn",
            "type": "route",
            "target": "theme",
            "themeId": "bonbon",
            "mode": "try",
            "label": { "en": "Try theme" }
        },
        {
            "id": "bad-future",
            "type": "futureType",
            "label": { "en": "Future" }
        }
    ]);

    let mut item2 = make_item(
        "play-and-route",
        "chat",
        "2026-12-01T11:00:00Z",
        "act-v2",
        "More actions",
        "Play and routes.",
    );
    item2["actions"] = json!([
        {
            "id": "play-station",
            "type": "play",
            "media": "station",
            "station": { "cluster": "freshDrops" },
            "label": { "en": "Fresh Drops" }
        },
        {
            "id": "open-page",
            "type": "route",
            "target": "page",
            "page": "track",
            "param": "soundcloud:tracks:42",
            "label": { "en": "Track" }
        },
        {
            "id": "open-star",
            "type": "route",
            "target": "star",
            "intent": "buy",
            "offerId": "promo1",
            "label": { "en": "STAR" }
        }
    ]);

    direct.set_index(&make_index(REV, vec![item, item2], vec![]));

    let calls: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let c1 = Arc::clone(&calls);
    let c2 = Arc::clone(&calls);
    let c3 = Arc::clone(&calls);

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| cfg.clock = clock,
        |builder| {
            builder
                .method("opener.offer", move |_: App, args: Value| {
                    let calls = Arc::clone(&c1);
                    async move {
                        calls
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(("opener.offer".to_owned(), args));
                        Ok::<(), RpcError>(())
                    }
                })
                .method("library.play_station", move |_: App, args: Value| {
                    let calls = Arc::clone(&c2);
                    async move {
                        calls
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(("library.play_station".to_owned(), args));
                        Ok::<bool, RpcError>(true)
                    }
                })
                .method("pay.open", move |_: App, args: Value| {
                    let calls = Arc::clone(&c3);
                    async move {
                        calls
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(("pay.open".to_owned(), args));
                        Ok::<(), RpcError>(())
                    }
                });
        },
    )
    .await;
    rig.news.refresh(true).await;

    let feed = rig.news.feed();
    let act1 = &feed.items[0].actions;
    assert_eq!(act1.len(), 1);
    assert_eq!(act1[0].id, "ext-link");
    assert_eq!(act1[0].kind, NewsActionKind::Link);

    let act2 = &feed.items[1].actions;
    assert_eq!(act2.len(), 1);
    assert_eq!(act2[0].id, "open-page");

    let link_res = rig
        .app
        .dispatch(
            "news.act",
            json!({ "item_id": "action-item", "action_id": "ext-link" }),
        )
        .await
        .unwrap();
    assert_eq!(link_res, json!({ "ok": true, "error": null }));
    assert!(rig.opener.urls().is_empty());

    let mut bus = rig.app.store().bus().subscribe();
    let page_res = rig
        .app
        .dispatch(
            "news.act",
            json!({ "item_id": "play-and-route", "action_id": "open-page" }),
        )
        .await
        .unwrap();
    assert_eq!(page_res, json!({ "ok": true, "error": null }));

    let nav_event = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(Change::Event(ev)) = bus.recv().await
                && &*ev.name == NAVIGATE_EVENT
            {
                return Value::clone(&ev.payload);
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(
        nav_event,
        json!({ "kind": "page", "page": "track", "id": "soundcloud:tracks:42" })
    );

    rig.auth.set_session("valid-token").await.unwrap();
    wait_until("logged-in gated buttons appear", || {
        rig.news.feed().items[1].actions.len() == 3
    })
    .await;

    let play_res = rig
        .app
        .dispatch(
            "news.act",
            json!({ "item_id": "play-and-route", "action_id": "play-station" }),
        )
        .await
        .unwrap();
    assert_eq!(play_res, json!({ "ok": true, "error": null }));

    let star_res = rig
        .app
        .dispatch(
            "news.act",
            json!({ "item_id": "play-and-route", "action_id": "open-star" }),
        )
        .await
        .unwrap();
    assert_eq!(star_res, json!({ "ok": true, "error": null }));

    let recorded = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!(
        recorded,
        vec![
            (
                "opener.offer".to_owned(),
                json!({ "url": "https://getsoundcloud.app/news" })
            ),
            (
                "library.play_station".to_owned(),
                json!({ "station": "fresh_drops" })
            ),
            (
                "pay.open".to_owned(),
                json!({ "intent": "buy", "plan": null, "offer_id": "promo1" })
            ),
        ]
    );

    let ts = rig.app.typescript();
    for needle in [
        "\"news.channel\": NewsChannelSlice;",
        "\"news.feed\": NewsFeedSlice;",
        "\"news.announcement\": NewsAnnouncementSlice;",
        "\"news.banner\": NewsBannerSlice;",
        "\"news.refresh\":",
        "\"news.mark_read\":",
        "\"news.mark_seen\":",
        "\"news.dismiss\":",
        "\"news.act\":",
        "\"news.navigate\": NewsNavigate;",
        "export type NewsBlock =",
        "export type NewsInline =",
        "export type NewsMedia =",
        "export type NewsAction =",
        "export type NewsPreview =",
        "export type NewsMessage =",
        "export type NewsAnnouncement =",
        "export type NewsBanner =",
        "export type NewsActResult =",
    ] {
        assert!(ts.contains(needle), "missing TS contract: {needle}");
    }

    rig.shutdown().await;
}
