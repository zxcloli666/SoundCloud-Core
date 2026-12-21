use std::sync::{Arc, PoisonError, Weak};

use sc_app::{Builder, Change};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;

use crate::scrobbler::{Inner, Scrobbler};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", default)]
struct Flags {
    #[serde(alias = "scrobbleEnabled")]
    scrobble_enabled: bool,
    #[serde(alias = "scrobbleNowPlaying")]
    scrobble_now_playing: bool,
}

impl Default for Flags {
    fn default() -> Self {
        Self {
            scrobble_enabled: true,
            scrobble_now_playing: true,
        }
    }
}

fn apply(scrobbler: &Scrobbler, value: &Value) {
    let flags: Flags = serde_json::from_value(value.clone()).unwrap_or_default();
    scrobbler.set_enabled(flags.scrobble_enabled);
    scrobbler.set_now_playing(flags.scrobble_now_playing);
}

pub(crate) fn follow(app: &Builder, scrobbler: &Scrobbler) {
    let mut changes = app.store().bus().subscribe();
    let keys = [sc_settings::SLICE_KEY.to_owned()];
    if let Some(slice) = app.store().snapshot(&keys).slices.first() {
        apply(scrobbler, &slice.value);
    }
    let weak: Weak<Inner> = Arc::downgrade(&scrobbler.0);
    let handle = app
        .runtime()
        .spawn(async move {
            loop {
                let change = match changes.recv().await {
                    Ok(Change::Slice(slice)) if &*slice.key == sc_settings::SLICE_KEY => {
                        Some(Some((*slice.value).clone()))
                    }
                    Ok(_) => None,
                    Err(RecvError::Lagged(_)) => Some(None),
                    Err(RecvError::Closed) => return,
                };
                let Some(maybe_value) = change else { continue };
                let Some(inner) = weak.upgrade() else { return };
                let value = match maybe_value {
                    Some(value) => Some(value),
                    None => inner
                        .app_store
                        .snapshot(&keys)
                        .slices
                        .first()
                        .map(|slice| (*slice.value).clone()),
                };
                if let Some(value) = value {
                    apply(&Scrobbler(inner), &value);
                }
            }
        })
        .abort_handle();
    scrobbler
        .0
        .tasks
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(handle);
}
