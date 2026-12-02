use std::sync::Arc;

use sc_api::Call;
use sc_model::Track;
use serde_json::{Map, Value};
use url::Url;

use super::Deck;
use super::notice::PlayerDeck;
use super::run::Msg;
use crate::autopilot::{is_local, segment};

const PREVIEW_MS: u64 = 30_000;
const KEPT: [&str; 3] = ["id", "urn", "duration"];

impl Deck {
    pub(crate) fn refresh(&self, track: &Track) {
        if is_local(&track.urn) {
            return;
        }
        let api = self.kit.player.0.api.clone();
        let cache = self.kit.cache.downgrade();
        let tx = self.kit.tx.clone();
        let mut track = track.clone();
        tokio::spawn(async move {
            let mut patches = Vec::new();
            let call = Call::get(format!("/tracks/{}", segment(&track.urn)));
            match api.call::<Value>(call).await {
                Ok(patch) => {
                    track = merged(&track, patch.clone());
                    patches.push(patch);
                }
                Err(error) => tracing::warn!(urn = %track.urn, "[Deck] fresh metadata: {error}"),
            }
            if let Some(url) = preview_url(&track)
                && let Some(cache) = cache.upgrade()
            {
                match cache.resolve_track(&url).await {
                    Some(patch) => patches.push(patch),
                    None => {
                        tracing::warn!(urn = %track.urn, "[Deck] the full duration did not resolve")
                    }
                }
            }
            if !patches.is_empty() {
                let _ = tx.send(Msg::Fresh {
                    urn: track.urn,
                    patches,
                });
            }
        });
    }

    pub(crate) fn on_fresh(&mut self, urn: &str, patches: Vec<Value>) {
        let own = match (&self.loading, &self.current) {
            (Some(loading), _) => &loading.plan.track,
            (None, Some(current)) => &current.track,
            (None, None) => return,
        };
        if own.urn != urn {
            return;
        }
        let known = self
            .kit
            .player
            .current()
            .filter(|track| track.urn == urn)
            .unwrap_or_else(|| own.clone());
        let fresh = patches
            .into_iter()
            .fold(Track::clone(&known), |track, patch| merged(&track, patch));
        let fresh = Arc::new(fresh);
        self.kit.player.replace_track(Track::clone(&fresh));
        if let Some(loading) = &mut self.loading {
            loading.plan.track = fresh.clone();
            if loading.file.urn == urn {
                loading.file = fresh.clone();
            }
        }
        let Some(current) = &mut self.current else {
            return;
        };
        current.track = fresh.clone();
        if current.file.urn != urn {
            return;
        }
        current.file = fresh.clone();
        if fresh.duration == 0 || u64::from(fresh.duration) == PREVIEW_MS {
            return;
        }
        current.duration = f64::from(fresh.duration) / 1000.0;
        let duration = Some(current.duration);
        let view = self.view.read(|view| PlayerDeck {
            duration,
            ..view.clone()
        });
        self.show(view);
    }
}

fn merged(base: &Track, patch: Value) -> Track {
    let Value::Object(patch) = patch else {
        return base.clone();
    };
    let kind = patch.get("kind").and_then(Value::as_str);
    if kind.is_some_and(|kind| kind != "track") {
        return base.clone();
    }
    let Ok(Value::Object(mut track)) = serde_json::to_value(base) else {
        return base.clone();
    };
    let known = u64::from(base.duration);
    let duration = match resolved_ms(&patch) {
        Some(PREVIEW_MS) if known > PREVIEW_MS => known,
        Some(ms) => ms,
        None => known,
    };
    for (key, value) in patch {
        if value.is_null() || KEPT.contains(&key.as_str()) {
            continue;
        }
        if key == "user"
            && let (Value::Object(fresh), Some(Value::Object(user))) = (&value, track.get_mut(&key))
        {
            for (field, value) in fresh.iter().filter(|(_, value)| !value.is_null()) {
                user.insert(field.clone(), value.clone());
            }
            continue;
        }
        track.insert(key, value);
    }
    track.insert("duration".into(), duration.into());
    serde_json::from_value(Value::Object(track)).unwrap_or_else(|error| {
        tracing::warn!(urn = %base.urn, "[Deck] fresh metadata does not fit a track: {error}");
        base.clone()
    })
}

