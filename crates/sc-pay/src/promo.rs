use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use crate::methods::{self, RouteContext};
use crate::shared_types::PayOfferTerms;
use crate::types::{PayMethod, PayMethodId, PayPlan, PayPrice};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayLocalizedText {
    #[serde(default)]
    pub ru: String,
    #[serde(default)]
    pub en: String,
}

fn localized_or_default<'de, D>(de: D) -> Result<PayLocalizedText, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<PayLocalizedText>::deserialize(de)?.unwrap_or_default())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayPromo {
    pub id: String,
    pub slug: String,
    #[serde(default)]
    pub theme: String,
    #[serde(default, deserialize_with = "localized_or_default")]
    pub badge: PayLocalizedText,
    #[serde(default, deserialize_with = "localized_or_default")]
    pub title: PayLocalizedText,
    #[serde(default, deserialize_with = "localized_or_default")]
    pub subtitle: PayLocalizedText,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub starts_at: Option<i64>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub ends_at: Option<i64>,
    #[serde(default)]
    pub applies_to_gifts: bool,
    #[serde(default)]
    pub applies_to_recurring: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayPlanBonusTag {
    pub case_id: String,
    #[serde(default)]
    pub case_name: String,
    #[serde(default)]
    pub min_rarity: String,
    #[serde(default)]
    pub max_rarity: String,
    #[serde(default)]
    pub fallback_days: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayOrderPromoBonus {
    pub kind: String,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub rarity: Option<String>,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub case_name: String,
    #[serde(default)]
    pub fallback_days: u32,
}

pub(crate) struct PromoPricing<'a> {
    pub promo: Option<&'a PayPromo>,
    pub offer: Option<&'a PayOfferTerms>,
    pub is_gift: bool,
    pub is_shared: bool,
    pub picked: Option<&'a PayMethod>,
    pub renew_pref: Option<bool>,
}

impl PromoPricing<'_> {
    pub(crate) fn applies(&self, plan: &PayPlan) -> bool {
        if self.offer.is_some() {
            return false;
        }
        if self.is_gift && !self.promo.is_some_and(|p| p.applies_to_gifts) {
            return false;
        }
        if let Some(method) = self.picked {
            let ctx = RouteContext {
                plan_id: Some(plan.id.as_str()),
                gift: self.is_gift,
                shared: self.is_shared,
            };
            let recurring = methods::choose_route(method, self.renew_pref, &ctx).recurring;
            if recurring
                && (method.id == PayMethodId::Stars
                    || !method.renew_offers
                    || !self.promo.is_some_and(|p| p.applies_to_recurring))
            {
                return false;
            }
        }
        true
    }

    pub(crate) fn effective_plan(&self, plan: &PayPlan, m1_list_rub: Option<i64>) -> PayPlan {
        if self.offer.is_some() || self.applies(plan) {
            return plan.clone();
        }
        let mut out = plan.clone();
        if let Some(lp) = &plan.list_price
            && plan.promo_discount_pct > 0
        {
            out.savings_pct = base_savings_pct(plan, lp, m1_list_rub);
            out.price = lp.clone();
        }
        out.list_price = None;
        out.promo_discount_pct = 0;
        out
    }
}

pub(crate) fn m1_list_rub(plans: &[PayPlan]) -> Option<i64> {
    plans
        .iter()
        .find(|p| p.months == 1)
        .map(|p| p.list_price.as_ref().unwrap_or(&p.price).rub)
}

fn base_savings_pct(plan: &PayPlan, list_price: &PayPrice, m1_list_rub: Option<i64>) -> u32 {
    if plan.months <= 1 {
        return 0;
    }
    let Some(base_month) = m1_list_rub.filter(|&v| v > 0) else {
        return plan.savings_pct;
    };
    let linear = base_month * i64::from(plan.months);
    ((1.0 - list_price.rub as f64 / linear as f64) * 100.0)
        .round()
        .max(0.0) as u32
}
