# sc-rpc

Transport-agnostic RPC `Router<S>` (JSON and bounded raw-bytes methods), slice/family/event schema registration, push channel wire messages (`ClientMsg`, `ServerMsg`), `RpcError`, name/header validation, and TypeScript (`rpc.ts`) code generation via `ts-rs`. Does not provide HTTP/WebSocket transport, state storage, or an event bus (`sc-app` builds on top of `sc-rpc`).

## Wire it

- Needs: no other workspace crates.
- Ports: none.
- Module order: wrapped by `sc-app`; apps normally register through `sc_app::Builder` rather than using `Router` directly. See [docs/rpc.md](../../docs/rpc.md).

```rust
use sc_rpc::{Router, RpcError};

let mut router = Router::<()>::new();
router.method("app.ping", |_, _: ()| async { Ok::<_, RpcError>("pong") });
let ts = router.typescript();
```

## Owns

- Wire types: `ClientMsg::{Subscribe, Unsubscribe}` and `ServerMsg::{Slice, Snapshot, Event}`.
- Standard error codes: `unknown_method`, `bad_args`, `internal`, `too_large`.
- Generated schema output: `<dir>/rpc.ts` via `Router::write_typescript(dir)`.
- No runtime slices, families, RPC methods, events, streams, routes, or store docs.

## Runs on its own

None.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-rpc
```
