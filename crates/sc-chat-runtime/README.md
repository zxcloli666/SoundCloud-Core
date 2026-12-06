# sc-chat-runtime

Single shared chat runtime used by both desktop (`sc-chat-app`) and mobile (`sc-chat-ffi`): manages chat lifecycle and bring-up, vault/keychain policy and reset plans, device-limit retries, encrypted SQLite store opening (`chat.db`), sync loop, expiry sweep, sleep/wake reconnect, public chat presence watch, typing throttle, sealed login/link lane with PoW solving, `BeforeWipe` hooks, and high-level async chat operations. Does not own `sc-app` slices/RPCs (`sc-chat-app`), `sc-net` HTTP transport, or media blob upload/download (`sc-chat-media`).

## Wire it

- Needs: `sc-chat`. Optional Cargo feature: `ts`.
- Ports to implement:
  - `Vault` (supertrait `sc_chat::KeyStore`, `crates/sc-chat-runtime/src/vault.rs`): `denied`, `allow`, `refusals`, `may_fall_back`, `fall_back`, `sweep`, `wipe`, `reset`, `reset_lately`; wrap a plain `KeyStore` with built-in `PlainVault`.
  - `BeforeWipe` (`crates/sc-chat-runtime/src/hook.rs`): optional cleanup hook run before store wipe.
  - `sc_chat::{Transport, Clock, Events}` (`crates/sc-chat/src/contracts/traits.rs`; built-in `SystemClock` in `sc-chat-runtime`).
- Module order: started by `sc-chat-app` (or `sc-chat-ffi` on mobile) before `sc-link` (so `Runtime` can be passed as `Arc<dyn sc_link::Sealed>`) and `sc-rooms`.

```rust
let runtime = sc_chat_runtime::Runtime::start(sc_chat_runtime::Parts {
    runtime: tokio_handle,
    dir: chat_dir,
    device,
    wake: false,
    public_watch: true,
    clock: Arc::new(sc_chat_runtime::SystemClock),
    transport,
    star: None,
    channel: None,
    exchange: None,
    vault,
    events,
    session: session_rx,
    foreground: foreground_rx,
});
```

## Owns

- Files under `parts.dir`: `chat.db` (`DATABASE`) and `signed-out` (`SIGNED_OUT` fingerprint marker).
- No `sc-app` slices, families, RPC methods, events, streams, routes, or `sc-store` docs.

## Runs on its own

All tasks spawn in `Runtime::start` and cancel on `Drop`:
- Main lifecycle and sync loop (2 s..60 s jittered retry backoff).
- `watch_session` and `watch_foreground` watchers.
- Optional `watch_wake` (when `parts.wake` is true): checks every 5 s and reconnects on clock jumps >25 s or <-20 s.
- Optional `watch_public` (when `parts.public_watch` is true): refreshes public chat presence every 30 s (5 s error retry).
- `watch_expiry` while the store is open: sleeps 1 s..15 s between expiry checks.
- Typing throttle: 3 s; sealed login lane timeouts: 8 s start, 10 s poll.

## Platforms

- Builds on Windows, macOS, Linux, Android, and iOS.
- Uses `cfg!(windows)` when selecting an initial `ResetPlan`.
- Mobile passes `wake: false`, wraps its `ChatKeys` / `KeyStore` in `PlainVault`, and provides `Transport`, `KeyStore`, and `Events`.

## Test

```sh
cargo test -p sc-chat-runtime
```
