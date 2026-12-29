# Composing Core on mobile

How an Android or iOS app builds on SoundCloud Core today: which crates to pick, the order to register them, which platform ports to implement, and how slices, RPCs, routes, and streams reach the UI.

## What exists today vs planned

- **Available now for mobile**:
  - [`sc-mobile-ffi`](../crates/sc-mobile-ffi) is the unified modular UniFFI 0.32 + zero-copy C ABI library for Android (`dev.scnative.mobile`) and iOS (`ScMobile`) with `lite` and `media` feature profiles (see the `sc-mobile-ffi` section below).
  - [`sc-chat-ffi`](../crates/sc-chat-ffi/README.md) ships Android AAR (`dev.scnative.chat`) and iOS XCFramework (`ScChat`) UniFFI packages wrapping `sc-chat` and `sc-chat-runtime` (see [chat-mobile.md](chat-mobile.md)).
  - [`sc-recognize-ffi`](../crates/sc-recognize-ffi) ships UniFFI bindings (`dev.scnative.recognize` / `ScRecognize`) for hybrid audio recognition over `sc-audio-fp` (see [recognize-mobile.md](recognize-mobile.md)).
- **Platform-neutral Rust crates**: every crate under `crates/` is CI-checked for Android (`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`, API 24) and iOS (`aarch64-apple-ios`, `aarch64-apple-ios-sim`). Note that `sc-audio` uses `audiopus`, so real Android/iOS builds must provide a target-compiled `libopus` (CI points `OPUS_LIB_DIR` at an empty directory for `cargo check`).
- **Planned (`sc-app-ffi`)**: step 7 of the rewrite plan adds a UniFFI wrapper over `sc-app` (following the `sc-chat-ffi` pattern) so Kotlin and Swift apps can embed the full Core kit without writing a custom Rust FFI crate. Until `sc-app-ffi` lands, a mobile app that wants the full kit builds a thin Rust crate that composes `sc-app` and bridges `Feed` + `dispatch` to Kotlin/Swift.

## Picking crates

Every Core crate is opt-in ("as a constructor"). Minimal playback + library stack:

- **Foundation**: [`sc-model`](../crates/sc-model/README.md), [`sc-store`](../crates/sc-store/README.md), [`sc-settings`](../crates/sc-settings/README.md), [`sc-i18n`](../crates/sc-i18n/README.md), [`sc-rpc`](../crates/sc-rpc/README.md), [`sc-app`](../crates/sc-app/README.md).
- **Networking & auth**: [`sc-fingerprint`](../crates/sc-fingerprint/README.md), [`sc-net`](../crates/sc-net/README.md), [`sc-api`](../crates/sc-api/README.md), [`sc-auth`](../crates/sc-auth/README.md), optional [`sc-netcheck`](../crates/sc-netcheck/README.md).
- **Audio, cache & library**: [`sc-audio`](../crates/sc-audio/README.md), [`sc-audio-fp`](../crates/sc-audio-fp), [`sc-recognize`](../crates/sc-recognize), [`sc-recognize-ffi`](../crates/sc-recognize-ffi), [`sc-cache`](../crates/sc-cache/README.md), [`sc-player`](../crates/sc-player/README.md), [`sc-sound`](../crates/sc-sound/README.md) (pure domain logic), [`sc-sound-app`](../crates/sc-sound-app/README.md) (`sc-app` integration), [`sc-library`](../crates/sc-library/README.md), optional [`sc-lyrics`](../crates/sc-lyrics/README.md), [`sc-palette`](../crates/sc-palette/README.md), [`sc-waveform`](../crates/sc-waveform/README.md), [`sc-video`](../crates/sc-video/README.md), [`sc-local`](../crates/sc-local/README.md), [`sc-scrobble`](../crates/sc-scrobble/README.md).
- **Social, commerce & utilities**: [`sc-notify`](../crates/sc-notify/README.md), [`sc-chat-wire`](../crates/sc-chat-wire/README.md), [`sc-chat`](../crates/sc-chat/README.md), [`sc-chat-media`](../crates/sc-chat-media/README.md), [`sc-chat-runtime`](../crates/sc-chat-runtime/README.md), [`sc-chat-app`](../crates/sc-chat-app/README.md), [`sc-link`](../crates/sc-link/README.md), [`sc-rooms`](../crates/sc-rooms/README.md), [`sc-import`](../crates/sc-import/README.md), [`sc-pay-card`](../crates/sc-pay-card/README.md), [`sc-pay`](../crates/sc-pay/README.md), [`sc-app-icon`](../crates/sc-app-icon/README.md), [`sc-news`](../crates/sc-news/README.md), [`sc-diag`](../crates/sc-diag/README.md), [`sc-diag-app`](../crates/sc-diag-app/README.md).

