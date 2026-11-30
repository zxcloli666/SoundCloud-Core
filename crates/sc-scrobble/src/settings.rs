use std::sync::{Arc, Weak};

use sc_app::{Builder, Change};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;

use crate::scrobbler::{Inner, Scrobbler};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Flags {
    scrobble_enabled: bool,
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
    let store = app.store().clone();
    let mut changes = store.bus().subscribe();
    let keys = [sc_settings::SLICE_KEY.to_owned()];
    if let Some(slice) = store.snapshot(&keys).slices.first() {
        apply(scrobbler, &slice.value);
    }
    let weak: Weak<Inner> = Arc::downgrade(&scrobbler.0);
    app.runtime().spawn(async move {
        loop {
            let value = match changes.recv().await {
                Ok(Change::Slice(slice)) if &*slice.key == sc_settings::SLICE_KEY => {
                    Some((*slice.value).clone())
                }
                Ok(_) => None,
                Err(RecvError::Lagged(_)) => store
                    .snapshot(&keys)
                    .slices
                    .first()
                    .map(|slice| (*slice.value).clone()),
                Err(RecvError::Closed) => return,
            };
            let Some(value) = value else { continue };
            let Some(inner) = weak.upgrade() else { return };
            apply(&Scrobbler(inner), &value);
        }
    });
}
