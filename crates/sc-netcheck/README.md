# sc-netcheck

Multi-phase network diagnostics over `sc-net` (DNS, TCP, TLS, HTTP, DoH, volume/throttling, relay/pro routes, external internet/status checks), DPI/DNS/volume verdict engine, manual fix commands, bounded report history, and localized report text. Does not inspect OS processes, interfaces, or TCP socket options directly (the host supplies `NetProbe`).

## Wire it

- Needs: `sc-app`, `sc-i18n`, `sc-net`, `sc-rpc`.
- Ports to implement:
  - `NetProbe` (`crates/sc-netcheck/src/probe.rs`): `detect_env`, optional `tcp_stats`; pass `Some(Arc<dyn NetProbe>)` or `None` in `NetCheckConfig.probe`.
  - Optional `CallStateFn` callback (`crates/sc-netcheck/src/lib.rs`) returning the current call-proxy state label.
- Module order: register after `Net` is built and before `sc-diag-app` (if passing `Some(netcheck)` in `DiagDeps`).

```rust
let netcheck = sc_netcheck::register(
    &mut builder,
    net.clone(),
    sc_netcheck::NetCheckConfig {
        probe: None,
        install: "source".into(),
        call_state: None,
        data_dir: None,
    },
);
```

## Owns

- Slice: `netcheck.state` (`NetCheckState { running, report }`, `SLICE_KEY`).
- RPC methods: `netcheck.run`, `netcheck.last`, `netcheck.report_text`, `netcheck.auto`, `netcheck.verdict`.
- File (raw atomic JSON in `data_dir`, not `sc-store`): `netcheck.json` (version 2, up to 5 reports / 256 KiB).
- Texts: `netcheck` namespace in `sc-i18n`.
- No families, events, streams, routes, or legacy imports.

## Runs on its own

- `hydrate`: one-shot startup task reading `netcheck.json` into `netcheck.state`.
- `watch_events`: subscribes to `net.subscribe()` and runs auto-checks on `NetEvent::AutoCheckRequested`, with backoff starting at 600 s and doubling up to 3600 s on repeated identical verdicts.
- On-demand deduplicated check runs (up to 6 parallel target probes, 30 s target cap, 15 s app timeout, 5 s env budget, 120 s `STALE_MS`).

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no `cfg(target_os)` guards; detects `Os::{Windows, Mac, Linux, Android, Ios}` via `std::env::consts::OS`. Mobile passes `probe: None` (sets `probe_missing = true`) or provides a mobile `NetProbe`.

## Test

```sh
cargo test -p sc-netcheck
```
