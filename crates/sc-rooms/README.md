# sc-rooms

Listen Together rooms over `sc-api`, `sc-auth`, `sc-player`, `sc-settings`, `sc-link`, `sc-chat-app`, and `sc-i18n`: private and public rooms, open rooms list, long-poll room sync, 8-sample lowest-RTT clock calibration, barrier start gate, two-tier guest drift correction, personal queue save/restore, room invite handling (`link.open`), track suggestions, and room-chat/moderation/backdrop forwarding to `sc-chat-app`. Does not decode audio (`sc-player`/`sc-audio`), store room chat messages (`sc-chat-app`/`sc-chat-runtime`), or parse deep links (`sc-link`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-chat`, `sc-chat-app`, `sc-i18n`, `sc-link`, `sc-model`, `sc-player`, `sc-rpc`, `sc-settings`.
- Ports: none (takes concrete handles in `Deps`; clock is `WallClock::{System, Held, Custom}`).
- Module order: register after `sc-settings`, `sc-api`, `sc-auth`, `sc_player::bind`, `sc-chat-app` (when enabled), and `sc-link`.

```rust
let mut deps = sc_rooms::Deps::new(api, auth, player, settings);
deps.chat = Some(chat);
let rooms = sc_rooms::register(&mut builder, deps);
```

## Owns

- Slices (4): `rooms.state` (`RoomState`), `rooms.sync` (`RoomSync`), `rooms.open` (`RoomOpenList`), `rooms.chat` (`RoomChatState`).
- Event: `rooms.notice` (`RoomNotice`).
- RPC methods (33):
  - Lifecycle & open rooms (13): `rooms.create`, `rooms.join`, `rooms.join_open`, `rooms.leave`, `rooms.end`, `rooms.set_public`, `rooms.open_list`, `rooms.open_watch`, `rooms.share_text`, `rooms.clear_error`, `rooms.sync_stats`, `rooms.set_crossfade`, `rooms.preview`.
  - Chat & suggestions (5): `rooms.chat_retry`, `rooms.chat_dismiss`, `rooms.check_link`, `rooms.suggest`, `rooms.queue_suggestion`.
  - Moderation & room settings (15): `rooms.kick`, `rooms.ban`, `rooms.mute`, `rooms.set_moderator`, `rooms.rename`, `rooms.set_chat_enabled`, `rooms.set_links`, `rooms.set_slow_mode`, `rooms.set_images`, `rooms.set_cover`, `rooms.set_backdrop`, `rooms.backdrop_pick`, `rooms.backdrop_stored`, `rooms.backdrop_stop`, `rooms.backdrop_report`.
- Texts: `rooms` namespace in `sc-i18n` across all 7 languages.
- No families, streams, routes, own `sc-store` docs, or legacy imports (reads/writes `room_crossfade` and `room_access` in `sc-settings`).

## Runs on its own

- Always-on watchers: `auth_task` (sign-out cleanup) and `bus_task` (handles 6-char room invite codes from `link.open`).
- Active-room tasks (`Timing` defaults):
  - Long-poll loop: `GET /rooms/{code}?since=<v>&follow=true` (35 s poll timeout, 12 s quick timeout, 1 s..15 s backoff).
  - Clock calibration: 3-sample warmup, 8-sample lowest-RTT window, 60 s refresh.
  - Open-rooms watcher: refreshes every 20 s while watched.
  - Host heartbeat (15 s) and barrier start gate (8 s barrier timeout, 15 s gate timeout, 700 ms start lead, 600 ms host drift threshold).
  - Guest drift loop: checks every 1 s (350 ms deadband / 150 ms settled, +-2% pitch-preserving nudge up to 1000 ms, hard seek above 1000 ms with 2.5 s cooldown).
  - Chat link retry (1.5 s / 15 s..120 s), 3 s notice cooldown, 8 s handoff banner, 30 s profile wait.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards or extra mobile ports.

## Test

```sh
cargo test -p sc-rooms
```
