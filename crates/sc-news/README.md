# sc-news

Remote news catalog (`news-dist` `v1/index.json` via `sc_net::RawFetcher`), atomic disk index and SHA-256/magic-byte verified media cache served on `/m/news_media`, live targeting (app version, OS, STAR, language, time window), typed markdown AST (`NewsBlock`/`NewsInline`, no HTML), read/seen/dismiss persistence (`sc-store`), and action execution filtered against registered RPC methods. Does not render HTML or navigate UI routes itself (emits `news.navigate`).

## Wire it

- Needs: `sc-app`, `sc-auth`, `sc-i18n`, `sc-net`, `sc-rpc`, `sc-settings`, `sc-store`.
- Ports to implement:
  - `Clock` (`crates/sc-news/src/clock.rs`): optional custom clock (built-in `SystemClock`).
- Module order: call `sc_news::register(&mut builder, deps, config)` after `sc-store`, `sc-net`, `sc-auth`, and `sc-settings`; after `builder.build()`, call `sc_news::bind(&app)` so action buttons filter against all registered RPC methods via `app.has_method`.

```rust
let news = sc_news::register(
    &mut builder,
    sc_news::NewsDeps { store: store.clone(), net: net.clone(), settings: settings.clone(), auth: auth.clone() },
    sc_news::NewsConfig::default(),
)?;
let app = builder.build();
sc_news::bind(&app);
```

## Owns

- Slices (4): `news.channel`, `news.feed`, `news.announcement`, `news.banner`.
- Event: `news.navigate` (`NewsNavigate`).
- Route: prefix `news_media` (`/m/news_media/<sha256>.<ext>`, immutable cache).
- RPC methods (5): `news.refresh`, `news.mark_read`, `news.mark_seen`, `news.dismiss`, `news.act`.
- Store doc: `news` (v2; v1 -> v2 migration marks `discord-server-2025-04` read and dismissed).
- Disk cache: `<data_dir>/news/index.json` and `<data_dir>/news/media/<sha256>.<ext>` (GC on index swap).
- Legacy import: one-time import of `<data_dir>/news.json` (Zustand).
- Texts: `news` namespace in `sc-i18n` across all 7 languages.
- No families or streams.

## Runs on its own

- `watch_bus` (language changes and focus-return retry after failure with >=5 min gap) and `watch_auth` (`SignedIn | SignedOut | Premium`).
- `spawn_background_poll`: first fetch after 3 s (`startup_delay`; 30 s `launch_window`), periodic every 45 min + 0..15 min jitter, manual refresh throttled to 30 s.
- `arm_window_timer`: single timer to next item appearance/expiry boundary capped at 24 h.
- `spawn_media_prefetch`: prefetches pending media with concurrency 2.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards or extra mobile ports (`NewsConfig::os` defaults to `std::env::consts::OS`). Remember to call `sc_news::bind(&app)` after `builder.build()`.

## Test

```sh
cargo test -p sc-news
```
