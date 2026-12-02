# sc-rooms

Listen Together rooms on `sc-api`, `sc-auth`, `sc-player`, `sc-settings`, `sc-link`, `sc-chat-app` and `sc-i18n`. The UI renders slices and calls rpc; the player obeys the room through narrow hooks.

```rust
let mut deps = sc_rooms::Deps::new(api, auth, player, settings);
deps.chat = Some(chat);
let rooms = sc_rooms::register(&mut builder, deps);
```

Register `sc-settings`, `sc-api`, `sc-auth`, `sc-link`, `sc-player` (and `sc-chat-app` when chat is enabled) before `sc-rooms`. `sc-rooms` subscribes to `link.open` for 6-char room invite codes (`scd://invite?token=...`), to `auth` for sign-out cleanup, and to `sc-chat-app` for room chat linking and track suggestions. Room chat stays in `sc-chat-app` and `sc-chat-runtime`.

## Slices and events

| key | value |
| --- | --- |
| `rooms.state` | room lifecycle, role, code, visibility, title, ordered members with per-actor actions, rules, perks, playback snapshot, suggestions, error |
| `rooms.sync` | UI sync state: phase, status, waiting count, badge, online counts (writes only on visible changes) |
| `rooms.open` | public open rooms list, availability, loading/watching flags, error |
| `rooms.chat` | room chat link state (`idle`/`opening`/`open`/`off`/`failed`), conversation id, exit card (`ended`/`kicked`/`evicted`), handoff banner |

Event `rooms.notice` carries `RoomNotice` (`memberJoined`, `memberLeft`, `hostLeads`, `youLead`, `roomEnded`, `kicked`, `evicted`, `error`) with localized text from the `rooms` namespace in `sc-i18n`.

A slice is written only when its value changed; empty long-poll responses do not mutate any slice.

## Sync and drift

- Long poll uses `GET /rooms/{code}?since=<version>&follow=true` with 35 s timeout and exponential backoff on transient failures.
- Clock offset calibrates over an 8-sample window (startup warmup + periodic refresh) using the lowest-RTT sample.
- Barrier start: when the host changes track with online guests, the player holds in the start gate until guests report `PUT /rooms/{code}/ready` (or timeout), then publishes `playing` with a lead window.
- Guest drift: deadband 350 ms (settled at 150 ms), gentle +-2% pitch-preserving rate nudge up to 1000 ms, hard seek above 1000 ms (or forced >350 ms) with a 2.5 s cooldown.

## Methods

Lifecycle: `rooms.create`, `rooms.join`, `rooms.join_open`, `rooms.leave`, `rooms.end`, `rooms.set_public`, `rooms.open_list`, `rooms.open_watch`, `rooms.share_text`, `rooms.clear_error`, `rooms.sync_stats`, `rooms.set_crossfade`, `rooms.preview`.

Chat and suggestions: `rooms.chat_retry`, `rooms.chat_dismiss`, `rooms.check_link`, `rooms.suggest`, `rooms.queue_suggestion`.

Moderation and settings (forwarded to `sc-chat-runtime` / `sc-chat-app`): `rooms.kick`, `rooms.ban`, `rooms.mute`, `rooms.set_moderator`, `rooms.rename`, `rooms.set_chat_enabled`, `rooms.set_links`, `rooms.set_slow_mode`, `rooms.set_images`, `rooms.set_cover`, `rooms.set_backdrop`, `rooms.backdrop_pick`, `rooms.backdrop_stored`, `rooms.backdrop_stop`, `rooms.backdrop_report`. Active room backdrop, cooldown and image attach policy sync into `sc-chat-app`.

## Texts

Namespace `rooms` in `sc-i18n` across all 7 languages (`en`, `ru`, `tr`, `ko`, `pt`, `es`, `fr`).

## Tests

`cargo test -p sc-rooms` runs ported rule and scenario tests, TS schema duplicate checks, single-app lifecycle/invite/error/empty-poll tests, and two-app host/guest sync tests against a local HTTP rooms server with a real `sc-player` and silent `sc-audio::Engine`.
