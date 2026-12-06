# sc-video

Per-track video selection (clip, loop, generated), range-cached MP4 downloading into `<cache_dir>/video` (`MAX_BYTES = 60 MiB`), live range serving while downloads are in flight, lookahead prefetch, host-claim and curtain arbitration, and audio-led drift/sync math. Does not decode or render video frames (the UI renders `<video>` where `video.now` says and follows `video.sync`) or persist `sc-store` docs.

## Wire it

- Needs: `sc-app`, `sc-i18n`, `sc-model`, `sc-net`, `sc-player`, `sc-rpc`, `sc-settings`.
- Ports: none (UI reports codec/reduced-motion state via `video.set_env`).
- Module order: register after `sc-net`, `sc-settings`, and `sc_player::bind`.

```rust
let video = sc_video::register(&mut builder, sc_video::Deps::new(
    net.clone(),
    player.clone(),
    settings.clone(),
));
```

## Owns

- Slices:
  - `video.now`: track, status (`off`/`no-codec`/`none`/`loading`/`ready`/`failed`), kind, `src` (`/m/video/<64-hex>.mp4`), loop flag, offset, place, cover opacity, winning host and owner slot id, fit (`cover`/`contain`), still mode, curtain (`shown`, `opaque`, `fadeMs`, `coverOpacity`, `loading`), `h264`.
  - `video.sync`: audio-led anchor (`track`, `positionS`, `atMs`, `rate`, `playing`, `seekEpoch`, `phase` `idle`/`waiting`/`active`/`ended`).
- Route: prefix `video` (`/m/video/<64-hex>.mp4`; 200/206/416/404, `video/mp4`, `Accept-Ranges: bytes`, `cache-control: no-store`, `x-content-type-options: nosniff`, no CORS).
- RPC methods (11): `video.fetch`, `video.ahead`, `video.cache_size`, `video.cache_clear`, `video.cache_enforce_limit`, `video.report`, `video.media_error`, `video.retry`, `video.claim`, `video.release`, `video.set_env`.
- Disk cache: `<cache_dir>/video/<64-hex>.mp4` (stale `.part` files swept on startup).
- Texts: `video` namespace in `sc-i18n` across all 7 languages.
- No families, events, streams, store docs, or legacy imports.

## Runs on its own

- `run::run`: reconciles `player.subscribe()`, `player.watch_clock()`, `player.now`, `player.preview`, `player.queue`, `player.deck`, `settings.core`, `window.state`, and curtain deadlines (300 ms fade, 250 ms load mark, 700 ms hold frame, 1500 ms end hold, 30 s stall, 30 s prefetch lookahead); computes sync hysteresis (0.15 s / 0.04 s settled, +-5% rate nudge up to 0.5 s, hard seek above 0.5 s).
- `loader::work`: download worker for active and prefetched reels (up to 3 tries, 500 ms check, 15 s headers timeout, 2 s hedge, 10 s chunk timeout).
- Drawing gate: while `App::drawing()` is `false`, sync wakeups, curtain timers, reconcile passes, and `video.now`/`video.sync` slice writes stop, and reconcile once when drawing turns `true`. Current-track video download and next-track video prefetch keep warming the disk cache so clips start immediately on show.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards or mobile ports; mobile UI calls `video.set_env { h264, reducedMotion }` with its codec capability.

## Test

```sh
cargo test -p sc-video
```
