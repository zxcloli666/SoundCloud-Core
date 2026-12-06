# sc-waveform

SoundCloud waveform JSON fetcher and downsampler over `sc-net`: caches raw waveform samples in memory with bounded LRU and TTL (`CACHE_LIMIT = 256`, `CACHE_TTL = 30 min`, in-flight deduplication) and renders full tracks or time windows into normalized `0..1` bar arrays (`MAX_BARS = 512`). Does not persist waveforms to disk, decode audio files, or own slices/events.

## Wire it

- Needs: `sc-app`, `sc-net`, `sc-rpc`.
- Ports: none.
- Module order: register after `sc-net` (reads `track:<urn>` from the app store when called with `urn` instead of `url`).

```rust
let waveform = sc_waveform::register(&mut builder, net.clone());
```

## Owns

- RPC method: `waveform.bars` (`{ urn? | url?, count, startMs?, lengthMs? }`, returning normalized bars or `null`).
- No slices, families, events, streams, routes, store docs, or legacy imports.

## Runs on its own

No persistent background loops or timers. Cache misses spawn a short-lived leader fetch task; the 30 min TTL is checked lazily on lookup.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-waveform
```
