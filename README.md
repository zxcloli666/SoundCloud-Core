# SoundCloud Core

Shared Rust crates of the SoundCloud apps.

A crate lives here only if it is platform neutral: it builds for Windows, Linux, macOS, Android and iOS. Desktop-only crates (tray and the like) stay in Desktop, and the Tauri app keeps only the UI shell.

| Crate | What it is |
|---|---|
| [`sc-chat-wire`](crates/sc-chat-wire) | chat wire format and crypto, the protocol spec and the test vectors |
| [`sc-chat`](crates/sc-chat) | chat client core: sealed channel, store, sync, outbox, search |
| [`sc-chat-runtime`](crates/sc-chat-runtime) | the one chat runtime for desktop and mobile: lifecycle, session, keys policy, device limit, status watch |
| [`sc-chat-app`](crates/sc-chat-app) | the chat module on sc-app: status, config, badge, list and conversation slices, login and life rpc, chat transport on sc-net, chatmedia route; threads (windowed rows, messages, composer, typing), search, members, block and report, settings, devices, public chat |
| [`sc-chat-ffi`](crates/sc-chat-ffi) | UniFFI wrapper of `sc-chat`: an AAR for Android and an XCFramework for iOS, see [docs/chat-mobile.md](docs/chat-mobile.md) |
| [`sc-audio`](crates/sc-audio) | playback engine: decode, EQ, effects, crossfade, silence skip, spectrum, preview player, cpal output, silent wall-clock output for tests and headless runs |
| [`sc-diag`](crates/sc-diag) | diagnostics bundle contract of the apps and the Backend; `cargo run -p sc-diag --bin export-diag-contract` writes `contract/diag-contract.json` |
| [`sc-model`](crates/sc-model) | domain types (Track, User, Playlist, Comment), Urn, track title and artist display parsing, TS types through ts-rs |
| [`sc-store`](crates/sc-store) | disk persistence of app state: typed JSON docs, versions and migrations, throttled atomic writes, legacy zustand import and KV |
| [`sc-settings`](crates/sc-settings) | shared user settings: typed Core fields, validation and normalization, `sc-store` doc, `sc-app` slice and RPC methods (EQ fields are refused there, they change only through `sound.*`), legacy `sc-settings.json` v27 migration |
| [`sc-fingerprint`](crates/sc-fingerprint) | browser TLS and HTTP/2 fingerprints for wreq, the only HTTP client of the apps and the Backend |
| [`sc-rpc`](crates/sc-rpc) | rpc router, push channel messages and the TypeScript schema of the app API, transport-agnostic, see [docs/rpc.md](docs/rpc.md) |
| [`sc-app`](crates/sc-app) | app kit: versioned slices and families, the change bus, platform ports, modules, GET routes with byte ranges and the built-in `app` module |
| [`sc-i18n`](crates/sc-i18n) | user-facing string tables for Rust crates in all app languages (chat alerts, tray labels, dialogs) |
| [`sc-net`](crates/sc-net) | HTTP transport core: fingerprinted fetch, edge tier routing, DoH fallback, relay pro, health probes, audio routes, disk image cache and asset proxy served as the `img` and `asset` routes |
| [`sc-netcheck`](crates/sc-netcheck) | network diagnostics check, DPI/DNS/volume verdict engine, manual fixes and localized report builder over `sc-net` (OS probes via `NetProbe`) |
| [`sc-api`](crates/sc-api) | catalog API client on `sc-net`: typed calls, main and star routing with failover, host verdicts and probes in the `api.hosts` slice, the status page check for playback servers, 401 and 429 burst events |
| [`sc-auth`](crates/sc-auth) | session on `sc-api`: the token in the `auth` doc with the legacy `sc-auth.json` import, the `/me` user, premium with its cooldown, silent renew and the relogin modal in the `auth.session` slice |
| [`sc-scrobble`](crates/sc-scrobble) | Last.fm and ListenBrainz scrobbling over `sc-net`: accounts, offline queue, Last.fm auth flow, the play-count tracker rules, `scrobble.*` slices and methods |
| [`sc-cache`](crates/sc-cache) | track cache on `sc-net`, `sc-api` and `sc-auth`: quality ladder over storage, api, direct and anon sources, pins, bulk saves, eviction, export with tags (transcoding via the `Transcoder` port), the offline index doc with the legacy `offline-index.json` import, track resolve on the stream hosts, and the `cache.saved`, `cache.offline`, `cache.bulk` slices with the `download:` progress family |
| [`sc-player`](crates/sc-player) | player queue, state and the deck on `sc-api`, `sc-cache`, `sc-audio`, `sc-auth` and `sc-scrobble`: shuffle, repeat, play next, origins and contexts, autopilot with the context, wave and related continuation, the one wave, related and tracks-by-id fetch path (`Player::wave`, `related`, `tracks_by_urns`) that `sc-library` also uses, the taste write tracker that holds wave fetches until likes and skips land (`taste_wait`, 2 s) and the taste notes stream, the `player` doc with the legacy `sc-player.json` import; the deck loads through the cache (copy race, stuck watchdog, early-end refetch, a servers-down check after a halted skip streak) and local files through the `LocalFiles` port, refreshes the started track metadata, drives volume, speed, normalization and skip silence on the engine (EQ and effects belong to `sc-sound`), crossfades, preloads, writes history, listened time and taste events, feeds the scrobbler and the cache `playing` watch; `player.*` slices with `player.deck`, methods and events with `player.notice` |
| [`sc-library`](crates/sc-library) | server state on `sc-api`, `sc-auth`, `sc-player` and `sc-cache`: list queries with paging, refresh, collection sync, a recheck of stuck collections when the app is visible again and eviction in the `list:` family, entities shared by urn in `track:`, `user:`, `playlist:` that take the deck's fresh track copies and send newer ones back to the player, optimistic likes, dislikes, superlikes, follows, orders, comment likes and moment reactions, liked tracks and their order kept in the cache offline index, one liked snapshot shared with the player's shuffled likes, blocked artists and keyword filters fed to the player with the legacy `sc-blocked-artists.json` import, the `/me/sync` status, playlist writes (create with delayed refreshes, add, remove, debounced reorder, details, sharing, delete, duplicates, cover upload with sync watch in `cover_change:`) and track writes (details, sharing, delete, rating in `rating:`) with rollback, comments and timed comments in `comment:`, page data keys for artist, album, aura, listening stats and history, uploads with progress in `upload:` and collection export with numbered file names; discovery: debounced search and Discover input (`library.type`, 350 and 220 ms, the settled query in `library.search`), the home station pick in the `home` doc with the old `homeStation` import in `library.home`, search keys for tracks, playlists, strips, lyrics, vibe (2.5 s polls while the index prepares) and search wave with the old retry and trouble rules, link resolve, text filter, the `search` doc (history, prefs) with the legacy `sc-search-history.json` and `sc-search-prefs.json` import in `library.search`, discover catalogs with cursor paging to the cap in `catalog_artist:` and `catalog_album:`, years, tags, spotlight, summary, random picks, the related pool feed, related tracks, home, similar and artist cluster waves with the feed filter and trouble, moments and the teaser, the infinite wave top-up with wave and cluster feedback, featured play, genre colors and aura, new releases with heard tracks and the release watcher (first check after 60 s, then every 30 min) that sends `library.releases`, with the `releases_seen` doc and the legacy `sc-releases-seen.json` import |
| [`sc-sound`](crates/sc-sound) | sound shaping on `sc-player`, `sc-settings`, `sc-audio` and `sc-auth`: effect presets with the speed restore point, manual effects, STAR gating, EQ bands, presets, preamp and curve, APO and GraphicEQ text import and export, per-track sound with the baseline restored on track change (cap 500), the only code that pushes EQ, effects and premium to the engine; `effects` and `track_sound` docs with the legacy `sc-effects.json` and `sc-track-sound.json` import, `sound.*` slices and methods |
| [`sc-lyrics`](crates/sc-lyrics) | lyrics on `sc-api`, `sc-auth`, `sc-player`, `sc-settings` and `sc-library`: one LRU entry cache (24) in the `lyrics:` family for the playing and any opened track with the status (loading, none, plain, synced, pending, error), the old retry and poll rules (`Timing`, mobile passes its own), synced and word-tag parse, display rows with pause rows and sweep marks, the per-track offset (step 0.5, limit 15, 500 kept) applied to lines, words and ends together; own lyrics (paste, attach, find through `lyrics.find` with its 12-query cache, edit text, reset) with the sync loop, retries, refused statuses and the pending doc; the active line and word from the player position without a clock tick (`lyrics.active` changes only on a new line or word, the UI sweeps from `marks` and the player clock), the timed comments timeline from the `sc-library` list in `lyrics.comments` with the +-2 s window, the Discord line (`Lyrics::discord_line`, gated by `set_discord`); `lyrics_offset` and `own_lyrics` docs with the legacy `sc-lyrics-offset.json` and `sc-own-lyrics.json` import, `lyrics.*` slices, methods and the `lyrics.notice` event |
| [`sc-palette`](crates/sc-palette) | cover colors on `sc-net` and `sc-player`: the old cover and home scene palettes ported 1:1 (hue bins, clusters, tints), image decode and a Triangle downscale to 32 and 48 px on a blocking thread, `palette.current` for the playing track (cover from the artwork at t200x200, scene from artwork or avatar at t500x500, stale results never win), `palette.cover` and `palette.scene` for any cover with an LRU of 48 and one fetch per URL |

Apps pin a crate by its tag, `<crate>-v<version>`:

```toml
sc-chat = { git = "https://github.com/zxcloli666/SoundCloud-Core", tag = "sc-chat-v0.1.0" }
```

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

CI runs the tests on Linux, macOS and Windows and `cargo check` for Android (`aarch64`, `armv7`, `x86_64`) and iOS (device and simulator). `chat-mobile.yml` builds the Android AAR and the iOS XCFramework and keeps them as run artifacts.

The chat integration tests need the Backend dev stack from `scripts/chat-it.sh`, see [crates/sc-chat/tests/integration](crates/sc-chat/tests/integration/README.md).

## License

MIT
