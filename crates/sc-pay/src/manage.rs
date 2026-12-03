use std::sync::Weak;

use sc_pay_card::acceptable_page;
use sc_rpc::RpcError;

use crate::link_views::PayNotice;
use crate::state::{Inner, Pay};
use crate::status::normalize_trial;
use crate::types::{PayBindFlow, PayMethodId, PayStep};
use crate::views::PayOrderActionView;

impl Pay {
    pub async fn remove_bind(&self, method: PayMethodId) {
        let account = self.account();
        self.lock().binds.removing = Some(method);
        self.publish_binds();
        match self.0.client.bind_remove(method).await {
            Ok(data) => {
                let is_qr = data
                    .methods
                    .iter()
                    .find(|b| b.method == method)
                    .is_some_and(|b| b.flow == PayBindFlow::Qr);
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.binds.removing = None;
                    st.binds.loaded = true;
                    st.binds.methods = data.methods;
                    if let Some(trial) = data.trial {
                        st.subscription.trial = Some(normalize_trial(trial));
                    }
                }
                self.publish_binds();
                self.publish_subscription();
                self.publish_chooser();
                self.notify(if is_qr {
                    PayNotice::BindRemovedSbp
                } else {
                    PayNotice::BindRemovedCard
                });
                self.sync_after_entitlement_change(false).await;
            }
            Err(_) => {
                let Some(mut st) = self.lock_for(account) else {
                    return;
                };
                st.binds.removing = None;
                drop(st);
                self.publish_binds();
                self.notify(PayNotice::BindRemoveFailed);
            }
        }
    }

    pub async fn cancel_subscription(&self, method: PayMethodId) {
        let account = self.account();
        let was_trial = self
            .lock()
            .subscription
            .trial
            .as_ref()
            .and_then(|t| t.active.as_ref())
            .is_some_and(|a| a.method == method);
        self.lock().subscription.canceling = true;
        self.publish_subscription();
        match self.0.client.cancel(method).await {
            Ok(_) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.subscription.canceling = false;
                    if was_trial {
                        st.chooser.ask_trial = false;
                        st.chooser.step = PayStep::Overview;
                    }
                }
                self.publish_subscription();
                self.publish_chooser();
                self.notify(if was_trial {
                    PayNotice::TrialCanceled
                } else {
                    PayNotice::SubscriptionCanceled
                });
                self.sync_after_entitlement_change(false).await;
            }
            Err(_) => {
                let Some(mut st) = self.lock_for(account) else {
                    return;
                };
                st.subscription.canceling = false;
                drop(st);
                self.publish_subscription();
                self.notify(if was_trial {
                    PayNotice::TrialCancelFailed
                } else {
                    PayNotice::SubscriptionCancelFailed
                });
            }
        }
    }

    pub fn open_boosty(&self) -> Result<(), RpcError> {
        if !acceptable_page(&self.0.boosty_url) {
            return Err(RpcError::new("bad_url", "boosty url is not acceptable"));
        }
        self.0
            .opener
            .open_url(&self.0.boosty_url)
            .map_err(RpcError::from)
    }

    pub fn open_checkout_url(&self, url: &str) -> Result<(), RpcError> {
        let allowed = {
            let st = self.lock();
            match &st.order.action {
                Some(PayOrderActionView::Open { url: main, alt }) => {
                    main == url || alt.iter().any(|link| link.url == url)
                }
                Some(PayOrderActionView::Qr {
                    url: Some(qr_url), ..
                }) => qr_url == url,
                _ => false,
            }
        };
        if !allowed || !acceptable_page(url) {
            return Err(RpcError::new(
                "bad_url",
                "url does not belong to current order",
            ));
        }
        self.0.opener.open_url(url).map_err(RpcError::from)
    }

    pub(crate) async fn sync_after_entitlement_change_weak(
        weak: Weak<Inner>,
        refresh_shared: bool,
    ) {
        if let Some(inner) = weak.upgrade() {
            inner.auth.trigger_premium_check();
        } else {
            return;
        }
        if refresh_shared {
            tokio::join!(Pay::refresh_subscription_weak(weak.clone()), async {
                if let Some(inner) = weak.upgrade() {
                    Pay(inner, None).refresh_shared().await;
                }
            });
        } else {
            Pay::refresh_subscription_weak(weak).await;
        }
    }

    pub(crate) async fn sync_after_entitlement_change(&self, refresh_shared: bool) {
        let _ = self.0.auth.refresh_premium().await;
        if refresh_shared {
            tokio::join!(self.refresh_subscription(), self.refresh_shared());
        } else {
            self.refresh_subscription().await;
        }
    }
}
