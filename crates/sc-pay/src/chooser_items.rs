use crate::chooser::{ChooserEnv, ChooserState};
use crate::format::{charge_amount, per_month, per_person, plan_price, price_in};
use crate::shared_types::PayOfferTerms;
use crate::status::PayTrialOffer;
use crate::types::{PayCurrency, PayMethodId, PayPlan, PayTierId};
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
    offer: Option<&PayOfferTerms>,
) -> Vec<PayPlanItem> {
    plan_list
        .iter()
        .map(|plan| {
            let list_price_text = offer.and_then(|o| o.list_price.as_ref()).map(|lp| {
                let (amt, cur) = price_in(lp, currency);
                charge_amount(amt, cur)
            });
            PayPlanItem {
                id: plan.id.clone(),
                months: plan.months,
                period_days: plan.period_days,
                savings_pct: plan.savings_pct,
                price_text: plan_price(plan, currency),
                list_price_text,
                per_month_text: (offer.is_none() && plan.months > 1)
                    .then(|| per_month(plan, currency)),
                selected: selected_id == Some(plan.id.as_str()),
            }
        })
        .collect()
}

pub(crate) fn build_tiers(
    current: PayTierId,
    plan_id: Option<&str>,
    currency: PayCurrency,
    offer: Option<&PayOfferTerms>,
    env: &ChooserEnv<'_>,
) -> Vec<PayTierOption> {
    let solo_plan = plan_id.and_then(|id| env.plans.iter().find(|p| p.id == id));
    let effective_solo = solo_plan.map(|p| match offer {
        Some(o) => PayPlan {
            price: o.price.clone(),
            ..p.clone()
        },
        None => p.clone(),
    });
    let solo_each = effective_solo
        .as_ref()
        .map(|p| plan_price(p, currency))
        .unwrap_or_default();
    let solo_was = offer.and_then(|o| o.list_price.as_ref()).map(|lp| {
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

pub(crate) fn trial_amount(method: Option<PayMethodId>, env: &ChooserEnv<'_>) -> String {
    let Some(method) = method else {
        return String::new();
    };
    let Some(plan) = env.plans.iter().find(|p| p.id == TRIAL_PLAN_ID) else {
        return String::new();
    };
    let currency = env
        .methods
        .iter()
        .find(|m| m.id == method)
        .and_then(|m| m.bind.as_ref())
        .map_or(PayCurrency::RUB, |b| b.currency);
    plan_price(plan, currency)
}
