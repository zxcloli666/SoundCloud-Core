use super::*;
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paused_before_seeked_never_publishes_pre_seek_position() {
    let mut h = playing_harness(8.0, 2048).await;

    h.player.seek(4.0);
    h.player.pause();
    let before = h.player.clock();
    assert!((before.pos - 4.0).abs() < 0.05, "before={before:?}");
    assert!(!before.playing, "before={before:?}");

    h.deck.on_engine(Event::Paused);
    let after_paused = h.player.clock();
    assert!(
        (after_paused.pos - 4.0).abs() < 0.05,
        "Paused before Seeked overwrote clock: {after_paused:?}"
    );
    assert!(!after_paused.playing, "after_paused={after_paused:?}");

    h.deck.on_player(PlayerEvent::Seek(4.0));
    h.deck.on_player(PlayerEvent::Playing(false));
    h.deck.on_engine(Event::Seeked { position: 4.0 });
    let after_seeked = h.player.clock();
    assert!(
        (after_seeked.pos - 4.0).abs() < 0.05,
        "after_seeked={after_seeked:?}"
    );
    assert!(!after_seeked.playing);
    assert!((h.engine.position() - 4.0).abs() < 0.05);
    h.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_tick_between_seek_and_pause_never_reverts_clock() {
    let mut h = playing_harness(8.0, 2048).await;

    h.player.seek(4.0);
    h.deck.on_tick();
    h.player.pause();
    let paused = h.player.clock();
    assert!(
        (paused.pos - 4.0).abs() < 0.05,
        "stale tick reverted clock before pause: {paused:?}"
    );
    assert!(!paused.playing);

    h.deck.on_player(PlayerEvent::Seek(4.0));
    h.deck.on_player(PlayerEvent::Playing(false));
    let after = h.player.clock();
    assert!((after.pos - 4.0).abs() < 0.05, "after={after:?}");
    assert!(!after.playing);
    h.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_align_clock_start_never_reverts_backward_seek() {
    let mut h = playing_harness(8.0, 2048).await;

    h.player.seek(4.0);
    h.deck.on_player(PlayerEvent::Seek(4.0));
    let deadline = StdInstant::now() + Duration::from_secs(5);
    while h.engine.position() < 4.05 {
        assert!(StdInstant::now() < deadline, "engine did not play past 4s");
        tokio::task::yield_now().await;
    }

    h.player.seek(0.5);
    h.deck.align_clock_start();
    let clock = h.player.clock();
    assert!(
        (clock.pos - 0.5).abs() < 0.05,
        "stale align_clock_start reverted backward seek: {clock:?}"
    );
    h.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paused_seek_snaps_now_and_playing_seek_keeps_latency_start() {
    let mut h = playing_harness(8.0, 20_480).await;

    let before_play_seek = now_ms();
    h.player.seek(4.0);
    h.deck.on_player(PlayerEvent::Seek(4.0));
    let playing_clock = h.player.clock();
    assert!((playing_clock.pos - 4.0).abs() < 0.05);
    assert!(playing_clock.playing);
    assert!(
        playing_clock.at >= before_play_seek + 200,
        "playing seek lost latency offset: at={} before={before_play_seek}",
        playing_clock.at
    );

    h.player.pause();
    h.deck.on_player(PlayerEvent::Playing(false));
    h.player.seek(2.0);
    h.deck.on_player(PlayerEvent::Seek(2.0));
    let after_paused_seek = now_ms();
    let paused_clock = h.player.clock();
    assert!((paused_clock.pos - 2.0).abs() < 0.05);
    assert!(!paused_clock.playing);
    assert!(
        paused_clock.at <= after_paused_seek + 5,
        "paused seek delayed clock start: at={} now={after_paused_seek}",
        paused_clock.at
    );
    h.engine.stop();
}
