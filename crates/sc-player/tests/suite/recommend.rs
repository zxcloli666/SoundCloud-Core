use crate::common;

use std::time::Duration;

use common::{Script, rig_with, settle, timing, wave, wave_path};
use sc_api::Call;
use sc_api::testing::{Gate, Reply};
use sc_player::{Timing, WaveAsk, WaveSeed};

fn ask() -> WaveAsk {
    WaveAsk {
        seed: WaveSeed::Track("soundcloud:tracks:1".into()),
        cursor: None,
        limit: 5,
        moments: false,
    }
}

#[tokio::test]
async fn a_wave_fetch_waits_for_taste_writes_in_flight() {
    let gate = Gate::closed();
    let script = Script::default()
        .on("/events", [Reply::json(200, "{}").until(&gate)])
        .on(&wave_path(1), [wave([2, 3])]);
    let timing = Timing {
        taste_wait: Duration::from_secs(600),
        ..timing()
    };
    let rig = rig_with(script, timing).await;
    rig.player.send_taste(Call::post("/events"));
    let player = rig.player.clone();
    let fetch = tokio::spawn(async move { player.wave(ask()).await });
    settle("taste write sent", || rig.hits("/events") == 1).await;
    assert_eq!(rig.hits(&wave_path(1)), 0);
    assert!(!fetch.is_finished());
    gate.open();
    let batch = fetch.await.unwrap();
    let ids: Vec<i64> = batch.tracks.iter().map(|track| track.id).collect();
    assert_eq!(ids, vec![2, 3]);
    assert_eq!(rig.hits(&wave_path(1)), 1);
}

#[tokio::test]
async fn a_wave_fetch_stops_waiting_for_a_stuck_taste_write() {
    let gate = Gate::closed();
    let script = Script::default()
        .on("/events", [Reply::json(200, "{}").until(&gate)])
        .on(&wave_path(1), [wave([2])]);
    let timing = Timing {
        taste_wait: Duration::from_millis(50),
        ..timing()
    };
    let rig = rig_with(script, timing).await;
    rig.player.send_taste(Call::post("/events"));
    assert_eq!(rig.player.wave(ask()).await.tracks.len(), 1);
    assert_eq!(rig.hits("/events"), 1);
}

#[tokio::test]
async fn wave_sends_constructor_params_only_when_non_default() {
    let script = Script::default().on("/recommendations/wave", [wave([10]), wave([11])]);
    let rig = rig_with(script, timing()).await;

    let user_ask = WaveAsk {
        seed: WaveSeed::User,
        cursor: None,
        limit: 10,
        moments: false,
    };
    rig.player.wave(user_ask.clone()).await;
    let first = &rig.server.hits()[0].path;
    assert!(!first.contains("discovery="), "{first}");
    assert!(!first.contains("popularity="), "{first}");
    assert!(!first.contains("versions="), "{first}");
    assert!(!first.contains("anchor="), "{first}");
    assert!(!first.contains("seed_tracks="), "{first}");
    assert!(!first.contains("seed_artists="), "{first}");
    assert!(!first.contains("no_remixes="), "{first}");

    rig.settings(serde_json::json!({
        "soundwave_discovery": 0.85,
        "soundwave_popularity": 0.2,
        "soundwave_versions": "originals",
        "soundwave_anchor": "custom",
        "soundwave_seed_tracks": [{ "id": "soundcloud:tracks:1", "title": "T1" }],
        "soundwave_seed_artists": [{ "id": "soundcloud:users:2", "title": "A2" }],
    }))
    .await;
    rig.player.wave(user_ask).await;
    let second = &rig.server.hits()[1].path;
    assert!(second.contains("discovery=0.85"), "{second}");
    assert!(second.contains("popularity=0.20"), "{second}");
    assert!(second.contains("versions=originals"), "{second}");
    assert!(second.contains("no_remixes=true"), "{second}");
    assert!(second.contains("anchor=custom"), "{second}");
    assert!(
        second.contains("seed_tracks=soundcloud%3Atracks%3A1"),
        "{second}"
    );
    assert!(
        second.contains("seed_artists=soundcloud%3Ausers%3A2"),
        "{second}"
    );
}

