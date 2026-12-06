# sc-store

Disk persistence for app state: typed versioned JSON docs (`Doc<T>`), sequential `Migrations`, throttled atomic writes (`<name>.json`, quarantining corrupt files to `<name>.json.broken`), `Kv` (`Doc<BTreeMap<String, Value>>`), and one-time legacy Zustand JSON parsing. Does not own app schemas, slices, or RPC methods.

## Wire it

- Needs: no other workspace crates.
- Ports: none.
- Module order: construct `Store::new(root, runtime)` before any crate that persists docs (`sc-settings`, `sc-api`, `sc-auth`, and feature modules).

```rust
use sc_store::{Migrations, Store};

let store = Store::new(data_dir.join("state"), runtime);
let doc = store.doc_with::<MyState>("my_doc", Migrations::new(1))?;
doc.update(|s| s.count += 1);
doc.flush().await?;
```

## Owns

- Disk envelope format: `{"version": u32, "value": T}` under `<root>/<name>.json` (atomic temp `<path>.<pid>.<seq>.tmp`, corrupt backup `<path>.broken`).
- Legacy reader (`legacy::{ZustandDoc, parse_zustand, load_zustand_bytes, load_zustand_file}`) for Zustand `{"version", "state"}` files; tried automatically on `Doc::open_with` fallback and `Kv::import_zustand_file`.
- No slices, families, RPC methods, events, streams, or routes.

## Runs on its own

- One background `writer_loop` Tokio task per opened `Doc<T>` (including `Kv`): coalesces writes with `DEFAULT_THROTTLE` (500 ms, configurable via `Store::with_throttle`), retries write errors after `throttle.max(200 ms)`, and flushes synchronously on `Drop`.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-store
```
