# sc-cache

Audio track download and caching layer over `sc-net`, `sc-api`, and `sc-auth`: quality ladder across storage, API, direct, HLS, and anonymous sources (SQ/HQ/UQ), pins, bulk offline saves, LRU and played eviction, tagged export via `Transcoder`, and the persisted `offline` track index. Does not decode or play audio (`sc-audio`, `sc-player`) and does not embed FFmpeg or private HLS decryption (delegated through ports).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-model`, `sc-net`, `sc-rpc`, `sc-store`.
- Ports to implement:
  - `Transcoder` (`crates/sc-cache/src/ports.rs`): `state`, `mp3_supported`, `to_m4a`, `probe_duration_ms`, `export` (optional; `None` disables transcode and export).
  - `Decryptor` (`crates/sc-cache/src/ports.rs`): `decrypt_segment` (optional; `None` disables encrypted HLS segments).
- Module order: register after `sc-net`, `sc-api`, `sc-auth`, `sc-store`, `sc-settings`, and `sc_player::register` (for `player.playing()`), and before `sc_player::bind`, `sc-library`, and `sc-diag-app`.

```rust
let cache = sc_cache::register(&mut builder, sc_cache::Deps {
    net: net.clone(),
    api: api.clone(),
    auth: auth.clone(),
    store: store.clone(),
    bases: sc_cache::Bases::default(),
    roots: None,
    transcoder: None,
    decryptor: None,
    prefs,
    playing: player.playing(),
})?;
```

## Owns

- Slices: `cache.saved`, `cache.forge` (`TranscodeStatus`, updated on transcoder state changes, transcode start/finish, incoming staging/removal, cache remove/clear, and eviction), `cache.offline`, `cache.bulk`.
- Family: `download:` (`DownloadProgress`).
- RPC methods (30): `cache.ensure`, `cache.upgrade`, `cache.save_offline`, `cache.pinned`, `cache.mark_played`, `cache.is_cached`, `cache.info`, `cache.path`, `cache.preload`, `cache.size`, `cache.liked_size`, `cache.clear`, `cache.remove`, `cache.demote_liked`, `cache.clear_liked`, `cache.list`, `cache.inventory`, `cache.enforce_limit`, `cache.purge_played`, `cache.bulk_start`, `cache.bulk_status`, `cache.bulk_cancel`, `cache.transcode_status`, `cache.mp3_supported`, `cache.offline_tracks`, `cache.offline_liked_tracks`, `cache.offline_save_order`, `cache.offline_remember_collection`, `cache.offline_forget_collection`, `cache.offline_kept`.
- Broadcast event (`Cache::subscribe()`): `CacheEvent::RequestFailed`.
- Store doc: `offline` (v1, `OfflineIndex`).
- Cache dirs (default under `<cache_dir>`): `audio`, `audio_liked`, `audio_incoming`.
- Legacy import: one-time import of `<data_dir>/offline-index.json` when `offline.json` does not exist yet.
- No `sc-app` events, streams, or routes.

## Runs on its own

- `watch_premium`: reacts to `auth.subscribe()` (`AuthChange::Premium`).
- `watch_transcoder` (when `transcoder` is `Some`): recovers `audio_incoming` files when `TranscoderState::Ready` arrives.
- `audio_loop`: runs cache limit/eviction maintenance on start, every 60 s while `App::drawing()` is `true`, on drawing gain, and 800 ms after `prefs` changes while drawing.
- `image_loop`: trims `sc-net` image cache after 30 s, then every 15 min while `App::drawing()` is `true`, and 800 ms after `image_limit_mb` changes while drawing.
- On-demand workers: preloads (up to 20 parallel), bulk downloads (up to 4 parallel), background HQ upgrades (1), and transcodes (up to 2 parallel, 30 s incoming grace).
- Drawing gate: while `App::drawing()` is `false`, periodic `audio_loop` and `image_loop` maintenance wakeups sleep and run one catch-up pass when drawing turns `true`. Audio downloads, preloads, offline cache writes (`save_offline`, bulk downloads), and transcodes never stop. `cache.forge` is written on events only (no new timer), so it needs no drawing gate.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile may pass `transcoder: None` (skipping FFmpeg) and provide a `Decryptor` if encrypted HLS streams are needed.

## Test

```sh
cargo test -p sc-cache
```
