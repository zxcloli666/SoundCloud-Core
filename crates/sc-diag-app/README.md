# sc-diag-app

Diagnostics runtime for the SoundCloud apps: rotating redacted `desktop.log` sink and `tracing_subscriber::Layer`, panic capture (`last_panic.json`), persistent 12-hex install id (`diag_install.txt`), deduped `ErrorRing`, persistent `diag_queue.json` with background `POST /diag/events` flush, `<= 256 KiB` contract-checked `Bundle` builder and `POST /diag/bundles` upload with offline file fallback, live error listeners, and `diag.*` slice/RPCs. Does not define the wire contract (`sc-diag`) or OS log/report reveal actions (`scd-diag`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-cache`, `sc-diag`, `sc-net`, `sc-netcheck`, `sc-rpc`, `sc-settings`.
- Ports: none (host passes `AppMeta` and optional `downloads_dir` in `DiagConfig`).
- Module order: call `sc_diag_app::boot` at process start before building the app; call `sc_diag_app::register` after `sc-settings`, `sc-net`, `sc-api`, `sc-auth`, and (when enabled) `sc-netcheck` and `sc-cache`.

```rust
let sink = sc_diag_app::boot(sc_diag_app::BootConfig::new(
    data_dir.clone(),
    log_dir.clone(),
    env!("CARGO_PKG_VERSION"),
))?;

let mut config = sc_diag_app::DiagConfig::new(data_dir, log_dir, app_meta);
config.downloads_dir = Some(downloads_dir);
config.log_sink = Some(sink);

let diag = sc_diag_app::register(&mut builder, config, sc_diag_app::DiagDeps {
    net, api, auth, settings, netcheck: Some(netcheck), cache: Some(cache),
})?;
```

## Owns

- Slice: `diag.info` (`DiagInfo { logDir, logFile, lastSavedFile }`).
- RPC methods:
  - `diag.log` (`{ level, message }`; redacts secrets, flattens newlines, caps at 4096 chars).
  - `diag.report_error` (`{ kind, message, stack?, componentStack?, trace?, context? }`; filters `"ResizeObserver loop"`, records in error ring, opens the 10 min debug window on `render`/`request`/`playback`, queues when `sendErrorReports` is enabled).
  - `diag.send_report` (`{ trigger }` -> `{ kind: "code", code }` or `{ kind: "file", file }`; uploads `POST /diag/bundles`, falls back to `downloads_dir` or errors with `"no downloads folder"` if `downloads_dir` is `None`).
- Files (raw atomic files, not `sc-store`): `<log_dir>/desktop.log` and `desktop.old.log` (5 MiB cap), `<data_dir>/last_panic.json` (always read and removed on register; recorded in `ErrorRing`, queued only when `sendErrorReports` is enabled), `<data_dir>/diag_install.txt`, `<data_dir>/diag_queue.json` (capacity 200), and `<downloads_dir>/scd-diagnostics-YYYYMMDD-HHMMSS.json` on offline fallback.
- Consumes: `ApiEvent::RequestFailed`, `CacheEvent::RequestFailed`, `player.notice` (`loadError`), `settings.core` (`sendErrorReports`; turning it off clears `diag_queue.json`).
- No families, emitted events, streams, routes, or `sc-store` docs.

## Runs on its own

- `listen::api_loop`, `listen::cache_loop` (when `deps.cache` is `Some`), and `listen::bus_loop`: event-driven error and settings watchers.
- `flush::flush_loop`: flushes up to 50 events to `POST /diag/events` (20 s timeout) every 60 s (`flush_interval`) or immediately when the queue reaches 10 items (`FLUSH_AT`).
- All tasks abort on `DiagHandle::shutdown()` or drop.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or extra ports. Mobile fills `AppMeta`, passes an app-writable `downloads_dir` if offline fallback is wanted, and may pass `netcheck: None` or `cache: None`.

## Test

```sh
cargo test -p sc-diag-app
```
