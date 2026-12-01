use crate::chooser_items::{effective_plans, resolved_plan_id};
use crate::error::shared_failure_of_client;
use crate::link_views::PayNotice;
use crate::state::Pay;
use crate::types::PayTierId;

impl Pay {
    pub async fn refresh_shared(&self) {
        if !self.0.auth.logged_in() {
            return;
        }
        let account = self.account();
        {
            let mut st = self.lock();
            st.shared.loading = true;
            st.shared.error = None;
        }
        self.publish_shared();
        match self.0.client.shared().await {
            Ok(data) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.loading = false;
                    st.shared.loaded = true;
                    st.shared.error = None;
                    st.shared.role = data.role;
                    st.shared.members = data
                        .owner
                        .as_ref()
                        .map_or_else(Vec::new, |o| o.members.clone());
                    st.shared.owner = data.owner;
                    st.shared.member_of = data.member_of;
                }
                self.publish_shared();
                self.publish_subscription();
                self.publish_chooser();
            }
            Err(error) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.loading = false;
                    st.shared.error = Some(shared_failure_of_client(&error));
                }
                self.publish_shared();
            }
        }
    }

    pub async fn load_shared_preview(&self, tier: PayTierId, plan_id: &str) {
        if !tier.is_shared() || !self.0.auth.logged_in() {
            return;
        }
        let account = self.account();
        if let Ok(preview) = self.0.client.shared_preview(tier, plan_id).await {
            {
                let Some(mut st) = self.lock_for(account) else {
                    return;
                };
                let env = self.chooser_env(&st);
                let plans = effective_plans(&st.chooser, &env);
                let current = resolved_plan_id(&st.chooser, &env, &plans);
                if st.chooser.tier != tier || current.as_deref() != Some(plan_id) {
                    return;
                }
                st.chooser.shared_preview = Some(preview);
            }
            self.publish_chooser();
        }
    }

    pub async fn shared_join(&self, code: &str) {
        let account = self.account();
        self.lock().shared.busy = true;
        self.publish_shared();
        match self.0.client.shared_join(code).await {
            Ok(_) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                }
                self.publish_shared();
                self.sync_after_entitlement_change(true).await;
            }
            Err(error) => {
                let mapped = shared_failure_of_client(&error);
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                    st.shared.error = Some(mapped);
                }
                self.publish_shared();
                self.notify(PayNotice::SharedFailed { error: mapped });
            }
        }
    }

    pub async fn shared_leave(&self) {
        let account = self.account();
        self.lock().shared.busy = true;
        self.publish_shared();
        match self.0.client.shared_leave().await {
            Ok(()) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                }
                self.publish_shared();
                self.notify(PayNotice::LeftShared);
                self.sync_after_entitlement_change(true).await;
            }
            Err(error) => {
                let mapped = shared_failure_of_client(&error);
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                    st.shared.error = Some(mapped);
                }
                self.publish_shared();
                self.notify(PayNotice::SharedFailed { error: mapped });
            }
        }
    }

    pub async fn shared_remove(&self, member: &str) {
        let account = self.account();
        self.lock().shared.busy = true;
        self.publish_shared();
        match self.0.client.shared_remove(member).await {
            Ok(()) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                }
                self.publish_shared();
                self.notify(PayNotice::SeatRemoved);
                tokio::join!(self.refresh_subscription(), self.refresh_shared());
            }
            Err(error) => {
                let mapped = shared_failure_of_client(&error);
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                    st.shared.error = Some(mapped);
                }
                self.publish_shared();
                self.notify(PayNotice::SharedFailed { error: mapped });
            }
        }
    }

    pub async fn shared_regenerate_invite(&self) {
        let account = self.account();
        self.lock().shared.busy = true;
        self.publish_shared();
        match self.0.client.shared_regenerate_invite().await {
            Ok(data) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                    if let Some(owner) = &mut st.shared.owner {
                        owner.invite_code = data.invite_code;
                    }
                }
                self.publish_shared();
                self.notify(PayNotice::InviteRegenerated);
            }
            Err(error) => {
                let mapped = shared_failure_of_client(&error);
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.shared.busy = false;
                    st.shared.error = Some(mapped);
                }
                self.publish_shared();
                self.notify(PayNotice::SharedFailed { error: mapped });
            }
        }
    }
}
