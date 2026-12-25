use std::sync::Weak;

use sc_rpc::RpcError;

use crate::error::ClientError;
use crate::partner::types::{
    PartnerAttachResult, PartnerBonusView, PendingPartnerRef, client_error_code, normalize_choice,
    normalize_partner_slug, normalize_via,
};
use crate::publish::set_if_changed;
use crate::state::{Inner, Pay};

impl Pay {
    pub fn partner_view(&self) -> PartnerBonusView {
        self.0.slices.partner.get()
    }

    pub(crate) fn publish_partner(&self) {
        set_if_changed(&self.0.slices.partner, self.lock().partner.clone());
    }

    pub async fn refresh_partner(&self) -> PartnerBonusView {
        if !self.0.auth.logged_in() {
            return self.partner_view();
        }
        let (account, seq) = {
            let st = self.lock();
            (st.tasks.account_gen, st.partner_seq)
        };
        let result = self.0.client.partner_bonus().await;
        self.apply_partner_refresh(account, seq, result);
        self.partner_view()
    }

    pub(crate) async fn refresh_partner_weak(weak: Weak<Inner>) {
        let (account, seq, client) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            if !pay.0.auth.logged_in() {
                return;
            }
            let st = pay.lock();
            (st.tasks.account_gen, st.partner_seq, pay.0.client.clone())
        };
        let result = client.partner_bonus().await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        Pay(inner, None).apply_partner_refresh(account, seq, result);
    }

    pub async fn attach_partner(
        &self,
        slug: &str,
        choice: Option<String>,
        via: Option<String>,
    ) -> PartnerAttachResult {
        let Some(slug) = normalize_partner_slug(slug) else {
            return PartnerAttachResult {
                ok: false,
                staged: false,
                error: Some("invalid_slug".to_string()),
                partner: self.partner_view(),
            };
        };
        let choice = normalize_choice(choice.as_deref());
        let via = normalize_via(via.as_deref(), "manual_code");
        if !self.0.auth.logged_in() {
            self.save_pending_ref(PendingPartnerRef { slug, choice, via });
            return PartnerAttachResult {
                ok: true,
                staged: true,
                error: None,
                partner: self.partner_view(),
            };
        }
        let _guard = self.0.partner_flush.lock().await;
        let account = self.account();
        match self
            .0
            .client
            .partner_attach(&slug, choice.as_deref(), Some(&via))
            .await
        {
            Ok(view) => {
                self.clear_pending_ref();
                self.apply_partner_mutation(account, view.clone());
                PartnerAttachResult {
                    ok: true,
                    staged: false,
                    error: None,
                    partner: view,
                }
            }
            Err(error) => PartnerAttachResult {
                ok: false,
                staged: false,
                error: Some(client_error_code(&error)),
                partner: self.partner_view(),
            },
        }
    }

    pub async fn set_partner_choice(&self, choice: &str) -> Result<PartnerBonusView, RpcError> {
        let Some(choice) = normalize_choice(Some(choice)) else {
            return Err(RpcError::new(
                "invalid_choice",
                "choice must be days or discount",
            ));
        };
        if !self.0.auth.logged_in() {
            return Err(RpcError::new("auth_required", "sign in required"));
        }
        let account = self.account();
        match self.0.client.partner_set_choice(&choice).await {
            Ok(view) => {
                self.apply_partner_mutation(account, view.clone());
                Ok(view)
            }
            Err(error) => Err(RpcError::new(
                client_error_code(&error),
                "failed to update partner choice",
            )),
        }
    }

    fn apply_partner_refresh(
        &self,
        account: u64,
        seq: u64,
        result: Result<PartnerBonusView, ClientError>,
    ) {
        {
            let Some(mut st) = self.lock_for(account) else {
                return;
            };
            if st.partner_seq != seq {
                return;
            }
            match result {
                Ok(view) => st.partner = view,
                Err(ClientError::Shape | ClientError::Status { status: 404, .. }) => {
                    st.partner = PartnerBonusView::default();
                }
                Err(_) => return,
            }
        }
        self.publish_partner();
    }

    pub(crate) fn apply_partner_mutation(&self, account: u64, view: PartnerBonusView) {
        {
            let Some(mut st) = self.lock_for(account) else {
                return;
            };
            st.partner = view;
            st.partner_seq += 1;
        }
        self.publish_partner();
    }
}
