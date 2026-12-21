use crate::common;

use std::fs;

use common::{DirectServer, NOW_MS, REV, Rig, TestClock, closed_base, make_index, make_item};
use sc_news::DISCORD_NEWS_ID;
use serde_json::{Value, json};
use tempfile::TempDir;

#[tokio::test]
async fn legacy_v0_v1_and_g7_v1_migrate_to_v2_with_discord_read_and_dismissed() {
    for case in ["legacy_v0", "legacy_v1", "g7_v1"] {
        let dir = TempDir::new().unwrap();
        let direct = DirectServer::start().await;
        let dead_mirror = closed_base();

        match case {
            "legacy_v0" => {
                let legacy = json!({
                    "state": {
                        "permanentlyDismissed": [DISCORD_NEWS_ID, 42, "", null, DISCORD_NEWS_ID, "old-ann"]
                    },
                    "version": 0
                });
                fs::write(dir.path().join("news.json"), legacy.to_string()).unwrap();
            }
            "legacy_v1" => {
                let legacy = json!({
                    "state": { "dismissed": ["old-ann", 7, "old-ann"] },
                    "version": 1
                });
                fs::write(dir.path().join("news.json"), legacy.to_string()).unwrap();
            }
            "g7_v1" => {
                fs::create_dir_all(dir.path().join("state")).unwrap();
                fs::write(
                    dir.path().join("state/news.json"),
                    json!({
                        "version": 1,
                        "value": { "dismissed": ["old-ann"] }
                    })
                    .to_string(),
                )
                .unwrap();
            }
            _ => unreachable!(),
        }

        direct.set_index(&make_index(
            REV,
            vec![
                make_item(
                    DISCORD_NEWS_ID,
                    "chat",
                    "2025-04-01T00:00:00Z",
                    "discord-v1",
                    "Discord",
                    "Join Discord.",
                ),
                make_item(
                    "old-ann",
                    "announce",
                    "2026-12-01T10:00:00Z",
                    "old-ann-v1",
                    "Old hero",
                    "Already dismissed.",
                ),
            ],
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

        assert!(rig.news.announcement().item.is_none(), "{case}");
        assert_eq!(rig.news.channel().unread, 0, "{case}");
        assert!(rig.news.feed().items.iter().all(|m| m.read), "{case}");
        rig.shutdown().await;

        let saved: Value =
            serde_json::from_str(&fs::read_to_string(dir.path().join("state/news.json")).unwrap())
                .unwrap();
        assert_eq!(saved["version"], 2, "{case}");
        let dismissed = saved["value"]["dismissed"].as_array().unwrap();
        let read_ids = saved["value"]["read_ids"].as_array().unwrap();
        assert!(dismissed.contains(&json!(DISCORD_NEWS_ID)), "{case}");
        assert!(dismissed.contains(&json!("old-ann")), "{case}");
        assert!(read_ids.contains(&json!(DISCORD_NEWS_ID)), "{case}");
    }
}
