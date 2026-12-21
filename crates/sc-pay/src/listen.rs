use std::sync::Weak;

use sc_app::{Builder, Change, WINDOW_KEY, WindowState};
use sc_i18n::Lang;
use sc_settings::SLICE_KEY as SETTINGS_KEY;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;

use crate::state::{Inner, Pay};

const PLAYER_KEY: &str = "player.now";
const LIBRARY_EVENT: &str = "library.notice";
const SUPERLIKE_LIMIT: &str = "superlike_limit";

#[derive(Deserialize)]
struct PlayerSeen {
    track: Option<String>,
    playing: bool,
}

pub(crate) fn listen(app: &Builder, pay: &Pay) {
    if let Some(settings) = app.store().get(SETTINGS_KEY) {
        pay.language_changed(settings.value["language"].as_str().unwrap_or_default());
    }
    let focused = app
        .store()
        .get(WINDOW_KEY)
        .and_then(|slice| serde_json::from_value::<WindowState>((*slice.value).clone()).ok())
        .is_some_and(|state| state.focused);
    let weak = std::sync::Arc::downgrade(&pay.0);
    let changes = app.store().bus().subscribe();
    app.runtime().spawn(run(weak, changes, focused));
}

async fn run(
    weak: Weak<Inner>,
    mut changes: tokio::sync::broadcast::Receiver<Change>,
    mut focused: bool,
) {
    loop {
        let change = match changes.recv().await {
            Ok(change) => change,
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let pay = Pay(inner, None);
        match change {
            Change::Slice(slice) if &*slice.key == WINDOW_KEY => {
                let Ok(state) = serde_json::from_value::<WindowState>((*slice.value).clone())
                else {
                    continue;
                };
                if state.focused && !focused {
                    pay.on_focus();
                }
                focused = state.focused;
            }
            Change::Slice(slice) if &*slice.key == PLAYER_KEY => {
                if let Ok(seen) = serde_json::from_value::<PlayerSeen>((*slice.value).clone()) {
                    pay.player_changed(seen.track, seen.playing);
                }
            }
            Change::Slice(slice) if &*slice.key == SETTINGS_KEY => {
                pay.language_changed(slice.value["language"].as_str().unwrap_or_default());
            }
            Change::Event(event)
                if &*event.name == LIBRARY_EVENT
                    && event.payload["kind"].as_str() == Some(SUPERLIKE_LIMIT) =>
            {
                pay.raise_peak();
            }
            _ => {}
        }
    }
}

impl Pay {
    fn language_changed(&self, code: &str) {
        let lang = Lang::parse(code);
        {
            let mut live = self.0.live.lock().unwrap_or_else(|e| e.into_inner());
            if live.lang == lang {
                return;
            }
            live.lang = lang;
        }
        self.publish_discord();
    }

    fn player_changed(&self, track: Option<String>, playing: bool) {
        {
            let mut live = self.0.live.lock().unwrap_or_else(|e| e.into_inner());
            live.track = track.clone();
            live.playing = playing;
        }
        let now = self.0.clock.now_ms();
        let raise = self
            .lock()
            .moments
            .peaks
            .as_mut()
            .is_some_and(|peaks| peaks.observe(track.as_deref(), playing, now));
        if raise {
            self.raise_peak();
        }
    }

    fn raise_peak(&self) {
        {
            let mut st = self.lock();
            if st.moments.peaks.is_none() {
                return;
            }
            st.moments.peak = true;
        }
        self.publish_moment();
    }
}
