# sc-scrobble

Last.fm and ListenBrainz scrobbling over `sc-net` and `sc-store`: account management, persistent offline retry queue (up to 3000 entries per service), Last.fm browser auth and polling, ListenBrainz token connect, and playback threshold tracking for now-playing and scrobble submission. Does not subscribe to `sc-player` directly (the player deck calls `track_started`, `playback`, and `track_ended` on `Scrobbler`).

## Wire it

- Needs: `sc-app`, `sc-model`, `sc-net`, `sc-rpc`, `sc-settings`, `sc-store`.
- Ports: consumes `sc_app::Opener` (`crates/sc-app/src/ports.rs`) to open the Last.fm auth page (falls back to `AuthPhase::Manual { url }` if opening fails).
- Module order: register after `sc-net`, `sc-store`, and `sc-settings`, before `sc_player::bind` (pass `Some(scrobbler)` in `sc_player::Parts::scrobbler`).

```rust
let scrobbler = sc_scrobble::register(
    &mut builder,
    net.clone(),
    &store,
    sc_scrobble::ScrobbleConfig::default(),
)?;
```

## Owns

- Slices: `scrobble.state` (`ScrobbleStatus`), `scrobble.live` (`Live`).
- RPC methods (9): `scrobble.status`, `scrobble.refresh`, `scrobble.disconnect`, `scrobble.now_playing`, `scrobble.submit`, `scrobble.lastfm_auth_start`, `scrobble.lastfm_auth_finish`, `scrobble.lastfm_auth_cancel`, `scrobble.listenbrainz_connect`.
- Store doc: `scrobble` (unversioned, accounts + queue).
- Legacy imports: one-time import of `<data_dir>/scrobble_accounts.json` and `<data_dir>/scrobble_queue.json`.
- No families, events, streams, or routes.

## Runs on its own

- Queue flush loop: sleeps 20 s (`first_flush`), then flushes queued scrobbles every 120 s (`flush_every`).
- Settings follower: event-driven watcher on `settings.core` (`scrobbleEnabled`, `scrobbleNowPlaying`).
- On-demand tasks: Last.fm auth poller (every 3 s up to 300 s timeout) and now-playing/enqueue submission tasks. All persistent tasks abort on drop.
- Drawing gate: while `App::drawing()` is `false`, `scrobble.live` slice writes stop and reconcile once on show. Playback threshold tracking, now-playing pings, scrobble submissions, and retry queue flushes never stop.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile provides `sc-app`'s `Opener` (or renders the `AuthPhase::Manual { url }` link for Last.fm auth).

## Test

```sh
cargo test -p sc-scrobble
```
