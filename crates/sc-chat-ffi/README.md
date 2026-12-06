# sc-chat-ffi

UniFFI native bindings wrapping `sc-chat` and `sc-chat-runtime` for Android (Kotlin package `dev.scnative.chat`, `cdylib` AAR) and iOS (Swift package `ScChat` / `ScChatFFI.xcframework`, `staticlib`). Does not bundle `sc-net`, a disk media cache, or presigned PUT/GET execution (the mobile app supplies HTTP transport and uploads/downloads media files directly). See [docs/chat-mobile.md](../../docs/chat-mobile.md) for the full mobile integration guide.

## Wire it

- Needs: `sc-chat`, `sc-chat-runtime`. Optional Cargo features: `bindgen` (enables the `uniffi-bindgen` binary), `testing`.
- Ports mobile must implement (UniFFI callback interfaces):
  - `ChatKeys` (`crates/sc-chat-ffi/src/platform/keys.rs`): `load`, `save`, `delete` for `KeyName::{Database, DeviceId, DeviceAuth, DeviceBox}` in Android Keystore / iOS Keychain.
  - `ChatTransport` (`crates/sc-chat-ffi/src/platform/transport.rs`): `tiers`, `exchange` (sends sealed envelopes to `/chat/x` and `/auth/x`).
  - `ChatListener` (`crates/sc-chat-ffi/src/platform/listener.rs`): `on_event(CoreEvent)`.
- Module order: standalone mobile entry point (one `ChatClient` per process); call `set_session`, `set_visible`, `set_focus`, and `network_changed` from app lifecycle hooks.

```rust
use std::sync::Arc;
use sc_chat_ffi::{ChatClient, ChatSetup};

let client = ChatClient::new(
    ChatSetup {
        data_dir: chat_dir,
        platform: "android".into(),
        device_name: "Pixel".into(),
        app_version: "1.0.0".into(),
    },
    keys,
    transport,
    listener,
)?;
```

## Owns

- Top-level UniFFI functions: `chat_version`, `post_body_len`.
- `ChatClient` UniFFI methods:
  - Constructors & lifecycle: `new`, `new_with_star`, `status`, `set_session`, `set_visible`, `set_focus`, `network_changed`, `retry_keychain`.
  - Auth & linking: `login_begin`, `login_poll`, `link_create`, `link_claim`, `link_poll`, `log_out`.
  - Messaging & devices: `conversations`, `images_before`, `open_public`, `open_thread`, `history`, `create_conversation`, `send`, `mark_read`, `set_ttl`, `report`, `devices`, `confirm_device`, `device_not_me`, `remove_device`.
  - Media & backdrops: `media_config`, `prepare_image`, `prepare_avatar`, `prepare_backdrop`, `enqueue_upload`, `reserve_upload`, `upload_progress`, `upload_object_done`, `upload_redo`, `upload_failed`, `upload_restart`, `commit_upload`, `remove_album_uploads`, `remove_upload`, `upload`, `uploads`, `album_uploads`, `next_upload`, `send_album`, `media_urls`, `media_info`, `media_usage`, `media_mine`, `open_image`, `open_thumb`, `delete_media`, `restore_media`, `set_group_avatar`, `report_backdrop`, `set_backdrop`, `set_backdrop_preset`, `set_room_backdrop`, `set_room_preset`.
- No `sc-app` slices, families, RPC methods, events, streams, routes, or `sc-store` docs.

## Runs on its own

- Owns a 2-thread Tokio runtime (`sc-chat`, shut down in background on `Drop`).
- Runs `sc_chat_runtime::Runtime` with `wake: false` and `public_watch: true`.
- Enforces `request.timeout_ms + 5000 ms` grace timeout around `ChatTransport::exchange`.

## Platforms

- Android (`android/build.gradle.kts`, `uniffi.toml`): package `dev.scnative.chat`, `minSdk = 24`, `compileSdk = 35`, targets `arm64-v8a`, `armeabi-v7a`, `x86_64`.
- iOS (`ios/Package.swift`, `uniffi.toml`): Swift 5.9, iOS 15+, module `ScChat` + `ScChatFFI.xcframework` (device arm64, simulator arm64 and x86_64).
- Mobile must provide `ChatKeys`, `ChatTransport`, and `ChatListener`.

## Test

```sh
cargo test -p sc-chat-ffi
```
