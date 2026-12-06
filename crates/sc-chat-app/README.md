# sc-chat-app

Chat module for `sc-app`, wiring `sc-chat-runtime`, `sc-chat-media`, `sc-net`, `sc-auth`, `sc-notify`, `sc-library`, and `sc-link` into UI slices, families, RPC methods, events, `/m/chatmedia` route, OS notifications and in-app toasts, drag-and-drop attach, SC link embeds, storage management with undo, and room-chat sync helpers. Does not own a login poller (`chat.login_begin` calls into `sc-link`) or an OS keychain backend (caller supplies `Vault`).

## Wire it

- Needs: `sc-app`, `sc-auth`, `sc-chat`, `sc-chat-media`, `sc-chat-runtime`, `sc-i18n`, `sc-library`, `sc-link`, `sc-net`, `sc-notify`, `sc-rpc`, `sc-store`.
- Ports to implement:
  - `sc_chat_runtime::Vault` (`crates/sc-chat-runtime/src/vault.rs`) and `sc_chat::Clock` (`crates/sc-chat/src/contracts/traits.rs`).
  - `sc_notify::Notifier` (`crates/sc-notify/src/notifier.rs`) and `sc_notify::Badge` (`crates/sc-notify/src/badge.rs`).
  - Consumes `sc_app::FilePicker` (`crates/sc-app/src/picker.rs`) for attach/avatar/backdrop pickers.
- Module order: register via `sc_chat_app::register(deps)(&mut builder)` (or `builder.module(...)`) after `sc-net`, `sc-auth`, `sc-library`, and `sc-settings`, and immediately before `sc-link` (pass `chat.runtime().clone()` as `Sealed`) and `sc-rooms`.

```rust
sc_chat_app::register(sc_chat_app::Deps {
    dir: chat_dir,
    device,
    vault,
    clock: Arc::new(sc_chat_runtime::SystemClock),
    origins: sc_chat_app::Origins::edge(api_base, Some(star_base)),
    ock: None,
    wake: true,
    public_watch: true,
    net: net.clone(),
    auth: auth.clone(),
    badge,
    notifier,
    library: Some(library.clone()),
})(&mut builder);
let chat = builder.state::<sc_chat_app::Chat>().unwrap().clone();
```

## Owns

- Slices (12): `chat.status`, `chat.config`, `chat.badge`, `chat.list`, `chat.search`, `chat.settings`, `chat.devices`, `chat.public`, `chat.notify`, `chat.toasts`, `chat.storage`, `chat.drop`.
- Families (12): `chat_conv:`, `chat_thread:`, `chat_msg:`, `chat_compose:`, `chat_typing:`, `chat_members:`, `chat_user:`, `chat_upload:`, `chat_media:`, `chat_backdrop:`, `chat_gallery:`, `chat_embeds:`.
- Events (2): `chat.drop_notice`, `chat.open`.
- Route: prefix `chatmedia` (`/m/chatmedia/<uuid>/<variant>`, main scope only, no CORS).
- RPC methods (86 JSON + 1 raw-bytes):
  - Core & list (14): `chat.retry_keychain`, `chat.reset_keys`, `chat.logout`, `chat.show`, `chat.login_begin`, `chat.login_cancel`, `chat.set_filter`, `chat.list_more`, `chat.create`, `chat.accept`, `chat.decline`, `chat.update`, `chat.remove`, `chat.mute`.
  - Threads & composer (19): `chat.open`, `chat.close`, `chat.load_before`, `chat.load_after`, `chat.jump`, `chat.seen`, `chat.set_ttl`, `chat.compose_text`, `chat.compose_reply`, `chat.compose_edit`, `chat.compose_edit_last`, `chat.compose_pick_mention`, `chat.compose_send`, `chat.forward`, `chat.react`, `chat.pin`, `chat.delete`, `chat.retry`, `chat.actions`.
  - Search, social, devices & public chat (22): `chat.search`, `chat.search_more`, `chat.member_add`, `chat.member_remove`, `chat.member_role`, `chat.invite_create`, `chat.invite_revoke`, `chat.invite_join`, `chat.user_card`, `chat.block`, `chat.unblock`, `chat.report`, `chat.settings_put`, `chat.device_confirm`, `chat.device_not_me`, `chat.device_remove`, `chat.devices_refresh`, `chat.device_alerts_seen`, `chat.public_open`, `chat.public_moderate`, `chat.public_log`, `chat.public_people`.
  - Media, gallery, embeds, backdrops, storage & notifications (31 JSON + 1 raw-bytes): `chat.attach_pick`, `chat.attach_data` (raw bytes, 48 MiB limit, headers `x-chat-conv` and `x-chat-name`), `chat.attach_remove`, `chat.album_cancel`, `chat.upload_cancel`, `chat.upload_retry`, `chat.media_retry`, `chat.cache_size`, `chat.cache_clear`, `chat.gallery_open`, `chat.gallery_more`, `chat.gallery_close`, `chat.embeds_open`, `chat.embeds_more`, `chat.embeds_close`, `chat.avatar_pick`, `chat.backdrop_pick`, `chat.backdrop_set`, `chat.backdrop_stored`, `chat.backdrop_stop`, `chat.backdrop_report`, `chat.backdrop_hide`, `chat.storage_open`, `chat.storage_more`, `chat.storage_close`, `chat.storage_select`, `chat.storage_delete`, `chat.media_delete`, `chat.media_restore`, `chat.notify_put`, `chat.toast_dismiss`, `chat.toast_hold`.
- Host-called methods (not RPC): `drag_enter`, `drag_leave`, `drop_paths`, `backdrop_set_room`, `backdrop_pick_room`, `backdrop_stored_room`, `sync_room`, `clear_room`, `set_streaming`.
- Local files under `deps.dir`: `notify.json`, `backdrop.json`, `devices.json`.
- Legacy imports: `sc-chat-backdrop.json` -> `backdrop.json`, `sc-chat-devices.json` -> `devices.json`, plus `legacy_dock()` helper reading `sc-chat-prefs.json` for desktop host.
- Texts: `chat` namespace in `sc-i18n`.
- No streams.

## Runs on its own

- 6 listener loops (`listen::start`): `event_loop`, `list_loop`, `window_loop`, `net_loop`, `upload_loop`, `download_loop`, plus all `sc-chat-runtime` and `sc-chat-media` tasks.
- Timers: toast expiry (6.5 s, max 3 toasts), device alert reminder (24 h), search debounce (200 ms), embed resolve timeout (8 s), storage delete undo window (15 s), and mute-lapse timer.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile apps today use `sc-chat-ffi` instead; a mobile app composing `sc-app` directly must provide `Vault`, `Notifier`, `Badge`, and `FilePicker`, and pass `wake: false`.

## Test

```sh
cargo test -p sc-chat-app
```
