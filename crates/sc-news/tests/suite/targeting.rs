use crate::common;

use std::fs;
use std::sync::PoisonError;

use common::{
    DirectServer, NOW_MS, REV, Rig, TestClock, closed_base, make_index, make_item, rfc3339_utc,
    wait_slice, wait_until,
};
use sc_news::{BANNER_KEY, CHANNEL_KEY};
use serde_json::json;
use tempfile::TempDir;

#[tokio::test]
async fn targeting_matrix_filters_lang_semver_os_and_live_star_changes() {
    let dir = TempDir::new().unwrap();
    let direct = DirectServer::start().await;
    let dead_mirror = closed_base();

    let mut fallback_lang = make_item(
        "lang-fallback",
        "chat",
        "2026-12-01T08:00:00Z",
        "lang-fb",
        "English title",
        "English body",
    );
    fallback_lang["text"]["ru"] = json!({ "title": "Русский заголовок", "body": "Русский текст" });

    let mut strict_ru = make_item(
        "strict-ru",
        "chat",
        "2026-12-01T09:00:00Z",
        "strict-ru",
        "Only RU",
        "Body",
    );
    strict_ru["text"] = json!({ "ru": { "title": "Только для RU", "body": "Привет" } });
    strict_ru["target"] = json!({ "strictLang": true });

    let mut version_ok = make_item(
        "ver-match",
        "chat",
        "2026-12-01T10:00:00Z",
        "ver-ok",
        "Ver ok",
        "Body",
    );
    version_ok["target"] = json!({ "minApp": "9.0.0", "maxApp": "9.1.0" });

    let mut version_too_high = make_item(
        "ver-high",
        "chat",
        "2026-12-01T10:30:00Z",
        "ver-hi",
        "Too new",
        "Body",
    );
    version_too_high["target"] = json!({ "minApp": "9.2.0" });

    let mut linux_only = make_item(
        "linux-only",
        "chat",
        "2026-12-01T11:00:00Z",
        "linux-only",
        "Linux",
        "Body",
    );
    linux_only["target"] = json!({ "os": ["linux"] });

    let mut star_only = make_item(
        "star-only",
        "chat",
        "2026-12-01T12:00:00Z",
        "star-only",
        "Star perk",
        "Body",
    );
    star_only["target"] = json!({ "star": true });

    let mut non_star_only = make_item(
        "free-only",
        "chat",
        "2026-12-01T12:30:00Z",
        "free-only",
        "Upgrade",
        "Body",
    );
    non_star_only["target"] = json!({ "star": false });

    direct.set_index(&make_index(
        REV,
        vec![
            fallback_lang,
            strict_ru,
            version_ok,
            version_too_high,
            linux_only,
            star_only,
            non_star_only,
        ],
        vec![],
    ));

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| {
            cfg.clock = clock;
            cfg.os = "macos".to_owned();
        },
        |_| {},
    )
    .await;
    rig.news.refresh(true).await;

    let ids = || -> Vec<String> {
        rig.news
            .feed()
            .items
            .into_iter()
            .map(|item| item.id)
            .collect()
    };
    assert_eq!(ids(), vec!["lang-fallback", "ver-match"]);
    assert_eq!(rig.news.channel().title, "News");

    let mut rx = rig.app.store().bus().subscribe();
    rig.app
        .dispatch("settings.patch", json!({ "language": "ru" }))
        .await
        .unwrap();
    wait_slice(&mut rx, CHANNEL_KEY, |v| v["title"] == "Новости").await;
    assert_eq!(ids(), vec!["lang-fallback", "strict-ru", "ver-match"]);
    assert_eq!(rig.news.feed().items[0].title, "Русский заголовок");

    rig.app
        .dispatch("settings.patch", json!({ "language": "tr" }))
        .await
        .unwrap();
    wait_slice(&mut rx, CHANNEL_KEY, |v| v["title"] == "Haberler").await;
    assert_eq!(ids(), vec!["lang-fallback", "ver-match"]);
    assert_eq!(rig.news.feed().items[0].title, "English title");

    rig.auth.set_session("valid-token").await.unwrap();
    wait_until("non-star item visible after login", || {
        ids().contains(&"free-only".to_owned()) && !ids().contains(&"star-only".to_owned())
    })
    .await;

    *rig.premium_flag
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = true;
    rig.auth.refresh_premium().await;
    wait_until("star item visible after premium upgrade", || {
        ids().contains(&"star-only".to_owned()) && !ids().contains(&"free-only".to_owned())
    })
    .await;

    rig.auth.logout().await;
    wait_until("star-targeted items hidden on logout", || {
        !ids().contains(&"star-only".to_owned()) && !ids().contains(&"free-only".to_owned())
    })
    .await;

    rig.shutdown().await;
}

#[tokio::test]
async fn window_boundary_timer_shows_and_expires_items_offline() {
    let dir = TempDir::new().unwrap();
    let dead = closed_base();

    let from_ms = NOW_MS + 60_000;
    let until_ms = NOW_MS + 120_000;
    let mut scheduled = make_item(
        "timed-banner",
        "banner",
        "2026-12-01T10:00:00Z",
        "timed-banner-v1",
        "Timed outage",
        "Temporary notice.",
    );
    scheduled["window"] = json!({
        "from": rfc3339_utc(from_ms),
        "until": rfc3339_utc(until_ms),
    });

    fs::create_dir_all(dir.path().join("news")).unwrap();
    fs::write(
        dir.path().join("news/index.json"),
        serde_json::to_vec(&make_index(REV, vec![scheduled], vec![])).unwrap(),
    )
    .unwrap();

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &dead,
        &dead,
        |cfg| cfg.clock = clock.clone(),
        |_| {},
    )
    .await;
    let mut rx = rig.app.store().bus().subscribe();

    assert!(rig.news.banner().item.is_none());

    clock.advance_both_ms(60_000);
    wait_slice(&mut rx, BANNER_KEY, |v| !v["item"].is_null()).await;
    assert_eq!(rig.news.banner().item.unwrap().id, "timed-banner");

    clock.advance_both_ms(60_000);
    wait_slice(&mut rx, BANNER_KEY, |v| v["item"].is_null()).await;
    assert!(rig.news.banner().item.is_none());

    rig.shutdown().await;
}
