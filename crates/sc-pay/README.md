# sc-pay

STAR checkout, payments, order polling, subscription management, binds, trials and shared seats on `sc-app`, `sc-net`, `sc-auth` and `sc-pay-card`. The UI renders slices and calls rpc.

```rust
let pay = sc_pay::register(&mut builder, &net, &auth, PayConfig {
    app_version: env!("CARGO_PKG_VERSION").into(),
    device_id: Some(device_id),
    bundle_keys: bundle_keys_csv,
    language: "ru-RU".into(),
    tz_offset: -180,
    pay_window: Some(Arc::new(host_pay_window)),
    ..PayConfig::default()
});
```

Register `sc-pay` after `sc-api` and `sc-auth` (so `auth.subscribe()` and `auth.refresh_premium()` are active). Without `pay_window` or `bundle_keys`, card-runner flows are advertised as unsupported (`runner=0; flows=open,qr`) and hosted open/QR flows remain active.

## Slices

| key | value |
| --- | --- |
| `pay.plans` | plans, shared tiers, ordered methods, `runner_supported`, loading and shape/network error |
| `pay.chooser` | active step, tier, recipient, picked plan and method, formatted prices, per-person savings, renew/bind routing, trial offer, shared preview and receipt summary |
| `pay.order` | active order phase, summary, QR matrix or open/confirm/wait action, failure kind, relink flag and QR refresh count |
| `pay.subscription` | premium state, `premium_until`, sources, renewal, trial offer, discord link and derived `PayStarStatus` |
| `pay.binds` | linked payment methods and removal state |
| `pay.card_link` | card bind / trial flow: phase, worker phase, invalid fields, held last4, failure kind and trial outcome |
| `pay.sbp_link` | SBP bind / trial flow: phase, QR payload and matrix, expiry, failure kind and trial outcome |
| `pay.shared` | shared seats role (`none`, `owner`, `member`), owner invite and members, membership and failure kind |
| `pay.redeem` | parsed STAR / JOIN code, formatted string, validity, submit state, last redeemed result and error |
| `pay.growth` | purchased gifts, referral summary and ref-code check state |

A slice is written only when its value changed.

## Methods

Chooser and refresh: `pay.open`, `pay.set_step`, `pay.set_tier`, `pay.set_recipient`, `pay.pick_plan`, `pay.pick_method`, `pay.set_renew`, `pay.pick_trial_method`, `pay.ask_trial`, `pay.set_ref_bonus`, `pay.check_ref`, `pay.refresh_plans`, `pay.refresh_subscription`, `pay.refresh_binds`, `pay.refresh_shared`, `pay.refresh_gifts`, `pay.refresh_referral`.

Checkout and orders: `pay.checkout`, `pay.checkout_once`, `pay.checkout_retry`, `pay.checkout_cancel`, `pay.confirm_renewal`, `pay.confirm_reopen`, `pay.open_checkout_url`, `pay.open_boosty`.

Card and SBP binds / trial: `pay.card_link_start`, `pay.card_link_submit`, `pay.card_link_retry`, `pay.card_link_cancel`, `pay.sbp_link_start`, `pay.sbp_link_relink`, `pay.sbp_link_cancel`, `pay.bind_remove`.

Subscription, redeem and shared seats: `pay.cancel_subscription`, `pay.redeem_input`, `pay.redeem_submit`, `pay.shared_preview`, `pay.shared_join`, `pay.shared_leave`, `pay.shared_remove`, `pay.shared_regenerate_invite`.

## Events

`pay.notice` carries a `PayNotice` for transient feedback (bind removed, subscription/trial canceled, seat removed, invite regenerated, left shared plan, checkout or shared failure).

## Ports

- `PayWindow`: host opens an isolated external webview/window for 3DS or confirmation pages, checks each navigation with `PayPageJudge` (`allows` + `check`), returns `PayWindowEnd` and closes on `close()`.
- `Opener` from `sc-app`: opens external checkout URLs (Boosty, CryptoBot, Telegram Stars, SBP link).
- `Fetch` from `sc-pay-card`: direct HTTP transport for sandboxed card runner bundles (defaults to `sc-net` direct route when omitted).
- `Clock`: times polling and timeouts (`testing::HeldClock` holds time in tests).

## Texts

Namespace `pay` in `sc-i18n` across all 7 languages (`en`, `ru`, `tr`, `ko`, `pt`, `es`, `fr`). Failure enums (`PayOrderFailure`, `PayCardFailure`, `PaySbpFailure`, `PayTrialRefusal`, `PayRedeemFailure`, `PaySharedFailure`, `PayRefFailure`, `PayCodeError`), `PayConfirmState`, `PayMethodId` and `PayNotice` map directly to keys via `text_key()` / `title_key()`.

## Tests

`cargo test -p sc-pay` drives a real `sc_app::App` against local HTTP test servers matching the `Internal/pay` contract, with `HeldClock`, `FakePayWindow`, `RecordingOpener` and `sc_api::testing::Gate` (no fixed sleeps, no real providers). `cargo test -p sc-pay-card` runs the card runner unit and signed-bundle tests.
