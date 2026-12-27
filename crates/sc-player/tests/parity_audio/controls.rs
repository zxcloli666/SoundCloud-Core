use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sc_app::Change;
use sc_cache::{Ask, Priority};
use sc_player::{DECK_KEY, NOTICE_EVENT};
use serde_json::json;

use crate::rig::{
    HttpReply, RATE, build_rig, drain, join_wav, measure_rms, slice, start_server, track, until,
    wait_rms, wav,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn normalize_volume_setting_toggles_playback_gain_on_a_playing_deck() {
    let clip = Arc::new(wav(12.0, 440.0, 0.04));
    let clip_ref = clip.clone();
    let server = start_server(move |_, path, _, _| {
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            HttpReply::redirect("/audio/1".into())
        } else if path == "/audio/1" {
            HttpReply::wav((*clip_ref).clone())
        } else {
            HttpReply::not_found()
        }
    })
    .await;

    let rig = build_rig(server, None, true, Duration::from_secs(60)).await;
    let mut reference = rig.engine.master().attach_reference().unwrap();
    rig.player.set_volume(80.0);
    rig.player.play(track(1, 12_000), None, None);
    until("track 1 playing", || {
        let d = slice(&rig.app, DECK_KEY);
        d["file"] == "soundcloud:tracks:1" && d["loading"] == false && rig.engine.is_playing()
    })
    .await;

    drain(&mut reference);
    wait_rms(&mut reference, 4_000, "normalized gain", |v| v > 0.05).await;
    let normalized = measure_rms(&mut reference, 4_000, 16_000).await;

    let mut events = rig.engine.subscribe();
    rig.app
        .dispatch("settings.patch", json!({ "normalize_volume": false }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if matches!(events.recv().await, Ok(sc_audio::Event::Loaded { .. })) {
                break;
            }
        }
    })
    .await
    .expect("deck did not reload after normalizeVolume toggled");
    until("reloaded playing", || rig.engine.is_playing()).await;

    drain(&mut reference);
    let unnormalized = measure_rms(&mut reference, 10_000, 16_000).await;
    assert!(
        normalized > unnormalized * 2.0,
        "expected normalized RMS ({normalized}) > 2x unnormalized ({unnormalized})"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn preview_set_volume_changes_level_and_pins_against_main_volume() {
    let clip = Arc::new(wav(12.0, 440.0, 0.4));
    let clip_ref = clip.clone();
    let server = start_server(move |_, path, _, _| {
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            HttpReply::redirect("/audio/2".into())
        } else if path == "/audio/2" {
            HttpReply::wav((*clip_ref).clone())
        } else {
            HttpReply::not_found()
        }
    })
    .await;

    let rig = build_rig(server, None, true, Duration::from_secs(60)).await;
    let mut reference = rig.engine.master().attach_reference().unwrap();
    rig.cache
        .ensure("soundcloud:tracks:2", &Ask::default(), Priority::Playback)
        .await
        .unwrap();
    rig.player.set_volume(100.0);

    rig.app
        .dispatch(
            "preview.play",
            json!({ "urn": "soundcloud:tracks:2", "kind": "moment" }),
        )
        .await
        .unwrap();
    drain(&mut reference);
    wait_rms(&mut reference, 4_000, "audible preview", |v| v > 0.05).await;
    let initial = measure_rms(&mut reference, 4_000, 6_000).await;
    assert!(initial > 0.05, "expected audible preview, got {initial}");

    rig.player.set_volume(20.0);
    drain(&mut reference);
    wait_rms(
        &mut reference,
        4_000,
        "unpinned preview to track main volume",
        |v| v < initial * 0.4,
    )
    .await;
    let tracked_low = measure_rms(&mut reference, 4_000, 6_000).await;
    assert!(
        tracked_low < initial * 0.4,
        "expected unpinned preview to track main volume ({tracked_low} vs {initial})"
    );

    rig.app
        .dispatch("preview.set_volume", json!({ "volume": 0.9 }))
        .await
        .unwrap();
    drain(&mut reference);
    wait_rms(
        &mut reference,
        4_000,
        "preview.set_volume to raise output",
        |v| v > tracked_low * 3.0,
    )
    .await;
    let pinned_loud = measure_rms(&mut reference, 4_000, 6_000).await;
    assert!(
        pinned_loud > tracked_low * 3.0,
        "expected preview.set_volume to raise output ({pinned_loud} vs {tracked_low})"
    );

    rig.player.set_volume(0.0);
    drain(&mut reference);
    let after_main_zero = measure_rms(&mut reference, 16_000, 6_000).await;
    assert!(
        (after_main_zero - pinned_loud).abs() < pinned_loud * 0.25,
        "pinned preview volume was overwritten by main volume ({after_main_zero} vs {pinned_loud})"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn crossfade_curve_setting_drives_deck_crossfade_gain_profile() {
    let silent = Arc::new(wav(6.0, 0.0, 0.0));
    let tone = Arc::new(wav(6.0, 440.0, 0.5));

    let run = |curve: &'static str| {
        let silent = silent.clone();
        let tone = tone.clone();
        async move {
            let server = start_server(move |_, path, _, _| {
                if let Some(rest) = path.strip_prefix("/tracks/")
                    && rest.ends_with("/stream")
                {
                    let id = if rest.contains('2') { "2" } else { "1" };
                    return HttpReply::redirect(format!("/audio/{id}"));
                }
                if path == "/audio/1" {
                    return HttpReply::wav((*silent).clone());
                }
                if path == "/audio/2" {
                    return HttpReply::wav((*tone).clone());
                }
                HttpReply::not_found()
            })
            .await;

            let rig = build_rig(server, None, true, Duration::from_secs(60)).await;
            let mut reference = rig.engine.master().attach_reference().unwrap();
            rig.app
                .dispatch(
                    "settings.patch",
                    json!({
                        "normalize_volume": false,
                        "crossfade_sec": 2,
                        "crossfade_curve": curve,
                    }),
                )
                .await
                .unwrap();
            rig.player.set_volume(75.0);
            rig.cache
                .ensure("soundcloud:tracks:2", &Ask::default(), Priority::Playback)
                .await
                .unwrap();

            let t1 = track(1, 6_000);
            let t2 = track(2, 6_000);
            rig.player.play(t1.clone(), Some(vec![t1, t2]), None);
            until("track 1 playing", || {
                let d = slice(&rig.app, DECK_KEY);
                d["file"] == "soundcloud:tracks:1" && d["loading"] == false
            })
            .await;

            rig.player.seek(3.7);
            until("crossfade started", || rig.engine.is_crossfading()).await;
            drain(&mut reference);
            measure_rms(&mut reference, 0, (RATE as usize * 5) / 10).await
        }
    };

    let (equal_power, smooth) = tokio::join!(run("equal_power"), run("smooth"));
    assert!(
        equal_power > smooth * 1.25,
        "expected equal_power crossfade ({equal_power}) > smooth ({smooth})"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trailing_silence_skip_advances_deck_without_early_end_refetch() {
    let audio1_hits = Arc::new(AtomicUsize::new(0));
    let hits_ref = audio1_hits.clone();
    let silence = Duration::from_secs(60);
    let clip1 = Arc::new(join_wav(
        &wav(1.2, 440.0, 0.4),
        &wav(silence.as_secs_f32(), 0.0, 0.0),
    ));
    let clip2 = Arc::new(wav(3.0, 330.0, 0.3));

    let server = start_server(move |_, path, _, _| {
        if let Some(rest) = path.strip_prefix("/tracks/")
            && rest.ends_with("/stream")
        {
            let id = if rest.contains('2') { "2" } else { "1" };
            return HttpReply::redirect(format!("/audio/{id}"));
        }
        if path == "/audio/1" {
            hits_ref.fetch_add(1, Ordering::SeqCst);
            return HttpReply::wav((*clip1).clone());
        }
        if path == "/audio/2" {
            return HttpReply::wav((*clip2).clone());
        }
        HttpReply::not_found()
    })
    .await;

    let rig = build_rig(server, None, true, Duration::from_secs(60)).await;
    rig.app
        .dispatch("settings.patch", json!({ "skip_silence": true }))
        .await
        .unwrap();
    let mut bus = rig.app.store().bus().subscribe();

    let t1 = track(1, 62_000);
    let t2 = track(2, 3_000);
    let started = Instant::now();
    rig.player.play(t1.clone(), Some(vec![t1, t2]), None);

    until("track 2 plays after silence skip", || {
        let d = slice(&rig.app, DECK_KEY);
        d["file"] == "soundcloud:tracks:2" && d["loading"] == false
    })
    .await;

    assert!(started.elapsed() < silence / 2);
    assert_eq!(audio1_hits.load(Ordering::SeqCst), 1);
    while let Ok(change) = bus.try_recv() {
        if let Change::Event(ev) = change
            && &*ev.name == NOTICE_EVENT
        {
            assert_ne!(ev.payload["kind"], "file_damaged");
        }
    }
}
