use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_api::Api;
use sc_api::testing::{Reply, Server, app_builder, endpoints, net};
use serde_json::json;

use crate::{
    RecapActKind, RecapData, RecapDeps, RecapLoadArgs, RecapStatus, SLICE_KEY, build_acts,
    register_with_offset,
};

fn open_window_json() -> serde_json::Value {
    json!({
        "open": true,
        "activeYear": 2026,
        "serverTime": "2026-12-14T12:00:00Z",
        "opensAt": "2026-12-01T00:00:00Z",
        "closesAt": "2027-01-07T23:59:59Z"
    })
}

fn closed_window_json() -> serde_json::Value {
    json!({
        "open": false,
        "activeYear": null,
        "serverTime": "2027-01-08T00:01:00Z",
        "opensAt": "2027-12-01T00:00:00Z",
        "closesAt": "2028-01-07T23:59:59Z"
    })
}

fn track_ref_json(id: &str, title: &str) -> serde_json::Value {
    json!({
        "urn": format!("soundcloud:tracks:{id}"),
        "scTrackId": id,
        "title": title,
        "artistName": "Kuro",
        "artistUrn": "soundcloud:users:10",
        "artworkUrl": "https://img/1.jpg",
        "durationMs": 180000,
        "highlight": { "startMs": 48000, "lengthMs": 20000 }
    })
}

