# sc-link

Every way an account gets into or out of the app, plus app links. The UI renders slices and calls rpc.

```rust
let link = sc_link::register(&mut builder, &store, &api, &auth, Some(sealed))?;
```

`sealed` is the chat lane (`Arc<sc_chat_runtime::Runtime>` implements `Sealed`). Without it everything goes to the plain Backend routes.

With the chat module the host registers the chat first and hands its runtime over:

```rust
let mut builder = builder.module(sc_chat_app::register(deps));
let sealed = builder.state::<sc_chat_app::Chat>().unwrap().runtime().clone();
sc_link::register(&mut builder, &store, &api, &auth, Some(sealed))?;
```

`sc-chat-app` depends on `sc-link` and reaches `Link` through app state when `chat.login_begin` runs; it starts `login.start {sealed_only: true}` and owns no poller of its own.

## Slices

| key | value |
| --- | --- |
| `login.state` | browser login: phase, stage, url, error, keychain, flags |
| `link.qr` | the code to show: payload, matrix (`size`, row-major `dark` of 0/1), expiry, error |
| `link.approve` | scanned code to approve: mode, account, replaces, error |
| `link.phone` | phone link: phase, account chip, step, minutes left, flags (persisted in `state/phone_link.json` with one-time legacy `sc-mobile-link.json` import) |
| `link.mobile` | mobile access: linked, plan, UQ opt-in and the `uq` verdict |

A slice is written only when its value changed.

## Methods

`login.start {plain, sealed_only}`, `login.retry`, `login.reopen`, `login.cancel`

`link.qr_start {mode, plain}`, `link.qr_stop`, `link.approve_scan {text}`, `link.approve_confirm`, `link.approve_cancel`

`link.phone_start`, `link.phone_open`, `link.phone_close`, `link.phone_reopen`, `link.phone_paste {text}`, `link.phone_clear_paste_error`

`link.mobile_refresh`, `link.mobile_unlink`, `link.mobile_set_uq {opt_in}`

`link.incoming {text}` takes a raw url from the host and returns the parsed intent (error `invalid_link`), `link.take_pending` gives the link that arrived before the UI listened.

## Events

`link.open` carries a `LinkIntent` (`auth`, `qr`, `invite`, `resolve`) for the UI to route. An auth callback taken by a waiting phone link is not sent. `link.phone_done` carries the final phone phase.

## Ports

`Opener` from `sc-app` opens the browser. `Sealed` is the chat login and link lane. `Clock` times polling, `testing::HeldClock` holds it in tests.

## Texts

Namespace `link` in `sc-i18n`. `LoginStage`, `LoginErrorKind`, `QrErrorKind`, `ApproveErrorKind`, `PhonePhase` and `KeychainReason` give their keys through `text_key` or `text_keys`.

## Tests

`cargo test -p sc-link` runs a real `sc_app::App` against a local HTTP server. The ignored `real` test runs against the Backend `scripts/chat-it.sh up` stack and reads `CHAT_IT_ORIGIN` (the front nginx, `/auth/*` goes to the full api) and `CHAT_IT_PSQL` (inserts a test account, a session and a mobile oauth profile). It shows a pull QR on one app, approves it from a second signed-in app and waits for the claim, then starts a phone link. The phone step needs `MOBILE_LINK_ALLOW=all` in the full api environment, which `chat-it.sh` does not set.
