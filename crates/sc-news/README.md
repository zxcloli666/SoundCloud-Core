# sc-news

Remote news catalog, disk cache, targeting, markdown AST, read/dismiss state, and typed actions on `sc-app`, `sc-store`, `sc-net`, `sc-auth`, `sc-settings`, and `sc-i18n`.

## Layout

- Fetches `refs/heads/news-dist/v1/index.json` and `<rev>/news/<id>/<media>` via `sc_net::RawFetcher` (RU mirror first, direct fallback).
- Caches `<data>/news/index.json` atomically and content-addressed media at `<data>/news/media/<sha256>.<ext>` (SHA-256 + magic-byte sniff + GC on index swap), served on `/m/news_media/<sha256>.<ext>`.
- Persists user state in `state/news.json` (`DOC_VERSION = 2`: `dismissed`, `bannerDismissed`, `seenAnnouncements`, `readIds`, `installedAt`, `checkedAt`) with `sc_store` v1 -> v2 migration and one-time legacy `news.json` import (`discord-server-2025-04` starts read and dismissed for migrated users).
- Boot publishes slices synchronously from disk cache with no network wait; first fetch at 3 s, periodic every 45-60 min, focus-return retry after failure (>= 5 min gap), manual refresh throttled to 30 s, and a single window-boundary timer (capped at 24 h) for offline appearance/expiry.
- Parses body markdown into typed `NewsBlock` / `NewsInline` values (no HTML).
- Evaluates targeting live against app version, OS, `auth.session` (STAR), `settings.language` (`lang -> en -> ru -> first`, or exact when `strictLang: true`), and `window`.

## Slices, RPC, Events

- Slices: `news.channel`, `news.feed`, `news.announcement`, `news.banner`.
- RPC: `news.refresh`, `news.mark_read`, `news.mark_seen`, `news.dismiss`, `news.act`.
- Event: `news.navigate`.
- Call `sc_news::bind(&app)` after `builder.build()` so action buttons are filtered against registered RPC methods via `app.has_method`.
