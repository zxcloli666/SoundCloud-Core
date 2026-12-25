use sc_app::{Event, Family, Slice};
use sc_i18n::Lang;

use crate::aura::PayAura;
use crate::discord_view::PayDiscordView;
use crate::link_views::{
    PayBindsView, PayCardLinkView, PayGrowthView, PayNotice, PayRedeemView, PaySbpLinkView,
    PaySharedView,
};
use crate::moments::PayMomentView;
use crate::offer::PayOfferSlice;
use crate::partner::PartnerBonusView;
use crate::profile::{PayArtistView, PayProfileView};
use crate::views::{PayChooserView, PayOrderView, PayPlansView, PaySubscriptionView};
use crate::winback::PayWinbackView;

pub(crate) struct Slices {
    pub plans: Slice<PayPlansView>,
    pub chooser: Slice<PayChooserView>,
    pub order: Slice<PayOrderView>,
    pub subscription: Slice<PaySubscriptionView>,
    pub binds: Slice<PayBindsView>,
    pub card_link: Slice<PayCardLinkView>,
    pub sbp_link: Slice<PaySbpLinkView>,
    pub shared: Slice<PaySharedView>,
    pub redeem: Slice<PayRedeemView>,
    pub growth: Slice<PayGrowthView>,
    pub partner: Slice<PartnerBonusView>,
    pub offer: Slice<PayOfferSlice>,
    pub moment: Slice<PayMomentView>,
    pub winback: Slice<PayWinbackView>,
    pub discord: Slice<PayDiscordView>,
    pub viewer_aura: Slice<PayAura>,
    pub profiles: Family<PayProfileView>,
    pub artists: Family<PayArtistView>,
    pub notice: Event<PayNotice>,
}

pub(crate) struct Live {
    pub track: Option<String>,
    pub playing: bool,
    pub lang: Lang,
    pub viewer: PayAura,
}
