# sc-palette

Cover and 4-color ambient scene palette extraction over `sc-net` and `sc-player`: fetches artwork, decodes JPEG/PNG/WebP on blocking threads, caches results in memory (48-entry LRU per palette kind with in-flight deduplication), and publishes the playing track's cover and scene palettes in `palette.current`. Does not persist palettes to disk or serve HTTP routes.

## Wire it

- Needs: `sc-app`, `sc-net`, `sc-player`, `sc-rpc`.
- Ports: none.
- Module order: register after `sc-net` and `sc-player`.

```rust
let palette = sc_palette::register(&mut builder, sc_palette::Deps {
    net: net.clone(),
    player: player.clone(),
});
```

## Owns

- Slice: `palette.current` (`Option<CurrentPalette>`, `CURRENT_KEY`).
- RPC methods: `palette.cover`, `palette.scene`.
- No families, events, streams, routes, store docs, or legacy imports.

## Runs on its own

- `run::run`: event-driven task (no timers) subscribing to the app bus for `player.now` and `player.queue`, spawning artwork fetches and `spawn_blocking` image decodes so stale results never overwrite newer tracks.
- Drawing gate: while `App::drawing()` is `false`, all artwork fetches, decodes, and `palette.current` publishes stop (in-flight work is cancelled on hide) and reconcile once against the live track when drawing turns `true`. Nothing in `sc-palette` needs to run while hidden.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-palette
```
