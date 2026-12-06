# sc-model

Domain types (`Track`, `User`, `UserProfile`, `WebProfile`, `Playlist`, `PlaylistKind`, `Comment`, `Urn`, `UrnKind`, `TrackEnrichment`, `TrackScdMeta`), URN helpers, track title/artist/participant display parsing, and `ts-rs` TypeScript bindings. Does not do networking, disk I/O, persistence, or `sc-app` registration.

## Wire it

- Needs: no other workspace crates.
- Ports: none.
- Module order: pure library, no `register` call.

```rust
use sc_model::{canonical_track_urn, display::track_display, Track};

let urn = canonical_track_urn("12345");
let parts = track_display(&track);
```

## Owns

- Domain types and URN helpers (`canonical_track_urn`, `track_id`, `track_urn_from_storage_name`).
- Display parser (`display::track_display`, `display_title`, `artist_display`, `artist_link_items`, `participants`, `fold_name`, `split_names`).
- No slices, families, RPC methods, events, streams, routes, or store docs.

## Runs on its own

None.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-model
```
