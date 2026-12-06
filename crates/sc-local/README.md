# sc-local

Local music library over `sc-app`, `sc-store`, `sc-model`, `sc-player`, and `sc-i18n`: recursive folder/file scan through the `LocalFs` port, symphonia tag and embedded cover extraction, missing-file detection, local playlists, filtered/sorted Local view state, cover route (`/m/local/<id>/cover`), and the `sc_player::LocalFiles` implementation. Does not play audio itself (`sc-player`/`sc-audio`) or expose raw OS paths across RPC.

## Wire it

- Needs: `sc-app`, `sc-i18n`, `sc-model`, `sc-player`, `sc-rpc`, `sc-store`.
- Ports to implement:
  - `LocalFs` and `LocalFile` (`crates/sc-local/src/fs.rs`): desktop uses built-in `StdFs`; mobile plugs in its own file-access adapter.
  - Consumes `sc_app::FilePicker` (`crates/sc-app/src/picker.rs`) for pick RPCs and `sc_app::Opener` (`crates/sc-app/src/ports.rs`) for `local.reveal`.
  - Implements `sc_player::LocalFiles` (`crates/sc-player/src/deck/local.rs`): pass `Some(Arc::new(local.clone()))` as `sc_player::Parts::local`.
- Module order: register after `sc-store` and `sc_player::register`, before `sc_player::bind`.

```rust
let local = sc_local::register(&mut builder, &store, sc_local::Deps {
    player: Some(player.clone()),
    ..sc_local::Deps::default()
})?;
```

## Owns

- Slices: `local.library`, `local.view`, `local.import`.
- Families: `local_track:` (`LocalTrackItem`, keyed by `local:tracks:<id>`), `local_playlist:` (`LocalPlaylistItem`).
- Event: `local.imported` (`LocalImportResult`).
- Route: prefix `local` (`/m/local/<id>/cover`, serves extracted covers from `<data_dir>/local-covers`, 20 MiB cap, rejects symlinks and malformed ids).
- RPC methods (24):
  - Import & files: `local.pick_files`, `local.pick_folders`, `local.rescan`, `local.check_missing`, `local.remove_tracks`, `local.remove_folder`, `local.clear_import`, `local.reveal`, `local.reorder`.
  - Playlists: `local.playlist_create`, `local.playlist_rename`, `local.playlist_delete`, `local.playlist_add`, `local.playlist_remove`, `local.playlist_reorder`.
  - View & playback: `local.set_query`, `local.set_sort`, `local.set_filter`, `local.open_playlist`, `local.set_selection`, `local.toggle_selection`, `local.clear_selection`, `local.play` (supports optional `shuffle: bool` to shuffle the playable queue copy), `local.play_next`.
- Host-called methods (not RPC): `drop_enter`, `drop_leave`, `drop_paths`, `import_paths`, `cover_path`.
- Store doc: `local` (v1).
- Legacy import: one-time import of `<data_dir>/sc-local-library.json` (Zustand v0 or v1).
- Texts: `local` namespace in `sc-i18n` across all 7 languages.
- No streams.

## Runs on its own

- `language_loop`: event-driven watcher on `settings.core` re-localizing track and view labels on language changes.
- Startup one-shot `check_missing_weak` task when `deps.check_on_start` is true and tracks exist (existence checks run on `spawn_blocking`).
- On-demand `spawn_blocking` workers for scans, cover reads, and cover cleanup. No timers run on their own.

## Platforms

- Builds on Windows, macOS, Linux, Android, and iOS.
- Path normalization lowercases keys on Windows and macOS (`cfg!(any(target_os = "windows", target_os = "macos"))`) and keeps case sensitivity on Linux, Android, and iOS.
- Mobile must provide a `LocalFs` implementation (e.g., Android SAF / iOS security-scoped files) and `sc-app`'s `FilePicker`/`Opener` if pick/reveal RPCs are exposed.

## Test

```sh
cargo test -p sc-local
```
