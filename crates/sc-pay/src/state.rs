use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_api::Api;
use sc_app::Opener;
use sc_auth::Auth;
use sc_i18n::Lang;
use sc_net::Net;
use sc_notify::Notifier;
use sc_pay_card::{Bundle, Card, Env, Fetch};
use sc_store::Doc;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::aura::default_aura;
use crate::chooser::{ChooserState, PurchaseRequest};
use crate::client::PayClient;
use crate::clock::Clock;
use crate::config::PayConfig;
use crate::link_views::{
    PayBindsView, PayCardLinkView, PayGrowthView, PayNotice, PayRedeemView, PaySbpLinkView,
    PaySharedView,
};
use crate::moments_flow::MomentState;
use crate::partner::{PENDING_REF_DOC, PartnerBonusView, PendingPartnerRef, PendingPartnerStore};
use crate::profile::{ArtistRaw, ProfileRaw};
use crate::runner::CardRunner;
use crate::seen::{SEEN_DOC, Seen};
use crate::shared_types::PayOfferTerms;
use crate::shop::ShopProductKind;
use crate::slices::{Live, Slices};
use crate::types::PayMethodId;
use crate::views::{PayOrderView, PayPlansView, PaySubscriptionView};

pub(crate) struct ConfirmTarget {
    pub url: String,
    pub bundle: Bundle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShopOrderRequest {
    pub product_kind: ShopProductKind,
    pub product_ref: Option<String>,
    pub method: PayMethodId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ActiveOrderRequest {
    Star(PurchaseRequest),
    Shop(ShopOrderRequest),
}

#[derive(Default)]
pub(crate) struct ActiveTasks {
    pub order_poll: Option<AbortHandle>,
    pub order_confirm: Option<AbortHandle>,
    pub order_script: Option<AbortHandle>,
    pub card_link: Option<AbortHandle>,
    pub card_page: Option<AbortHandle>,
    pub sbp_link: Option<AbortHandle>,
    pub order_gen: u64,
    pub card_gen: u64,
    pub sbp_gen: u64,
    pub account_gen: u64,
    pub card_session_id: Option<i64>,
    pub sbp_session_id: Option<i64>,
    pub held_card: Option<Card>,
    pub confirm_target: Option<ConfirmTarget>,
    pub confirm_opened_url: Option<String>,
    pub opened_checkout_url: Option<String>,
    pub script_order_id: Option<String>,
    pub script_fallback_url: Option<String>,
    pub tried_steps: Vec<String>,
    pub current_step: Option<String>,
    pub fallback_in_flight: bool,
    pub fallback_override_order_id: Option<String>,
    pub active_order: Option<ActiveOrderRequest>,
    pub shop_paying: bool,
}

#[derive(Default)]
pub(crate) struct PayState {
    pub plans: PayPlansView,
    pub chooser: ChooserState,
    pub order: PayOrderView,
    pub subscription: PaySubscriptionView,
    pub binds: PayBindsView,
    pub card_link: PayCardLinkView,
    pub sbp_link: PaySbpLinkView,
    pub shared: PaySharedView,
    pub redeem: PayRedeemView,
    pub growth: PayGrowthView,
    pub partner: PartnerBonusView,
    pub partner_seq: u64,
    pub offer: Option<PayOfferTerms>,
    pub moments: MomentState,
    pub profiles: HashMap<String, ProfileRaw>,
    pub artists: HashMap<String, ArtistRaw>,
    pub aura_save_gen: u64,
    pub sub_at_ms: Option<u64>,
    pub sub_seq: u64,
    pub plans_failed_at_ms: Option<u64>,
    pub driver: Option<AbortHandle>,
    pub tasks: ActiveTasks,
}

impl ActiveTasks {
    pub fn is_shop(&self) -> bool {
        matches!(self.active_order, Some(ActiveOrderRequest::Shop(_)))
    }

    pub fn stop_card(&mut self) {
        stop(&mut self.card_link);
        stop(&mut self.card_page);
    }

    pub fn stop_all(&mut self) {
        stop(&mut self.order_poll);
        stop(&mut self.order_confirm);
        stop(&mut self.order_script);
        stop(&mut self.card_link);
        stop(&mut self.card_page);
        stop(&mut self.sbp_link);
    }
}

pub(crate) struct Inner {
    pub client: PayClient,
    pub runner: Arc<CardRunner>,
    pub auth: Auth,
    pub api: Api,
    pub seen: Doc<Seen>,
    pub pending_ref_doc: Doc<PendingPartnerStore>,
    pub pending_ref: Mutex<Option<PendingPartnerRef>>,
    pub partner_flush: tokio::sync::Mutex<()>,
    pub notifier: Arc<dyn Notifier>,
    pub live: Mutex<Live>,
    pub opener: Arc<dyn Opener>,
    pub clock: Arc<dyn Clock>,
    pub runtime: Handle,
    pub boosty_url: String,
    pub discord_url: String,
    pub tz_offset: AtomicI32,
    pub aura_put: tokio::sync::Mutex<()>,
    pub slices: Slices,
    pub drawing: watch::Receiver<bool>,
    pub account_resets: watch::Sender<u64>,
    pub state: Mutex<PayState>,
}

pub(crate) struct Owner(Arc<Inner>);

impl Drop for Owner {
    fn drop(&mut self) {
        let pay = Pay(self.0.clone(), None);
        pay.flush_aura_on_drop();
        let mut st = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        st.tasks.stop_all();
        stop(&mut st.driver);
        drop(st);
        self.0.runner.close();
    }
}

#[derive(Clone)]
pub struct Pay(
    pub(crate) Arc<Inner>,
    #[allow(dead_code)] pub(crate) Option<Arc<Owner>>,
);

impl Pay {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        net: Net,
        auth: Auth,
        api: Api,
        opener: Arc<dyn Opener>,
        clock: Arc<dyn Clock>,
        runtime: Handle,
        data_dir: PathBuf,
        config: PayConfig,
        slices: Slices,
        drawing: watch::Receiver<bool>,
    ) -> Self {
        let data_dir_copy = data_dir.clone();
        let fetch = config.card_fetch.or_else(|| {
            crate::direct_fetch::DirectFetch::from_net(&net, runtime.clone())
                .map(|f| Arc::new(f) as Arc<dyn Fetch>)
        });
        let runner = Arc::new(CardRunner::new(
            &config.bundle_keys,
            data_dir,
            fetch,
            config.pay_window,
            clock.clone(),
        ));
        let tz_offset = config.tz_offset;
        let seen = Doc::<Seen>::open(&data_dir_copy, SEEN_DOC, runtime.clone())
            .expect("the moments doc name is valid");
        let pending_ref_doc =
            Doc::<PendingPartnerStore>::open(&data_dir_copy, PENDING_REF_DOC, runtime.clone())
                .expect("the partner ref doc name is valid");
        let pending_ref = pending_ref_doc.get().pending;
        let runner_supported = runner.supported();
        let script_supported = runner.script_supported();
        let client = PayClient::new(
            net,
            auth.clone(),
            config.base,
            config.app_version,
            runner_supported,
            script_supported,
            config.device_id,
        )
        .with_source_pay(config.source_pay);
        let mut initial = PayState::default();
        initial.plans.runner_supported = runner_supported;
        let inner = Arc::new(Inner {
            client,
            runner,
            auth,
            api,
            seen,
            pending_ref_doc,
            pending_ref: Mutex::new(pending_ref),
            partner_flush: tokio::sync::Mutex::new(()),
            notifier: config
                .notifier
                .unwrap_or_else(|| Arc::new(sc_notify::NoopNotifier)),
            live: Mutex::new(Live {
                track: None,
                playing: false,
                lang: Lang::En,
                viewer: default_aura(),
            }),
            opener,
            clock,
            runtime,
            boosty_url: config.boosty_url,
            discord_url: config.discord_url,
            tz_offset: AtomicI32::new(tz_offset),
            aura_put: tokio::sync::Mutex::new(()),
            slices,
            drawing,
            account_resets: watch::channel(0).0,
            state: Mutex::new(initial),
        });
        let pay = Self(inner.clone(), Some(Arc::new(Owner(inner))));
        pay.publish_plans();
        pay.publish_chooser();
        pay
    }

    pub(crate) fn detached(&self) -> Self {
        Self(self.0.clone(), None)
    }

    pub fn client(&self) -> &PayClient {
        &self.0.client
    }

    pub fn runner_supported(&self) -> bool {
        self.0.runner.supported()
    }

    pub(crate) fn tz(&self) -> i32 {
        self.0.tz_offset.load(Ordering::Relaxed)
    }

    pub fn card_env(&self) -> Env {
        let lang = self
            .0
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lang;
        Env {
            language: language_tag(lang).to_string(),
            tz_offset: self.tz(),
        }
    }

    pub fn set_tz_offset(&self, minutes: i32) {
        if self.0.tz_offset.swap(minutes, Ordering::Relaxed) != minutes {
            self.publish_subscription();
            self.publish_shared();
        }
    }

    pub fn subscription_view(&self) -> PaySubscriptionView {
        self.0.slices.subscription.get()
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, PayState> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn lock_for(&self, account: u64) -> Option<MutexGuard<'_, PayState>> {
        let st = self.lock();
        (st.tasks.account_gen == account).then_some(st)
    }

    pub(crate) fn account(&self) -> u64 {
        self.lock().tasks.account_gen
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn subscribe_account_resets(&self) -> watch::Receiver<u64> {
        self.0.account_resets.subscribe()
    }

    pub(crate) fn notify(&self, notice: PayNotice) {
        self.0.slices.notice.emit(&notice);
    }
}

fn language_tag(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "en-US",
        Lang::Ru => "ru-RU",
        Lang::Tr => "tr-TR",
        Lang::Ko => "ko-KR",
        Lang::Pt => "pt-BR",
        Lang::Es => "es-ES",
        Lang::Fr => "fr-FR",
        Lang::Uk => "uk-UA",
        Lang::De => "de-DE",
        Lang::Ar => "ar-SA",
        Lang::Zh => "zh-CN",
    }
}

pub(crate) fn stop(handle: &mut Option<AbortHandle>) {
    if let Some(task) = handle.take() {
        task.abort();
    }
}
