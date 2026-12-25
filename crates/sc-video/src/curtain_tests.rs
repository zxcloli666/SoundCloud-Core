use std::time::Duration;

use sc_settings::VideoPlace;
use tokio::time::Instant;

use crate::curtain::{Claims, CurtainState, CurtainTiming};
use crate::types::{VideoFit, VideoHost};

#[test]
fn claims_rank_player_view_over_player_over_room() {
    let mut claims = Claims::default();
    assert_eq!(
        claims.owner(VideoPlace::Background),
        (None, VideoHost::PlayerBackground, VideoFit::Cover)
    );
    claims.claim("bg".into(), VideoHost::AppBackground);
    assert_eq!(
        claims.owner(VideoPlace::Background),
        (Some("bg".into()), VideoHost::AppBackground, VideoFit::Cover)
    );
    claims.claim("a".into(), VideoHost::Room);
    assert_eq!(
        claims.owner(VideoPlace::Background),
        (Some("a".into()), VideoHost::Room, VideoFit::Cover)
    );
    claims.claim("b".into(), VideoHost::PlayerCover);
    assert_eq!(
        claims.owner(VideoPlace::Background),
        (Some("b".into()), VideoHost::PlayerCover, VideoFit::Cover)
    );
    claims.claim("c".into(), VideoHost::PlayerView);
    assert_eq!(
        claims.owner(VideoPlace::Background),
        (Some("c".into()), VideoHost::PlayerView, VideoFit::Contain)
    );
    claims.release("c");
    assert_eq!(
        claims.owner(VideoPlace::Background),
        (Some("b".into()), VideoHost::PlayerCover, VideoFit::Cover)
    );
    claims.release("b");
    claims.release("a");
    assert_eq!(
        claims.owner(VideoPlace::Background),
        (Some("bg".into()), VideoHost::AppBackground, VideoFit::Cover)
    );
}

#[tokio::test(start_paused = true)]
async fn curtain_fades_in_sets_opaque_and_holds_frame_on_buffer() {
    let timing = CurtainTiming::default();
    let mut state = CurtainState::default();
    let t0 = Instant::now();

    let out = state.evaluate(
        t0,
        true,
        false,
        true,
        VideoHost::PlayerBackground,
        0.3,
        timing,
    );
    assert!(!out.view.shown);
    assert!(!out.view.loading);
    assert_eq!(out.view.cover_opacity, 1.0);

    tokio::time::advance(Duration::from_millis(260)).await;
    let out = state.evaluate(
        Instant::now(),
        true,
        false,
        true,
        VideoHost::PlayerBackground,
        0.3,
        timing,
    );
    assert!(out.view.loading);

    state.on_report(Instant::now(), true, false, true, timing);
    let out = state.evaluate(
        Instant::now(),
        true,
        false,
        true,
        VideoHost::PlayerBackground,
        0.3,
        timing,
    );
    assert!(out.view.shown);
    assert!(!out.view.opaque);
    assert!(!out.view.loading);
    assert_eq!(out.view.fade_ms, 300);
    assert_eq!(out.view.cover_opacity, 1.0);

    tokio::time::advance(Duration::from_millis(300)).await;
    let out = state.evaluate(
        Instant::now(),
        true,
        false,
        true,
        VideoHost::PlayerBackground,
        0.3,
        timing,
    );
    assert!(out.view.opaque);
    assert_eq!(out.view.cover_opacity, 0.3);

    state.on_report(Instant::now(), false, true, true, timing);
    let out = state.evaluate(
        Instant::now(),
        true,
        false,
        true,
        VideoHost::PlayerBackground,
        0.3,
        timing,
    );
    assert!(out.view.shown);

    tokio::time::advance(Duration::from_millis(700)).await;
    let out = state.evaluate(
        Instant::now(),
        true,
        false,
        true,
        VideoHost::PlayerBackground,
        0.3,
        timing,
    );
    assert!(!out.view.shown);
    assert!(!out.view.opaque);
    assert_eq!(out.view.cover_opacity, 1.0);
}
