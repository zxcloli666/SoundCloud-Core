use std::fmt;

use sc_pay_card::Card;
use serde::Deserialize;
use ts_rs::TS;
use zeroize::Zeroize;

use crate::aura::PayAuraId;
use crate::card_link::PayCardRetryMode;
use crate::shared_types::PayRefBonus;
use crate::shop::ShopProductKind;
use crate::types::{PayIntent, PayMethodId, PayRecipient, PayStep, PayTierId};

#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayOpenArgs {
    #[serde(default)]
    pub intent: Option<PayIntent>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub offer_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayStepArgs {
    pub step: PayStep,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayTierArgs {
    pub tier: PayTierId,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayRecipientArgs {
    pub recipient: PayRecipient,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayPlanArgs {
    pub plan_id: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayMethodArgs {
    pub method_id: PayMethodId,
}

#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayContinueArgs {
    #[serde(default)]
    pub method_id: Option<PayMethodId>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayRenewArgs {
    pub renew: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayAskTrialArgs {
    pub ask: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayRefBonusArgs {
    pub bonus: Option<PayRefBonus>,
}

#[derive(Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayCodeArgs {
    pub code: String,
}

#[derive(Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayRedeemSubmitArgs {
    #[serde(default)]
    pub code: Option<String>,
}

#[derive(Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayRawInputArgs {
    pub raw: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayLinkStartArgs {
    pub method: PayMethodId,
    #[serde(default)]
    pub trial: bool,
    #[serde(default)]
    pub for_checkout: bool,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayCardSubmitArgs {
    pub number: String,
    pub expiry: String,
    pub cvv: String,
}

impl PayCardSubmitArgs {
    pub fn into_card(mut self) -> Card {
        Card {
            number: std::mem::take(&mut self.number),
            expiry: std::mem::take(&mut self.expiry),
            cvv: std::mem::take(&mut self.cvv),
        }
    }
}

impl fmt::Debug for PayCardSubmitArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PayCardSubmitArgs").finish_non_exhaustive()
    }
}

impl Drop for PayCardSubmitArgs {
    fn drop(&mut self) {
        self.number.zeroize();
        self.expiry.zeroize();
        self.cvv.zeroize();
    }
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayCardRetryArgs {
    pub mode: PayCardRetryMode,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PaySharedMemberArgs {
    pub member: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PaySharedPreviewArgs {
    pub tier: PayTierId,
    pub plan_id: String,
}

#[derive(Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayUrlArgs {
    pub url: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayKeyArgs {
    pub key: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayIdArgs {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayUrnArgs {
    pub urn: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayAuraArgs {
    pub id: PayAuraId,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayMinutesArgs {
    pub minutes: i32,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayHexArgs {
    pub hex: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayShopCheckoutArgs {
    pub product_kind: ShopProductKind,
    #[serde(default)]
    pub product_ref: Option<String>,
    pub method: PayMethodId,
}
