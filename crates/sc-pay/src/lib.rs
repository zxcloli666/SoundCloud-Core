mod account;
mod aura;
mod aura_flow;
mod card_finish;
mod card_follow;
mod card_link;
mod card_submit;
mod checkout;
mod chooser;
mod chooser_items;
mod chooser_ops;
mod client;
mod client_api;
mod client_gift_box;
mod client_offer;
mod client_shop;
mod clock;
mod code;
mod config;
mod continue_sub;
mod direct_fetch;
mod discord_view;
mod driver;
mod error;
mod failure_map;
mod format;
mod gift_box_types;
mod link_views;
mod listen;
mod lossy;
mod manage;
mod methods;
mod moments;
mod moments_flow;
mod offer;
mod offer_flow;
mod order_apply;
mod order_confirm;
mod order_poll;
mod order_script;
mod order_script_fallback;
mod partner;
mod peaks;
mod profile;
mod profiles_flow;
mod promo;
mod publish;
mod redact;
mod redeem;
mod refresh;
mod rpc;
mod rpc_args;
mod rpc_star;
mod runner;
mod sbp_link;
mod sbp_poll;
mod seen;
mod shared;
mod shared_types;
mod shop;
mod slices;
mod star_line;
mod state;
mod status;
mod tenure;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod text;
mod texts;
mod types;
mod views;
mod winback;
mod window;
mod wire;

use std::sync::Arc;

use sc_api::Api;
use sc_app::Builder;
use sc_auth::{Auth, AuthChange};
use sc_net::Net;
use tokio::sync::broadcast::error::RecvError;

