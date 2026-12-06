# sc-net

HTTP transport core on `wreq` and `sc-fingerprint`: multi-tier edge routing (direct, relay, pro), DoH DNS fallback with distrust and zone warming, health probes and topology discovery, relay speed metering, `Net::open` streaming, `RawFetcher` (raw GitHub plus RU mirror with size and SHA-256 checks), disk `ImageCache` and `AssetProxy`, and the `img`/`asset` `sc-app` routes. Does not handle catalog host verdicts/failover (`sc-api`) or user network check reports (`sc-netcheck`).

## Wire it

- Needs: `sc-app`, `sc-diag`, `sc-fingerprint`, `sc-rpc`.
- Ports to implement:
  - `SystemProxy` (`crates/sc-net/src/system_proxy.rs`): `proxy_for`, optional `env_proxy_set` and `is_proxied`; pass via `NetConfig.system_proxy` (optional, `None` disables OS proxy lookup).
- Module order: construct `Net::new(config)` and call `sc_net::register(&mut builder, &net)` before `sc-api`, `sc-netcheck`, `sc-scrobble`, `sc-news`, `sc-cache`, `sc-video`, `sc-waveform`, `sc-palette`, `sc-import`, `sc-pay`, `sc-chat-app`, and `sc-diag-app`. Optionally call `net.start_health_on(app.runtime())`.

```rust
let mut config = sc_net::NetConfig::new(data_dir, cache_dir);
config.app_version = env!("CARGO_PKG_VERSION").into();
let net = sc_net::Net::new(config)?;
sc_net::register(&mut builder, &net);
let health = net.start_health_on(builder.runtime());
```

## Owns

- Routes: `img` (`/m/img/<base64-json>`, cached in `<data_dir>/images`), `asset` (`/m/asset/<base64-json>`, cached in `<cache_dir>/assets`).
- RPC methods: `image_cache.size`, `image_cache.clear`, `image_cache.enforce_limit`.
- Broadcast events (`Net::subscribe()`): `NetEvent::{EdgeConfigChanged, AutoCheckRequested, HealthRound}`.
- Files (raw atomic JSON in `data_dir`, not `sc-store`): `edge_state.json`, `health_identity.json`.
- No `sc-app` slices, families, `sc-app` events, streams, or legacy imports.

## Runs on its own

- When `start_health()` or `start_health_on()` is called (stopped via `HealthHandle::stop()`):
  - `net_watch::run`: polls primary UDP route every 10 s, detects wake (>20 s clock slack) and route changes, triggers a 45 s edge settle window.
  - `Agent::run`: probes topology/relays/pros/services every `probe_interval_secs` (default 300 s, clamped 30 s to 86400 s), or on nudges (15 s min gap, 180 s nudge floor).
- On-demand background tasks: DoH distrust/warming probes (suspect gap 300 s, warm every 600 s), relay speed comparisons (120 s / 600 s gaps), `edge_state.json` writer thread, and image cache disk writes/touch throttling (3600 s).

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS; production code has no OS-specific `cfg` guards (only Unix/Linux dev-tests). Mobile can pass `system_proxy: None` or implement `SystemProxy` from Android/iOS proxy settings.

## Test

```sh
cargo test -p sc-net
```
