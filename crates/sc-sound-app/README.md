# sc-sound

Sound-shaping controller over `sc-player`, `sc-settings`, `sc-audio`, and `sc-auth`: manages effect presets and manual DSP parameters, 10-band EQ state with curve points and preset CRUD, APO/Peace/graphic EQ import and export, per-track sound overrides (cap 500), and sound indicator tokens. It is the single writer that pushes EQ, effects, and STAR premium gating to `sc-audio::Engine`. Does not perform DSP (`sc-audio`) or manage transport/queue (`sc-player`).

## Wire it

- Needs: `sc-app`, `sc-audio`, `sc-auth`, `sc-i18n`, `sc-player`, `sc-rpc`, `sc-settings`, `sc-store`.
- Ports: consumes `sc_app::FilePicker` (`crates/sc-app/src/picker.rs`) via `app.ports().picker` for `sound.import_eq_pick` and `sound.save_eq_pick`.
- Module order: register after `sc-store`, `sc-settings`, `sc-auth`, `sc-audio::Engine::start`, and `sc_player::bind`.

```rust
let sound = sc_sound::register(&mut builder, &store, sc_sound::Parts {
    player: player.clone(),
    settings: settings.clone(),
    engine: engine.clone(),
    auth: auth.clone(),
})?;
```

## Owns

- Slices: `sound.eq`, `sound.effects`, `sound.presets`, `sound.track`, `sound.tokens`, `sound.catalog`.
- RPC methods (18):
  - Effects: `sound.select_effect`, `sound.toggle_effects`, `sound.set_fx`, `sound.reset`.
  - EQ: `sound.set_eq_enabled`, `sound.set_eq_band`, `sound.eq_pointer`, `sound.set_eq_preamp`, `sound.apply_eq_preset`, `sound.reset_eq`, `sound.save_eq_preset`, `sound.delete_eq_preset`, `sound.import_eq`, `sound.export_eq`, `sound.import_eq_pick`, `sound.save_eq_pick`.
  - Per-track: `sound.remember`, `sound.forget`.
- Store docs: `effects` (v1), `track_sound` (v1).
- Legacy imports: one-time import of `<data_dir>/sc-effects.json` (Zustand v1) and `<data_dir>/sc-track-sound.json` (Zustand v1 or v2).
- Texts: `eq` namespace in `sc-i18n`.
- No families, events, streams, or routes.

## Runs on its own

- `watch::watch`: event-driven task (no timers) watching `settings.core`, `player.now`, `player.sleep` on the app bus and `auth.subscribe()` (`AuthChange::Premium`) to restore per-track sound and push EQ, effects, and premium state to `Engine`.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile only needs `FilePicker` if exposing `sound.import_eq_pick` or `sound.save_eq_pick`.

## Test

```sh
cargo test -p sc-sound
```
