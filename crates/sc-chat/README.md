# sc-chat

Transport-agnostic, `sc-app`-free chat client core over `sc-chat-wire`: HPKE sealed `Channel`, typed `Api`, device keypairs (`DeviceKeys`), encrypted SQLite store with FTS search (`Store`, `Search`), offline `Outbox`, long-poll `SyncEngine` with tier failover, disappearing-message `ExpiryTimer`, image/thumb/motion WebP preparation and decryption worker (`media`), embed validation, and sealed login helpers (`login::seal_login`). Does not own a Tokio runtime, HTTP client (`sc-net`), keychain backend, upload PUT/GET runner, or `sc-app` slices/RPCs.

## Wire it

- Needs: `sc-chat-wire` (with `solve` feature). Optional Cargo features: `ts`, `test-support`.
- Ports to implement (`crates/sc-chat/src/contracts/traits.rs`):
  - `Transport`: `tiers`, `exchange` (sends sealed envelopes to `/chat/x` and `/auth/x`).
  - `KeyStore`: `storage`, `load`, `save`, `delete` for `KeyName::{Database, DeviceId, DeviceAuth, DeviceBox}`.
  - `Clock`: `now_ms`, `sleep`.
  - `Events`: `emit(CoreEvent)`.
- Module order: lower-level core wrapped by `sc-chat-runtime` (which both `sc-chat-app` and `sc-chat-ffi` use); most apps wire `sc-chat-runtime` or `sc-chat-app` instead of calling `sc-chat` directly.

```rust
use sc_chat::{api::Api, channel::Channel, store::Store, sync::SyncEngine};

let channel = Channel::new(clock.clone());
let api = Api::new(channel, transport);
let store = Store::open_keyed(&db_path, &keys)?;
let sync = SyncEngine::new(api, store, events);
```

## Owns

- SQLite store schema v9 (`chat.db`: `meta`, `users`, `conversations`, `members`, `marks`, `conversation_keys`, `messages`, `drafts`, `outbox`, `hidden_messages`, `group_meta`, `message_embeds`, `message_media`, `media_uploads`, FTS tables).
- Sealed paths: `/chat/x`, `/auth/x`, and sealed auth inner paths `/auth/login`, `/auth/login/status`, `/auth/link/create`, `/auth/link/claim`, `/auth/link/status`.
- Debug-only env var: `SC_CHAT_DEV_OCK`.
- No `sc-app` slices, families, RPC methods, streams, routes, or `sc-store` docs.

## Runs on its own

Spawns no tasks on its own; callers drive `SyncEngine` and `ExpiryTimer::run` (`sc-chat-runtime` does this). Key built-in timings: 3 s short-poll gap, 60 s hidden sync interval, 20 s call timeout (+15 s answer slack), 1 s..15 s tier backoff (10 min preferred-tier retry), 2 s..60 s outbox retry, 30 s..600 s room-meta retry, up to 15 s expiry nap, 60 s compaction gap, 8 s decode / 60 s prepare worker timeouts.

## Platforms

- Builds on Windows, macOS, Linux, Android, and iOS.
- Unix (`cfg(unix)`): sets `0600` permissions on SQLite DB, `-wal`, and `-shm` files; no-op on Windows.
- Mobile hosts implement `Transport`, `KeyStore`, `Clock`, and `Events` (typically through `sc-chat-ffi` or `sc-chat-runtime`).

## Test

```sh
cargo test -p sc-chat
```