fn sample_payload(year: i32, ready: bool) -> serde_json::Value {
    let main_ref = track_ref_json("1", "Midnight Drift");
    let sound_twin = json!({
        "kind": "listener",
        "similarityPct": 91,
        "name": "Sora",
        "urn": "soundcloud:users:99",
        "avatarUrl": "https://img/s.jpg",
        "subtitleKey": "twinListenerRevealed",
        "isRevealed": true,
        "selfVisible": true,
        "twinHours": 142,
        "twinPlays": 1820,
        "twinPeakHour": 2,
        "twinRhythmKey": "nightOwl",
        "twinDesktopSinceYear": 2024,
        "twinPlatform": "macOS",
        "twinAuraHex": "#7c3aed",
        "sharedTracks": [main_ref.clone()],
        "giftTracks": [{
            "urn": "soundcloud:tracks:99",
            "scTrackId": "99",
            "title": "Hidden Gem",
            "artistName": "Kuro",
            "artistUrn": "soundcloud:users:10",
            "artworkUrl": null,
            "durationMs": 195000,
            "highlight": null,
            "plays": 47
        }]
    });
    json!({
        "year": year,
        "availableYears": [2026, 2025],
        "generatedAt": "2026-12-14T12:00:00Z",
        "window": open_window_json(),
        "minPlaysRequired": 20,
        "ready": ready,
        "totals": {
            "plays": 120,
            "listenedMs": 21600000,
            "minutes": 360,
            "hours": 6,
            "days": 0,
            "uniqueTracks": 40,
            "uniqueArtists": 15,
            "activeDays": 30,
            "avgCompletionPct": 84,
            "likesAdded": 18,
            "superlikesAdded": 2,
            "dislikesAdded": 1,
            "blockedArtistsCount": 0,
            "prevYear": { "year": 2025, "plays": 80, "minutes": 240, "playsDeltaPct": 50, "minutesDeltaPct": 50 }
        },
        "archetype": {
            "id": "night_owl",
            "dnaCode": "NO-26-4A9F",
            "accentHue": 222,
            "traits": ["midnight_listener", "loop_devotee"]
        },
        "topTracks": [{
            "urn": "soundcloud:tracks:1",
            "scTrackId": "1",
            "title": "Midnight Drift",
            "artistName": "Kuro",
            "artistUrn": "soundcloud:users:10",
            "artworkUrl": "https://img/1.jpg",
            "durationMs": 180000,
            "plays": 42,
            "listenedMs": 7200000,
            "avgCompletionPct": 95,
            "firstPlayedAt": "2026-01-12T00:00:00Z",
            "lastPlayedAt": "2026-12-10T00:00:00Z",
            "peakDay": "2026-06-15",
            "peakDayPlays": 9,
            "highlight": { "startMs": 48000, "lengthMs": 20000 },
            "desktopSharePct": 10.5,
            "desktopTotalPlays": 400,
            "scPlayCount": 12000,
            "releaseYear": 2024,
            "genre": "Electronic",
            "language": "en",
            "isLiked": true,
            "isSuperliked": true,
            "skipCount": 0,
            "hasVideo": true,
            "lyricLine": { "text": "lights blur past the glass", "timeMs": 50000, "language": "en" }
        }],
        "topArtists": [{
            "artistKey": "soundcloud:users:10",
            "canonicalId": null,
            "artistUrn": "soundcloud:users:10",
            "name": "Kuro",
            "avatarUrl": "https://img/a.jpg",
            "plays": 60,
            "listenedMs": 10000000,
            "uniqueTracks": 5,
            "shareOfPlaysPct": 50.0,
            "firstPlayedAt": "2026-01-12T00:00:00Z",
            "longestStreakDays": 7,
            "country": "JP",
            "monthlyListeners": 90000,
            "topTrackUrn": "soundcloud:tracks:1",
            "topTrackTitle": "Midnight Drift",
            "topTrackArtworkUrl": "https://img/1.jpg",
            "topTrackHighlight": { "startMs": 48000, "lengthMs": 20000 }
        }],
        "insights": {
            "dropTrap": {
                "track": main_ref.clone(),
                "momentMs": 55000,
                "rewindsCount": 11
            },
            "desktopCrown": {
                "track": main_ref.clone(),
                "userPlays": 42,
                "totalDesktopPlays": 400,
                "sharePct": 10.5,
                "isSoleListener": false
            },
            "secretObsession": null,
            "untouchableTrack": null,
            "loveAtFirstPlay": null,
            "skipReflex": null,
            "longestMarathon": null,
            "bingeDay": null,
            "recordDay": null,
            "longestStreak": null,
            "firstTrackOfYear": null,
            "lastTrackOfYear": null,
            "underground": {
                "undergroundScorePct": 65,
                "rarestGem": {
                    "track": main_ref.clone(),
                    "plays": 42,
                    "scPlayCount": 12000,
                    "artistMonthlyListeners": 90000
                }
            },
            "timeMachine": null,
            "geography": null,
            "contrast3amVsDay": {
                "nightSharePct": 44,
                "daySharePct": 56,
                "nightTrack": main_ref.clone(),
                "dayTrack": main_ref.clone(),
                "nightGenre": "Ambient",
                "dayGenre": "Electronic"
            }
        },
        "rhythm": {
            "listenerKind": "night",
            "kindSharePct": 44,
            "peakWeekday": 5,
            "peakHour": 23,
            "byHour": vec![0; 24],
            "byWeekday": vec![0; 7],
            "heatmap7x24": vec![0; 168]
        },
        "eras": [{
            "month": 1,
            "plays": 30,
            "minutes": 90,
            "topTrack": null,
            "topArtistName": "Kuro",
            "topGenre": "Electronic",
            "moodTag": "midnight_haze",
            "driftFromPrev": null
        }],
        "calendar": [],
        "sonic": {
            "diversityScore": 64,
            "mertCoverageCount": 12,
            "axes": [{ "id": "energy", "value": 72, "source": "mert" }],
            "galaxy": [{
                "urn": "soundcloud:tracks:1",
                "scTrackId": "1",
                "title": "Midnight Drift",
                "artistName": "Kuro",
                "artworkUrl": "https://img/1.jpg",
                "x": 0.25,
                "y": -0.4,
                "clusterId": 0,
                "plays": 42,
                "highlight": null
            }],
            "clusters": [],
            "opposites": null,
            "pivotMonth": null
        },
        "soundTwin": sound_twin,
        "quiz": {
            "topTrackChoices": [],
            "correctTrackUrn": "soundcloud:tracks:1",
            "topArtistChoices": [],
            "correctArtistKey": "soundcloud:users:10"
        },
        "badges": [{ "id": "night_owl", "tier": "gold", "value": "44%" }]
    })
}

