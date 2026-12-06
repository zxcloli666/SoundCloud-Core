# sc-link

Account sign-in and linking flows (browser OAuth login, push/pull QR linking with matrix generation, phone OAuth linking and mobile access/UQ status) plus deep-link parsing (`sc://`, `scd://`, `https://[www.|m.|on.]soundcloud.com/...`). Uses the sealed chat lane when provided, otherwise plain Backend routes. Does not store or refresh OAuth tokens (`sc-auth`) or navigate UI screens (emits `link.open` with `LinkIntent`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-chat`, `sc-chat-runtime`, `sc-rpc`, `sc-store`. Optional Cargo feature: `testing` (`HeldClock`).
- Ports to implement:
  - `Sealed` (`crates/sc-link/src/sealed.rs`): optional sealed chat login/link lane; `sc_chat_runtime::Runtime` already implements it.
  - `Clock` (`crates/sc-link/src/clock.rs`): built-in `SystemClock`; pass custom clock via `register_with_clock`.
  - Consumes `sc_app::Opener` (`crates/sc-app/src/ports.rs`) to open browser login URLs.
- Module order: register after `sc-store`, `sc-api`, `sc-auth`, and (when chat is enabled) `sc-chat-app`; register before `sc-rooms` (which subscribes to `link.open`). `sc-chat-app`'s `chat.login_begin` reaches `Link` via `app.state::<Link>()`.

```rust
use std::sync::Arc;

let sealed: Arc<dyn sc_link::Sealed> = chat.runtime().clone();
let link = sc_link::register(&mut builder, &store, &api, &auth, Some(sealed))?;
```

## Owns

- Slices (5): `login.state` (`LoginView`), `link.qr` (`QrView`), `link.approve` (`ApproveView`), `link.phone` (`PhoneView`), `link.mobile` (`MobileView`).
- Events (2): `link.open` (`LinkIntent::{Auth, Qr, Invite, Resolve}`), `link.phone_done` (`PhoneDone`).
- RPC methods (20):
  - Login: `login.start`, `login.retry`, `login.reopen`, `login.cancel`.
  - QR: `link.qr_start`, `link.qr_stop`, `link.approve_scan`, `link.approve_confirm`, `link.approve_cancel`.
  - Phone & mobile access: `link.phone_start`, `link.phone_open`, `link.phone_close`, `link.phone_reopen`, `link.phone_paste`, `link.phone_clear_paste_error`, `link.mobile_refresh`, `link.mobile_unlink`, `link.mobile_set_uq`.
  - Deep links: `link.incoming` (returns `invalid_link` on bad URLs), `link.take_pending`.
- Store doc: `phone_link` (v1).
- Legacy import: one-time import of `<data_dir>/sc-mobile-link.json`.
- Texts: `link` namespace in `sc-i18n` across all 7 languages.
- No families, streams, or routes.

## Runs on its own

- Startup tasks: `watch_account` (resets mobile access view on `AuthChange::SignedIn | SignedOut`) and one-shot `phone.resume()`.
- On-demand pollers: login poll (700 ms normal, 5 s stalled, 15 min TTL), QR poll (2 s), phone poll (2 s normal, 700 ms once received, 15 min TTL, 2 s callback retry), 15 min pending link TTL, 10 s plain poll HTTP timeout.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile provides `sc-app`'s `Opener` (Custom Tabs / `ASWebAuthenticationSession`) for browser login and passes `Some(sealed)` from `sc-chat-runtime` when chat is enabled.

## Test

```sh
cargo test -p sc-link
```