pub use aura::{
    DEFAULT_CUSTOM_HEX, PayAura, PayAuraId, aura_from_hex, default_aura, normalize_hex,
    resolve_aura,
};
pub use card_follow::{CARD_CLOSED_GRACE_MS, CARD_LINK_WAIT_MS, CARD_PAGE_WAIT_MS, CARD_POLL_MS};
pub use card_link::PayCardRetryMode;
pub use client::PayClient;
pub use clock::{Clock, SystemClock};
pub use code::{ParsedCode, PayCodeKind, format_code, parse_code};
pub use config::{DEFAULT_BOOSTY_URL, DEFAULT_DISCORD_URL, DEFAULT_PAY_BASE, PayConfig};
pub use discord_view::{DISCORD_COMMAND, PayDiscordView};
pub use driver::{HEARTBEAT_MS, OFFER_STALE_MS, POLL_MS, SUBSCRIPTION_STALE_MS};
pub use error::{
    ClientError, PayCardFailure, PayCodeError, PayOrderFailure, PayRedeemFailure, PayRefFailure,
    PaySbpFailure, PaySharedFailure, PayTrialRefusal,
};
pub use format::{
    charge_amount, days_until, pass_date, pass_serial, per_month, per_person, plan_price, price_in,
    qr_matrix, short_date,
};
pub use gift_box_types::{
    GiftBoxCatalogPayload, GiftBoxCheckoutBody, GiftBoxClaimBody, GiftBoxClaimResult,
    GiftBoxInspectPayload, GiftBoxMineResponse, GiftBoxOrderView, GiftBoxPlanOption,
    GiftBoxPublicView, GiftBoxReplacementTag, GiftBoxTagOption, GiftBoxTagView, GiftBoxTheme,
};
pub use link_views::{
    PayBindsView, PayCardField, PayCardLinkPhase, PayCardLinkView, PayCardWorkerPhase,
    PayGrowthView, PayNotice, PayRedeemResult, PayRedeemView, PaySbpLinkPhase, PaySbpLinkView,
    PaySharedView,
};
pub use moments::{PayCta, PayMoment, PayMomentView, PayYearOffer, RECAP_MIN_PLAYS};
pub use offer::{PayOffer, PayOfferProof, PayOfferSlice, PayOfferView};
pub use order_poll::{ORDER_POLL_MS, QR_REFRESH_CAP};
pub use partner::{
    PartnerAttachResult, PartnerAttributionView, PartnerBonusView, PayAttachPartnerArgs,
    PayPartnerChoiceArgs, PayStagePendingRefArgs, PendingPartnerRef, normalize_partner_slug,
};
pub use profile::{PayArtistView, PayLoadState, PayProfileView};
pub use promo::{PayLocalizedText, PayOrderPromoBonus, PayPlanBonusTag, PayPromo};
pub use rpc_args::{
    PayAskTrialArgs, PayAuraArgs, PayCardRetryArgs, PayCardSubmitArgs, PayCodeArgs,
    PayContinueArgs, PayHexArgs, PayIdArgs, PayKeyArgs, PayLinkStartArgs, PayMethodArgs,
    PayMinutesArgs, PayOpenArgs, PayPlanArgs, PayRawInputArgs, PayRecipientArgs,
    PayRedeemSubmitArgs, PayRefBonusArgs, PayRenewArgs, PaySharedMemberArgs, PaySharedPreviewArgs,
    PayShopCheckoutArgs, PayStepArgs, PayTierArgs, PayUrlArgs, PayUrnArgs,
};
pub use runner::PAGE_BUDGET_MS;
pub use sbp_poll::SBP_POLL_MS;
pub use sc_pay_card::{Bundle, Card, Fetch, acceptable_page};
pub use shared_types::{
    PayBindState, PayBindView, PayGift, PayOfferTerms, PayQrMatrix, PayRefBonus, PayReferral,
    PaySharedMember, PaySharedMembership, PaySharedOwner, PaySharedPreview, PaySharedRole,
    PayTrialActive, PayTrialGrant, PayTrialMethodTerms, PayTrialMode,
};
pub use shop::{
    CustomTagStatus, ShopCaseOpeningView, ShopCheckoutBody, ShopCustomTagConfig,
    ShopCustomTagSubmission, ShopMethodOption, ShopOrderPayload, ShopOrderResult, ShopProductKind,
    ShopTagCase, ShopTagCaseItem, ShopTagGrant, ShopTagSku, SubmitCustomTagBody, TagCaseKind,
    TagCaseOddsMode, TagCaseOverflowPolicy, TagCaseRewardKind, TagRarity, TagSaleMode,
    TagShopPayload, TierOdds,
};
pub use state::Pay;
pub use status::{
    PayContinueView, PayEndLevel, PayStarStatus, PayTrialOffer, PayTrialOutcome, SOON_DAYS,
    URGENT_DAYS, primary_source,
};
pub use tenure::{MONTH_SEC, PayTenure, tenure_of, tier_of, tier_of_since};
pub use text::PayText;
pub use types::{
    PayAltKind, PayAltLink, PayBindFlow, PayContinueMode, PayContinuePlan, PayCurrency,
    PayDiscordLink, PayIntent, PayMethod, PayMethodBind, PayMethodId, PayOnceFlow, PayOrderStatus,
    PayPausedRenewal, PayPlan, PayPrice, PayRecipient, PayRegionTag, PayRenewal, PaySharedTier,
    PaySource, PaySourceCategory, PayStep, PayTierId,
};
pub use views::{
    PayChooserView, PayConfirmState, PayMethodOption, PayOrderActionView, PayOrderPhase,
    PayOrderSummary, PayOrderView, PayPlanItem, PayPlansView, PayReceiptView, PaySubscriptionView,
    PayTierOption,
};
pub use winback::{PayWinbackLane, PayWinbackView};
pub use window::{PageVisit, PayPageJudge, PayWindow, PayWindowEnd};

