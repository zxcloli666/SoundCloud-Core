# sc-pay-card

Sandboxed Lua 5.4 card-payment runner with Ed25519 signed bundle verification (`CONTRACT = 2`, `SERIAL_FLOOR = 10_000_000_000`, monotonic `SerialStore` replay guard), P-256 ECDH-ES + A256GCM JWE card encryption, HTTP/3DS host allowlists, card formatting and zeroizing, and a 3DS confirmation page visitor (`visit`). Intentionally has no `sc-app`, `sc-net`, `sc-auth`, or `sc-rpc` dependencies (`sc-pay` drives it).

## Wire it

- Needs: no other workspace crates.
- Ports to implement:
  - `Fetch` (`crates/sc-pay-card/src/fetch.rs`): synchronous `call(&self, Request) -> Response`, invoked from `spawn_blocking` inside the Lua VM.
- Module order: standalone library called by `sc-pay`; no `register` call.

```rust
let serials = sc_pay_card::SerialStore::at(data_dir.join("pay_bundle_serial.txt"));
let session = sc_pay_card::open(bundle, params, env, &keys, &serials, now, fetch)?;
let outcome = session.submit(card)?;
```

## Owns

- Monotonic bundle serial file written atomically at the path given to `SerialStore::at`.
- Sandbox limits: 24 HTTP calls max, 45 s execution time, 32 MiB Lua memory, instruction hook every 50000 ops.
- No `sc-app` slices, families, RPC methods, events, streams, routes, or `sc-store` docs.

## Runs on its own

None (executes on demand on `spawn_blocking` inside `Session::run`; `visit()` applies `tokio::time::timeout` for the caller's budget).

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Bundles vendored Lua 5.4 via `mlua` (requires a C compiler for the target). Mobile hosts using `sc-pay` can use `sc-pay`'s default `sc-net` `Fetch` or supply a custom `Fetch`.

## Test

```sh
cargo test -p sc-pay-card
```
