use crate::common;

use std::fs;

use common::{
    DirectServer, NOW_MS, PNG_BYTES, REV, REV_2, Rig, TestClock, WEBP_BYTES, closed_base,
    make_index, make_item, sha256_hex, wait_until,
};
use sc_news::{NewsMediaRole, NewsTone, parse_index};
use serde_json::{Value, json};
use tempfile::TempDir;

const BUILT_INDEX_JSON: &str = include_str!("../fixtures/built_index.json");

#[tokio::test]
async fn revoked_items_are_purged_from_slices_cache_and_media_gc() {
    let dir = TempDir::new().unwrap();
    let direct = DirectServer::start().await;
    let dead_mirror = closed_base();

    let webp_hash = sha256_hex(WEBP_BYTES);
    let png_hash = sha256_hex(PNG_BYTES);

    let mut announce = make_item(
        "revoked-hero",
        "announce",
        "2026-12-01T10:00:00Z",
        "hero-v1",
        "Hero",
        "Hero body.",
    );
    announce["media"] = json!([{
        "path": "media/hero.webp",
        "sha256": webp_hash,
        "size": WEBP_BYTES.len(),
        "width": 320,
        "height": 200,
        "role": "hero"
    }]);
    let banner = make_item(
        "revoked-banner",
        "banner",
        "2026-12-01T11:00:00Z",
        "banner-v1",
        "Outage",
        "Working on it.",
    );
    let mut chat = make_item(
        "kept-chat",
        "chat",
        "2026-12-01T09:00:00Z",
        "chat-v1",
        "Kept",
        "Still here.",
    );
    chat["media"] = json!([{
        "path": "media/cover.png",
        "sha256": png_hash,
        "size": PNG_BYTES.len(),
        "width": 200,
        "height": 200,
        "role": "cover"
    }]);

    let hero_hash = announce["hash"].as_str().unwrap().to_owned();
    direct.put(
        &format!("{REV}/news/revoked-hero/media/hero.webp"),
        WEBP_BYTES,
    );
    direct.put(&format!("{REV}/news/kept-chat/media/cover.png"), PNG_BYTES);
    direct.set_index(&make_index(
        REV,
        vec![announce.clone(), banner.clone(), chat.clone()],
        vec![],
    ));

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| cfg.clock = clock,
        |_| {},
    )
    .await;
    rig.news.refresh(true).await;

    wait_until("both media files cached", || {
        dir.path()
            .join(format!("news/media/{webp_hash}.webp"))
            .exists()
            && dir
                .path()
                .join(format!("news/media/{png_hash}.png"))
                .exists()
    })
    .await;
    assert_eq!(
        rig.news.announcement().item.as_ref().unwrap().id,
        "revoked-hero"
    );
    assert_eq!(
        rig.news.banner().item.as_ref().unwrap().id,
        "revoked-banner"
    );
    assert_eq!(rig.news.feed().items.len(), 2);

    direct.set_index(&make_index(
        REV_2,
        vec![announce, banner, chat],
        vec![
            json!({ "id": "revoked-hero", "hash": hero_hash }),
            json!({ "id": "revoked-banner", "hash": "*" }),
        ],
    ));
    rig.news.refresh(true).await;

    assert!(rig.news.announcement().item.is_none());
    assert!(rig.news.banner().item.is_none());
    assert_eq!(rig.news.feed().items.len(), 1);
    assert_eq!(rig.news.feed().items[0].id, "kept-chat");
    assert!(
        !dir.path()
            .join(format!("news/media/{webp_hash}.webp"))
            .exists()
    );
    assert!(
        dir.path()
            .join(format!("news/media/{png_hash}.png"))
            .exists()
    );

    let saved: Value =
        serde_json::from_slice(&fs::read(dir.path().join("news/index.json")).unwrap()).unwrap();
    assert_eq!(saved["rev"], REV_2);

    rig.shutdown().await;
}

#[test]
fn parses_index_built_by_desktop_build_mjs_into_expected_items() {
    let raw: Value = serde_json::from_str(BUILT_INDEX_JSON).unwrap();
    let index = parse_index(&raw).expect("built_index.json must parse");
    let ids: Vec<&str> = index.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "discord-server-2025-04",
            "good-announce",
            "good-banner",
            "good-chat"
        ]
    );
    let discord = &index.items[0];
    assert_eq!(discord.text.len(), 7);
    assert_eq!(discord.actions.len(), 1);
    assert_eq!(discord.actions[0].id, "join-discord");

    let announce = &index.items[1];
    assert!(announce.also_in_chat);
    assert_eq!(announce.priority, 40);
    assert_eq!(announce.style.accent, "#7aa2ff");
    assert_eq!(announce.style.tone, NewsTone::Promo);
    assert!(announce.target.strict_lang);
    assert_eq!(announce.media.len(), 1);
    assert_eq!(announce.media[0].role, NewsMediaRole::Hero);

    let banner = &index.items[2];
    assert!(!banner.also_in_chat);
    assert!(!banner.style.dismissible);
    assert_eq!(banner.priority, 80);
    assert_eq!(banner.style.tone, NewsTone::Outage);

    let chat = &index.items[3];
    assert_eq!(chat.text.len(), 7);
    assert_eq!(chat.media.len(), 1);
    assert_eq!(chat.media[0].role, NewsMediaRole::Cover);
    assert_eq!(chat.actions.len(), 1);
}

#[tokio::test]
async fn real_chat_news_item_populates_channel_total() {
    let dir = TempDir::new().unwrap();
    let direct = DirectServer::start().await;
    let dead_mirror = closed_base();

    let raw: Value = serde_json::from_str(BUILT_INDEX_JSON).unwrap();
    let discord = raw["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "discord-server-2025-04")
        .unwrap()
        .clone();
    let index = json!({
        "schema": 1,
        "generated": raw["generated"],
        "rev": raw["rev"],
        "items": [discord],
        "revoked": []
    });
    assert_eq!(parse_index(&index).unwrap().items.len(), 1);
    direct.set_index(&index);

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| cfg.clock = clock,
        |_| {},
    )
    .await;
    rig.news.refresh(true).await;

    assert!(rig.news.channel().total >= 1);
    assert_eq!(rig.news.feed().items.len(), 1);
    assert_eq!(rig.news.feed().items[0].id, "discord-server-2025-04");

    rig.shutdown().await;
}
