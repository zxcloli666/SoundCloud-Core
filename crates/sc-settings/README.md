# sc-settings

Shared cross-platform user `Settings`, field validation and normalization, `sc-store` persistence, `sc-app` slice and patch/reset RPCs, and initial language detection from the host locale. Does not own desktop-only preferences (`scd-settings`) and refuses EQ field mutations (`eqEnabled`, `eqGains`, `eqPreset`, `eqPreamp`, `eqCustomPresets` belong to `sc-sound`).

## Wire it

- Needs: `sc-app`, `sc-rpc`, `sc-store`.
- Ports: none (pass host `system_locale: Option<&str>` into `register`).
- Module order: register first among Core modules, right after `Store::new`, before `sc-app-icon`, `sc-api`, `sc-auth`, `sc-player`, `sc-sound`, `sc-library`, `sc-lyrics`, `sc-video`, `sc-import`, `sc-rooms`, `sc-news`, and `sc-diag-app`.

```rust
let settings = sc_settings::register(&mut builder, &store, Some("en-US"))?;
let current = settings.get();
```

## Owns

- Slice: `settings.core` (`Settings`, `SLICE_KEY`).
- RPC methods: `settings.patch`, `settings.reset`, `settings.set_video_kind_on`, `settings.set_playlist_sort`.
- Store doc: `settings` (v1).
- Legacy import: one-time import of `<data_dir>/sc-settings.json` (Zustand up to v27) when `settings.json` does not exist yet.
- No families, events, streams, or routes.

## Runs on its own

None beyond the underlying `sc-store` `Doc<Settings>` background writer loop (500 ms throttle).

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports; mobile passes its system locale string to `register`.

## Test

```sh
cargo test -p sc-settings
```