## Module registration order

Derived from Desktop `host/src/modules.rs` and `host/src/playback.rs`. Steps marked **desktop-only** are skipped on mobile (mobile replaces desktop OS integrations with its own platform services).

1. **Pre-builder**:
   - `sc_diag_app::boot(BootConfig::new(data_dir, log_dir, version))` (optional log sink + panic hook).
   - Construct `sc_app::Ports { window, opener, picker }` and `App::builder(config, runtime, ports)`.
   - Construct `Store::new(data_dir.join("state"), runtime)`.
2. **Core foundation**:
   - *(desktop-only: `scd_keychain::register`)* -> mobile uses Android Keystore / iOS Keychain for `Vault` and `TokenVault`.
   - `sc_settings::register(&mut builder, &store, locale)`
   - *(desktop-only: `scd_settings`, `scd_boot`, `pins::follow`)*
   - `sc_app_icon::register(&mut builder, deps)` (optional; mobile `AppIconDriver` sets `allows_custom() == false`)
   - *(desktop-only: `scd_autostart`, `scd_badge`, `scd_notify`, `scd_opener`, `scd_storage`)* -> mobile constructs its own `Arc<dyn Notifier>` and `Arc<dyn Badge>`.
3. **Network, API, auth & news**:
   - `Net::new(net_config)` -> `sc_net::register(&mut builder, &net)` -> optional `net.start_health_on(runtime)`.
   - *(desktop-only: `scd_wallpaper`, `scd_updater`)*
   - `Api::new(net, Endpoints::default())` -> `sc_api::register(&mut builder, &store, &api)`
   - `sc_auth::register(&mut builder, &store, &api)`
   - *(desktop-only: `scd_call`)*
   - `sc_netcheck::register(&mut builder, net, config)` (optional)
   - `sc_scrobble::register(&mut builder, net, &store, config)` (optional)
   - `sc_news::register(&mut builder, deps, config)` (optional)
4. **Playback & media (`host/src/playback.rs` order)**:
   - `sc_player::register(&mut builder, &store, &api, Timing::default())` (phase 1: queue and slices, produces `player.playing()` watch for `sc-cache`).
   - `sc_cache::register(&mut builder, deps)` (pass `roots: None`, `transcoder: None` on mobile unless bundling FFmpeg, `decryptor`, `prefs` watch from `settings`, `playing: player.playing()`).
   - `sc_local::register(&mut builder, &store, deps)` (optional; mobile plugs in a custom `LocalFs`).
   - `sc_audio::Engine::start(EngineConfig { cache_dir, silent: false })` and `builder.provide(engine.clone())`.
   - `sc_player::bind(&mut builder, &player, Parts { engine, cache, auth, scrobbler, local, pace })` (phase 2: deck, output, preview, spectrum).
   - `sc_video::register(&mut builder, sc_video::Deps::new(net, player, settings))` (optional).
   - `sc_waveform::register(&mut builder, net)` (optional).
   - `sc_sound_app::register(&mut builder, &store, Parts { player, settings, engine, auth })` (wraps pure `sc-sound` with `sc-app` slices, store docs, and reactive engine sync; apps without `sc-app` use `sc-sound` directly).
   - `sc_library::register(&mut builder, deps)`.
   - `sc_lyrics::register(&mut builder, &store, parts)` (optional).
5. **Diagnostics, import & payments**:
   - `sc_diag_app::register(&mut builder, config, deps)` (optional; *(desktop-only: `scd_diag`)*).
   - `sc_import::register(&mut builder, deps)` (optional).
   - `sc_pay::register(&mut builder, &net, &auth, &api, config)` (optional).
   - *(desktop-only: `scd_tray`)*
6. **Chat, links & rooms**:
   - *(desktop-only: `scd_chat`)*
   - `sc_chat_app::register(deps)(&mut builder)` (optional; set `wake: false` on mobile; if using `sc-chat-ffi` separately, omit `sc-chat-app` here).
   - `sc_link::register(&mut builder, &store, &api, &auth, sealed)` (pass `Some(chat.runtime().clone() as Arc<dyn sc_link::Sealed>)` when `sc-chat-app` is enabled, else `None`).
   - `sc_rooms::register(&mut builder, deps)` (optional; set `deps.chat = Some(chat)` when chat is enabled).
   - *(desktop-only: `scd_instance`, `scd_themes`)*
   - `sc_palette::register(&mut builder, Deps { net, player })` (optional).
   - *(desktop-only: `scd_hotkeys`, `scd_discord`, `scd_obs`, `scd_media_keys`, `scd_voice_agent`, and host `ui_*` view-model modules)*
