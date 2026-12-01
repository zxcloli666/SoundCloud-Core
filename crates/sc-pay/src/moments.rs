use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::format::pass_date;
use crate::offer::PayOfferView;
use crate::status::{PayEndLevel, PayStarStatus, URGENT_DAYS};
use crate::tenure::PayTenure;
use crate::text::PayText;
use crate::types::{PayIntent, PayPlan};

pub const RECAP_MIN_PLAYS: i64 = 20;
const LAST_JANUARY_DAY: u32 = 10;
const YEAR_PLAN_ID: &str = "m12";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayCta {
    pub intent: PayIntent,
    pub label: PayText,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayYearOffer {
    pub plan_id: String,
    pub percent: u32,
    #[ts(type = "number")]
    pub saved_rub: i64,
    pub label: PayText,
    pub saved: PayText,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum PayMoment {
    Expiry {
        key: String,
        days: u32,
        cells: u32,
        trial: bool,
        until: String,
        left: PayText,
        streak: Option<PayTenure>,
        cta: PayCta,
        year: Option<PayYearOffer>,
    },
    Charge {
        key: String,
        days: u32,
        cells: u32,
        trial: bool,
        charge: String,
        date: String,
        keep_label: PayText,
    },
    Offer {
        offer: PayOfferView,
    },
    Tenure {
        key: String,
        tenure: PayTenure,
    },
    Recap {
        key: String,
        year: i32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct PayMomentView {
    pub moment: Option<PayMoment>,
}

pub(crate) struct MomentEnv<'a> {
    pub premium: bool,
    pub status: Option<&'a PayStarStatus>,
    pub tenure: Option<&'a PayTenure>,
    pub offer: Option<&'a PayOfferView>,
    pub peak: bool,
    pub page_open: bool,
    pub seen: &'a [String],
    pub year: Option<PayYearOffer>,
    pub recap_year: Option<i32>,
    pub recap_plays: Option<i64>,
    pub tz_offset: i32,
}

pub(crate) fn step_of(days: u32) -> u32 {
    if days <= 1 { 1 } else { URGENT_DAYS }
}

pub(crate) fn derive_moment(env: &MomentEnv) -> Option<PayMoment> {
    let unseen = |key: &str| !env.seen.iter().any(|seen| seen == key);
    if let Some(PayStarStatus::Ends {
        at,
        days,
        level: PayEndLevel::Urgent,
        trial,
        ..
    }) = env.status.filter(|_| env.premium)
    {
        let key = format!("expiry:{at}:{}", step_of(*days));
        if *days >= 1 && unseen(&key) {
            let label = if *trial {
                "pay.moment_get_star"
            } else {
                "pay.moment_extend"
            };
            return Some(PayMoment::Expiry {
                key,
                days: *days,
                cells: URGENT_DAYS,
                trial: *trial,
                until: pass_date(Some(*at), env.tz_offset),
                left: PayText::counted("pay.moment_expiry_left", i64::from(*days)),
                streak: env.tenure.filter(|t| t.months >= 1 && !trial).cloned(),
                cta: PayCta {
                    intent: if *trial {
                        PayIntent::Buy
                    } else {
                        PayIntent::Extend
                    },
                    label: PayText::plain(label),
                },
                year: env.year.clone(),
            });
        }
    }
    if let Some(PayStarStatus::Renews {
        at,
        days,
        charge,
        soon: true,
        trial_until,
        ..
    }) = env.status.filter(|_| env.premium)
    {
        let key = format!("charge:{at}:{}", step_of(*days));
        if *days >= 1 && !env.page_open && unseen(&key) {
            return Some(PayMoment::Charge {
                key,
                days: *days,
                cells: URGENT_DAYS,
                trial: trial_until.is_some(),
                charge: charge.clone(),
                date: pass_date(Some(*at), env.tz_offset),
                keep_label: PayText::plain("pay.moment_charge_keep"),
            });
        }
    }
    if let (Some(offer), true, false) = (env.offer, env.peak, env.page_open) {
        return Some(PayMoment::Offer {
            offer: offer.clone(),
        });
    }
    if let Some(tenure) = env.tenure.filter(|t| env.premium && t.tier > 0) {
        let key = format!("tenure:{}", tenure.tier);
        if unseen(&key) {
            return Some(PayMoment::Tenure {
                key,
                tenure: tenure.clone(),
            });
        }
    }
    let year = env.recap_year?;
    let key = format!("recap:{year}");
    (unseen(&key)
        && env
            .recap_plays
            .is_some_and(|plays| plays >= RECAP_MIN_PLAYS))
    .then_some(PayMoment::Recap { key, year })
}

pub(crate) fn recap_year(year: i32, month: u32, day: u32) -> Option<i32> {
    match month {
        12 => Some(year),
        1 if day <= LAST_JANUARY_DAY => Some(year - 1),
        _ => None,
    }
}

pub(crate) fn year_offer(plans: &[PayPlan]) -> Option<PayYearOffer> {
    let plan = plans.iter().find(|plan| plan.id == YEAR_PLAN_ID)?;
    let month = plans.iter().find(|plan| plan.months == 1)?;
    if plan.savings_pct == 0 {
        return None;
    }
    let saved = (month.price.rub * i64::from(plan.months) - plan.price.rub).max(0);
    Some(PayYearOffer {
        plan_id: plan.id.clone(),
        percent: plan.savings_pct,
        saved_rub: saved,
        label: PayText::plain("pay.moment_year_cta"),
        saved: PayText::plain("pay.moment_year_saved").arg("sum", saved.to_string()),
    })
}
