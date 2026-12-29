use std::sync::Weak;

use sc_app::Change;
use sc_auth::AuthChange;
use sc_player::{NOW_KEY, SLEEP_KEY};
use sc_settings::Settings;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::broadcast::{Receiver, error::RecvError};

use crate::sound::{Inner, Sound};
use crate::speed::Live;

#[derive(Deserialize)]
struct Asleep {
    kind: Option<String>,
}

pub(crate) async fn watch(
    weak: Weak<Inner>,
    mut bus: Receiver<Change>,
    mut auth: Receiver<AuthChange>,
) {
    loop {
        tokio::select! {
            change = bus.recv() => match change {
                Ok(Change::Slice(slice)) => {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    Sound(inner).on_slice(&slice.key, &slice.value);
                }
                Ok(Change::Event(_)) => {}
                Err(RecvError::Lagged(_)) => {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    Sound(inner).resync();
                }
                Err(RecvError::Closed) => return,
            },
            change = auth.recv() => match change {
                Ok(AuthChange::Premium(premium)) => {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    Sound(inner).on_premium(premium);
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let sound = Sound(inner);
                    sound.on_premium(sound.0.auth.premium());
                }
                Err(RecvError::Closed) => return,
            },
        }
    }
}

impl Sound {
    pub(crate) fn start(&self) {
        let live = Live::of(&self.0.player.now());
        let settings = self.0.settings.get();
        let premium = self.0.auth.premium();
        let sleep = self.0.player.sleep().kind.is_some();
        self.change(|state| {
            state.settings = settings;
            state.premium = premium;
            state.sleep = sleep;
            state.live = live;
            self.sync_track(state);
        });
    }

    fn resync(&self) {
        let settings = self.0.settings.get();
        let sleep = self.0.player.sleep().kind.is_some();
        self.change(|state| {
            state.settings = settings;
            state.sleep = sleep;
        });
        self.on_live(Live::of(&self.0.player.now()));
    }

    fn on_slice(&self, key: &str, value: &Value) {
        if key == sc_settings::SLICE_KEY {
            if let Ok(settings) = Settings::deserialize(value) {
                self.change(|state| state.settings = settings);
            }
        } else if key == NOW_KEY
            && let Ok(live) = Live::deserialize(value)
        {
            self.on_live(live);
        } else if key == SLEEP_KEY
            && let Ok(asleep) = Asleep::deserialize(value)
        {
            self.set_sleep(asleep.kind.is_some());
        }
    }

    fn on_premium(&self, premium: bool) {
        self.change(|state| state.premium = premium);
    }
}