#[test]
fn build_acts_filters_to_available_sections() {
    let data: RecapData = serde_json::from_value(sample_payload(2026, true)).expect("parse");
    let acts = build_acts(&data);
    assert_eq!(acts.first(), Some(&RecapActKind::Opening));
    assert_eq!(acts.last(), Some(&RecapActKind::ArchetypeFinale));
    assert!(acts.contains(&RecapActKind::TopArtist));
    assert!(acts.contains(&RecapActKind::TopTrack));
    assert!(acts.contains(&RecapActKind::SignatureMoment));
    assert!(acts.contains(&RecapActKind::NightVsDay));
    assert!(acts.contains(&RecapActKind::SoundTwin));
    assert!(acts.contains(&RecapActKind::TasteCoords));
    assert!(!acts.contains(&RecapActKind::QuizArtist));
    assert!(!acts.contains(&RecapActKind::TopTracks));
}

#[test]
fn build_acts_keeps_top_artist_and_top_lists_alongside_quizzes() {
    let mut raw = sample_payload(2026, true);
    let artist0 = raw["topArtists"][0].clone();
    let track0 = raw["topTracks"][0].clone();
    raw["topArtists"].as_array_mut().unwrap().push(artist0);
    raw["topTracks"].as_array_mut().unwrap().push(track0);
    raw["quiz"]["topArtistChoices"] = json!([
        { "artistKey": "a", "name": "Kuro", "avatarUrl": null },
        { "artistKey": "b", "name": "Sora", "avatarUrl": null }
    ]);
    raw["quiz"]["topTrackChoices"] = json!([
        { "urn": "soundcloud:tracks:1", "title": "Midnight Drift", "artistName": "Kuro", "artworkUrl": null },
        { "urn": "soundcloud:tracks:2", "title": "Dawn", "artistName": "Sora", "artworkUrl": null }
    ]);
    let data: RecapData = serde_json::from_value(raw).expect("parse");
    let acts = build_acts(&data);
    assert!(acts.contains(&RecapActKind::QuizArtist));
    assert!(acts.contains(&RecapActKind::TopArtist));
    assert!(acts.contains(&RecapActKind::TopArtists));
    assert!(acts.contains(&RecapActKind::QuizTrack));
    assert!(acts.contains(&RecapActKind::TopTrack));
    assert!(acts.contains(&RecapActKind::TopTracks));
}

