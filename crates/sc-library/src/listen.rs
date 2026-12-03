mod react;

use std::sync::Weak;
use std::time::Duration;

use sc_api::{Api, ApiEvent, pacing};
use sc_app::{Change, Slice, Store as AppStore, WINDOW_KEY, WindowState};
use sc_auth::{Auth, AuthChange};
use sc_player::{QUEUE_KEY, TasteNote};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::library::{Inner, Library};
use crate::status;

pub(crate) fn start(
    library: &Library,
    store: &AppStore,
    window: &Slice<WindowState>,
    api: &Api,
    auth: &Auth,
) {
    let runtime = &library.0.runtime;
    let timing = &library.0.timing;
    runtime.spawn(bus_loop(library.weak(), store.bus().subscribe()));
    runtime.spawn(auth_loop(library.weak(), auth.subscribe()));
    runtime.spawn(api_loop(library.weak(), api.subscribe()));
    runtime.spawn(sweep_loop(library.weak(), timing.sweep));
    runtime.spawn(taste_loop(library.weak(), library.0.player.taste_notes()));
    runtime.spawn(window_loop(
        library.weak(),
        window.get(),
        store.bus().subscribe(),
    ));
    runtime.spawn(status::poll_loop(
        library.weak(),
        library.0.wake_sync.clone(),
        timing.sync_poll,
    ));
}

async fn bus_loop(weak: Weak<Inner>, mut bus: broadcast::Receiver<Change>) {
    loop {
        let change = bus.recv().await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        match change {
            Ok(Change::Slice(slice)) => library.on_slice(&slice.key),
            Ok(Change::Event(_)) => {}
            Err(RecvError::Lagged(_)) => {
                for key in [QUEUE_KEY, sc_settings::SLICE_KEY, sc_auth::SLICE_KEY] {
                    library.on_slice(key);
                }
            }
            Err(RecvError::Closed) => return,
        }
    }
}

async fn window_loop(
    weak: Weak<Inner>,
    mut state: WindowState,
    mut changes: broadcast::Receiver<Change>,
) {
    loop {
        let next = match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == WINDOW_KEY => {
                serde_json::from_value::<WindowState>(slice.value.as_ref().clone()).unwrap_or(state)
            }
            Ok(_) => continue,
            Err(RecvError::Lagged(_)) => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                inner.window.get()
            }
            Err(RecvError::Closed) => return,
        };
        let came_back = next.visible && !state.visible;
        let focused = next.focused && !state.focused;
        state = next;
        if !came_back && !focused {
            continue;
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        if came_back {
            library.recover();
        }
        if focused {
            library.on_window_focused();
        }
    }
}

async fn auth_loop(weak: Weak<Inner>, mut changes: broadcast::Receiver<AuthChange>) {
    loop {
        let change = changes.recv().await;
        let load_quota = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let library = Library(inner);
            match change {
                Ok(AuthChange::SignedIn) | Err(RecvError::Lagged(_)) if library.me().is_some() => {
                    library.start_watched();
                    false
                }
                Ok(AuthChange::SignedIn | AuthChange::SignedOut) | Err(RecvError::Lagged(_)) => {
                    library.forget_account();
                    false
                }
                Ok(AuthChange::Premium(_)) => {
                    library.release_watch_changed();
                    true
                }
                Ok(AuthChange::Recovered) => {
                    library.invalidate(|_| true);
                    false
                }
                Err(RecvError::Closed) => return,
            }
        };
        if load_quota {
            Library::load_quota_weak(weak.clone(), true).await;
        }
    }
}

async fn api_loop(weak: Weak<Inner>, mut events: broadcast::Receiver<ApiEvent>) {
    loop {
        match events.recv().await {
            Ok(ApiEvent::MainBack) => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let library = Library(inner);
                let wait = pacing::recovery_delay(library.watched().len(), fastrand::f64());
                library.later(wait, |library| library.invalidate(|_| true));
            }
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

async fn taste_loop(weak: Weak<Inner>, mut notes: broadcast::Receiver<TasteNote>) {
    loop {
        let note = notes.recv().await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        match note {
            Ok(note) => Library(inner).note_outcome(&note),
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

async fn sweep_loop(weak: Weak<Inner>, every: Duration) {
    loop {
        tokio::time::sleep(every).await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        Library(inner).sweep();
    }
}
