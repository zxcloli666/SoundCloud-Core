# sc-player

Playback state machine, queue (shuffle, repeat, play next, origins, contexts, detached queue, autopilot continuation), sleep timer, and the `deck` runtime driving `sc-cache` and `sc-audio` (crossfade, preload, copy-race, stuck watchdog, fresh track metadata, history/listened/taste events, scrobbling, output device selection, preview player, and the `player.spectrum` stream). Does not manage EQ/effects DSP settings (`sc-sound`), scan local files (`sc-local`), or own library entity caches (`sc-library`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-audio`, `sc-auth`, `sc-cache`, `sc-model`, `sc-rpc`, `sc-scrobble`, `sc-settings`, `sc-store`.
- Ports to implement:
  - `LocalFiles` (`crates/sc-player/src/deck/local.rs`): `path`, `missing`, `duration` (optional; implemented by `sc_local::Local`).
  - Optional runtime hooks on `Player` (`crates/sc-player/src/inputs.rs`): `Director`, `TrackFilter` (`set_hidden`), `LikesFeed` (`set_all_likes`), `StartGate`.
- Module order: two-phase wiring:
  1. Call `sc_player::register(&mut builder, &store, &api, Timing::default())` after `sc-store`, `sc-api`, and `sc-settings`, before `sc-cache` and `sc-local`.
  2. Call `sc_player::bind(&mut builder, &player, Parts { ... })` after `sc-cache`, `sc-audio::Engine::start`, `sc-auth`, and (if used) `sc-scrobble` and `sc-local`, and before `sc-video`, `sc-sound`, `sc-library`, `sc-lyrics`, `sc-rooms`, and `sc-palette`.

```rust
let player = sc_player::register(&mut builder, &store, &api, sc_player::Timing::default())?;
sc_player::bind(&mut builder, &player, sc_player::Parts {
    engine: engine.clone(),
    cache: cache.clone(),
    auth: auth.clone(),
    scrobbler: Some(scrobbler),
    local: Some(Arc::new(local.clone())),
    pace: sc_player::Pace::default(),
});
```

## Owns

- Slices: `player.now`, `player.queue`, `player.clock`, `player.sleep`; added by `bind`: `player.deck`, `player.output`, `player.preview`.
- Events: `player.queue_ended`, `player.skipped`; added by `bind`: `player.notice`, `player.preview_ended`.
- Stream (added by `bind`): `player.spectrum` (64 little-endian `f32` values = 256 bytes, ~30 Hz only while subscribed).
- RPC methods from `register` (39):
  - Sleep: `sleep.start`, `sleep.at_track_end`, `sleep.cancel`.
  - Playback: `player.play`, `player.play_at`, `player.play_index`, `player.pause`, `player.resume`, `player.toggle`, `player.next`, `player.prev`, `player.seek`, `player.replace_track`.
  - Sound/A-B: `player.set_volume`, `player.reset_volume`, `player.toggle_mute`, `player.set_rate`, `player.reset_rate`, `player.set_pitch`, `player.reset_pitch`, `player.set_pitch_mode`, `player.ab_cycle`, `player.ab_nudge`, `player.ab_clear`.
  - Queue: `player.set_queue`, `player.queue_add`, `player.queue_add_next`, `player.queue_add_end`, `player.queue_set_origin`, `player.queue_remove`, `player.queue_move`, `player.queue_clear`, `player.queue_undo_clear`, `player.set_context`, `player.toggle_shuffle`, `player.set_shuffle`, `player.toggle_repeat`, `player.set_repeat`.
- RPC methods from `bind` (7): `player.cancel_load`, `output.list`, `output.set`, `preview.play`, `preview.stop`, `preview.pause`, `preview.set_volume`.
- Store docs: `player` (v1), `output` (unversioned).
- Legacy import: one-time import of `<data_dir>/sc-player.json` (Zustand v3 or v4).
- No families or routes.

## Runs on its own

- Spawned by `bind` (aborted on deck drop):
  - Deck loop: ticks every 250 ms (`pace.tick`), handles preload (800 ms delay), copy-race (10 s), slow-load notice (60 s), seek report (700 ms), stuck watchdog (halts after 3 skips), crossfade scheduling, and 1 s clock resync.
  - Output watcher: restores saved output on start and follows `engine.subscribe()` device events.
  - Preview runner: reacts to `player.subscribe()` and `engine.preview().subscribe()` (400 ms settle).
  - Spectrum pump: subscribes to `engine.subscribe_spectrum()` only while `App::drawing()` is `true` and `player.spectrum` has listeners.
- On-demand tasks: sleep timer (1 s idle, 250 ms track-end, 100 ms steps during the final 15 s quadratic fade), autopilot top-up (180 ms delay; retries at 1 s, 3 s, 8 s), and taste write wait (2 s).
- Drawing gate: while `App::drawing()` is `false`, periodic `player.clock` slice writes and the `player.spectrum` FFT pump stop (in-memory `Player::clock()` and `Player::watch_clock()` stay exact and flush once when drawing turns `true`). Audio output, decode, crossfade, gapless/silence skip, queue advance, preload, wave top-up, sleep timer, history/taste events, and scrobble hooks never stop.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile may pass `local: None` (or a `LocalFiles` impl) and `scrobbler: None` if unused; `output.list`/`output.set` mirror `sc-audio` devices.

## Test

```sh
cargo test -p sc-player
```
