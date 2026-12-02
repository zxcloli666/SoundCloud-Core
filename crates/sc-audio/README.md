# sc-audio

Playback engine of the SoundCloud apps. No UI, no Tauri: a handle, a few setters and event streams.

```rust
let engine = Engine::start(EngineConfig { cache_dir: Some(dir) });
let mut events = engine.subscribe();

engine.load(Input::Path(path), LoadOptions::default()).await?;
engine.set_volume(0.5);
engine.seek(42.0)?;
engine.position();
```

## API

| | |
|---|---|
| `Engine::start(config)` | opens the default output, or plays into a silent one until a device appears |
| `load(Input, LoadOptions)` | path or bytes; crossfade, paused start, normalization cache key; a newer `load` or `stop` makes the older one fail with `Error::Superseded` |
| `play` `pause` `stop` `seek` | transport; `position()` and `duration()` are in source seconds at any rate |
| `set_volume` `set_rate` `set_pitch` `set_eq` `set_effects` `set_premium` `set_normalization` `set_skip_silence` `set_ab_loop` | live settings |
| `output_devices` `set_output_device` `follow_default_output` | cpal devices (Linux: the `pactl` sinks, `pactl set-default-sink` routing and a `pactl subscribe` watch of the default sink, polling every 2 s where `pactl` is missing), switch keeps the track and position, the default output is followed while the flag is on |
| `simulate_outputs` `simulate_default_output` | a silent engine plays on a made-up device list: the real switch and follow code runs without a sound card, for tests; a silent engine without it lists no devices and never asks the OS |
| `spectrum_running()` | whether the analyser is collecting samples, true only while a `subscribe_spectrum` receiver lives |
| `subscribe()` | `Event`: `Loaded`, `Playing`, `Paused`, `Stopped`, `Seeked`, `Ended`, `LeadSkipped`, `DeviceLost`, `DeviceRestored`, `DefaultOutputChanged`, `Error`; no position ticks, the clock is `position()` |
| `subscribe_spectrum()` | 64 bins at about 30 Hz; the analyser runs only while a receiver exists |
| `preview()` | second player on the same output for hover previews and moments: `play`, `stop`, `pause`, `set_volume`, `subscribe()` for `PreviewEvent::Ended` |
| `master()` | duck, speech over music, echo reference for the voice assistant |
| `eq::{import, export, auto_preamp, decode}` | EQ preset files (APO, Peace, graphic) |

Not here: system media controls, lyrics and comment timelines. They live in Desktop crates and in `sc-lyrics`.

## Mobile builds

`audiopus` builds libopus with autotools on unix hosts. The CI `cargo check` for Android and iOS points `OPUS_LIB_DIR` at an empty directory to skip it; an app build needs a libopus for its own target.
