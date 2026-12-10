use crate::common;

use common::{
    DirectServer, NOW_MS, REV, REV_2, Rig, TestClock, closed_base, make_index, make_item,
    sha256_hex,
};
use serde_json::{Value, json};
use tempfile::TempDir;

#[tokio::test]
async fn announce_banner_and_chat_lifecycles_follow_surface_rules() {
    let dir = TempDir::new().unwrap();
    let direct = DirectServer::start().await;
    let dead_mirror = closed_base();

    let mut hero_hi = make_item(
        "hero-high",
        "announce",
        "2026-12-01T10:00:00Z",
        "hero-hi-v1",
        "High hero",
        "First hero.",
    );
    hero_hi["priority"] = json!(80);

    let mut hero_lo = make_item(
        "hero-low",
        "announce",
        "2026-12-01T11:00:00Z",
        "hero-lo-v1",
        "Low hero",
        "Second hero.",
    );
    hero_lo["priority"] = json!(20);
    hero_lo["alsoInChat"] = json!(false);

    let mut locked_banner = make_item(
        "locked-banner",
        "banner",
        "2026-12-01T12:00:00Z",
        "locked-v1",
        "Major outage",
        "Cannot dismiss.",
    );
    locked_banner["priority"] = json!(90);
    locked_banner["style"]["dismissible"] = json!(false);

    let mut soft_banner = make_item(
        "soft-banner",
        "banner",
        "2026-12-01T12:05:00Z",
        "soft-v1",
        "Minor notice",
        "Can dismiss.",
    );
    soft_banner["priority"] = json!(50);

    let old_chat = make_item(
        "ancient-chat",
        "chat",
        "2025-01-01T00:00:00Z",
        "ancient-v1",
        "Old post",
        "Published over 30 days ago.",
    );
    let fresh_chat = make_item(
        "fresh-chat",
        "chat",
        "2026-12-01T12:00:00Z",
        "fresh-v1",
        "Fresh post",
        "Published recently.",
    );

    direct.set_index(&make_index(
        REV,
        vec![
            hero_hi.clone(),
            hero_lo.clone(),
            locked_banner.clone(),
            soft_banner.clone(),
            old_chat.clone(),
            fresh_chat.clone(),
        ],
        vec![],
    ));

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| cfg.clock = clock.clone(),
        |_| {},
    )
    .await;
    rig.news.refresh(true).await;

    let feed = rig.news.feed();
    assert_eq!(feed.items.len(), 3);
    assert_eq!(feed.items[0].id, "ancient-chat");
    assert!(feed.items[0].read);
    assert_eq!(feed.items[1].id, "hero-high");
    assert!(!feed.items[1].read);
    assert_eq!(feed.items[2].id, "fresh-chat");
    assert!(!feed.items[2].read);
    assert_eq!(rig.news.channel().unread, 2);
    assert_eq!(feed.first_unread_id.as_deref(), Some("hero-high"));

    assert_eq!(
        rig.news.announcement().item.as_ref().unwrap().id,
        "hero-high"
    );
    rig.app
        .dispatch("news.mark_seen", json!({ "id": "hero-high" }))
        .await
        .unwrap();
    assert_eq!(
        rig.news.announcement().item.as_ref().unwrap().id,
        "hero-high"
    );

    rig.app
        .dispatch("news.dismiss", json!({ "id": "hero-high" }))
        .await
        .unwrap();
    assert_eq!(
        rig.news.announcement().item.as_ref().unwrap().id,
        "hero-low"
    );
    assert_eq!(rig.news.channel().unread, 1);

    rig.app
        .dispatch("news.mark_seen", json!({ "id": "hero-low" }))
        .await
        .unwrap();
    assert_eq!(
        rig.news.announcement().item.as_ref().unwrap().id,
        "hero-low"
    );

    assert_eq!(rig.news.banner().item.as_ref().unwrap().id, "locked-banner");
    rig.app
        .dispatch("news.dismiss", json!({ "id": "locked-banner" }))
        .await
        .unwrap();
    assert_eq!(rig.news.banner().item.as_ref().unwrap().id, "locked-banner");

    rig.app
        .dispatch("news.dismiss", json!({ "id": "fresh-chat" }))
        .await
        .unwrap();
    assert_eq!(rig.news.feed().items.len(), 3);

    rig.app
        .dispatch("news.mark_read", Value::Null)
        .await
        .unwrap();
    assert_eq!(rig.news.channel().unread, 0);

    let mid_session_hero = make_item(
        "mid-session-hero",
        "announce",
        "2026-12-02T12:00:00Z",
        "mid-v1",
        "Later launch",
        "Should wait until next boot.",
    );
    direct.set_index(&make_index(
        REV_2,
        vec![
            hero_hi.clone(),
            hero_lo.clone(),
            soft_banner.clone(),
            old_chat.clone(),
            fresh_chat.clone(),
            mid_session_hero.clone(),
        ],
        vec![],
    ));
    rig.news.refresh(true).await;

    assert_eq!(
        rig.news.announcement().item.as_ref().unwrap().id,
        "hero-low"
    );
    assert_eq!(rig.news.channel().unread, 1);
    assert_eq!(rig.news.banner().item.as_ref().unwrap().id, "soft-banner");

    rig.app
        .dispatch("news.dismiss", json!({ "id": "soft-banner" }))
        .await
        .unwrap();
    assert!(rig.news.banner().item.is_none());

    let mut updated_soft = soft_banner.clone();
    updated_soft["hash"] = json!(sha256_hex(b"soft-v2"));
    updated_soft["text"]["en"]["title"] = json!("Updated ETA");
    direct.set_index(&make_index(
        REV_2,
        vec![
            hero_hi,
            hero_lo,
            updated_soft,
            old_chat,
            fresh_chat,
            mid_session_hero,
        ],
        vec![],
    ));
    rig.news.refresh(true).await;
    assert_eq!(
        rig.news.banner().item.as_ref().unwrap().title,
        "Updated ETA"
    );

    rig.shutdown().await;

    let restarted = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| cfg.clock = clock,
        |_| {},
    )
    .await;
    assert_eq!(
        restarted.news.announcement().item.as_ref().unwrap().id,
        "mid-session-hero"
    );
    assert_eq!(restarted.news.channel().unread, 1);
    restarted.shutdown().await;
}