#[tokio::test]
async fn wave_preview_rpc_merges_draft_overrides_with_prefs() {
    let preview_body = serde_json::json!({ "tracks": [], "pool_size": 42 }).to_string();
    let script = Script::default().on(
        "/recommendations/wave/preview",
        [
            Reply::json(200, &preview_body),
            Reply::json(200, &preview_body),
        ],
    );
    let rig = rig_with(script, timing()).await;
    rig.settings(serde_json::json!({
        "soundwave_languages": ["ru"],
        "soundwave_discovery": 0.75,
        "soundwave_versions": "no_remixes",
    }))
    .await;

    let out = rig
        .app
        .dispatch(
            "player.wave_preview",
            serde_json::json!({
                "popularity": 0.15,
                "anchor": "custom",
                "seed_tracks": ["t1", { "id": "t2", "title": "T2" }],
                "seed_artists": ["a1"],
                "limit": 6
            }),
        )
        .await
        .unwrap();
    assert_eq!(out["pool_size"], 42);
    let first = &rig.server.hits()[0].path;
    assert!(
        first.starts_with("/recommendations/wave/preview?"),
        "{first}"
    );
    assert!(first.contains("limit=6"), "{first}");
    assert!(first.contains("languages=ru"), "{first}");
    assert!(first.contains("discovery=0.75"), "{first}");
    assert!(first.contains("popularity=0.15"), "{first}");
    assert!(first.contains("versions=no_remixes"), "{first}");
    assert!(first.contains("no_remixes=true"), "{first}");
    assert!(first.contains("anchor=custom"), "{first}");
    assert!(first.contains("seed_tracks=t1%2Ct2"), "{first}");
    assert!(first.contains("seed_artists=a1"), "{first}");

    rig.app
        .dispatch("player.wave_preview", serde_json::Value::Null)
        .await
        .unwrap();
    let second = &rig.server.hits()[1].path;
    assert!(second.contains("discovery=0.75"), "{second}");
    assert!(!second.contains("popularity="), "{second}");
    assert!(!second.contains("anchor="), "{second}");
}

#[tokio::test]
async fn wave_and_preview_send_extended_v2_params_and_clear_cluster() {
    let preview_body = serde_json::json!({ "tracks": [], "pool_size": 12 }).to_string();
    let script = Script::default()
        .on("/recommendations/wave", [wave([10])])
        .on(
            "/recommendations/wave/preview",
            [
                Reply::json(200, &preview_body),
                Reply::json(200, &preview_body),
            ],
        );
    let rig = rig_with(script, timing()).await;
    rig.settings(serde_json::json!({
        "soundwave_vibe": "late night",
        "soundwave_energy": 0.9,
        "soundwave_mood": 0.2,
        "soundwave_focus": 0.8,
        "soundwave_source_balance": 0.1,
        "soundwave_era": "fresh",
        "soundwave_duration": "short",
        "soundwave_vocals": "instrumental",
        "soundwave_exclude_genres": ["metal"],
        "soundwave_exclude_languages": ["de"],
        "soundwave_avoid_tracks": [{ "id": "t9", "title": "T9" }],
        "soundwave_avoid_artists": [{ "id": "a9", "title": "A9" }],
        "soundwave_cluster": 2
    }))
    .await;

    rig.player
        .wave(WaveAsk {
            seed: WaveSeed::User,
            cursor: None,
            limit: 10,
            moments: false,
        })
        .await;
    let wave_hit = &rig.server.hits()[0].path;
    assert!(wave_hit.contains("vibe=late+night"), "{wave_hit}");
    assert!(wave_hit.contains("energy=0.90"), "{wave_hit}");
    assert!(wave_hit.contains("mood=0.20"), "{wave_hit}");
    assert!(wave_hit.contains("focus=0.80"), "{wave_hit}");
    assert!(wave_hit.contains("source_balance=0.10"), "{wave_hit}");
    assert!(wave_hit.contains("era=fresh"), "{wave_hit}");
    assert!(wave_hit.contains("duration=short"), "{wave_hit}");
    assert!(wave_hit.contains("vocals=instrumental"), "{wave_hit}");
    assert!(wave_hit.contains("exclude_genres=metal"), "{wave_hit}");
    assert!(wave_hit.contains("exclude_languages=de"), "{wave_hit}");
    assert!(wave_hit.contains("avoid_tracks=t9"), "{wave_hit}");
    assert!(wave_hit.contains("avoid_artists=a9"), "{wave_hit}");
    assert!(wave_hit.contains("cluster=2"), "{wave_hit}");

    rig.app
        .dispatch(
            "player.wave_preview",
            serde_json::json!({
                "vibe": "deep focus",
                "cluster": 1,
                "avoid_tracks": ["t11", { "id": "t12", "title": "T12" }]
            }),
        )
        .await
        .unwrap();
    let preview_hit = &rig.server.hits()[1].path;
    assert!(preview_hit.contains("vibe=deep+focus"), "{preview_hit}");
    assert!(preview_hit.contains("cluster=1"), "{preview_hit}");
    assert!(
        preview_hit.contains("avoid_tracks=t11%2Ct12"),
        "{preview_hit}"
    );

    rig.app
        .dispatch(
            "player.wave_preview",
            serde_json::json!({ "clear_cluster": true }),
        )
        .await
        .unwrap();
    let cleared_hit = &rig.server.hits()[2].path;
    assert!(!cleared_hit.contains("cluster="), "{cleared_hit}");

    let ts = rig.app.typescript();
    assert!(ts.contains("cluster?: number"), "{ts}");
    assert!(ts.contains("clear_cluster?: boolean"), "{ts}");
}
