use std::collections::HashSet;
use std::sync::Weak;

use sc_player::{NOW_KEY, QUEUE_KEY};

use crate::keys::ListKey;
use crate::library::{Inner, Library, TastePrefs, lock};
use crate::query::Load;
use crate::reactions::order::Orders;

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
        let weak = self.weak();
        self.0
            .runtime
            .spawn(async move { Library::boot_weak(weak, owner).await });
    }

    pub(crate) fn taste_changed(&self) {
        let prefs = self.0.settings.read(|settings| TastePrefs {
            languages: settings.soundwave_languages.clone(),
            genres: settings.soundwave_genres.clone(),
            hide_listened: settings.soundwave_hide_listened,
            hide_liked: settings.soundwave_hide_liked,
            no_remixes: settings.soundwave_no_remixes,
            discovery: (settings.soundwave_discovery * 100.0).round() as i32,
            popularity: (settings.soundwave_popularity * 100.0).round() as i32,
            versions: settings.soundwave_versions.clone(),
            anchor: settings.soundwave_anchor.clone(),
            seed_tracks: settings
                .soundwave_seed_tracks
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            seed_artists: settings
                .soundwave_seed_artists
                .iter()
                .map(|item| item.id.clone())
                .collect(),
        });
        let before = lock(&self.0.taste_prefs).replace(prefs.clone());
        let Some(before) = before.filter(|before| *before != prefs) else {
            return;
        };
        let refetch = before.languages != prefs.languages
            || before.genres != prefs.genres
            || before.hide_listened != prefs.hide_listened
            || before.hide_liked != prefs.hide_liked
            || before.no_remixes != prefs.no_remixes
            || before.discovery != prefs.discovery
            || before.popularity != prefs.popularity
            || before.versions != prefs.versions
            || before.anchor != prefs.anchor
            || before.seed_tracks != prefs.seed_tracks
            || before.seed_artists != prefs.seed_artists;
        if refetch {
            self.invalidate_wave();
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
            self.invalidate_wave();
            self.republish_feeds();
        }
    }

    async fn boot_weak(weak: Weak<Inner>, owner: String) {
        let generation = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let library = Library(inner);
            library.0.wake_sync.notify_one();
            library.generation()
        };
        tokio::join!(
            Library::load_dislike_ids_weak(weak.clone()),
            Library::load_quota_weak(weak.clone(), true),
            Library::load_blocked_weak(weak.clone(), owner)
        );
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        let warm = generation == library.generation()
            && library.marks().quota.is_some_and(|quota| quota.used > 0);
        if warm {
            library.open(ListKey::Superlikes);
            library.close(&ListKey::Superlikes);
        }
        library
            .0
            .boot_done
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    pub(super) fn forget_account(&self) {
        self.next_generation();
        self.clear_lists();
        let held: HashSet<String> = self.held().keys().cloned().collect();
        self.0.entities.sweep(&held);
        self.forget_reactions();
        self.forget_talk();
        self.forget_sync();
        self.forget_action_history();
        self.drop_all_likes();
        self.forget_owned();
        *self.orders() = Orders::default();
        self.forget_edits();
        self.cancel_comment_deletes();
        self.clear_pending_release_toast();
        self.forget_waves();
        self.start_watched();
    }

    pub(super) fn start_watched(&self) {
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

    pub(super) fn on_slice(&self, key: &str) {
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
