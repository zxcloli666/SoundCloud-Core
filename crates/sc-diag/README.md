# sc-diag

Diagnostics wire contract shared by the SoundCloud apps and Backend: `Bundle`, `EventsBody`, `App`, `Session`, `Trigger`, `Attempt`, `ErrorEntry`, `Report`, strict payload validators (`Bundle::check`, `EventsBody::check`, `App::check`), deterministic 16-hex error `fingerprint()`, and JSON Schema export (`contract/diag-contract.json`). Does not capture logs, install panic hooks, queue events, or upload bundles (`sc-diag-app` does that).

## Wire it

- Needs: no other workspace crates.
- Ports: none.
- Module order: pure schema library, no `register` call.

```rust
use sc_diag::diag::{Bundle, MAX_BUNDLE_BYTES};
use sc_diag::diag_fingerprint::fingerprint;

let fp = fingerprint("playback", "decode failed", Some("player.rs:42"));
assert_eq!(MAX_BUNDLE_BYTES, 256 * 1024);
```

## Owns

- Contract schema file: `crates/sc-diag/contract/diag-contract.json` (`CONTRACT_VERSION = 1`, `BUNDLE_KIND = "scd-diagnostics"`, `BUNDLE_VERSION = 1`, `MAX_BUNDLE_BYTES = 256 KiB`), regenerated with `cargo run -p sc-diag --bin export-diag-contract`.
- No slices, families, RPC methods, events, streams, routes, or store docs.

## Runs on its own

None.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-diag
```