7. **Build & post-build `bind`**:
   - `let app = builder.build();`
   - `sc_news::bind(&app)` (required if `sc-news` was registered, so action buttons filter against `app.has_method`).

## Ports mobile implements

| Trait | Defining file in Core | Mobile role |
|---|---|---|
| `sc_app::Window` | `crates/sc-app/src/ports.rs` | Stub returning `PortError` (desktop window buttons are unused on mobile) |
| `sc_app::Opener` | `crates/sc-app/src/ports.rs` | Open URLs in Custom Tabs / `ASWebAuthenticationSession` / system browser; `reveal_path` may return `PortError` |
| `sc_app::FilePicker` | `crates/sc-app/src/picker.rs` | Document/photo picker for chat attach, import lists, EQ files, or `sc_app::NoPicker` |
| `sc_notify::Notifier` | `crates/sc-notify/src/notifier.rs` | OS notifications + click routing (`NotificationManager` / `UNUserNotificationCenter`), or `NoopNotifier` |
| `sc_notify::Badge` | `crates/sc-notify/src/badge.rs` | App icon unread badge count, or `NoopBadge` |
| `sc_chat::KeyStore` | `crates/sc-chat/src/contracts/traits.rs` | 4 chat secrets in Android Keystore / iOS Keychain |
| `sc_chat_runtime::Vault` | `crates/sc-chat-runtime/src/vault.rs` | Policy wrapper over `KeyStore`; wrap with `sc_chat_runtime::PlainVault` |
| `sc_import::TokenVault` | `crates/sc-import/src/config.rs` | Per-account Yandex Music OAuth token in Keystore / Keychain (only if using `sc-import`) |
| `sc_app_icon::AppIconDriver` | `crates/sc-app-icon/src/driver.rs` | `allows_custom() -> false`; map preset id to activity-alias / `setAlternateIconName` (only if using `sc-app-icon`) |
| `sc_cache::Decryptor` | `crates/sc-cache/src/ports.rs` | AES-128 HLS segment decryptor (optional) |
| `sc_cache::Transcoder` | `crates/sc-cache/src/ports.rs` | Optional; pass `None` on mobile unless shipping FFmpeg |
| `sc_local::LocalFs` | `crates/sc-local/src/fs.rs` | Android SAF / iOS security-scoped file access (only if using `sc-local`) |
| `sc_net::SystemProxy` | `crates/sc-net/src/system_proxy.rs` | Optional OS proxy resolver (pass `None` to skip) |
| `sc_netcheck::probe::NetProbe` | `crates/sc-netcheck/src/probe.rs` | Optional OS network probe (pass `None` to skip) |
| `sc_pay::PayWindow` | `crates/sc-pay/src/window.rs` | Optional in-app 3DS/confirmation webview gated by `PayPageJudge` (omit for hosted/QR flows only) |
| `sc_pay_card::Fetch` | `crates/sc-pay-card/src/fetch.rs` | Optional; `sc-pay` defaults to `sc-net` direct transport |
| `sc_recognize::AudioCapturePort` | `crates/sc-recognize/src/ports.rs` | Optional; mobile can use `NoCapturePort` and push PCM via `Recognize::start_push` + `push_pcm_i16` / `push_pcm_f32`, or use `sc-recognize-ffi` directly |

## How slices, RPCs, routes, and streams reach the UI

The wire contract is documented in [rpc.md](rpc.md). A mobile host talks to the built `sc_app::App` directly in-process (no loopback HTTP server is needed unless serving media to a WebView):

- **RPC calls**:
  - JSON methods: `app.dispatch(method, args_json).await -> Result<Value, RpcError>`.
  - Binary methods (e.g., `chat.attach_data`): `app.dispatch_bytes(method, Raw { headers, body }).await -> Result<Value, RpcError>`.
- **Slices, families & events (`Feed`)**:
  - Open one feed per UI client: `let mut feed = app.feed(Scope::Main);`.
  - Subscribe to exact slice keys (`"player.now"`), family prefixes (`"track:"`), or event names (`"player.notice"`): `let snapshot = feed.subscribe(keys);` returns `ServerMsg::Snapshot`.
  - Unsubscribe with `feed.unsubscribe(&keys)`.
  - Drive `while let Some(msg) = feed.next().await` on a background task and forward `ServerMsg::Slice`, `ServerMsg::Event`, and lag-recovery `ServerMsg::Snapshot` messages to the UI store.
