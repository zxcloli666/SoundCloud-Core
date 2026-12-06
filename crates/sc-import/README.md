# sc-import

Playlist and library import pipeline over `sc-net`, `sc-api`, `sc-auth`, `sc-library`, `sc-settings`, `sc-notify`, and `sc-i18n`: source detection, Spotify / Yandex Music / VK text / YouTube / plain text and `.txt`/`.csv`/`.tsv` list file readers, SoundCloud catalog matching in 100-row chunks with stop/resume, saving to new/existing playlists or likes, pending/owned playlist bookkeeping, per-account history (last 20), completion alerts, and 6 h STAR auto-sync. Does not implement an OS secret vault (`TokenVault`) or UI dialogs (`FilePicker`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-i18n`, `sc-library`, `sc-model`, `sc-net`, `sc-notify`, `sc-rpc`, `sc-settings`, `sc-store`.
- Ports to implement:
  - `TokenVault` (`crates/sc-import/src/config.rs`): blocking `load`, `save`, `clear` for per-account Yandex Music OAuth tokens (test stub `MemoryVault`; tokens never enter slices, events, logs, or JSON docs).
  - `Clock` (`crates/sc-import/src/config.rs`): `now_ms` (built-in `SystemClock`).
  - `sc_notify::Notifier` (`crates/sc-notify/src/notifier.rs`) for completion alerts.
  - Consumes `sc_app::FilePicker` (`crates/sc-app/src/picker.rs`) for `import.pick_list_file`.
- Module order: register after `sc-store`, `sc-net`, `sc-api`, `sc-auth`, `sc-settings`, and `sc-library`.

```rust
let import = sc_import::register(&mut builder, sc_import::Deps {
    store: store.clone(),
    net: net.clone(),
    api: api.clone(),
    auth: auth.clone(),
    library: library.clone(),
    settings: settings.clone(),
    notifier: notifier.clone(),
    vault,
    clock: Arc::new(sc_import::SystemClock),
    endpoints: sc_import::Endpoints::default(),
    timing: sc_import::Timing::default(),
})?;
```

## Owns

- Slices (4): `import.state` (`ImportState`), `import.history` (`Vec<ImportHistoryEntry>`), `import.sync` (`ImportSyncState`), `import.missed` (`Vec<usize>`).
- Family: `import_chunk:` (`ImportRowChunk`, 100-row chunks keyed `0`, `1`, ...).
- Event: `import.notice` (`ImportNotice::{Saved, SyncAdded, ListFileError}`).
- RPC methods (27):
  - Detection & inputs: `import.detect`, `import.text_preview`, `import.pick_list_file`, `import.ym_library`, `import.find_tracks`, `import.syncable`.
  - Session & saving: `import.open_dialog`, `import.close_dialog`, `import.start`, `import.retry`, `import.stop`, `import.set_destination`, `import.set_match`, `import.save`, `import.discard`, `import.missed_text`, `import.rerun_history`, `import.forget_history`, `import.retry_pending`.
  - Auto-sync: `import.sync_enable`, `import.sync_disable`, `import.sync_resume`, `import.sync_now`, `import.sync_reconnect`, `import.sync_disconnect_ym`, `import.sync_acknowledge`, `import.sync_forget`.
- Host-called methods (not RPC): `drag_enter`, `drag_leave`, `drop_list` (`.txt`/`.csv`/`.tsv`, 2 MiB limit).
- Store docs: `import` (v1), `import_session` (v1).
- Legacy imports: one-time import from `<data_dir>/{import-history.json, import-session.json, import_sync.json, import-sync.json, ym-import-pending.json, ym-import-owned.json}` (moves legacy `ymToken` into `TokenVault` and scrubs the old file).
- Texts: `import` namespace in `sc-i18n` across all 7 languages.
- No streams or routes.

## Runs on its own

All tasks spawn in `register` and abort on drop:
- `watch_account` (watches `auth.session`), `watch_library_sync` (watches `library.sync`, 30 s status cache), and `watch_auth` (`AuthChange::Premium | SignedOut`).
- `start_sync_loop`: first tick after 20 s, then every 60 s; runs enabled auto-sync entries every 6 h (15 min backoff start, 17 min stagger, 400 ms session persist debounce, 24 h pending TTL, 1 h gone TTL).

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile provides `TokenVault` (Android Keystore / iOS Keychain), `Notifier`, and `FilePicker` (or `NoPicker`).

## Test

```sh
cargo test -p sc-import
```
