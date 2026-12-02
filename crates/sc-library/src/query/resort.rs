use std::collections::BTreeSet;

use sc_settings::TrackSort;

use crate::keys::ListKey;
use crate::library::{Library, SortPrefs, lock};

impl Library {
    pub(crate) fn sorts_changed(&self) {
        let next = self.0.settings.read(|settings| SortPrefs {
            likes: settings.likes_sort,
            playlists: settings.playlist_sorts.clone(),
        });
        let before = {
            let mut known = lock(&self.0.sort_prefs);
            if *known == next {
                return;
            }
            std::mem::replace(&mut *known, next.clone())
        };
        if before.likes != next.likes {
            self.publish(&ListKey::Likes);
            self.load_more_if_sorted(&ListKey::Likes);
        }
        let urns: BTreeSet<String> = before
            .playlists
            .keys()
            .chain(next.playlists.keys())
            .cloned()
            .collect();
        for urn in urns {
            let was = before
                .playlists
                .get(&urn)
                .copied()
                .unwrap_or(TrackSort::Default);
            let now = next
                .playlists
                .get(&urn)
                .copied()
                .unwrap_or(TrackSort::Default);
            if was != now {
                let key = ListKey::PlaylistTracks { urn };
                self.publish(&key);
                self.load_more_if_sorted(&key);
            }
        }
    }
}
