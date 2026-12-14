use std::collections::HashSet;

use sc_api::Call;
use sc_notify::{Alert, SoundKind};
use serde::Deserialize;

use crate::clock::ymd_from_secs;
use crate::discord_view::discord_view;
use crate::moments::{MomentEnv, PayMoment, derive_moment, recap_year, step_of, year_offer};
use crate::offer::PayOffer;
use crate::peaks::Peaks;
use crate::publish::set_if_changed;
use crate::state::Pay;
use crate::status::{PayStarStatus, URGENT_DAYS};
use crate::text::PayText;
use crate::winback::{winback_due, winback_key, winback_view};

const PLANS_RETRY_MS: u64 = 5 * 60_000;

#[derive(Default)]
pub(crate) struct MomentState {
    pub offer: Option<PayOffer>,
    pub offer_at_ms: Option<u64>,
    pub offer_seq: u64,
    pub offer_inflight: bool,
    pub expiry_checked: Option<String>,
    pub shown_asked: HashSet<String>,
    pub peak: bool,
    pub peaks: Option<Peaks>,
    pub page_open: bool,
    pub recap: Option<(i32, i64)>,
    pub recap_asked: Option<i32>,
    pub server_recap_year: Option<Option<i32>>,
}

#[derive(Deserialize)]
struct StatsPayload {
    totals: StatsTotals,
}

#[derive(Deserialize)]
struct StatsTotals {
    plays: i64,
}

impl Pay {
    pub(crate) fn live_player(&self) -> (Option<String>, bool) {
        let live = self.0.live.lock().unwrap_or_else(|e| e.into_inner());
        (live.track.clone(), live.playing)
    }

    fn seen_keys(&self) -> Vec<String> {
        self.0.seen.read(|seen| seen.seen.clone())
    }

    pub(crate) fn mark_seen(&self, key: &str) -> bool {
        if self.0.seen.read(|seen| seen.seen.iter().any(|k| k == key)) {
            return false;
        }
        self.0.seen.update(|seen| seen.mark(key))
    }

    pub fn set_recap_window(&self, year: Option<i32>) {
        let changed = {
            let mut st = self.lock();
            let next = Some(year);
            if st.moments.server_recap_year == next {
                false
            } else {
                st.moments.server_recap_year = next;
                true
            }
        };
        if changed {
            self.publish_moment();
        }
    }

    fn recap_window(&self) -> Option<i32> {
        if let Some(override_year) = self.lock().moments.server_recap_year {
            return override_year;
        }
        let (year, month, day) = ymd_from_secs(self.0.clock.now_secs(), self.tz());
        recap_year(year, month, day)
    }

    pub(crate) fn publish_moment(&self) {
        let recap = self.recap_window();
        let now = self.0.clock.now_secs();
        let tz_offset = self.tz();
        let premium = self.0.auth.premium();
        let (moment, seen) = {
            let st = self.lock();
            let seen = self.seen_keys();
            let offer = st
                .moments
                .offer
                .as_ref()
                .filter(|offer| !premium && !offer.expired(now))
                .map(|offer| offer.view(now, tz_offset));
            let env = MomentEnv {
                premium,
                status: st.subscription.status.as_ref(),
                tenure: st.subscription.tenure.as_ref(),
                offer: offer.as_ref(),
                peak: st.moments.peak,
                page_open: st.moments.page_open,
                seen: &seen,
                year: year_offer(&st.plans.plans),
                recap_year: recap,
                recap_plays: st
                    .moments
                    .recap
                    .filter(|(year, _)| Some(*year) == recap)
                    .map(|(_, plays)| plays),
                tz_offset,
            };
            let moment = derive_moment(&env);
            set_if_changed(
                &self.0.slices.moment,
                crate::moments::PayMomentView {
                    moment: moment.clone(),
                },
            );
            (moment, seen)
        };
        self.after_moment(&moment, recap, &seen);
    }

    fn subscription_agrees(&self) -> bool {
        let st = self.lock();
        st.subscription.loaded && st.subscription.premium == self.0.auth.premium()
    }

