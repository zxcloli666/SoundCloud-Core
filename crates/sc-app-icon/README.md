# sc-app-icon

App icon selector across all platforms: 21 embedded 512 px WebP presets (`ember` default) plus an optional custom picture from disk (`app-icon.png`, desktop only), persisted in `sc-settings` (`appIcon`), served via `/m/app_icon`, and applied through `AppIconDriver`. Does not touch OS Dock, taskbar, launcher, or mobile alternate-icon APIs directly (the host implements `AppIconDriver`).

## Wire it

- Needs: `sc-app`, `sc-i18n`, `sc-rpc`, `sc-settings`.
- Ports to implement:
  - `AppIconDriver` (`crates/sc-app-icon/src/driver.rs`): `allows_custom(&self) -> bool` and `apply(&self, &Icon) -> Result<(), String>` (built-in `NoopDriver` for tests/headless).
  - Consumes `sc_app::FilePicker` (`crates/sc-app/src/picker.rs`) for `app_icon.pick`.
- Module order: register right after `sc-settings`, before any desktop tray or window icon consumer.

```rust
let icon = sc_app_icon::register(&mut builder, sc_app_icon::Deps {
    settings: settings.clone(),
    driver: Arc::new(sc_app_icon::NoopDriver),
});
```

## Owns

- Slice: `app_icon.state` (`AppIconState`: `choice`, `version`, `customAllowed`, localized `presets`, `texts`).
- Route: prefix `app_icon` (`current` / `current.png` / empty path -> PNG `no-store`; `<id>.webp` -> preset WebP immutable).
- RPC methods (3):
  - `app_icon.set` (`{ id }`; error `unknown_preset`).
  - `app_icon.pick` (returns state or `null` if cancelled; errors `custom_unavailable`, `empty`, `too_large`, `unsupported_format`, `invalid_image`, `io`, `busy`, `unavailable`).
  - `app_icon.reset` (back to `ember`).
- Presets (21): `ember`, `mono`, `glass`, `dusk`, `wave`, `porcelain`, `sakura`, `vinyl`, `aurora`, `neon`, `moon`, `holo`, `paper`, `pixel`, `jelly`, `gold`, `phones`, `cat`, `synthwave`, `cassette`, `classic` (`preset_art(id)` exposes the embedded WebP bytes).
- Host-called methods: `state()`, `slice()`, `current_png()`, `icon_rgba(size)`, `set_custom_from_path(path)`.
- File: `<data_dir>/app-icon.png` (512 px square crop from png/jpeg/webp, up to 16 MiB / 4096 px; existing `app-icon.png` with default `ember` is adopted at startup; `appIcon` legacy import comes through `sc-settings`).
- Texts: `app_icon` namespace in `sc-i18n` across all 7 languages.
- No families, events, streams, or own `sc-store` doc.

## Runs on its own

- Two tasks spawned in `register` (aborted on drop): event-driven settings watcher (`run::run`) and one-shot startup icon restore (`run::restore_weak`, calling `driver.apply` on `spawn_blocking`). No periodic timers.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile implements `AppIconDriver` returning `allows_custom() == false` and maps `Icon::Preset { id, .. }` to bundled alternate app icons (iOS `setAlternateIconName` / Android activity-alias).

## Test

```sh
cargo test -p sc-app-icon
```
