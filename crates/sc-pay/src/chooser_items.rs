use crate::chooser::{ChooserEnv, ChooserState};
use crate::format::{charge_amount, per_month, per_person, plan_price, price_in};
use crate::promo::{PromoPricing, m1_list_rub};
use crate::shared_types::{PayOfferTerms, PayTrialMethodTerms};
use crate::status::PayTrialOffer;
use crate::types::{PayCurrency, PayMethodId, PayPlan, PayStep, PayTierId};
use crate::views::{PayPlanItem, PayTierOption};

const TRIAL_PLAN_ID: &str = "m1";

pub(crate) fn active_offer<'a>(
    state: &ChooserState,
    env: &'a ChooserEnv<'a>,
) -> Option<&'a PayOfferTerms> {
    let offer = env.offer?;
    if state.offer_id.as_deref() == Some(offer.id.as_str())
        && state.tier == PayTierId::Solo
        && !state.is_gift()
    {
        Some(offer)
    } else {
        None
    }
}

pub(crate) fn tier_plans<'a>(tier: PayTierId, env: &'a ChooserEnv<'a>) -> &'a [PayPlan] {
    if tier == PayTierId::Solo {
        return env.plans;
    }
    env.shared
        .iter()
        .find(|s| s.tier == tier)
        .map_or(&[], |s| s.plans.as_slice())
}

pub(crate) fn best_plan_id(plans: &[PayPlan]) -> Option<String> {
    let mut best: Option<&PayPlan> = None;
    for plan in plans {
        if best.is_none_or(|current| plan.savings_pct > current.savings_pct) {
            best = Some(plan);
        }
    }
    best.map(|plan| plan.id.clone())
}

pub(crate) fn effective_plans(state: &ChooserState, env: &ChooserEnv<'_>) -> Vec<PayPlan> {
    let raw = tier_plans(state.tier, env);
    let Some(offer) = active_offer(state, env) else {
        return raw.to_vec();
    };
    raw.iter()
        .filter(|plan| plan.id == offer.plan_id)
        .map(|plan| PayPlan {
            id: plan.id.clone(),
            months: plan.months,
            period_days: plan.period_days,
            savings_pct: 0,
            price: offer.price.clone(),
            list_price: None,
            promo_discount_pct: 0,
            bonus_tag: None,
        })
        .collect()
}

pub(crate) fn resolved_plan_id(
    state: &ChooserState,
    env: &ChooserEnv<'_>,
    plans: &[PayPlan],
) -> Option<String> {
    if let Some(offer) = active_offer(state, env) {
        return Some(offer.plan_id.clone());
    }
    if let Some(picked) = &state.plan_id
        && plans.iter().any(|plan| &plan.id == picked)
    {
        return Some(picked.clone());
    }
    best_plan_id(plans)
}

pub(crate) fn build_plan_items(
    plan_list: &[PayPlan],
    selected_id: Option<&str>,
    currency: PayCurrency,
    pricing: &PromoPricing<'_>,
) -> Vec<PayPlanItem> {
    let base_m1_rub = m1_list_rub(plan_list);
    plan_list
        .iter()
        .map(|plan| {
            let effective = pricing.effective_plan(plan, base_m1_rub);
            let list_price = match pricing.offer {
                Some(o) => o.list_price.as_ref(),
                None if effective.promo_discount_pct > 0 => effective.list_price.as_ref(),
                None => None,
            };
            let list_price_text = list_price.map(|lp| {
                let (amt, cur) = price_in(lp, currency);
                charge_amount(amt, cur)
            });
            let promo_discount_pct = if pricing.offer.is_some() {
                0
            } else {
                effective.promo_discount_pct
            };
            let bonus_tag = if pricing.offer.is_some() || pricing.is_gift {
                None
            } else {
                effective.bonus_tag.clone()
            };
            PayPlanItem {
                id: effective.id.clone(),
                months: effective.months,
                period_days: effective.period_days,
                savings_pct: effective.savings_pct,
                price_text: plan_price(&effective, currency),
                list_price_text,
                per_month_text: (pricing.offer.is_none() && effective.months > 1)
                    .then(|| per_month(&effective, currency)),
                selected: selected_id == Some(effective.id.as_str()),
                promo_discount_pct,
                bonus_tag,
            }
        })
        .collect()
}

