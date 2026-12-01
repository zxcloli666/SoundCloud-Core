use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::aura::{DEFAULT_CUSTOM_HEX, PayAura, resolve_aura};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayLoadState {
    #[default]
    Loading,
    Ready,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayProfileView {
    pub state: PayLoadState,
    pub own: bool,
    pub has_star: bool,
    pub tier: u8,
    pub aura: PayAura,
    pub custom_hex: String,
    pub editable: bool,
    pub saving: bool,
    pub save_failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayArtistView {
    pub state: PayLoadState,
    pub has_star: bool,
    pub aura: PayAura,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AuraPayload {
    pub aura_id: Option<String>,
    pub custom_hex: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UserStarPayload {
    pub premium: bool,
    #[serde(default, rename = "starSince")]
    pub star_since: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ArtistStarPayload {
    pub premium: bool,
    #[serde(default)]
    pub aura_id: Option<String>,
    #[serde(default)]
    pub custom_hex: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ProfileRaw {
    pub state: PayLoadState,
    pub premium: bool,
    pub since: Option<i64>,
    pub aura: AuraPayload,
    pub loaded_at: u64,
    pub inflight: bool,
    pub fetched_premium: bool,
    pub saving: bool,
    pub save_failed: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ArtistRaw {
    pub state: PayLoadState,
    pub premium: bool,
    pub aura: AuraPayload,
    pub loaded_at: u64,
}

impl ProfileRaw {
    pub fn view(
        &self,
        own: bool,
        own_star: bool,
        own_tier: u8,
        now_secs: i64,
        viewer: &PayAura,
    ) -> PayProfileView {
        let has_star = if own { own_star } else { self.premium };
        let tier = if own {
            own_tier
        } else {
            crate::tenure::tier_of_since(self.since, now_secs)
        };
        let aura = if has_star {
            resolve_aura(
                self.aura.aura_id.as_deref(),
                self.aura.custom_hex.as_deref(),
            )
        } else {
            viewer.clone()
        };
        PayProfileView {
            state: self.state,
            own,
            has_star,
            tier: if has_star { tier } else { 0 },
            aura,
            custom_hex: self
                .aura
                .custom_hex
                .clone()
                .unwrap_or_else(|| DEFAULT_CUSTOM_HEX.to_string()),
            editable: own && has_star,
            saving: self.saving,
            save_failed: self.save_failed,
        }
    }
}

impl ArtistRaw {
    pub fn view(&self, viewer: &PayAura) -> PayArtistView {
        let aura = if self.premium {
            resolve_aura(
                self.aura.aura_id.as_deref(),
                self.aura.custom_hex.as_deref(),
            )
        } else {
            viewer.clone()
        };
        PayArtistView {
            state: self.state,
            has_star: self.premium,
            aura,
        }
    }
}
