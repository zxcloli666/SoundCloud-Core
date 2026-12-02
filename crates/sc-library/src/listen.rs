use std::collections::HashSet;
use std::sync::Weak;
use std::time::Duration;

use sc_api::{Api, ApiEvent, pacing};
use sc_app::{Change, Slice, Store as AppStore, WINDOW_KEY, WindowState};
use sc_auth::{Auth, AuthChange};
use sc_player::{NOW_KEY, QUEUE_KEY, TasteNote};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::keys::ListKey;
use crate::library::{Inner, Library, TastePrefs, lock};
use crate::query::Load;
use crate::reactions::order::Orders;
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
        window.clone(),
        store.bus().subscribe(),
    ));
    runtime.spawn(status::poll_loop(
        library.weak(),
        library.0.wake_sync.clone(),
        timing.sync_poll,
    ));
}

impl Library {
    pub(crate) fn me_changed(&self) {
        let user = self.0.auth.session().user;
        let urn = user.as_ref().map(|user| user.user.urn.clone());
        let before = std::mem::replace(&mut *lock(&self.0.me), urn.clone());
        if before.is_some() && before != urn {
            self.forget_account();
        }
        if let Some(user) = &user {
            self.0.entities.put_user(user);
        }
        let Some(owner) = urn.filter(|urn| before.as_ref() != Some(urn)) else {
            return;
        };
        let library = self.clone();
        self.0
            .runtime
            .spawn(async move { library.boot(&owner).await });
    }

    pub(crate) fn taste_changed(&self) {
        let prefs = self.0.settings.read(|settings| TastePrefs {
            languages: settings.soundwave_languages.clone(),
            genres: settings.soundwave_genres.clone(),
            hide_listened: settings.soundwave_hide_listened,
            hide_liked: settings.soundwave_hide_liked,
        });
        let before = lock(&self.0.taste_prefs).replace(prefs.clone());
        let Some(before) = before.filter(|before| *before != prefs) else {
            return;
        };
        let refetch = before.languages != prefs.languages
            || before.genres != prefs.genres
            || before.hide_listened != prefs.hide_listened;
        if refetch {
            let keys: Vec<ListKey> = self
                .queries()
                .map
                .keys()
                .filter(|key| key.tasteful())
                .cloned()
                .collect();
            for key in keys {
                self.reset(&key);
            }
        } else {
            self.republish_feeds();
        }
    }

    fn keywords_changed(&self) {
        let keywords = self
            .0
            .settings
            .read(|settings| settings.blocked_keywords.clone());
        let changed = {
            let mut known = lock(&self.0.keywords);
            let changed = *known != keywords;
            *known = keywords;
            changed
        };
        if changed {
            self.refilter();
            self.republish_feeds();
        }
    }

    async fn boot(&self, owner: &str) {
        self.0.wake_sync.notify_one();
        let generation = self.generation();
        tokio::join!(
            self.load_dislike_ids(),
            self.load_quota(true),
            self.load_blocked(owner)
        );
        let warm = generation == self.generation()
            && self.marks().quota.is_some_and(|quota| quota.used > 0);
        if warm {
            self.open(ListKey::Superlikes);
            self.close(&ListKey::Superlikes);
        }
    }

    fn forget_account(&self) {
        self.next_generation();
        self.clear_lists();
        let held: HashSet<String> = self.held().keys().cloned().collect();
        self.0.entities.sweep(&held);
        self.forget_reactions();
        self.forget_talk();
        self.forget_sync();
        self.drop_all_likes();
        self.forget_owned();
        *self.orders() = Orders::default();
        self.forget_edits();
        self.cancel_comment_deletes();
        self.clear_pending_release_toast();
        self.forget_waves();
        self.start_watched();
    }

    fn start_watched(&self) {
        let empty: Vec<ListKey> = self
            .queries()
            .map
            .values()
            .filter(|query| query.watchers > 0 && query.loaded_at.is_none() && query.run.is_none())
            .map(|query| query.key.clone())
            .collect();
        for key in empty {
            self.start(&key, Load::First);
        }
    }

    fn on_slice(&self, key: &str) {
        match key {
            QUEUE_KEY => {
                self.hold_player_tracks();
                self.wave_tick();
            }
            NOW_KEY => self.wave_tick(),
            sc_settings::SLICE_KEY => {
                self.keywords_changed();
                self.taste_changed();
                self.sorts_changed();
                self.release_watch_changed();
            }
            sc_auth::SLICE_KEY => {
                self.me_changed();
                self.release_watch_changed();
            }
            _ => {}
        }
    }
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
    window: Slice<WindowState>,
    mut changes: broadcast::Receiver<Change>,
) {
    let mut state = window.get();
    loop {
        let next = match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == WINDOW_KEY => {
                serde_json::from_value::<WindowState>(slice.value.as_ref().clone()).unwrap_or(state)
            }
            Ok(_) => continue,
            Err(RecvError::Lagged(_)) => window.get(),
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
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        match change {
            Ok(AuthChange::SignedIn) | Err(RecvError::Lagged(_)) if library.me().is_some() => {
                library.start_watched()
            }
            Ok(AuthChange::SignedIn | AuthChange::SignedOut) | Err(RecvError::Lagged(_)) => {
                library.forget_account()
            }
            Ok(AuthChange::Premium(_)) => {
                library.release_watch_changed();
                library.load_quota(true).await
            }
            Ok(AuthChange::Recovered) => library.invalidate(|_| true),
            Err(RecvError::Closed) => return,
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
