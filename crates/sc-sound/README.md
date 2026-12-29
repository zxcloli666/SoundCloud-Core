# sc-sound

Pure sound-shaping domain crate for SoundCloud apps. Holds the state machine (`SoundController`), 10-band EQ model, curve math, builtin and custom presets, APO/Peace/GraphicEQ import and export, effect presets and manual FX parameters, per-track overrides (cap 500), speed state, and sound indicator tokens.

Has no app bus, storage, RPC, or audio engine dependencies. For desktop/app integration (slices, RPC handlers, persistence, legacy imports, and pushing parameters to `sc-audio::Engine`), see `crates/sc-sound-app`.

## Dependencies

- `sc-dsp` (`eq` feature only, for `EqParams`, `FxSettings`, and EQ math)
- `serde`
- Optional `ts-types` feature (`ts-rs`) for TypeScript bindings

## Main API

- `SoundController`: pure state machine over `SoundState`. Every mutation returns `SoundOutput` containing the updated `Equalizer`, `Fx`, ready-to-apply `EqParams` and `FxSettings`, optional `Speed` change, `track_saved` flag, and UI `SoundToken`s.
  - EQ: `set_eq_enabled`, `set_eq_band`, `eq_pointer`, `set_eq_preamp`, `apply_eq_preset`, `reset_eq`, `save_eq_preset`, `delete_eq_preset`, `import_eq`, `export_eq`.
  - Effects: `select_effect`, `toggle_effects`, `set_fx`, `reset_all`.
  - Per-track and playback context: `set_track`, `set_live_speed`, `remember_track`, `forget_track`, `set_premium`, `set_sleep`, `set_looped`.
- `catalog()`: static EQ band metadata, bounds, builtin presets, and effect ranges.
- `curve`: SVG path and pointer coordinate conversion for the 10-band EQ editor.
- `transfer`: `import_eq_text`, `export_eq_text`, `decode_eq_bytes`, `auto_preamp`.

```rust
let mut ctrl = sc_sound::SoundController::new(sc_sound::SoundState::default());
let out = ctrl.set_eq_enabled(true);
// Apply out.eq_params and out.fx_settings to DspControl or an audio engine.
```

## Platforms

Pure Rust with no OS-specific code. Builds on Windows, macOS, Linux, Android, and iOS.

## Test

```sh
cargo test -p sc-sound
```
