# sc-local

Local music library of the SoundCloud apps: recursive folder scan, symphonia tags and cover extraction, missing file detection, local playlists, the Local view state, the cover route and the `sc_player::LocalFiles` implementation.

```rust
let local = sc_local::register(
    &mut builder,
    &store,
    sc_local::Deps {
        fs: Arc::new(sc_local::StdFs),
        player: Some(player.clone()),
        check_on_start: true,
        limits: sc_local::ScanLimits::default(),
    },
)?;
```

Pass `Some(Arc::new(local.clone()))` as `Parts::local` into `sc_player::bind` so the deck loads local files, records missing files and reports learned durations.

Paths stay in Rust and never cross RPC to the UI. Native shell drag-and-drop calls `local.drop_enter(&paths)`, `local.drop_leave()`, `local.drop_paths(paths)` or `local.import_paths(paths)` directly on the `Local` handle.

## Slices and families

| key | value |
| --- | --- |
| `local.library` | summary counts, total bytes, remembered folders (`id`, `label`, `trackCount`), playlist ids, `railUrns` (up to 14 playable) |
| `local.view` | search `query`, `sort`, `filter`, open `playlistId`, `selectedUrns`, visible `items`, `playableUrns`, `sortable`, `total` |
| `local.import` | active `scanning` progress, `dragging` candidate count, `last` import result (added, skipped with reason, failed, localized message) |
| `local_track:<urn>` | `LocalTrackItem` with embedded `sc_model::Track`, tag metadata, format, file basename and `missing` flag |
| `local_playlist:<id>` | `LocalPlaylistItem` with track ids/urns, count and up to 4 cover URLs |

A slice or family entry is written only when its value changed.

## Methods

Import and files: `local.pick_files`, `local.pick_folders`, `local.rescan`, `local.check_missing`, `local.remove_tracks`, `local.remove_folder`, `local.clear_import`, `local.reveal`, `local.reorder`.

Playlists: `local.playlist_create`, `local.playlist_rename`, `local.playlist_delete`, `local.playlist_add`, `local.playlist_remove`, `local.playlist_reorder`.

View state: `local.set_query`, `local.set_sort`, `local.set_filter`, `local.open_playlist`, `local.set_selection`, `local.toggle_selection`, `local.clear_selection`.

Playback: `local.play`, `local.play_next`.

## Events and routes

- Event `local.imported` carries `LocalImportResult` when a scan finishes (including host drag-and-drop).
- `Local::cover_path(urn_or_id)` returns the extracted cover file path for host media controls, only when it passes the cover route checks (strict name, inside the covers dir, no symlink, size cap); `None` for unknown ids or tracks without a cover.
- Route `local` (`/m/local/<id>/cover`) serves extracted covers from `<data_dir>/local-covers` and refuses unknown or malformed ids.

## Ports and persistence

- `LocalFs` abstracts file access (`stat`, `exists`, `read_dir`, `canonical`, `read`) with `StdFs` for desktop; mobile can plug in its own implementation.
- Uses `FilePicker` and `Opener` from `sc-app` and implements `sc_player::LocalFiles`.
- Persists to the `local` doc in `sc-store`, with a one-time legacy import from `sc-local-library.json` (Zustand v1) under `src/legacy/`.

## Texts

Namespace `local` in `sc-i18n` across all 7 languages (`en`, `ru`, `tr`, `ko`, `pt`, `es`, `fr`).

## Tests

`cargo test -p sc-local` runs real `sc_app::App` tests covering folder scan (generated WAV and tagged FLAC with embedded PNG cover), skips and failures, rescan ID stability, missing checks, cover route, playlists CRUD and reorder, legacy one-time import, i18n/TS export and real WAV playback through `sc-audio`.
