use std::sync::{Arc, PoisonError, Weak};

use sc_rpc::RpcError;

use crate::partner::types::{
    PendingPartnerRef, PendingPartnerStore, is_terminal_attach_error, normalize_choice,
    normalize_partner_slug,
};
use crate::state::{Inner, Pay};

impl Pay {
    pub fn pending_ref(&self) -> Option<PendingPartnerRef> {
        self.0
            .pending_ref
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn handle_ref_link(&self, slug: String, choice: Option<String>) {
        let Some(slug) = normalize_partner_slug(&slug) else {
            return;
        };
        let pending = PendingPartnerRef {
            slug,
            choice: normalize_choice(choice.as_deref()),
            via: "deeplink".to_string(),
        };
        self.save_pending_ref(pending);
        if self.0.auth.logged_in() {
            let weak = Arc::downgrade(&self.0);
            self.0.runtime.spawn(async move {
                Pay::flush_pending_partner_weak(weak).await;
            });
        }
    }

    pub fn stage_pending_ref(&self, slug: String, choice: Option<String>) -> Result<(), RpcError> {
        if normalize_partner_slug(&slug).is_none() {
            return Err(RpcError::new("invalid_slug", "invalid partner slug"));
        }
        self.handle_ref_link(slug, choice);
        Ok(())
    }

    pub(crate) async fn sync_partner_weak(weak: Weak<Inner>) {
        let has_pending = weak
            .upgrade()
            .is_some_and(|inner| Pay(inner, None).pending_ref().is_some());
        if has_pending {
            Pay::flush_pending_partner_weak(weak).await;
        } else {
            Pay::refresh_partner_weak(weak).await;
        }
    }

    pub(crate) async fn flush_pending_partner_weak(weak: Weak<Inner>) {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let pay = Pay(inner, None);
        let _guard = pay.0.partner_flush.lock().await;
        if !pay.0.auth.logged_in() {
            return;
        }
        let Some(pending) = pay.pending_ref() else {
            return;
        };
        let account = pay.account();
        let result = pay
            .0
            .client
            .partner_attach(&pending.slug, pending.choice.as_deref(), Some(&pending.via))
            .await;
        match result {
            Ok(view) => {
                pay.clear_pending_ref_if(&pending);
                pay.apply_partner_mutation(account, view);
            }
            Err(error) if is_terminal_attach_error(&error) => {
                pay.clear_pending_ref_if(&pending);
                drop(_guard);
                drop(pay);
                Pay::refresh_partner_weak(weak).await;
            }
            Err(error) => {
                tracing::warn!(?error, "[Pay] pending partner ref kept for retry");
            }
        }
    }

    pub(crate) fn save_pending_ref(&self, pending: PendingPartnerRef) {
        {
            let mut slot = self
                .0
                .pending_ref
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *slot = Some(pending.clone());
        }
        self.0.pending_ref_doc.set(PendingPartnerStore {
            pending: Some(pending),
        });
    }

    pub(crate) fn clear_pending_ref_if(&self, expected: &PendingPartnerRef) {
        let cleared = {
            let mut slot = self
                .0
                .pending_ref
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if slot.as_ref() == Some(expected) {
                *slot = None;
                true
            } else {
                false
            }
        };
        if cleared {
            self.0
                .pending_ref_doc
                .set(PendingPartnerStore { pending: None });
        }
    }

    pub(crate) fn clear_pending_ref(&self) {
        {
            let mut slot = self
                .0
                .pending_ref
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *slot = None;
        }
        self.0
            .pending_ref_doc
            .set(PendingPartnerStore { pending: None });
    }
}