- **Media routes (`GET /m/<prefix>/<path>`)**:
  - Call `app.serve(prefix, Request { path, query, headers }).await -> Response` directly from a custom URL scheme / `WKURLSchemeHandler` / Android `WebViewAssetLoader` or native media data source (e.g., `img`, `asset`, `video`, `local`, `app_icon`, `chatmedia`, `news_media`).
- **Binary streams**:
  - Open `app.listen(Scope::Main, "player.spectrum")` only while a visualizer screen is visible; read `Bytes` frames from `Listener::next().await` and drop the `Listener` when leaving the screen so `sc-audio` stops the FFT thread.

## Lifecycle: screen off and on

Mobile keeps audio playing when the screen locks or the app moves to the background, without running drawing work. `sc-app` owns the shared drawing gate (`App::drawing()`), so the mobile shell only reports its own lifecycle on a single surface id (`"app"`).

### Calls from the mobile shell

1. At startup, if the app opens visible (the normal case):
   `app.set_surface("app", true);`
   If launched headless (for example by a media-button or OS playback service):
   `app.set_surface("app", false);`
2. When the app goes to the background or the screen turns off (`onStop` / `didEnterBackground` / screen-off broadcast):
   `app.set_surface("app", false);`
3. When the app returns to the foreground with the screen on (`onStart` / `willEnterForeground`):
   `app.set_surface("app", true);`
4. On shutdown:
   `app.drop_surface("app");`

If the mobile UI talks to `App` over a local WebSocket or `Feed`, also pause the `Feed` (`feed.set_paused(true)`) and drop binary stream listeners (`player.spectrum`) when hidden, then call `feed.set_paused(false)` and send the single returned `resync` snapshot when returning to the foreground.

Keep `window.state` separate from `"app"` visibility: `window.state` is for main-window focus and foreground refresh behavior, not for gating drawing work.

### What stops while `"app"` is hidden

- Periodic `player.clock` slice writes (the in-memory clock stays exact and flushes once when `"app"` turns `true`)
- `player.spectrum` binary frames and the FFT thread
- `sc-palette` cover fetches, decodes, and publishes
- `sc-lyrics` fetches, active-line timers, and `lyrics.*` slice writes
- `sc-video` sync wakeups, reconcile, and `video.*` slice writes (current-track video download and next-track prefetch keep warming the disk cache so video opens immediately on resume)
- `scrobble.live` live progress writes
- `sc-pay` 60 s heartbeat republish and offer-countdown wakeups
- `sc-cache` periodic audio and image maintenance loops

### What keeps running

- Audio output, decode, EQ/FX, crossfade, gapless playback, and silence skip
- Queue advance, next-track audio preload, and wave top-up
- Sleep timer fade and pause
- Scrobble tracking and submissions
- Offline cache writes, playback history, and taste events
- Rooms sync and OS media controls / lock-screen metadata

When `app.set_surface("app", true)` is called again, each gated module reconciles once against live playback state and publishes only what changed.

## Unified mobile library (`sc-mobile-ffi`)

`crates/sc-mobile-ffi` packages mobile-ready audio, sound shaping, decryption, and streaming into one native binary (`libsc_mobile_ffi.so` / `ScMobileFFI.xcframework`) compiled with `[profile.mobile-release]` (`opt-level = "z"`, fat LTO, `panic = "abort"`, with `opt-level = 3` overrides for `sc-dsp`, `rustfft`, `biquad`, and `signalsmith-stretch` so hot DSP loops keep full NEON auto-vectorization).

### Feature profiles

- **`lite`** (default, arm64-v8a budget `<= 2.5 MiB`): `dsp-eq`, `dsp-fx`, `dsp-limiter`, `sound`, `diag`. Zero `tokio`, `cpal`, `rodio`, `symphonia`, `audiopus`, `wreq`, `btls`, `sc-store`, or `ts-rs`. Built for native ExoPlayer / `AVAudioEngine` apps that want shared SoundCloud EQ, reverb, 8D, bass, presets, per-track sound, and real-time diagnostics.
- **`media`** (arm64-v8a budget `<= 5.5 MiB`): everything in `lite`, plus `dsp-pitch`, `dsp-resample`, `dsp-analyser`, `cenc` (`MobileCencSession`, `decrypt_hls_aes128`), and `stream` (`MobileDiskCache`, `MobileSegmentFetcher`, `parse_hls_manifest_json`).
- Chat and audio recognition remain separate packages for now: [`sc-chat-ffi`](../crates/sc-chat-ffi/README.md) and [`sc-recognize-ffi`](../crates/sc-recognize-ffi).

