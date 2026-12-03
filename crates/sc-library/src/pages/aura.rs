#[path = "aura_palette.rs"]
mod palette;

pub use palette::{AuraPalette, aura_presets, resolve_aura};

use sc_api::Call;
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::keys::ListKey;
use crate::library::Library;
use crate::pages::PageData;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct Aura {
    #[serde(default)]
    pub aura_id: Option<String>,
    #[serde(default)]
    pub custom_hex: Option<String>,
}

const CUSTOM: &str = "custom";

impl Library {
    pub async fn set_aura(
        &self,
        aura_id: &str,
        custom_hex: Option<String>,
    ) -> Result<bool, RpcError> {
        let Some(me) = self.me() else {
            return Err(RpcError::new("signed_out", "sign in to change the aura"));
        };
        let key = ListKey::UserAura { urn: me };
        let aura = Aura {
            aura_id: Some(aura_id.to_string()),
            custom_hex: custom_hex.filter(|_| aura_id == CUSTOM),
        };
        let shown = self.aura_of(&key);
        let seq = {
            let mut edits = self.edits();
            let seq = edits.next();
            let before = edits.aura.take().map_or(shown, |(_, before)| before);
            edits.aura = Some((seq, before));
            seq
        };
        self.put_aura(&key, Some(aura.clone()));
        tokio::time::sleep(self.0.timing.aura_debounce).await;
        if self
            .edits()
            .aura
            .as_ref()
            .is_none_or(|(known, _)| *known != seq)
        {
            return Ok(false);
        }
        let body = json!({ "aura_id": aura.aura_id, "custom_hex": aura.custom_hex });
        let result = self
            .0
            .api
            .call::<Option<Aura>>(Call::put("/me/aura").json(&body))
            .await;
        let before = {
            let mut edits = self.edits();
            match edits.aura.take() {
                Some((known, before)) if known == seq => Some(before),
                other => {
                    edits.aura = other;
                    None
                }
            }
        };
        match result {
            Ok(saved) => {
                if before.is_some() {
                    self.put_aura(&key, Some(saved.unwrap_or(aura)));
                }
                Ok(true)
            }
            Err(error) => {
                if let Some(before) = before {
                    self.put_aura(&key, before);
                }
                Err(RpcError::new("failed", error.to_string()))
            }
        }
    }

    fn aura_of(&self, key: &ListKey) -> Option<Aura> {
        match self
            .queries()
            .map
            .get(key)
            .and_then(|query| query.page.clone())
        {
            Some(PageData::Aura { aura }) => Some(aura),
            _ => None,
        }
    }

    fn put_aura(&self, key: &ListKey, aura: Option<Aura>) {
        self.patch_list(key, |query| {
            query.page = aura.map(|aura| PageData::Aura { aura });
            true
        });
    }
}
