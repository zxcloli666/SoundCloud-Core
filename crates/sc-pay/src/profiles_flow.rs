use std::collections::HashMap;

use sc_api::Call;

use crate::aura::PayAura;
use crate::profile::{
    ArtistRaw, ArtistStarPayload, AuraPayload, PayLoadState, ProfileRaw, UserStarPayload,
};
use crate::state::Pay;

const STALE_MS: u64 = 5 * 60_000;
const KEEP: usize = 64;

fn segment(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

fn evict<T>(map: &mut HashMap<String, T>, at: impl Fn(&T) -> u64, remove: impl Fn(&str)) {
    while map.len() > KEEP {
        let Some(oldest) = map
            .iter()
            .min_by_key(|(_, raw)| at(raw))
            .map(|(id, _)| id.clone())
        else {
            return;
        };
        map.remove(&oldest);
        remove(&oldest);
    }
}

impl Pay {
    pub(crate) fn own_urn(&self) -> Option<String> {
        self.0.auth.session().user.map(|user| user.user.urn)
    }

    pub(crate) fn viewer(&self) -> PayAura {
        self.0
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .viewer
            .clone()
    }

    pub(crate) fn publish_profiles(&self) {
        let (own, viewer) = (self.own_urn(), self.viewer());
        let own_star = self.0.auth.premium();
        let now = self.0.clock.now_secs();
        let st = self.lock();
        let tier = st.subscription.tenure.as_ref().map_or(0, |t| t.tier);
        for (urn, raw) in &st.profiles {
            let is_own = own.as_deref() == Some(urn.as_str());
            let view = raw.view(is_own, own_star, tier, now, &viewer);
            if self.0.slices.profiles.read(urn, |v| *v != view) != Some(false) {
                self.0.slices.profiles.set(urn, view);
            }
        }
        for (id, raw) in &st.artists {
            let view = raw.view(&viewer);
            if self.0.slices.artists.read(id, |v| *v != view) != Some(false) {
                self.0.slices.artists.set(id, view);
            }
        }
    }

    pub(crate) fn reload_own_profile(&self) {
        let Some(own) = self.own_urn() else {
            return;
        };
        if !self.lock().profiles.contains_key(&own) {
            return;
        }
        let pay = self.detached();
        self.0
            .runtime
            .spawn(async move { pay.profile_load(&own).await });
    }

    pub async fn profile_load(&self, urn: &str) {
        if !self.0.auth.logged_in() {
            return;
        }
        let now = self.0.clock.now_ms();
        let account = self.account();
        let own = self.own_urn().as_deref() == Some(urn);
        let premium = self.0.auth.premium();
        {
            let mut st = self.lock();
            let raw = st.profiles.entry(urn.to_string()).or_default();
            let fresh = raw.state == PayLoadState::Ready
                && now.saturating_sub(raw.loaded_at) < STALE_MS
                && !(own && raw.fetched_premium != premium);
            if fresh || raw.inflight {
                return;
            }
            raw.inflight = true;
            raw.fetched_premium = premium;
            raw.loaded_at = now;
            evict(
                &mut st.profiles,
                |raw| raw.loaded_at,
                |id| {
                    self.0.slices.profiles.remove(id);
                },
            );
        }
        self.publish_profiles();
        let base = segment(urn);
        let mut raw = ProfileRaw {
            state: PayLoadState::Ready,
            loaded_at: now,
            fetched_premium: premium,
            ..ProfileRaw::default()
        };
        let mut star = premium;
        if !own {
            match self
                .0
                .api
                .call::<UserStarPayload>(Call::get(format!("/users/{base}/subscription")))
                .await
            {
                Ok(payload) => {
                    raw.premium = payload.premium;
                    raw.since = payload.star_since;
                    star = payload.premium;
                }
                Err(error) => {
                    tracing::warn!(?error, "[Pay] profile star state failed");
                    raw.state = PayLoadState::Failed;
                    star = false;
                }
            }
        }
        if star {
            match self
                .0
                .api
                .call::<AuraPayload>(Call::get(format!("/users/{base}/aura")))
                .await
            {
                Ok(aura) => raw.aura = aura,
                Err(error) => {
                    tracing::warn!(?error, "[Pay] profile aura failed");
                    raw.state = PayLoadState::Failed;
                }
            }
        }
        {
            let Some(mut st) = self.lock_for(account) else {
                return;
            };
            if let Some(old) = st.profiles.get(urn) {
                raw.save_failed = old.save_failed;
                if old.saving {
                    raw.aura = old.aura.clone();
                    raw.saving = true;
                }
            }
            st.profiles.insert(urn.to_string(), raw);
        }
        self.publish_profiles();
        if own && self.0.auth.premium() != premium {
            self.reload_own_profile();
        }
    }

    pub async fn artist_load(&self, id: &str) {
        if !self.0.auth.logged_in() {
            return;
        }
        let now = self.0.clock.now_ms();
        let account = self.account();
        {
            let mut st = self.lock();
            let raw = st.artists.entry(id.to_string()).or_default();
            if raw.state == PayLoadState::Ready && now.saturating_sub(raw.loaded_at) < STALE_MS {
                return;
            }
            raw.loaded_at = now;
            evict(
                &mut st.artists,
                |raw| raw.loaded_at,
                |id| {
                    self.0.slices.artists.remove(id);
                },
            );
        }
        self.publish_profiles();
        let result = self
            .0
            .api
            .call::<ArtistStarPayload>(Call::get(format!("/artists/{}/star", segment(id))))
            .await;
        let raw = match result {
            Ok(star) => ArtistRaw {
                state: PayLoadState::Ready,
                premium: star.premium,
                aura: AuraPayload {
                    aura_id: star.aura_id,
                    custom_hex: star.custom_hex,
                },
                loaded_at: now,
            },
            Err(error) => {
                tracing::warn!(?error, "[Pay] artist star state failed");
                ArtistRaw {
                    state: PayLoadState::Failed,
                    loaded_at: now,
                    ..ArtistRaw::default()
                }
            }
        };
        let Some(mut st) = self.lock_for(account) else {
            return;
        };
        st.artists.insert(id.to_string(), raw);
        drop(st);
        self.publish_profiles();
    }
}
