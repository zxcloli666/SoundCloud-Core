# sc-import

Playlist and library import pipeline for SoundCloud apps: source detection, Spotify / Yandex Music / VK text / YouTube / plain text and list file readers, SoundCloud catalog matching with chunked streaming and stop/resume, saving into new playlists, existing playlists or likes, pending and owned playlist bookkeeping, history with re-run, completion alerts through `sc-notify`, `sc-library` refresh, and periodic 6 h auto-sync with backoff and halting error rules.

## Slices, families and events

| Key | Type | What it holds |
|---|---|---|
| `import.state` | `ImportState` | phase, stage, kind, title, progress, row/chunk counts, destination, save progress, result, failure, dialog open, prefill and the `dropping` drag hint |
| `import.history` | `Vec<ImportHistoryEntry>` | last 20 completed imports with rerunnable requests and sync sources (tokens stripped) |
| `import.sync` | `ImportSyncState` | auto-sync entries, running/enabling ids, `ymConnected` flag and STAR `premium` flag |
| `import_chunk:` | `ImportRowChunk` | matched rows in 100-row chunks keyed by chunk index (`0`, `1`, ...) |
| `import.notice` | `ImportNotice` | `Saved`, `SyncAdded`, `ListFileError` events |

## RPC methods

- Detection & inputs: `import.detect`, `import.text_preview`, `import.pick_list_file`, `import.ym_library`, `import.find_tracks`, `import.syncable`
- Session & saving: `import.open_dialog`, `import.close_dialog`, `import.start`, `import.retry`, `import.stop`, `import.set_destination`, `import.set_match`, `import.save`, `import.discard`, `import.rerun_history`, `import.forget_history`, `import.retry_pending`
- Auto-sync: `import.sync_enable`, `import.sync_disable`, `import.sync_resume`, `import.sync_now`, `import.sync_reconnect`, `import.sync_disconnect_ym`, `import.sync_acknowledge`, `import.sync_forget`

## File drops (host-called, not RPC)

- `Import::drag_enter(&[PathBuf])` sets `import.state.dropping` when any path is a `.txt/.csv/.tsv` file; `drag_leave()` clears it.
- `Import::drop_list(&[PathBuf]) -> bool` clears the hint, takes the first list file, opens the dialog on the `text` tab with its content, or emits `import.notice` `ListFileError` (wrong type, over 2 MB, unreadable). Returns false when no path was a list file.

## Ports and registration

- `TokenVault`: host-provided secret store for the Yandex Music OAuth token, one entry per account urn (Desktop implements via `scd-keychain`, tests use `MemoryVault`). Calls are blocking: the crate runs them on blocking threads. The token never enters slices, events, logs or `sc-store` JSON files.
- `sc_notify::Notifier`: receives one completion alert per saved import.
- `sc_app::FilePicker`: opens `.txt`, `.csv`, `.tsv` list files in `import.pick_list_file` without exposing paths across RPC.
- Register after `sc-api`, `sc-auth`, `sc-settings`, and `sc-library`.

## Persistence and legacy import

- Persists `import.json` (history, sync entries, pending and owned playlists) and `import_session.json` (resumable review session) via `sc-store`.
- History, sync entries, review sessions and tokens belong to the account that made them. Logout or an account switch stops the running import and sync, clears the review and the in-memory token, and shows only the new account's data; the old account gets everything back on its next login.
- One-time import from `$DATA_DIR/{import-history.json, import-session.json, import_sync.json, import-sync.json, ym-import-pending.json, ym-import-owned.json}` in `legacy/`; legacy data has no owner and goes to the first account that signs in; a legacy `ymToken` moves into `TokenVault` under that account, and the old file is rewritten without tokens.

## Texts

Namespace `import` in `sc-i18n` across `en`, `ru`, `tr`, `ko`, `pt`, `es`, `fr`.
