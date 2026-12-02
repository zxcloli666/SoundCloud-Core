# sc-diag-app

Platform-neutral diagnostics runtime for the SoundCloud apps: rotating redacted `desktop.log` sink and `tracing_subscriber::Layer`, panic capture (`last_panic.json`), persistent install id (`diag_install.txt`), deduped error ring, persistent error queue with background flush (`POST /diag/events`), bundle builder and upload (`POST /diag/bundles`) with offline file fallback, live listeners for request and playback errors, and `diag.*` RPC.

## Boot

Call `sc_diag_app::boot` at process start before building the app or opening windows, then pass the returned `LogSink` into `DiagConfig`:

```rust
let sink = sc_diag_app::boot(sc_diag_app::BootConfig::new(
    data_dir.clone(),
    log_dir.clone(),
    env!("CARGO_PKG_VERSION"),
))?;

let mut config = sc_diag_app::DiagConfig::new(data_dir, log_dir, app_meta);
config.downloads_dir = downloads_dir;
config.log_sink = Some(sink);

let diag = sc_diag_app::register(&mut builder, config, deps)?;
```

`boot` opens and rotates `<log_dir>/desktop.log` (5 MiB cap at startup and runtime), installs `tracing_subscriber` with `FileLogLayer` (and optional stderr output), arms the panic hook with `<data_dir>/last_panic.json`, and writes the session banner.

`register` reads `sendErrorReports` from `sc-settings` before touching `last_panic.json` or `diag_queue.json` (turning it off clears the queue on disk), loads or creates the 12-char lowercase hex install id, ingests any previous panic, and starts listeners for `ApiEvent::RequestFailed`, `CacheEvent::RequestFailed`, `player.notice` (`loadError`), `settings.core`, and the 60 s / `FLUSH_AT=10` queue flush loop.

Tests construct `DiagConfig` with isolated `TempDir` paths and skip `boot`; nothing in `DiagHandle` uses process-global state.

## Slice

- `diag.info` (`DiagInfo`): `{ logDir, logFile, lastSavedFile: string | null }`

## RPC Methods

- `diag.log { level, message }` -> `null` (`level`: `"debug" | "info" | "warn" | "error"`; redacts secrets, flattens newlines, caps at 4096 chars)
- `diag.report_error { kind, message, stack, componentStack, trace, context }` -> `null` (records in error ring, opens the 10 min debug window on `render | request | playback`, queues when `sendErrorReports` is enabled)
- `diag.send_report { trigger }` -> `{ kind: "code", code } | { kind: "file", file }` (opens debug window, builds a `<= 256 KiB` contract-valid `Bundle`, uploads to `POST /diag/bundles`, falls back to atomic `scd-diagnostics-YYYYMMDD-HHMMSS.json` in `downloads_dir` and updates `diag.info.lastSavedFile`)