pub(crate) fn build_tiers(
    current: PayTierId,
    plan_id: Option<&str>,
    currency: PayCurrency,
    pricing: &PromoPricing<'_>,
    env: &ChooserEnv<'_>,
) -> Vec<PayTierOption> {
    let solo_plan = plan_id.and_then(|id| env.plans.iter().find(|p| p.id == id));
    let solo_m1_rub = m1_list_rub(env.plans);
    let effective_solo = solo_plan.map(|p| match pricing.offer {
        Some(o) => PayPlan {
            price: o.price.clone(),
            ..p.clone()
        },
        None => pricing.effective_plan(p, solo_m1_rub),
    });
    let solo_each = effective_solo
        .as_ref()
        .map(|p| plan_price(p, currency))
        .unwrap_or_default();
    let solo_was = pricing
        .offer
        .and_then(|o| o.list_price.as_ref())
        .map(|lp| {
            let (amt, cur) = price_in(lp, currency);
            charge_amount(amt, cur)
        });
    let mut out = vec![PayTierOption {
        id: PayTierId::Solo,
        people: 1,
        each_text: solo_each,
        was_text: solo_was,
        save_pct: 0,
        selected: current == PayTierId::Solo,
    }];
    for shared in env.shared {
        let plan = plan_id.and_then(|id| shared.plans.iter().find(|p| p.id == id));
        let (each_text, save_pct) =
            per_person(plan, effective_solo.as_ref(), shared.seats, currency);
        out.push(PayTierOption {
            id: shared.tier,
            people: shared.seats + 1,
            each_text,
            was_text: None,
            save_pct,
            selected: current == shared.tier,
        });
    }
    out
}

pub(crate) fn resolve_trial_method(
    picked: Option<PayMethodId>,
    trial: Option<&PayTrialOffer>,
) -> Option<PayMethodId> {
    let trial = trial?;
    if let Some(m) = picked
        && trial.methods.contains(&m)
    {
        return Some(m);
    }
    trial.methods.first().copied()
}

pub(crate) fn trial_terms_for(
    method: Option<PayMethodId>,
    trial: Option<&PayTrialOffer>,
) -> Option<&PayTrialMethodTerms> {
    let method = method?;
    trial?.method_terms.iter().find(|t| t.method == method)
}

pub(crate) fn trial_currency(method: Option<PayMethodId>, env: &ChooserEnv<'_>) -> PayCurrency {
    if let Some(terms) = trial_terms_for(method, env.trial) {
        return terms.currency;
    }
    let Some(method) = method else {
        return PayCurrency::RUB;
    };
    env.methods
        .iter()
        .find(|m| m.id == method)
        .and_then(|m| m.bind.as_ref())
        .map_or(PayCurrency::RUB, |b| b.currency)
}

pub(crate) fn trial_amount(method: Option<PayMethodId>, env: &ChooserEnv<'_>) -> String {
    if method.is_none() {
        return String::new();
    }
    let Some(plan) = env.plans.iter().find(|p| p.id == TRIAL_PLAN_ID) else {
        return String::new();
    };
    let price = plan.list_price.as_ref().unwrap_or(&plan.price);
    let (amount, shown) = price_in(price, trial_currency(method, env));
    charge_amount(amount, shown)
}

pub(crate) fn is_buying(step: PayStep, link_for_checkout: bool, link_trial: bool) -> bool {
    match step {
        PayStep::Overview | PayStep::Method | PayStep::Pay | PayStep::Trial => true,
        PayStep::Card | PayStep::Sbp => link_for_checkout || link_trial,
        PayStep::Success
        | PayStep::Redeem
        | PayStep::Manage
        | PayStep::Invite
        | PayStep::Gifts
        | PayStep::Plan => false,
    }
}

pub(crate) fn back_of(
    step: PayStep,
    premium: bool,
    link_for_checkout: bool,
    link_trial: bool,
) -> Option<PayStep> {
    match step {
        PayStep::Card | PayStep::Sbp => Some(if link_for_checkout {
            PayStep::Method
        } else if link_trial {
            PayStep::Trial
        } else {
            PayStep::Manage
        }),
        PayStep::Pay => Some(PayStep::Method),
        PayStep::Trial => Some(PayStep::Overview),
        PayStep::Redeem | PayStep::Invite | PayStep::Gifts | PayStep::Plan => Some(if premium {
            PayStep::Manage
        } else {
            PayStep::Overview
        }),
        PayStep::Overview | PayStep::Method if premium => Some(PayStep::Manage),
        PayStep::Overview | PayStep::Method | PayStep::Manage | PayStep::Success => None,
    }
}

pub(crate) fn next_renewal(now_secs: i64, period_days: i64, tz_offset: i32) -> i64 {
    let shift = i64::from(tz_offset) * 60;
    let local_day = (now_secs - shift).div_euclid(86_400);
    (local_day + period_days) * 86_400 + shift
}
