use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{PayTrialRefusal, trial_refusal_of_code};
use crate::format::{charge_amount, days_until};
use crate::shared_types::{PayTrialActive, PayTrialGrant, PayTrialMethodTerms};
use crate::types::{
    PayContinueMode, PayMethodId, PayRenewal, PaySource, PaySourceCategory, PayTierId,
};
use crate::wire::TrialPayload;

pub const SOON_DAYS: u32 = 7;
pub const URGENT_DAYS: u32 = 3;
const TRIAL_SOON_DAYS: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayEndLevel {
    Calm,
    Soon,
    Urgent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayContinueView {
    pub mode: PayContinueMode,
    pub method: Option<PayMethodId>,
    #[ts(type = "number")]
    pub preserve_until: i64,
    pub amount_text: Option<String>,
    #[serde(default)]
    pub tier: PayTierId,
    #[serde(default)]
    pub plan_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind", rename_all = "snake_case")]
pub enum PayStarStatus {
    Renews {
        #[ts(type = "number")]
        at: i64,
        days: u32,
        charge: String,
        method: PayMethodId,
        soon: bool,
        #[ts(type = "number | null")]
        trial_until: Option<i64>,
    },
    Relink {
        #[ts(type = "number")]
        at: i64,
        method: PayMethodId,
        #[serde(default)]
        continue_plan: Option<PayContinueView>,
    },
    Confirm {
        #[ts(type = "number")]
        at: i64,
        charge: String,
        method: PayMethodId,
        renewal: PayRenewal,
    },
    Ends {
        #[ts(type = "number")]
        at: i64,
        days: u32,
        level: PayEndLevel,
        trial: bool,
        can_extend: bool,
    },
    Open {
        category: PaySourceCategory,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayTrialOffer {
    pub available: bool,
    #[ts(type = "number")]
    pub days: i64,
    pub methods: Vec<PayMethodId>,
    #[serde(default)]
    pub method_terms: Vec<PayTrialMethodTerms>,
    pub reason: Option<PayTrialRefusal>,
    pub active: Option<PayTrialActive>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind", rename_all = "snake_case")]
pub enum PayTrialOutcome {
    Granted { grant: PayTrialGrant },
    Refused { refusal: PayTrialRefusal },
}

pub fn normalize_trial(raw: TrialPayload) -> PayTrialOffer {
    let available = raw.available && !raw.methods.is_empty();
    let reason = if available {
        None
    } else {
        Some(trial_refusal_of_code(raw.reason.as_deref()).unwrap_or(PayTrialRefusal::NoMethods))
    };
    PayTrialOffer {
        available,
        days: raw.days,
        methods: raw.methods,
        method_terms: raw.method_terms,
        reason,
        active: raw.active,
    }
}

pub fn trial_outcome(
    trial: Option<PayTrialGrant>,
    refused: Option<&str>,
) -> Option<PayTrialOutcome> {
    if let Some(grant) = trial {
        return Some(PayTrialOutcome::Granted { grant });
    }
    trial_refusal_of_code(refused).map(|refusal| PayTrialOutcome::Refused { refusal })
}

pub fn primary_source(sources: &[PaySource], now_secs: i64) -> Option<&PaySource> {
    sources
        .iter()
        .filter(|source| source.ends_at > now_secs)
        .max_by_key(|source| source.ends_at)
}

pub fn compute_star_status(
    premium: bool,
    premium_until: i64,
    sources: &[PaySource],
    renewal: Option<&PayRenewal>,
    trial: Option<&PayTrialOffer>,
    is_shared_member: bool,
    now_ms: u64,
) -> Option<PayStarStatus> {
    if !premium {
        return None;
    }
    if let Some(renewal) = renewal {
        let charge = charge_amount(renewal.amount_minor, renewal.currency);
        if renewal.relink {
            let continue_plan = renewal.continue_plan.as_ref().map(|plan| PayContinueView {
                mode: plan.mode,
                method: plan.method,
                preserve_until: plan.preserve_until,
                amount_text: (plan.amount_minor > 0)
                    .then(|| charge_amount(plan.amount_minor, plan.currency)),
                tier: plan.tier,
                plan_id: plan.plan_id.clone(),
            });
            return Some(PayStarStatus::Relink {
                at: renewal.at,
                method: renewal.method,
                continue_plan,
            });
        }
        if renewal.needs_confirm {
            return Some(PayStarStatus::Confirm {
                at: renewal.at,
                charge,
                method: renewal.method,
                renewal: renewal.clone(),
            });
        }
        let days = days_until(Some(renewal.at), now_ms);
        let trial_until = if renewal.trial {
            Some(
                trial
                    .and_then(|t| t.active.as_ref())
                    .map_or(renewal.at, |active| active.ends_at),
            )
        } else {
            None
        };
        let threshold = if trial_until.is_some() {
            TRIAL_SOON_DAYS
        } else {
            URGENT_DAYS
        };
        return Some(PayStarStatus::Renews {
            at: renewal.at,
            days,
            charge,
            method: renewal.method,
            soon: days <= threshold,
            trial_until,
        });
    }
    let now_secs = (now_ms / 1_000) as i64;
    let active: Vec<&PaySource> = sources.iter().filter(|s| s.ends_at > now_secs).collect();
    if let Some(external) = active.iter().find(|s| s.renews) {
        return Some(PayStarStatus::Open {
            category: external.category,
        });
    }
    let days = days_until(Some(premium_until), now_ms);
    let level = if days <= URGENT_DAYS {
        PayEndLevel::Urgent
    } else if days <= SOON_DAYS {
        PayEndLevel::Soon
    } else {
        PayEndLevel::Calm
    };
    let is_trial = !active.is_empty()
        && active
            .iter()
            .all(|s| s.category == PaySourceCategory::Trial);
    Some(PayStarStatus::Ends {
        at: premium_until,
        days,
        level,
        trial: is_trial,
        can_extend: !is_shared_member,
    })
}
