# sc-pay

STAR checkout, personal offers, STAR moments, tenure, aura, Discord role view, payments, order polling, subscription management, binds, trials and shared seats on `sc-app`, `sc-net`, `sc-auth` and `sc-pay-card`. The UI renders slices and calls rpc.

```rust
let pay = sc_pay::register(&mut builder, &net, &auth, &api, PayConfig {
    app_version: env!("CARGO_PKG_VERSION").into(),
    device_id: Some(device_id),
    bundle_keys: bundle_keys_csv,
    tz_offset: -180,
    pay_window: Some(Arc::new(host_pay_window)),
    notifier: Some(notifier),
    discord_url: None,
    ..PayConfig::default()
});
```

Register `sc-pay` after `sc-api` and `sc-auth` (it needs the `Api` for catalog calls: profile and artist STAR, aura save, year stats) (so `auth.subscribe()` and `auth.refresh_premium()` are active). Without `pay_window` or `bundle_keys`, card-runner flows are advertised as unsupported (`runner=0; flows=open,qr`) and hosted open/QR flows remain active.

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
| `pay.offer` | active personal offer view: formatted prices, headline, readout, deadline (`ends_at`, `last_day_at`, `window_secs`), proof lines; `null` when none or expired |
| `pay.moment` | the one STAR nudge to show now (`expiry`, `charge`, `offer`, `tenure`, `recap`) with texts and CTAs, or `null` |
| `pay.winback` | winback sheet: open flag, dismissal key, lanes and CTA |
| `pay.discord` | Discord STAR role link view: linked, name, initials, avatar, booster and role chips, `/sc-link` command |
| `pay.viewer_aura` | the viewer aura used on pages of people without STAR |
| `pay.aura_presets` | the seven aura presets and the default custom color |
| `pay_profile:<urn>` | family: user STAR flag, tenure tier, aura, own-profile edit state (`editable`, `saving`, `save_failed`) |
| `pay_artist:<id>` | family: artist STAR flag and aura |

`pay.subscription` also carries `line` (status text as `PayText`) and `tenure` (months, tier, next tier, ring).

A slice is written only when its value changed.

## Methods

Chooser and refresh: `pay.open`, `pay.set_step`, `pay.set_tier`, `pay.set_recipient`, `pay.pick_plan`, `pay.pick_method`, `pay.set_renew`, `pay.pick_trial_method`, `pay.ask_trial`, `pay.set_ref_bonus`, `pay.check_ref`, `pay.refresh_plans`, `pay.refresh_subscription`, `pay.refresh_binds`, `pay.refresh_shared`, `pay.refresh_gifts`, `pay.refresh_referral`.

Checkout and orders: `pay.checkout`, `pay.checkout_once`, `pay.checkout_retry`, `pay.checkout_cancel`, `pay.confirm_renewal`, `pay.confirm_reopen`, `pay.open_checkout_url`, `pay.open_boosty`.

Card and SBP binds / trial: `pay.card_link_start`, `pay.card_link_submit`, `pay.card_link_retry`, `pay.card_link_cancel`, `pay.sbp_link_start`, `pay.sbp_link_relink`, `pay.sbp_link_cancel`, `pay.bind_remove`.

Subscription, redeem and shared seats: `pay.cancel_subscription`, `pay.redeem_input`, `pay.redeem_submit`, `pay.shared_preview`, `pay.shared_join`, `pay.shared_leave`, `pay.shared_remove`, `pay.shared_regenerate_invite`.

Personal offers and moments: `pay.offer_dismiss`, `pay.offer_take`, `pay.refresh_offer`, `pay.moment_dismiss {key}`, `pay.discord_open`.

Profiles and aura: `pay.profile_load {urn}`, `pay.artist_load {id}`, `pay.aura_pick {id}`, `pay.aura_pick_custom {hex}` (strict `#rrggbb`, error `bad_hex`; `star_required` without STAR), `pay.set_viewer_accent {hex}`.

Time zone: `pay.set_tz_offset {minutes}` (host pushes changes, JS `getTimezoneOffset` sign; dates in lines, moments and the recap window follow it). Language comes from `settings.core` only (`PayConfig` has no language). Every card bundle session reads both values when it opens: `Pay::card_env()` gives `language` as a BCP 47 tag (`en-US`, `ru-RU`, `tr-TR`, `ko-KR`, `pt-BR`, `es-ES`, `fr-FR`), which is what the Yuno bundles send as the browser `language` and `accept-language`, and `tz_offset`.

## Driver

While signed in a task refreshes the subscription and the offer on start, every 30 min (`POLL_MS`), on window focus (offer after 5 min, subscription after 60 s) and on a premium change. A 60 s heartbeat republishes derived views (slices write only when changed) and a precise wake runs at the offer end, then refetches once. A bus listener reads `window.state` (focus), `player.now` (track and playing, for offer peaks), `settings.core` (language) and the `library.notice` event (superlike limit). Peaks: 8 new tracks while playing, 45 min listened (a break over 15 min resets), or a superlike limit.

Dismissals and OS reminder marks are stored in the `star-moments` document (`{seen: [keys]}`, last 50, old zustand file is read). The OS reminder goes through the `notifier` port once per step. Offer fetches are single-flight; a dismiss or start answer invalidates a fetch still in flight, and the newest subscription response wins. Failed plans are retried after 5 min. Own aura saves are debounced 500 ms, sent one at a time in order, and a pending one is sent when the app goes away; on failure `save_failed` is set and the server aura is reloaded. Discord linking happens in Discord with `/sc-link`; the contract has no start or unlink endpoint, so the crate only shows the mirror and opens the invite.

## Events

`pay.notice` carries a `PayNotice` for transient feedback (bind removed, subscription/trial canceled, seat removed, invite regenerated, left shared plan, checkout or shared failure).

## Ports

- `PayWindow`: host opens an isolated external webview/window for 3DS or confirmation pages, checks each navigation with `PayPageJudge` (`allows` + `check`), returns `PayWindowEnd` and closes on `close()`.
- `Opener` from `sc-app`: opens external checkout URLs (Boosty, CryptoBot, Telegram Stars, SBP link).
- `Fetch` from `sc-pay-card`: direct HTTP transport for sandboxed card runner bundles (defaults to `sc-net` direct route when omitted).
- `Clock`: times polling and timeouts (`testing::HeldClock` holds time in tests).

## Texts

Namespace `pay` in `sc-i18n` across all 7 languages (`en`, `ru`, `tr`, `ko`, `pt`, `es`, `fr`). Failure enums (`PayOrderFailure`, `PayCardFailure`, `PaySbpFailure`, `PayTrialRefusal`, `PayRedeemFailure`, `PaySharedFailure`, `PayRefFailure`, `PayCodeError`), `PayConfirmState`, `PayMethodId` and `PayNotice` map directly to keys via `text_key()` / `title_key()`. Moment, offer, tenure, aura and status texts are `PayText { key, count, args }`; the UI resolves plural suffixes (`_one/_few/_many/_other`) from `count`, `sc_i18n::plural_suffix` does the same in Rust.

## Tests

`cargo test -p sc-pay` drives a real `sc_app::App` against local HTTP test servers matching the `Internal/pay` contract, with `HeldClock`, `FakePayWindow`, `RecordingOpener` and `sc_api::testing::Gate` (no fixed sleeps, no real providers). `cargo test -p sc-pay-card` runs the card runner unit and signed-bundle tests.
