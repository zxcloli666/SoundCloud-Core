# sc-notify

Shared notification and badge ports (`Notifier`, `Badge`, `Clock`) with no-op defaults, `Alert`/`SoundKind`/`BadgeState` models, body clipping (`BODY_MAX_CHARS = 180`), and per-key throttle/click `History` (5 s per-key throttle, 10 s click window). Does not display OS notifications or render dock/taskbar badges (the host implements `Notifier` and `Badge`).

## Wire it

- Needs: no other workspace crates.
- Ports to implement:
  - `Notifier` (`crates/sc-notify/src/notifier.rs`): `show`, `on_click`, `clicked` (default `NoopNotifier`).
  - `Badge` (`crates/sc-notify/src/badge.rs`): `set` (default `NoopBadge`).
  - `Clock` (`crates/sc-notify/src/history.rs`): `now_ms` (default `SystemClock`).
- Module order: no `register` call; construct your `Arc<dyn Notifier>` and `Arc<dyn Badge>` before `sc-library`, `sc-import`, `sc-pay`, and `sc-chat-app`.

```rust
use std::sync::Arc;
use sc_notify::{Badge, NoopBadge, NoopNotifier, Notifier};

let notifier: Arc<dyn Notifier> = Arc::new(NoopNotifier);
let badge: Arc<dyn Badge> = Arc::new(NoopBadge);
```

## Owns

- Types: `Alert`, `SoundKind::{Silent, Default, Message}`, `BadgeState`, `History` (`ONE_PER_KEY_MS = 5000`, `OPEN_WITHIN_MS = 10000`), `cut_body`, `one_line`.
- No slices, families, RPC methods, events, streams, routes, or store docs.

## Runs on its own

None.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code. Mobile hosts implement `Notifier` (Android `NotificationManager` / iOS `UNUserNotificationCenter`) and `Badge` (Android shortcut/launcher badge / iOS app badge count), or pass `NoopNotifier`/`NoopBadge`.

## Test

```sh
cargo test -p sc-notify
```
