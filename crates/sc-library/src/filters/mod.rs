pub(crate) mod blocked;
mod keywords;

use std::collections::HashSet;
use std::sync::Arc;

use sc_model::Track;
use sc_player::TrackFilter;

use crate::filters::blocked::{BlockKind, BlockedArtist};
use crate::library::{Library, lock};

#[derive(Default)]
pub(crate) struct Matcher {
    users: HashSet<String>,
    artists: HashSet<String>,
    needles: Vec<String>,
}

impl Matcher {
    pub fn new(entries: &[BlockedArtist], keywords: &[String]) -> Self {
        let mut users = HashSet::new();
        let mut artists = HashSet::new();
        for entry in entries {
            match entry.kind {
                BlockKind::Artist => artists.insert(entry.id.clone()),
                BlockKind::User => users.insert(entry.id.clone()),
            };
            users.extend(entry.sc_user_ids.iter().cloned());
        }
        Self {
            users,
            artists,
            needles: keywords::needles(keywords),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.users.is_empty() && self.artists.is_empty() && self.needles.is_empty()
    }

    pub fn hides(&self, track: &Track) -> bool {
        self.blocked(track) || self.matches(track)
    }

    fn blocked(&self, track: &Track) -> bool {
        if self.users.is_empty() && self.artists.is_empty() {
            return false;
        }
        let uploader = bare_id(&track.user.urn).unwrap_or_else(|| track.user.id.to_string());
        if self.users.contains(&uploader) {
            return true;
        }
        let Some(enrichment) = &track.enrichment else {
            return false;
        };
        if let Some(primary) = &enrichment.primary_artist {
            let linked = primary.sc_user_id.as_deref().and_then(bare_id);
            if self.artists.contains(&primary.id)
                || linked.is_some_and(|id| self.users.contains(&id))
            {
                return true;
            }
        }
        enrichment
            .participants
            .iter()
            .flatten()
            .any(|participant| self.artists.contains(&participant.artist.id))
    }

    fn matches(&self, track: &Track) -> bool {
        if self.needles.is_empty() {
            return false;
        }
        let haystack = keywords::haystack(track);
        self.needles.iter().any(|needle| haystack.contains(needle))
    }
}

impl Library {
    pub fn hides(&self, track: &Track) -> bool {
        let matcher = lock(&self.0.matcher).clone();
        matcher.hides(track)
    }

    pub(crate) fn refilter(&self) {
        let entries = self.0.blocked.get();
        let keywords = self
            .0
            .settings
            .read(|settings| settings.blocked_keywords.clone());
        let matcher = Arc::new(Matcher::new(&entries, &keywords));
        *lock(&self.0.matcher) = matcher.clone();
        let hidden: Option<TrackFilter> = if matcher.is_empty() {
            None
        } else {
            Some(Arc::new(move |track: &Track| matcher.hides(track)))
        };
        self.0.player.set_hidden(hidden);
    }
}

fn bare_id(value: &str) -> Option<String> {
    let id = value.rsplit(':').next().filter(|id| !id.is_empty())?;
    id.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn track(value: serde_json::Value) -> Track {
        let mut base = json!({
            "id": 1,
            "urn": "soundcloud:tracks:1",
            "title": "Night Drive (Sped Up)",
            "duration": 1000,
            "user": { "id": 7, "urn": "soundcloud:users:7", "username": "uploader" }
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), value.as_object()) {
            base.extend(extra.clone());
        }
        serde_json::from_value(base).unwrap()
    }

    fn entry(kind: BlockKind, id: &str, users: &[&str]) -> BlockedArtist {
        BlockedArtist {
            kind,
            id: id.to_string(),
            name: id.to_string(),
            avatar_url: None,
            sc_user_ids: users.iter().map(|id| id.to_string()).collect(),
            created_at: None,
        }
    }

    #[test]
    fn a_blocked_uploader_or_linked_user_hides_the_track() {
        let plain = track(json!({}));
        assert!(Matcher::new(&[entry(BlockKind::User, "7", &[])], &[]).hides(&plain));
        assert!(Matcher::new(&[entry(BlockKind::Artist, "a1", &["7"])], &[]).hides(&plain));
        assert!(!Matcher::new(&[entry(BlockKind::User, "8", &[])], &[]).hides(&plain));
    }

    #[test]
    fn enrichment_artists_hide_the_track() {
        let enriched = track(json!({ "enrichment": {
            "primary_artist": { "id": "a1", "name": "Main", "sc_user_id": "soundcloud:users:9" },
            "participants": [{ "artist": { "id": "a2", "name": "Guest" }, "role": "featured" }]
        }}));
        assert!(Matcher::new(&[entry(BlockKind::Artist, "a1", &[])], &[]).hides(&enriched));
        assert!(Matcher::new(&[entry(BlockKind::Artist, "a2", &[])], &[]).hides(&enriched));
        assert!(Matcher::new(&[entry(BlockKind::User, "9", &[])], &[]).hides(&enriched));
        assert!(Matcher::new(&[], &["guest".into()]).hides(&enriched));
    }

    #[test]
    fn keywords_match_whole_words_only() {
        let plain = track(json!({ "genre": "Phonk" }));
        assert!(Matcher::new(&[], &["sped up".into()]).hides(&plain));
        assert!(Matcher::new(&[], &["PHONK".into()]).hides(&plain));
        assert!(Matcher::new(&[], &["drive (sped".into()]).hides(&plain));
        assert!(!Matcher::new(&[], &["phon".into()]).hides(&plain));
        assert!(Matcher::new(&[], &[]).is_empty());
    }
}