pub const PLANS_KEY: &str = "pay.plans";
pub const CHOOSER_KEY: &str = "pay.chooser";
pub const ORDER_KEY: &str = "pay.order";
pub const SUBSCRIPTION_KEY: &str = "pay.subscription";
pub const BINDS_KEY: &str = "pay.binds";
pub const CARD_LINK_KEY: &str = "pay.card_link";
pub const SBP_LINK_KEY: &str = "pay.sbp_link";
pub const SHARED_KEY: &str = "pay.shared";
pub const REDEEM_KEY: &str = "pay.redeem";
pub const GROWTH_KEY: &str = "pay.growth";
pub const PARTNER_KEY: &str = "pay.partner";
pub const OFFER_KEY: &str = "pay.offer";
pub const MOMENT_KEY: &str = "pay.moment";
pub const WINBACK_KEY: &str = "pay.winback";
pub const DISCORD_KEY: &str = "pay.discord";
pub const VIEWER_AURA_KEY: &str = "pay.viewer_aura";
pub const AURA_PRESETS_KEY: &str = "pay.aura_presets";
pub const PROFILE_PREFIX: &str = "pay_profile:";
pub const ARTIST_PREFIX: &str = "pay_artist:";
pub const NOTICE_EVENT: &str = "pay.notice";

pub fn register(app: &mut Builder, net: &Net, auth: &Auth, api: &Api, config: PayConfig) -> Pay {
    register_with_clock(app, net, auth, api, config, Arc::new(SystemClock))
}

pub fn register_with_clock(
    app: &mut Builder,
    net: &Net,
    auth: &Auth,
    api: &Api,
    config: PayConfig,
    clock: Arc<dyn Clock>,
) -> Pay {
    let slices = slices::Slices {
        plans: app.slice(PLANS_KEY, PayPlansView::default()),
        chooser: app.slice(CHOOSER_KEY, PayChooserView::default()),
        order: app.slice(ORDER_KEY, PayOrderView::default()),
        subscription: app.slice(SUBSCRIPTION_KEY, PaySubscriptionView::default()),
        binds: app.slice(BINDS_KEY, PayBindsView::default()),
        card_link: app.slice(CARD_LINK_KEY, PayCardLinkView::default()),
        sbp_link: app.slice(SBP_LINK_KEY, PaySbpLinkView::default()),
        shared: app.slice(SHARED_KEY, PaySharedView::default()),
        redeem: app.slice(REDEEM_KEY, PayRedeemView::default()),
        growth: app.slice(GROWTH_KEY, PayGrowthView::default()),
        partner: app.slice(PARTNER_KEY, PartnerBonusView::default()),
        offer: app.slice(OFFER_KEY, PayOfferSlice::default()),
        moment: app.slice(MOMENT_KEY, PayMomentView::default()),
        winback: app.slice(WINBACK_KEY, PayWinbackView::default()),
        discord: app.slice(DISCORD_KEY, PayDiscordView::default()),
        viewer_aura: app.slice(VIEWER_AURA_KEY, default_aura()),
        profiles: app.family(PROFILE_PREFIX),
        artists: app.family(ARTIST_PREFIX),
        notice: app.event(NOTICE_EVENT),
    };
    app.slice(AURA_PRESETS_KEY, aura::presets());
    let pay = Pay::new(
        net.clone(),
        auth.clone(),
        api.clone(),
        app.ports().opener.clone(),
        clock,
        app.runtime().clone(),
        app.config().data_dir.clone(),
        config,
        slices,
        app.watch_drawing(),
    );
    app.provide(pay.clone());
    rpc::register(app);
    rpc_star::register(app);
    partner::register(app);
    listen::listen(app, &pay);
    watch_account(app, auth, &pay);
    if auth.logged_in() {
        pay.start_driver();
    }
    pay
}

fn watch_account(app: &Builder, auth: &Auth, pay: &Pay) {
    let mut changes = auth.subscribe();
    let weak = Arc::downgrade(&pay.0);
    app.runtime().spawn(async move {
        loop {
            let change = changes.recv().await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            match change {
                Ok(AuthChange::SignedIn | AuthChange::SignedOut) | Err(RecvError::Lagged(_)) => {
                    Pay(inner, None).reset_account();
                }
                Ok(AuthChange::Premium(_)) => {
                    let pay = Pay(inner, None);
                    pay.publish_subscription();
                    pay.reload_own_profile();
                    drop(pay);
                    let next = weak.clone();
                    tokio::spawn(async move { Pay::refresh_core_weak(next).await });
                }
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
}
