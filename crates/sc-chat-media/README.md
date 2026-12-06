# sc-chat-media

Chat media upload and download engine over `sc-net`, `sc-chat`, and `sc-chat-runtime`: resumable upload queue (images, albums, group avatars, chat/room backdrops, presigned PUTs, deferred deletes, orphan sweep), single-flight batched media download and decryption, and a 1 GiB LRU ciphertext disk cache (`MediaCache`). Does not expose `sc-app` slices/RPCs/routes (`sc-chat-app` wraps it) and is not used by `sc-chat-ffi` (mobile performs presigned PUT/GET via platform HTTP).

## Wire it

- Needs: `sc-chat`, `sc-chat-runtime`, `sc-net`. Optional Cargo feature: `ts`.
- Ports:
  - `Chat` (`crates/sc-chat-media/src/chat.rs`): already implemented for `sc_chat_runtime::Runtime`.
  - Uses `sc_chat::Clock` (`crates/sc-chat/src/contracts/traits.rs`).
- Module order: constructed inside `sc-chat-app` (or directly after `sc_chat_runtime::Runtime::start` and `sc_net::Net::new`) via `ChatMedia::on_runtime` / `ChatMedia::on_wire` / `ChatMedia::start`.

```rust
let media = sc_chat_media::ChatMedia::on_runtime(
    &chat_runtime,
    &net,
    tokio_handle.clone(),
    chat_dir,
);
```

## Owns

- Disk directories and files under `chat_dir`:
  - `<dir>/media/` ciphertext LRU cache (1 GiB cap).
  - `<dir>/uploads/` staged upload blobs, `errors.json`, `deletes.json`, and `<dir>/deletes/`.
- Registers a `BeforeWipe` hook on `sc_chat_runtime::Runtime` when constructed via `on_runtime` / `on_wire`.
- No `sc-app` slices, families, RPC methods, events, streams, or routes.

## Runs on its own

- `Uploads::run`: drives staged upload queue (30 s idle recheck, 20 s stage pause, 3600 s orphan age, 300 s PUT timeout / 20 s stall / 45 s answer wait, 60 s prepare timeout).
- `wake_when_up`: watches `Runtime::status()` and wakes uploads whenever chat becomes `Ready` and `online`.
- On-demand single-flight downloads (30 s GET timeout). All tasks abort on `Drop`.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile apps using `sc-chat-ffi` do not use `sc-chat-media`; mobile apps composing `sc-app` + `sc-net` directly can use it with no extra ports.

## Test

```sh
cargo test -p sc-chat-media
```
