# sc-video

Per-track video selection, range-cached download and serving, lookahead prefetch, curtain and host ownership rules, and audio-led sync. The UI puts a `<video>` element where `video.now` says and follows `video.sync`.

```rust
let video = sc_video::register(&mut builder, sc_video::Deps::new(net, player, settings));
```

Register `sc-net`, `sc-settings`, and `sc-player` (plus `sc-cache` if used) before `sc-video`. Cache files live under `<cache_dir>/video` (`<sha256>.mp4`); incomplete `.part` files are swept on startup and never served directly.

## Slices

| key | value |
| --- | --- |
| `video.now` | what to show: track, status (`off`/`no-codec`/`none`/`loading`/`ready`/`failed`), kind, route url `/m/video/<id>`, loop flag, offset, place, cover opacity, winning host and owner slot id, object fit (`cover`/`contain`), still mode, curtain (`shown`, `opaque`, `fadeMs`, `coverOpacity`, `loading`), h264 flag |
| `video.sync` | audio-led sync anchor: track, `positionS`, `atMs`, `rate`, `playing`, `seekEpoch`, `phase` (`idle`/`waiting`/`active`/`ended`) |

Slices are written only when a visible field changes. Routine 1 s player clock ticks and in-bounds drift reports do not bump slice versions.

## Route

Mounted at prefix `video` (`/m/video/<64-hex>.mp4`). Answers 200, 206 (`Content-Range`, `Accept-Ranges: bytes`), 416, and 404 for unknown or non-hex names. Streams bytes as they land while a download is still in flight; never emits `access-control-allow-origin`; sets `cache-control: no-store` and `x-content-type-options: nosniff`.

## Methods

- `video.fetch {url}` -> `/m/video/<name>`
- `video.ahead {url}` -> `()`
- `video.cache_size` -> bytes (`u64`)
- `video.cache_clear` -> removed count (`u32`)
- `video.cache_enforce_limit {limitMb}` -> freed bytes (`u64`)
- `video.report {track, positionS, durationS, ready, buffering}` -> `()`
- `video.media_error {track, reason}` -> `()`
- `video.retry {track?}` -> `()`
- `video.claim {id, host}` / `video.release {id}` -> `()`
- `video.set_env {h264?, reducedMotion?}` -> `()`

## Sync and drift

The UI computes `target = positionS + (now - atMs) / 1000 * rate` when `seekEpoch` changes, applies `playbackRate = rate`, and toggles `play()` / `pause()` from `playing`. It reports `{track, positionS, durationS, ready, buffering}` on media events and every ~500 ms while playing. Rust handles clip offsets (`Waiting` / `Active` / `Ended`), loop wrapping with circular seam drift, hysteresis hold (`0.15 s` / `0.04 s` settled), `+-5%` rate nudges up to `0.5 s`, and hard seeks above `0.5 s`.

## Texts

Namespace `video` in `sc-i18n` in all 7 languages (`en`, `ru`, `tr`, `ko`, `pt`, `es`, `fr`). `status_label`, `kind_label`, and `badge_label` resolve the localized labels.

## Tests

```sh
cargo test -p sc-video
```