    fn after_moment(&self, moment: &Option<PayMoment>, recap: Option<i32>, seen: &[String]) {
        match moment {
            Some(PayMoment::Offer { offer }) if offer.ends_at.is_none() => {
                self.ask_offer_shown(offer.id.clone());
            }
            Some(PayMoment::Expiry { year: None, .. }) => self.need_plans(),
            None => {
                if let Some(year) = recap
                    && self.subscription_agrees()
                    && !seen.contains(&format!("recap:{year}"))
                {
                    self.ask_recap(year);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn need_plans(&self) {
        let now = self.0.clock.now_ms();
        let st = self.lock();
        let backing_off = st
            .plans_failed_at_ms
            .is_some_and(|at| now.saturating_sub(at) < PLANS_RETRY_MS);
        if st.plans.loaded || st.plans.loading || backing_off {
            return;
        }
        drop(st);
        let weak = std::sync::Arc::downgrade(&self.0);
        self.0
            .runtime
            .spawn(async move { Pay::refresh_plans_weak(weak).await });
    }

    fn ask_recap(&self, year: i32) {
        if !self.0.auth.logged_in() {
            return;
        }
        let account = self.account();
        {
            let mut st = self.lock();
            if st.moments.recap_asked == Some(year) {
                return;
            }
            st.moments.recap_asked = Some(year);
        }
        let weak = std::sync::Arc::downgrade(&self.0);
        let api = self.0.api.clone();
        let offset = -self.tz();
        self.0.runtime.spawn(async move {
            let call = Call::get("/history/stats")
                .query("period", "year")
                .query("utcOffset", offset);
            let result = api.call::<StatsPayload>(call).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = crate::state::Pay(inner, None);
            match result {
                Ok(stats) => {
                    let Some(mut st) = pay.lock_for(account) else {
                        return;
                    };
                    st.moments.recap = Some((year, stats.totals.plays));
                    drop(st);
                    pay.publish_moment();
                }
                Err(error) => {
                    tracing::warn!(?error, "[Pay] recap stats failed");
                    if let Some(mut st) = pay.lock_for(account) {
                        st.moments.recap_asked = None;
                    }
                }
            }
        });
    }

    pub(crate) fn publish_winback(&self) {
        let now = self.0.clock.now_secs();
        let premium = self.0.auth.premium();
        let tz_offset = self.tz();
        let needs_plans = {
            let st = self.lock();
            let seen = self.seen_keys();
            let ended = st.subscription.last_ended_at.unwrap_or(0);
            let open = st.subscription.loaded
                && !premium
                && !st.subscription.premium
                && winback_due(ended, now)
                && !seen.contains(&winback_key(ended));
            let view = open.then(|| winback_view(ended, tz_offset, year_offer(&st.plans.plans)));
            let needs_plans = matches!(&view, Some(v) if v.year.is_none());
            set_if_changed(&self.0.slices.winback, view.unwrap_or_default());
            needs_plans
        };
        if needs_plans {
            self.need_plans();
        }
    }

    pub(crate) fn publish_discord(&self) {
        let lang = self.0.live.lock().unwrap_or_else(|e| e.into_inner()).lang;
        let st = self.lock();
        let view = discord_view(st.subscription.discord.as_ref(), lang);
        set_if_changed(&self.0.slices.discord, view);
    }

    pub fn moment_dismiss(&self, key: &str) {
        self.mark_seen(key);
        self.publish_moment();
        self.publish_winback();
    }

    pub fn discord_open(&self) -> Result<(), sc_rpc::RpcError> {
        self.0
            .opener
            .open_url(&self.0.discord_url)
            .map_err(sc_rpc::RpcError::from)
    }

    pub(crate) fn remind(&self) {
        let (status, loaded) = {
            let st = self.lock();
            (st.subscription.status.clone(), st.subscription.loaded)
        };
        let Some(status) = status.filter(|_| loaded && self.0.auth.premium()) else {
            return;
        };
        let (kind, at, days, body) = match &status {
            PayStarStatus::Renews {
                at,
                days,
                charge,
                soon: true,
                ..
            } => (
                "renews",
                *at,
                *days,
                PayText::counted("pay.moment_os_charge", i64::from(*days)).arg("charge", charge),
            ),
            PayStarStatus::Ends { at, days, .. } => (
                "ends",
                *at,
                *days,
                PayText::counted("pay.moment_os_ends", i64::from(*days)),
            ),
            _ => return,
        };
        if !(1..=URGENT_DAYS).contains(&days) {
            return;
        }
        let key = format!("os:{kind}:{at}:{}", step_of(days));
        if !self.mark_seen(&key) {
            return;
        }
        let lang = self.0.live.lock().unwrap_or_else(|e| e.into_inner()).lang;
        self.0.notifier.show(Alert {
            id: key,
            title: Some(PayText::plain("pay.star_title").render(lang)),
            body: body.render(lang),
            sound: SoundKind::Default,
            group: Some("star".to_string()),
        });
    }
}