fn resolved_ms(patch: &Map<String, Value>) -> Option<u64> {
    ["full_duration", "duration"]
        .into_iter()
        .filter_map(|key| patch.get(key).and_then(Value::as_u64))
        .find(|ms| *ms > 0)
}

fn preview_url(track: &Track) -> Option<String> {
    if u64::from(track.duration) != PREVIEW_MS {
        return None;
    }
    let url = Url::parse(track.permalink_url.as_deref()?).ok()?;
    url.host_str()?
        .ends_with("soundcloud.com")
        .then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn base(duration: u32) -> Track {
        serde_json::from_value(json!({
            "id": 1,
            "urn": "soundcloud:tracks:1",
            "title": "old",
            "duration": duration,
            "permalink_url": "https://soundcloud.com/a/one",
            "user": { "id": 2, "urn": "soundcloud:users:2", "username": "a", "city": "Riga" },
        }))
        .unwrap()
    }

    #[test]
    fn fresh_fields_win_and_the_user_is_merged_field_by_field() {
        let track = merged(
            &base(200_000),
            json!({
                "id": 9,
                "urn": "soundcloud:tracks:9",
                "title": "new",
                "artwork_url": "https://i1.sndcdn.com/a.jpg",
                "permalink_url": null,
                "user": { "username": "b", "city": null },
            }),
        );
        assert_eq!(track.id, 1);
        assert_eq!(track.urn, "soundcloud:tracks:1");
        assert_eq!(track.title, "new");
        assert_eq!(
            track.artwork_url.as_deref(),
            Some("https://i1.sndcdn.com/a.jpg")
        );
        assert_eq!(
            track.permalink_url.as_deref(),
            Some("https://soundcloud.com/a/one")
        );
        assert_eq!(track.user.username, "b");
        assert_eq!(track.user.city.as_deref(), Some("Riga"));
        assert_eq!(track.user.urn, "soundcloud:users:2");
        assert_eq!(track.duration, 200_000);
    }

    #[test]
    fn the_full_duration_wins_but_a_preview_never_shortens_a_known_one() {
        let full = merged(
            &base(30_000),
            json!({ "full_duration": 180_000, "duration": 30_000 }),
        );
        assert_eq!(full.duration, 180_000);
        let preview = merged(&base(180_000), json!({ "duration": 30_000 }));
        assert_eq!(preview.duration, 180_000);
        let shorter = merged(&base(180_000), json!({ "duration": 120_000 }));
        assert_eq!(shorter.duration, 120_000);
        let none = merged(&base(180_000), json!({ "duration": 0 }));
        assert_eq!(none.duration, 180_000);
    }

    #[test]
    fn an_answer_about_another_kind_changes_nothing() {
        let track = merged(&base(30_000), json!({ "kind": "playlist", "title": "set" }));
        assert_eq!(track, base(30_000));
        assert_eq!(merged(&base(30_000), json!([1, 2])), base(30_000));
    }

    #[test]
    fn only_a_soundcloud_preview_is_resolved() {
        assert_eq!(
            preview_url(&base(30_000)).as_deref(),
            Some("https://soundcloud.com/a/one")
        );
        assert_eq!(preview_url(&base(31_000)), None);
        let mut elsewhere = base(30_000);
        elsewhere.permalink_url = Some("https://example.com/a/one".into());
        assert_eq!(preview_url(&elsewhere), None);
        elsewhere.permalink_url = Some("not a url".into());
        assert_eq!(preview_url(&elsewhere), None);
    }
}