#[tokio::test]
async fn server_status_controls_window_and_load_caches_until_closed() {
    let dir = tempfile::tempdir().unwrap();
    let payload_body = serde_json::to_string(&sample_payload(2026, true)).unwrap();
    let open_status = serde_json::to_string(&open_window_json()).unwrap();
    let closed_status = serde_json::to_string(&closed_window_json()).unwrap();
    let status_calls = Arc::new(AtomicUsize::new(0));
    let recap_calls = Arc::new(AtomicUsize::new(0));
    let sc = status_calls.clone();
    let rc = recap_calls.clone();

    let server = Server::start(move |hit| {
        if hit.path == "/history/recap/twin-visibility" {
            return Reply::json(200, r#"{"visible":false}"#);
        }
        if hit.path == "/history/recap/status" {
            let n = sc.fetch_add(1, Ordering::SeqCst);
            return if n == 0 {
                Reply::json(200, &open_status)
            } else {
                Reply::json(200, &closed_status)
            };
        }
        if hit.path.starts_with("/history/recap") {
            let n = rc.fetch_add(1, Ordering::SeqCst);
            assert!(hit.path.contains("utcOffset=180"));
            if n == 0 {
                assert!(!hit.path.contains("year="));
                return Reply::json(200, &payload_body);
            }
            return Reply::json(403, r#"{"code":"recap_closed"}"#);
        }
        Reply::json(404, "{}")
    })
    .await;

    let net = net(dir.path());
    let mut builder = app_builder(dir.path());
    builder.slice(
        sc_auth::SLICE_KEY,
        json!({ "user": { "urn": "soundcloud:users:1" } }),
    );
    let api = Api::new(net, endpoints(&server.base, &server.base, &server.base));
    let handle = register_with_offset(&mut builder, RecapDeps { api }, Arc::new(|| 180));
    let app = builder.build();

    assert_eq!(handle.window_year(), None);

    let delay = handle.refresh_window(&app).await;
    assert!(delay.is_some());
    assert_eq!(handle.window_year(), Some(2026));
    assert_eq!(handle.state().status, RecapStatus::Idle);

    let first = handle.load(&app, None, false).await;
    assert_eq!(first.status, RecapStatus::Ready);
    assert_eq!(first.selected_year, Some(2026));
    assert_eq!(recap_calls.load(Ordering::SeqCst), 1);

    let cached = handle.load(&app, Some(2026), false).await;
    assert_eq!(cached.status, RecapStatus::Ready);
    assert_eq!(recap_calls.load(Ordering::SeqCst), 1);

    let state = handle.state();
    assert!(state.data.as_ref().unwrap().twin_visible);
    let twin = state.data.as_ref().unwrap().sound_twin.as_ref().unwrap();
    assert_eq!(twin.twin_hours, Some(142));
    assert_eq!(twin.twin_platform.as_deref(), Some("macOS"));
    assert_eq!(twin.twin_aura_hex.as_deref(), Some("#7c3aed"));
    assert_eq!(twin.gift_tracks[0].plays, Some(47));

    let visible = handle
        .set_twin_visibility(false)
        .await
        .expect("toggle twin visibility");
    assert!(!visible);
    assert!(!handle.state().data.as_ref().unwrap().twin_visible);
    assert!(
        !handle
            .state()
            .data
            .as_ref()
            .unwrap()
            .sound_twin
            .as_ref()
            .unwrap()
            .self_visible
    );

    let closed_after_force = handle.load(&app, Some(2026), true).await;
    assert_eq!(closed_after_force.status, RecapStatus::Closed);
    assert_eq!(closed_after_force.window_year, None);
    assert_eq!(recap_calls.load(Ordering::SeqCst), 2);

    let _ = handle.refresh_window(&app).await;
    assert_eq!(handle.state().status, RecapStatus::Closed);
    assert_eq!(handle.window_year(), None);

    let slice = app.store().get(SLICE_KEY).expect("slice");
    assert_eq!(slice.value["status"], json!("closed"));

    let _: RecapLoadArgs = serde_json::from_value(json!({})).expect("default args");
}

#[tokio::test]
async fn typescript_exports_recap_without_duplicate_type_names() {
    use std::collections::HashSet;

    let dir = tempfile::tempdir().unwrap();
    let closed = Server::closed().await;
    let net = net(dir.path());
    let mut builder = app_builder(dir.path());
    let api = Api::new(net, endpoints(&closed, &closed, &closed));
    register_with_offset(&mut builder, RecapDeps { api }, Arc::new(|| 0));
    let app = builder.build();

    let ts = app.typescript();

    for marker in [
        "\"recap.state\"",
        "\"recap.status\"",
        "\"recap.load\"",
        "\"recap.clear\"",
        "\"recap.set_twin_visibility\"",
        "RecapTwinVisibilityArgs",
        "RecapTwinVisibilityResponse",
        "RecapRepeatStreak",
        "RecapState",
        "RecapStatus",
        "RecapWindowStatus",
        "RecapActKind",
        "RecapData",
        "RecapLoadArgs",
        "RecapSonicDna",
        "RecapSoundTwin",
        "RecapQuiz",
    ] {
        assert!(ts.contains(marker), "missing {marker} in generated TS");
    }

    let mut seen = HashSet::new();
    for line in ts.lines() {
        let trimmed = line.trim_start();
        let name = trimmed
            .strip_prefix("export type ")
            .or_else(|| trimmed.strip_prefix("export interface "))
            .and_then(|rest| rest.split([' ', '=', '<', '{']).next());
        if let Some(name) = name {
            assert!(
                seen.insert(name.to_string()),
                "duplicate exported TS type: {name}"
            );
        }
    }
    assert!(seen.len() >= 35);
}
