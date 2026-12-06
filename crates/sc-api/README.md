# sc-api

SoundCloud catalog API client over `sc-net`: typed JSON `Api::call`, raw `Api::bytes`, SSE/chunk `Api::stream`, main and star host routing with failover, degraded-host detection, active `/health` probes, internet and status-page checks, persisted `offlineBypass`, and 401/429 burst events. Does not store auth tokens or renew sessions (`sc-auth` drives `Api::set_session`).

## Wire it

- Needs: `sc-app`, `sc-net`, `sc-rpc`, `sc-store`.
- Ports: none.
- Module order: construct `Api::new(net, Endpoints::default())` inside a Tokio runtime and call `sc_api::register(&mut builder, &store, &api)` after `sc-store` and `sc-net`, before `sc-auth` and all API consumers.

```rust
let api = sc_api::Api::new(net.clone(), sc_api::Endpoints::default());
sc_api::register(&mut builder, &store, &api)?;
```

## Owns

- Slice: `api.hosts` (`Hosts`, `HOSTS_KEY`).
- Event: `api.refused` (`Refusal`, `REFUSED_EVENT`).
- Broadcast events (`Api::subscribe()`): `ApiEvent::{SessionRejected, RateLimited, SessionWorks, PremiumSuspect, MainBack, Refused, RequestFailed}`.
- RPC methods: `api.probe`, `api.dismiss_modal`, `api.dismiss_banner`, `api.reopen_modal`, `api.set_offline_bypass`.
- Store doc: `app_status` (v1, `offlineBypass`).
- Legacy import: one-time import of `<data_dir>/sc-app-status.json` (Zustand `offlineBypass`).
- No families, streams, or routes.

## Runs on its own

- Two bridge tasks spawned by `register`: `hosts` watch -> `api.hosts` slice, and `api.subscribe()` -> `api.refused` app event.
- Initial `api.request_probe(false)` on register; 5 s min probe gap, 5 s hop timeout, 2 s confirmation delay.
- `start_recheck`: 15 s interval probe task active while main is down or `NoInternet`, stopped on recovery or drop.
- Degraded-main expiry timer (60 s window, 60 s cooldown, 120 s re-arm); stream stall guard defaults to 60 s.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-api
```
