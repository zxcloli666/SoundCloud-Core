# sc-pay

STAR checkout, personal offers, STAR moments, tenure, aura, Discord role mirror, payments, order polling, subscription management, card/SBP binds, trials, redeem codes, gifts, referrals, and shared seats over `sc-app`, `sc-net`, `sc-auth`, `sc-api`, `sc-settings`, and `sc-pay-card`. Does not implement the 3DS webview UI (`PayWindow` port) or Lua card cryptography (`sc-pay-card`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-i18n`, `sc-net`, `sc-notify`, `sc-pay-card`, `sc-rpc`, `sc-settings`, `sc-store`. Optional Cargo feature: `testing` (`HeldClock`, fake servers).
- Ports to implement:
  - `PayWindow` (`crates/sc-pay/src/window.rs`): optional `open(url, PayPageJudge) -> PayWindowEnd` and `close()`; without `pay_window` or `bundle_keys`, card-runner flows advertise unsupported (`runner=0; flows=open,qr`) while hosted open/QR flows stay active.
  - `Clock` (`crates/sc-pay/src/clock.rs`): built-in `SystemClock`; pass custom clock via `register_with_clock`.
  - Optional `sc_pay_card::Fetch` (`crates/sc-pay-card/src/fetch.rs`, defaults to `sc-net` direct route) and `sc_notify::Notifier` (`crates/sc-notify/src/notifier.rs`, defaults to `NoopNotifier`).
  - Consumes `sc_app::Opener` (`crates/sc-app/src/ports.rs`) for external checkout, Boosty, and Discord URLs.
- Module order: register after `sc-net`, `sc-api`, `sc-auth`, and `sc-settings`.

```rust
let pay = sc_pay::register(&mut builder, &net, &auth, &api, sc_pay::PayConfig {
    app_version: env!("CARGO_PKG_VERSION").into(),
    device_id: Some(device_id),
    bundle_keys: bundle_keys_csv,
    tz_offset: -180,
    pay_window: Some(Arc::new(host_pay_window)),
    notifier: Some(notifier),
    ..sc_pay::PayConfig::default()
});
```

## Owns

- Slices (16): `pay.plans`, `pay.chooser`, `pay.order`, `pay.subscription`, `pay.binds`, `pay.card_link`, `pay.sbp_link`, `pay.shared`, `pay.redeem`, `pay.growth`, `pay.offer` (`PayOfferSlice { offer: Option<PayOfferView> }`), `pay.moment` (`PayMomentView { moment: Option<PayMoment> }`), `pay.winback`, `pay.discord`, `pay.viewer_aura`, `pay.aura_presets`.
- Families (2): `pay_profile:` (`PayProfileView`), `pay_artist:` (`PayArtistView`).
- Event: `pay.notice` (`PayNotice`).
- RPC methods (54):
  - Chooser & refresh (19): `pay.open`, `pay.close`, `pay.set_step`, `pay.back`, `pay.set_tier`, `pay.set_recipient`, `pay.pick_plan`, `pay.pick_method`, `pay.set_renew`, `pay.pick_trial_method`, `pay.ask_trial`, `pay.set_ref_bonus`, `pay.check_ref`, `pay.refresh_plans`, `pay.refresh_subscription`, `pay.refresh_binds`, `pay.refresh_shared`, `pay.refresh_gifts`, `pay.refresh_referral`.
  - Checkout & orders (8): `pay.checkout`, `pay.checkout_once`, `pay.checkout_retry`, `pay.checkout_cancel`, `pay.confirm_renewal`, `pay.confirm_reopen`, `pay.open_checkout_url`, `pay.open_boosty`.
  - Card & SBP binds (8): `pay.card_link_start`, `pay.card_link_submit`, `pay.card_link_retry`, `pay.card_link_cancel`, `pay.sbp_link_start`, `pay.sbp_link_relink`, `pay.sbp_link_cancel`, `pay.bind_remove`.
  - Subscription, redeem & shared seats (8): `pay.cancel_subscription`, `pay.redeem_input`, `pay.redeem_submit`, `pay.shared_preview`, `pay.shared_join`, `pay.shared_leave`, `pay.shared_remove`, `pay.shared_regenerate_invite`.
  - Offers, moments, Discord, profiles, aura & timezone (11): `pay.offer_dismiss`, `pay.offer_take`, `pay.refresh_offer`, `pay.moment_dismiss`, `pay.set_tz_offset`, `pay.discord_open`, `pay.profile_load`, `pay.artist_load`, `pay.aura_pick`, `pay.aura_pick_custom`, `pay.set_viewer_accent`.
- Store doc and serial files (in `data_dir`): `star-moments` (`sc-store` doc, cap 50, reads legacy Zustand file automatically); bundle serial files `boosty_bundle_serial.txt`, `boosty_bundle_serial_token.txt`, `pay_bundle_serial_<entry>.txt`.
- Texts: `pay` namespace in `sc-i18n` across all 7 languages.
- No streams or routes.

## Runs on its own

- Bus listener: watches `window.state` (focus refresh), `player.now` (offer peaks: 8 plays, 45 min session, 15 min break), `settings.core` (language), and `library.notice` (`superlikeLimit`).
- Auth watcher: resets state on `SignedIn | SignedOut`, refreshes on `Premium`.
- Signed-in driver: polls subscription and offer every 30 min (`POLL_MS`), runs a 60 s heartbeat (`HEARTBEAT_MS`), refreshes stale offer (5 min) and subscription (60 s) on focus, wakes at exact offer `ends_at`, and retries failed plans after 5 min.
- Active flow pollers: order poll (2.5 s), card bind poll (2.5 s; 60 s link wait, 8 min page budget, 15 s closed grace), SBP poll (3 s), and aura save debounce (500 ms, flushed on drop).
- Drawing gate: while `App::drawing()` is `false`, the 60 s heartbeat republish and offer-countdown wakeups stop and republish once via `set_if_changed` when drawing turns `true`. Active checkout/bind pollers and 30-min subscription/offer refreshes never stop.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile provides `Opener`, optionally `PayWindow` (omit to keep hosted/QR flows only) and `Notifier`, and calls `pay.set_tz_offset` when timezone changes.

## Test

```sh
cargo test -p sc-pay
```
