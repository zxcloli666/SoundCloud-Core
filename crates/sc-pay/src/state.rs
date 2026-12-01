use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_app::{Event, Opener, Slice};
use sc_auth::Auth;
use sc_net::Net;
use sc_pay_card::{Bundle, Card, Fetch};
use tokio::runtime::Handle;
use tokio::task::AbortHandle;

use crate::chooser::ChooserState;
use crate::client::PayClient;
use crate::clock::Clock;
use crate::link_views::{
    PayBindsView, PayCardLinkView, PayGrowthView, PayNotice, PayRedeemView, PaySbpLinkView,
    PaySharedView,
};
use crate::runner::CardRunner;
use crate::shared_types::PayOfferTerms;
use crate::views::{PayChooserView, PayOrderView, PayPlansView, PaySubscriptionView};
use crate::window::PayWindow;

pub const DEFAULT_PAY_BASE: &str = "https://pay.scnative.dev";
pub const DEFAULT_BOOSTY_URL: &str = "https://boosty.to/lolinamide";

#[derive(Clone)]
pub struct PayConfig {
    pub base: String,
    pub boosty_url: String,
    pub app_version: String,
    pub device_id: Option<String>,
    pub bundle_keys: String,
    pub language: String,
    pub tz_offset: i32,
    pub pay_window: Option<Arc<dyn PayWindow>>,
    pub card_fetch: Option<Arc<dyn Fetch>>,
}

impl Default for PayConfig {
    fn default() -> Self {
        Self {
            base: DEFAULT_PAY_BASE.to_string(),
            boosty_url: DEFAULT_BOOSTY_URL.to_string(),
            app_version: "9.1.0".to_string(),
            device_id: None,
            bundle_keys: String::new(),
            language: "en-US".to_string(),
            tz_offset: 0,
            pay_window: None,
            card_fetch: None,
        }
    }
}

pub(crate) struct ConfirmTarget {
    pub url: String,
    pub bundle: Bundle,
}

#[derive(Default)]
pub(crate) struct ActiveTasks {
    pub order_poll: Option<AbortHandle>,
    pub order_confirm: Option<AbortHandle>,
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
    pub offer: Option<PayOfferTerms>,
    pub tasks: ActiveTasks,
}

impl ActiveTasks {
    pub fn stop_card(&mut self) {
        stop(&mut self.card_link);
        stop(&mut self.card_page);
    }

    pub fn stop_all(&mut self) {
        stop(&mut self.order_poll);
        stop(&mut self.order_confirm);
        stop(&mut self.card_link);
        stop(&mut self.card_page);
        stop(&mut self.sbp_link);
    }
}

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
    pub notice: Event<PayNotice>,
}

pub(crate) struct Inner {
    pub client: PayClient,
    pub runner: CardRunner,
    pub auth: Auth,
    pub opener: Arc<dyn Opener>,
    pub clock: Arc<dyn Clock>,
    pub runtime: Handle,
    pub boosty_url: String,
    pub tz_offset: i32,
    pub slices: Slices,
    pub state: Mutex<PayState>,
}

pub(crate) struct Owner(Arc<Inner>);

impl Drop for Owner {
    fn drop(&mut self) {
        self.0
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tasks
            .stop_all();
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
        opener: Arc<dyn Opener>,
        clock: Arc<dyn Clock>,
        runtime: Handle,
        data_dir: PathBuf,
        config: PayConfig,
        slices: Slices,
    ) -> Self {
        let fetch = config.card_fetch.or_else(|| {
            crate::direct_fetch::DirectFetch::from_net(&net, runtime.clone())
                .map(|f| Arc::new(f) as Arc<dyn Fetch>)
        });
        let runner = CardRunner::new(
            &config.bundle_keys,
            data_dir,
            fetch,
            config.pay_window,
            clock.clone(),
            config.language,
            config.tz_offset,
        );
        let tz_offset = config.tz_offset;
        let runner_supported = runner.supported();
        let client = PayClient::new(
            net,
            auth.clone(),
            config.base,
            config.app_version,
            runner_supported,
            config.device_id,
        );
        let mut initial = PayState::default();
        initial.plans.runner_supported = runner_supported;
        let inner = Arc::new(Inner {
            client,
            runner,
            auth,
            opener,
            clock,
            runtime,
            boosty_url: config.boosty_url,
            tz_offset,
            slices,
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

    pub fn set_active_offer(&self, offer: Option<PayOfferTerms>) {
        self.lock().offer = offer;
        self.publish_chooser();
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

    pub(crate) fn notify(&self, notice: PayNotice) {
        self.0.slices.notice.emit(&notice);
    }

    pub(crate) fn reset_account(&self) {
        {
            let mut st = self.lock();
            st.tasks.stop_all();
            let plans = st.plans.clone();
            let mut next = PayState {
                plans,
                ..PayState::default()
            };
            next.tasks.order_gen = st.tasks.order_gen + 1;
            next.tasks.card_gen = st.tasks.card_gen + 1;
            next.tasks.sbp_gen = st.tasks.sbp_gen + 1;
            next.tasks.account_gen = st.tasks.account_gen + 1;
            *st = next;
        }
        self.0.runner.close();
        self.publish_chooser();
        self.publish_order();
        self.publish_subscription();
        self.publish_binds();
        self.publish_card_link();
        self.publish_sbp_link();
        self.publish_shared();
        self.publish_redeem();
        self.publish_growth();
    }
}

pub(crate) fn stop(handle: &mut Option<AbortHandle>) {
    if let Some(task) = handle.take() {
        task.abort();
    }
}
