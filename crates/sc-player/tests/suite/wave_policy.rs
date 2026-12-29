use crate::common::{Script, ids, page, rig, status, track, urn};
use sc_api::testing::Reply;
use sc_model::Track;
use sc_player::{QueueContext, QueueContextKind, TasteKind, TasteNote, WaveAsk, WaveSeed};
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;

fn song(id: i64, artist: i64) -> Track {
    let mut t = track(id);
    t.user.id = artist;
    t.user.urn = format!("soundcloud:users:{artist}");
    t.user.username = format!("artist {artist}");
    t
}

fn ask() -> WaveAsk {
    WaveAsk {
        seed: WaveSeed::User,
        cursor: None,
        limit: 20,
        moments: false,
    }
}

#[tokio::test]
async fn wave_dedups_reposts_versions_ids_and_dislikes_without_banning_namesakes() {
    let rig = rig(Script::default()).await;
    let mut original = song(2, 20);
    original.title = "Northern lights".into();
    let mut remix = song(1, 20);
    remix.title = "Northern lights (Guest RMX)".into();
    let mut alias = original.clone();
    alias.urn = "2".into();
    let mut unrelated = song(3, 30);
    unrelated.title = original.title.clone();
    let mut long = song(4, 40);
    long.duration = 3_600_000;
    rig.player.set_disliked(HashSet::from(["5".into()]));
    let picks = rig.player.wave_picks(
        vec![remix, original, alias, unrelated, long, song(5, 50)],
        &[],
        false,
    );
    assert_eq!(picks.iter().map(|t| t.id).collect::<Vec<_>>(), [2, 3, 4]);
}

#[tokio::test]
async fn wave_skip_penalty_and_positive_feedback_change_order() {
    let rig = rig(Script::default()).await;
    let player = &rig.player;
    player.play(song(1, 10), None, None);
    let picks = || player.wave_picks(vec![song(2, 10), song(3, 20), song(1, 10)], &[], false);
    player.note_taste(TasteNote {
        kind: TasteKind::Skip,
        urn: urn(1),
        share: Some(0.03),
    });
    let skipped = picks();
    assert_eq!(skipped[0].id, 3);
    assert!(!skipped.iter().any(|t| t.id == 1));
    player.note_taste(TasteNote {
        kind: TasteKind::Superlike,
        urn: urn(1),
        share: None,
    });
    assert_eq!(picks()[0].id, 2);
    player.reset_wave_profile();
    player.note_taste(TasteNote {
        kind: TasteKind::FullPlay,
        urn: urn(1),
        share: Some(0.97),
    });
    assert_eq!(picks()[0].id, 2);
}

#[tokio::test]
async fn wave_respects_language_profile_recent_history_and_language_switch() {
    let rig = rig(Script::default()).await;
    let make = |id, lang: &str| {
        let mut t = song(id, id);
        t.language = Some(lang.into());
        t
    };
    let seeds = (20..30).map(|id| (make(id, "en"), 7)).collect();
    rig.player.seed_wave(seeds, HashSet::from([urn(3)]));
    let picks = || {
        rig.player.wave_picks(
            vec![make(1, "ru"), make(2, "en-US"), make(3, "en")],
            &[],
            false,
        )
    };
    assert_eq!(picks()[0].id, 2);
    rig.settings(json!({"soundwave_languages":["ru"]})).await;
    assert_eq!(picks().iter().map(|t| t.id).collect::<Vec<_>>(), [1]);
}

#[tokio::test]
async fn wave_long_session_has_no_id_loops_and_spreads_artists_across_pages() {
    let rig = rig(Script::default()).await;
    let mut queued = Vec::new();
    let mut ids = HashSet::new();
    for round in 0..40 {
        let pool = (1..=24).map(|i| song(i + round * 12, i % 9)).collect();
        let picks = rig.player.wave_picks(pool, &queued, false);
        assert!(picks.len() >= 8);
        for t in picks {
            assert!(ids.insert(t.id));
            let last = queued.iter().rev();
            assert!(last.clone().take(3).all(|p| p.user.id != t.user.id));
            assert!(last.take(10).filter(|p| p.user.id == t.user.id).count() < 2);
            queued.push(Arc::new(t));
        }
    }
    assert!(queued.len() >= 480);
}

#[tokio::test]
async fn wave_rerank_preserves_manual_next_end_current_and_back_history() {
    let rig = rig(Script::default()).await;
    let player = &rig.player;
    let context = QueueContext {
        kind: QueueContextKind::Wave,
        id: None,
    };
    player.play(
        song(1, 1),
        Some((1..=7).map(|i| song(i, i)).collect()),
        Some(context),
    );
    player.next();
    player.add_next(vec![song(8, 8), song(9, 9)]);
    player.add_end(vec![song(10, 10)]);
    player.set_disliked(HashSet::from([urn(4)]));
    player.rerank_home_wave();
    assert_eq!(ids(&player.tracks()), [1, 2, 8, 9, 3, 5, 6, 7, 10]);
    assert_eq!(player.queue().index, Some(1));
    assert_eq!(player.queue().play_next, 2);
    player.next();
    assert_eq!(player.current().unwrap().id, 8);
}

#[tokio::test]
async fn wave_hydrates_urn_only_and_ignores_invalid_envelopes_in_order() {
    let batch = json!({"tracks":[{"urn":urn(9)},{"id":"9"},{"id":7,"track":track(6)},{"id":10,"track":track(10)}]});
    let rig = rig(Script::default()
        .on(
            "/recommendations/wave",
            [Reply::json(200, &batch.to_string())],
        )
        .on("/tracks", [page([9], false)]))
    .await;
    let batch = rig.player.try_wave(ask()).await.unwrap();
    assert_eq!(
        batch.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        [9, 10]
    );
    assert_eq!(rig.hits("/tracks"), 1);
}

#[tokio::test]
async fn wave_rejection_does_not_retry_authentication_errors() {
    let rig = rig(Script::default().on("/recommendations/wave", [status(403)])).await;
    assert_eq!(
        rig.player.try_wave(ask()).await.unwrap_err().status(),
        Some(403)
    );
    assert_eq!(rig.hits("/recommendations/wave"), 1);
}

#[tokio::test]
async fn wave_resolves_a_single_retry_on_service_recovery() {
    let rig = rig(Script::default().on(
        "/recommendations/wave",
        [status(503), crate::common::wave([7])],
    ))
    .await;
    let batch = rig.player.try_wave(ask()).await.unwrap();
    assert_eq!(batch.tracks[0].id, 7);
    assert_eq!(rig.hits("/recommendations/wave"), 2);
}

#[tokio::test]
async fn wave_disliked_work_stays_out_until_undo_and_missing_metadata_does_not_hide_others() {
    let rig = rig(Script::default()).await;
    let player = &rig.player;
    let t = song(12, 31);
    player.set_disliked(HashSet::from([urn(12)]));
    player.note_track_taste(
        TasteNote {
            kind: TasteKind::Dislike,
            urn: t.urn.clone(),
            share: None,
        },
        Some(&t),
    );
    let mut copy = song(13, 44);
    copy.title = "artist 31 - track 12 (slowed)".into();
    let mut missing = song(14, 32);
    missing.enrichment = Some(serde_json::from_value(json!({"availability":"not_found"})).unwrap());
    assert!(
        player
            .wave_picks(vec![copy.clone(), missing], &[], false)
            .is_empty()
    );
    player.set_disliked(HashSet::new());
    assert_eq!(player.wave_picks(vec![copy], &[], false)[0].id, 13);
}
