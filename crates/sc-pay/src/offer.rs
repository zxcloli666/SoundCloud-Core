use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::format::{charge_amount, pass_date, price_in};
use crate::shared_types::PayOfferTerms;
use crate::text::PayText;
use crate::types::{PayCurrency, PayPrice};

const HOUR_SEC: i64 = 3_600;
const DAY_SEC: i64 = 86_400;
const LONG_GRANT_DAYS: i64 = 60;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PayOfferProof {
    pub plays: i64,
    #[serde(default)]
    pub days: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PayOffer {
    pub id: String,
    pub plan_id: String,
    pub price: PayPrice,
    #[serde(default)]
    pub second_price: Option<PayPrice>,
    pub list_price: Option<PayPrice>,
    pub currency: PayCurrency,
    pub requires_bind: bool,
    pub grant_days: i64,
    pub renews_at_price: Option<PayPrice>,
    pub ends_at: Option<i64>,
    pub proof: PayOfferProof,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OfferPayload {
    pub offer: Option<PayOffer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct PayOfferView {
    pub id: String,
    pub plan_id: String,
    pub price: String,
    pub second_price: Option<String>,
    pub list_price: Option<String>,
    pub requires_bind: bool,
    #[ts(type = "number")]
    pub grant_days: i64,
    #[ts(type = "number | null")]
    pub ends_at: Option<i64>,
    #[ts(type = "number")]
    pub window_secs: i64,
    #[ts(type = "number | null")]
    pub last_day_at: Option<i64>,
    pub proof: Option<PayText>,
    pub headline: PayText,
    pub renews: Option<PayText>,
    pub deadline: Option<PayText>,
    pub left: PayText,
    pub short: PayText,
    pub readout: PayText,
    pub take: PayText,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct PayOfferSlice {
    pub offer: Option<PayOfferView>,
}

impl PayOffer {
    pub fn expired(&self, now_secs: i64) -> bool {
        self.ends_at.is_some_and(|ends| ends <= now_secs)
    }

    pub fn terms(&self) -> PayOfferTerms {
        PayOfferTerms {
            id: self.id.clone(),
            plan_id: self.plan_id.clone(),
            price: self.price.clone(),
            second_price: self.second_price.clone(),
            list_price: self.list_price.clone(),
            currency: self.currency,
            requires_bind: self.requires_bind,
            grant_days: self.grant_days,
            renews_at_price: self.renews_at_price.clone(),
        }
    }

    fn money(&self, price: &PayPrice) -> String {
        let (amount, shown) = price_in(price, self.currency);
        charge_amount(amount, shown).replace(' ', "\u{a0}")
    }

    pub fn view(&self, now_secs: i64, tz_offset: i32) -> PayOfferView {
        let price = self.money(&self.price);
        let months = if self.grant_days >= LONG_GRANT_DAYS {
            "m2"
        } else {
            "m1"
        };
        let at = now_secs + self.grant_days * DAY_SEC;
        let (renews, readout) = match (&self.second_price, &self.renews_at_price) {
            (Some(second), Some(renews)) => (
                Some(
                    PayText::plain("pay.offer_renews_ladder")
                        .arg("second", self.money(second))
                        .arg("price", self.money(renews))
                        .arg("date", pass_date(Some(at), tz_offset)),
                ),
                PayText::plain("pay.offer_readout_ladder")
                    .arg("second", self.money(second))
                    .arg("price", self.money(renews)),
            ),
            (_, Some(renews)) => (
                Some(
                    PayText::plain("pay.offer_renews")
                        .arg("price", self.money(renews))
                        .arg("date", pass_date(Some(at), tz_offset)),
                ),
                PayText::plain(&format!("pay.offer_readout_{months}"))
                    .arg("price", self.money(renews)),
            ),
            (_, None) => (
                None,
                PayText::plain(&format!("pay.offer_readout_plain_{months}")),
            ),
        };
        let deadline = self.ends_at.map(|ends| {
            PayText::plain("pay.offer_until").arg("date", pass_date(Some(ends), tz_offset))
        });
        PayOfferView {
            id: self.id.clone(),
            plan_id: self.plan_id.clone(),
            price: price.clone(),
            second_price: self.second_price.as_ref().map(|p| self.money(p)),
            list_price: self.list_price.as_ref().map(|p| self.money(p)),
            requires_bind: self.requires_bind,
            grant_days: self.grant_days,
            ends_at: self.ends_at,
            window_secs: (if self.requires_bind { 48 } else { 72 }) * HOUR_SEC,
            last_day_at: self.ends_at.map(|ends| ends - DAY_SEC),
            proof: (self.proof.plays > 0)
                .then(|| PayText::counted("pay.offer_proof", self.proof.plays)),
            headline: PayText::plain(&format!("pay.offer_first_{months}")).arg("price", &price),
            renews,
            deadline,
            left: PayText::plain("pay.offer_left"),
            short: PayText::plain(&format!("pay.offer_short_{months}")).arg("price", &price),
            readout,
            take: PayText::plain("pay.offer_take").arg("price", price),
        }
    }
}