### Native audio integration

UniFFI handles control-plane calls (`MobileSound`, `MobileDsp` parameter updates, snapshots), while the audio render thread calls two zero-copy C ABI symbols (declared in `crates/sc-mobile-ffi/include/sc_dsp_abi.h`) directly without copying PCM through JNA or Swift `Data`:

- `sc_dsp_is_bypassed(handle: u64) -> u8`: lock-free atomic check returning `1` when EQ, FX, gain, pitch, analyser, and reverb/limiter tails are idle.
- `sc_dsp_process_interleaved_f32(handle: u64, ptr: *mut f32, frames: u32, channels: u16) -> i32`: non-blocking in-place interleaved `f32` processing returning `0` on success (`-1` invalid/unaligned pointer or args, `-2` size overflow, `-3` unknown handle, `-4` poisoned lock, `-5` channel mismatch, `-6` caught panic, `-7` lock contention).

#### Android (ExoPlayer `AudioProcessor` + Hardware Audio Offload)

1. Hold `MobileSound` and `MobileDsp(sampleRate, channels)` on the player controller. Call `sound.applyToDsp(dsp)` whenever EQ, FX, track, or STAR status changes.
2. When `sc_dsp_is_bypassed(dsp.rawHandle()) == 1`, disable the custom `AudioProcessor` (`isActive() == false`) so Media3 / ExoPlayer can route compressed streams directly to Hardware Audio Offload (DSP chip) with zero CPU wakeups.
3. When active, implement a Media3 `BaseAudioProcessor` requesting `C.ENCODING_PCM_FLOAT`, pass the direct `ByteBuffer` pointer (`GetDirectBufferAddress` via a 10-line JNI shim or `Native.getDirectBufferPointer`) straight into `sc_dsp_process_interleaved_f32`, and keep `MobileDsp` alive until the processor releases.

#### iOS (`AVAudioEngine`)

The iOS XCFramework exports `sc_dsp_abi.h` inside `ScMobileFFI`'s `module.modulemap`, so Swift can call both C symbols directly after `import ScMobileFFI`:

```swift
import ScMobile
import ScMobileFFI

let handle = dsp.rawHandle()
if sc_dsp_is_bypassed(handle) == 0 {
    let rc = sc_dsp_process_interleaved_f32(handle, floatPtr, frameCount, channels)
    if rc != 0 { /* handle non-zero status without blocking render */ }
}
```

1. Attach an `AVAudioSourceNode` or render tap on `AVAudioEngine` (or an `MTAudioProcessingTap` for `AVPlayer`) operating on float PCM.
2. Interleave or pass the audio buffer pointer into `sc_dsp_process_interleaved_f32` on the real-time render callback (no Swift allocations, no UniFFI marshaling).
3. When `sc_dsp_is_bypassed(handle) == 1`, bypass the node or skip processing directly so the render callback stays a no-op.

### Real-time debugging and telemetry

- **Logcat and `os_log` bridge**: call `init_mobile_logging(level, sink)` at app startup. Rust `tracing` events and panics (with file, line, column, and payload instead of a silent `SIGABRT`) forward to `MobileLogSink.on_log(level, target, message)`, where Android writes to `android.util.Log` and iOS writes to `OSLog`. Call `set_mobile_log_level(level)` at runtime to raise or silence verbosity without restarting.
- **Lock-free metrics (`AudioStats`)**: `dsp.debug_snapshot_json()` returns live callback counts, processed frames, last/max callback microseconds, peak dB L/R, limiter gain reduction, clip count, active stage mask, and bypass state without blocking the audio thread.
- **Event timeline (`AudioTraceRing`)**: `dsp.dump_trace_json()` exports the ring buffer of timestamped DSP transitions (`bypass_changed`, `eq_updated`, `fx_updated`, `pitch_updated`, `xrun`, `rebuffer`, `cenc_error`).
- **Pre/post PCM capture (`WavTap`)**: `dsp.start_pre_wav_tap(path, max_secs)` and `dsp.start_post_wav_tap(path, max_secs)` write 32-bit IEEE float `.wav` files before and after DSP processing; `dsp.stop_wav_taps()` finalizes headers for offline comparison.
