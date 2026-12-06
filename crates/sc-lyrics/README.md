# sc-lyrics

Track lyrics fetching, polling, LRC and word-tag parsing, per-track timing offsets, user-submitted own lyrics with offline sync retries, LRCLIB search (`find`), active lyric line/word and timed comments tracking against `sc-player`, and a `watch` feed for Discord's current lyric line. Does not render lyrics UI or talk to Discord IPC directly (`scd-discord` reads `Lyrics::discord_line`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-library`, `sc-model`, `sc-player`, `sc-rpc`, `sc-settings`, `sc-store`.
- Ports: none.
- Module order: register after `sc-store`, `sc-api`, `sc-auth`, `sc-settings`, `sc_player::bind`, and `sc-library`.

```rust
let lyrics = sc_lyrics::register(&mut builder, &store, sc_lyrics::Parts {
    api: api.clone(),
    auth: auth.clone(),
    player: player.clone(),
    settings: settings.clone(),
    library: library.clone(),
    timing: sc_lyrics::Timing::default(),
})?;
```

## Owns

- Slices: `lyrics.active`, `lyrics.comments`, `lyrics.find`.
- Family: `lyrics:` (`LyricsEntry`, 24-entry LRU).
- Event: `lyrics.notice` (`LyricsNotice`).
- RPC methods (16): `lyrics.open`, `lyrics.close`, `lyrics.retry`, `lyrics.follow`, `lyrics.follow_comments`, `lyrics.set_offset`, `lyrics.step_offset`, `lyrics.check`, `lyrics.edit_text`, `lyrics.paste`, `lyrics.reset`, `lyrics.find_open`, `lyrics.find_type`, `lyrics.find_retry`, `lyrics.find_close`, `lyrics.find_use`.
- Store docs: `lyrics_offset` (v1), `own_lyrics` (v1, `Duration::ZERO` write throttle).
- Legacy imports: one-time imports of `<data_dir>/sc-lyrics-offset.json` (v1) and `<data_dir>/sc-own-lyrics.json` (v1).
- No streams or routes.

## Runs on its own

- `run::run`: driven by `player.subscribe()`, `player.watch_clock()`, `settings.core`, `auth.state`, comment updates, `auth.subscribe()`, and `api.hosts()` (no 1 Hz clock dependency); sleeps until the exact next lyric, word, or comment boundary (2 ms slack, capped at 3600 s).
- On-demand tasks: pending lyrics poll (3 s for 30 s, then 10 s up to 180 s; 30 s background; 1 s retry), own-lyrics upload retry (30 s, plus sign-in/host-recovery flush), and `find` search debounce (450 ms, 300 s cache TTL).
- Drawing gate: while `App::drawing()` is `false`, lyrics fetches, active-line timers, and `lyrics.*` slice writes stop and catch up once on show. When Discord lyrics are enabled (`set_discord(true)`), `discord_line()` keeps fetching and updating quietly on line boundaries with zero slice writes; own-lyrics upload retries also keep running.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports (mobile can pass custom `Timing` in `Parts`).

## Test

```sh
cargo test -p sc-lyrics
```
