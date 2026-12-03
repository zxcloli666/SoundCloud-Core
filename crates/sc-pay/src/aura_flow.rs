use std::sync::Arc;

use sc_api::Call;
use sc_rpc::RpcError;
use serde_json::json;

use crate::aura::{PayAuraId, aura_from_hex, aura_id_str, default_aura, normalize_hex};
use crate::profile::{AuraPayload, PayLoadState};
use crate::publish::set_if_changed;
use crate::state::Pay;

const SAVE_DEBOUNCE_MS: u64 = 500;

impl Pay {
    pub fn set_viewer_accent(&self, hex: &str) {
        let aura = aura_from_hex(hex).unwrap_or_else(default_aura);
        {
            let mut live = self.0.live.lock().unwrap_or_else(|e| e.into_inner());
            live.viewer = aura.clone();
        }
        set_if_changed(&self.0.slices.viewer_aura, aura);
        self.publish_profiles();
    }

    pub fn aura_pick(&self, id: PayAuraId) -> Result<(), RpcError> {
        if id == PayAuraId::Custom {
            return Err(RpcError::new("bad_aura", "custom needs a color"));
        }
        self.queue_aura(aura_id_str(id).to_string(), None)
    }

    pub fn aura_pick_custom(&self, hex: &str) -> Result<(), RpcError> {
        let hex =
            normalize_hex(hex).ok_or_else(|| RpcError::new("bad_hex", "color is not #rrggbb"))?;
        self.queue_aura("custom".to_string(), Some(hex))
    }

    fn queue_aura(&self, aura_id: String, hex: Option<String>) -> Result<(), RpcError> {
        let Some(own) = self.own_urn().filter(|_| self.0.auth.premium()) else {
            return Err(RpcError::new(
                "star_required",
                "STAR is needed to pick an aura",
            ));
        };
        let (gen_, account) = {
            let mut st = self.lock();
            st.aura_save_gen += 1;
            let raw = st.profiles.entry(own.clone()).or_default();
            if raw.state == PayLoadState::Loading {
                raw.state = PayLoadState::Ready;
            }
            raw.aura.aura_id = Some(aura_id);
            if hex.is_some() {
                raw.aura.custom_hex = hex;
            }
            raw.save_failed = false;
            raw.saving = true;
            (st.aura_save_gen, st.tasks.account_gen)
        };
        self.publish_profiles();
        let weak = Arc::downgrade(&self.0);
        let clock = self.0.clock.clone();
        self.0.runtime.spawn(async move {
            clock.sleep(SAVE_DEBOUNCE_MS).await;
            if let Some(inner) = weak.upgrade() {
                Pay(inner, None).send_aura(own, gen_, account).await;
            }
        });
        Ok(())
    }

    async fn send_aura(&self, own: String, gen_: u64, account: u64) {
        let _turn = self.0.aura_put.lock().await;
        let body = {
            let Some(st) = self.lock_for(account) else {
                return;
            };
            if st.aura_save_gen != gen_ {
                return;
            }
            let Some(raw) = st.profiles.get(&own).filter(|raw| raw.saving) else {
                return;
            };
            let id = raw.aura.aura_id.clone().unwrap_or_default();
            let hex = (id == "custom")
                .then(|| raw.aura.custom_hex.clone())
                .flatten();
            json!({ "aura_id": id, "custom_hex": hex })
        };
        let result = self
            .0
            .api
            .call::<AuraPayload>(Call::put("/me/aura").json(&body))
            .await;
        {
            let Some(mut st) = self.lock_for(account) else {
                return;
            };
            if st.aura_save_gen != gen_ {
                return;
            }
            let Some(raw) = st.profiles.get_mut(&own) else {
                return;
            };
            raw.saving = false;
            match result {
                Ok(saved) => {
                    let kept = raw.aura.custom_hex.take();
                    raw.aura = saved;
                    if raw.aura.custom_hex.is_none() {
                        raw.aura.custom_hex = kept;
                    }
                }
                Err(error) => {
                    tracing::warn!(?error, "[Pay] aura was not saved");
                    raw.save_failed = true;
                    raw.state = PayLoadState::Loading;
                }
            }
        }
        self.publish_profiles();
        let failed = self
            .lock()
            .profiles
            .get(&own)
            .is_some_and(|raw| raw.save_failed);
        drop(_turn);
        if failed {
            self.profile_load(&own).await;
        }
    }

    pub(crate) fn flush_aura_on_drop(&self) {
        let body = {
            let mut st = self.lock();
            let Some(own) = self.own_urn() else {
                return;
            };
            let Some(raw) = st.profiles.get_mut(&own).filter(|raw| raw.saving) else {
                return;
            };
            raw.saving = false;
            let id = raw.aura.aura_id.clone().unwrap_or_default();
            let hex = (id == "custom")
                .then(|| raw.aura.custom_hex.clone())
                .flatten();
            json!({ "aura_id": id, "custom_hex": hex })
        };
        let api = self.0.api.clone();
        self.0.runtime.spawn(async move {
            let _ = api
                .call::<AuraPayload>(Call::put("/me/aura").json(&body))
                .await;
        });
    }
}
