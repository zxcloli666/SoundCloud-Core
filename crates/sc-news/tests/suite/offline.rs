use crate::common;

use std::fs;
use std::time::Duration;

use common::{
    DirectServer, NOW_MS, REV, Rig, TestClock, WEBP_BYTES, closed_base, make_index, make_item,
    sha256_hex, wait_slice, wait_until,
};
use sc_app::WindowState;
use sc_news::{FEED_KEY, NEWS_MEDIA_URL_PREFIX, NewsStatus};
use serde_json::json;
use tempfile::TempDir;

#[tokio::test]
async fn cold_and_warm_offline_starts_behave_cleanly() {
    let dir = TempDir::new().unwrap();
    let dead = closed_base();

    fs::write(
        dir.path().join("news.json"),
        json!({ "state": { "dismissed": ["legacy-id"] }, "version": 1 }).to_string(),
    )
    .unwrap();

    let clock = TestClock::new(NOW_MS);
    let cold = Rig::start(
        dir.path(),
        "9.1.0",
        &dead,
        &dead,
        |cfg| {
            cfg.clock = clock.clone();
            cfg.startup_delay = Duration::from_secs(3);
        },
        |_| {},
    )
    .await;
    assert!(cold.news.feed().items.is_empty());
    assert!(cold.news.announcement().item.is_none());
    assert!(cold.news.banner().item.is_none());
    assert_eq!(cold.news.channel().status, NewsStatus::Idle);
    clock.advance_mono_ms(3_000);
    wait_until("startup fetch marks error", || {
        cold.news.channel().status == NewsStatus::Error
    })
    .await;
    cold.shutdown().await;

    let saved_state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("state/news.json")).unwrap())
            .unwrap();
    assert_eq!(saved_state["version"], 2);
    assert!(
        saved_state["value"]["dismissed"]
            .as_array()
            .unwrap()
            .contains(&json!("legacy-id"))
    );

    let webp_hash = sha256_hex(WEBP_BYTES);
    let mut cached_item = make_item(
        "cached-chat",
        "chat",
        "2026-12-01T10:00:00Z",
        "cached-v1",
        "Cached EN",
        "Offline body.",
    );
    cached_item["text"]["ru"] = json!({ "title": "Кэш RU", "body": "Офлайн текст." });
    cached_item["media"] = json!([{
        "path": "media/pic.webp",
        "sha256": webp_hash,
        "size": WEBP_BYTES.len(),
        "width": 100,
        "height": 100,
        "role": "cover"
    }]);
    fs::create_dir_all(dir.path().join("news/media")).unwrap();
    fs::write(
        dir.path().join("news/index.json"),
        serde_json::to_vec(&make_index(REV, vec![cached_item], vec![])).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.path().join(format!("news/media/{webp_hash}.webp")),
        WEBP_BYTES,
    )
    .unwrap();

    let warm = Rig::start(
        dir.path(),
        "9.1.0",
        &dead,
        &dead,
        |cfg| {
            cfg.clock = clock.clone();
            cfg.startup_delay = Duration::from_secs(3);
        },
        |_| {},
    )
    .await;

    assert_eq!(warm.news.feed().items.len(), 1);
    assert_eq!(warm.news.feed().items[0].title, "Cached EN");
    assert_eq!(
        warm.news.feed().items[0].media[0].url.as_deref(),
        Some(format!("{NEWS_MEDIA_URL_PREFIX}{webp_hash}.webp").as_str())
    );

    clock.advance_mono_ms(3_000);
    wait_until("failed refresh keeps cache and sets error", || {
        warm.news.channel().status == NewsStatus::Error
    })
    .await;
    assert_eq!(warm.news.feed().items.len(), 1);

    let mut rx = warm.app.store().bus().subscribe();
    warm.app
        .dispatch("settings.patch", json!({ "language": "ru" }))
        .await
        .unwrap();
    wait_slice(&mut rx, FEED_KEY, |v| v["items"][0]["title"] == "Кэш RU").await;

    warm.shutdown().await;
}

#[tokio::test]
async fn focus_return_retries_failed_fetch_and_manual_refresh_is_throttled() {
    let dir = TempDir::new().unwrap();
    let direct = DirectServer::start().await;
    let dead_mirror = closed_base();

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| {
            cfg.clock = clock.clone();
            cfg.focus_retry_gap = Duration::from_secs(300);
            cfg.manual_throttle = Duration::from_secs(30);
        },
        |_| {},
    )
    .await;

    rig.news.refresh(true).await;
    assert_eq!(rig.news.channel().status, NewsStatus::Error);
    let hits_after_first = direct.hits().len();

    rig.news.refresh(true).await;
    assert_eq!(direct.hits().len(), hits_after_first);

    direct.set_index(&make_index(
        REV,
        vec![make_item(
            "recovered-item",
            "chat",
            "2026-12-01T10:00:00Z",
            "rec-v1",
            "Back online",
            "Recovered.",
        )],
        vec![],
    ));

    rig.app.window().set(WindowState {
        visible: true,
        focused: true,
        fullscreen: false,
    });
    tokio::task::yield_now().await;
    assert_eq!(rig.news.channel().status, NewsStatus::Error);
    assert_eq!(direct.hits().len(), hits_after_first);

    rig.app.window().set(WindowState {
        visible: true,
        focused: false,
        fullscreen: false,
    });
    clock.advance_mono_ms(301_000);
    rig.app.window().set(WindowState {
        visible: true,
        focused: true,
        fullscreen: false,
    });

    wait_until("focus retry recovers feed", || {
        rig.news.channel().status == NewsStatus::Ready && rig.news.feed().items.len() == 1
    })
    .await;

    rig.shutdown().await;
}
