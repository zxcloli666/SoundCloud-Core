use sc_model::Track;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

const PREVIEW_MS: u32 = 30_000;

pub(crate) fn merged<T: Serialize + DeserializeOwned + Clone>(known: &T, fresh: &T) -> T {
    let (Ok(Value::Object(mut base)), Ok(Value::Object(patch))) =
        (serde_json::to_value(known), serde_json::to_value(fresh))
    else {
        return fresh.clone();
    };
    for (key, value) in patch {
        let empty_tracks = key == "tracks" && value.as_array().is_some_and(Vec::is_empty);
        if value.is_null() || empty_tracks {
            continue;
        }
        match (base.get_mut(&key), value) {
            (Some(Value::Object(known)), Value::Object(fresh)) => overlay(known, fresh),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
    serde_json::from_value(Value::Object(base)).unwrap_or_else(|_| fresh.clone())
}

pub(crate) fn merged_track(known: &Track, fresh: &Track) -> Track {
    let mut track = merged(known, fresh);
    if fresh.duration == 0 || (fresh.duration == PREVIEW_MS && known.duration > PREVIEW_MS) {
        track.duration = known.duration;
    }
    track
}

fn overlay(known: &mut Map<String, Value>, fresh: Map<String, Value>) {
    for (field, value) in fresh.into_iter().filter(|(_, value)| !value.is_null()) {
        known.insert(field, value);
    }
}

#[cfg(test)]
mod tests {
    use sc_model::{Playlist, Track};
    use serde_json::json;

    use super::*;

    fn track(value: Value) -> Track {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_fresh_copy_keeps_what_it_does_not_know() {
        let user = json!({ "id": 1, "urn": "soundcloud:users:1", "username": "a" });
        let known = track(json!({
            "id": 5, "urn": "soundcloud:tracks:5", "title": "old",
            "genre": "house", "user": user,
        }));
        let fresh = track(json!({
            "id": 5, "urn": "soundcloud:tracks:5", "title": "new", "user": user,
        }));
        let out = merged(&known, &fresh);
        assert_eq!(out.title, "new");
        assert_eq!(out.genre.as_deref(), Some("house"));
    }

    #[test]
    fn the_user_is_merged_field_by_field() {
        let known = track(json!({
            "id": 5, "urn": "soundcloud:tracks:5", "title": "t",
            "user": { "id": 1, "urn": "soundcloud:users:1", "username": "a", "city": "Riga" },
        }));
        let fresh = track(json!({
            "id": 5, "urn": "soundcloud:tracks:5", "title": "t",
            "user": { "id": 1, "urn": "soundcloud:users:1", "username": "b" },
        }));
        let out = merged(&known, &fresh);
        assert_eq!(out.user.username, "b");
        assert_eq!(out.user.city.as_deref(), Some("Riga"));
    }

    #[test]
    fn a_preview_or_a_missing_duration_never_shortens_a_known_one() {
        let user = json!({ "id": 1, "urn": "soundcloud:users:1", "username": "a" });
        let of = |duration: u32| {
            track(json!({
                "id": 5, "urn": "soundcloud:tracks:5", "title": "t",
                "duration": duration, "user": user,
            }))
        };
        assert_eq!(merged_track(&of(200_000), &of(30_000)).duration, 200_000);
        assert_eq!(merged_track(&of(200_000), &of(0)).duration, 200_000);
        assert_eq!(merged_track(&of(200_000), &of(120_000)).duration, 120_000);
        assert_eq!(merged_track(&of(30_000), &of(200_000)).duration, 200_000);
        assert_eq!(merged_track(&of(20_000), &of(30_000)).duration, 30_000);
    }

    #[test]
    fn an_empty_track_list_does_not_wipe_a_playlist() {
        let user = json!({ "id": 1, "urn": "soundcloud:users:1", "username": "a" });
        let inner = json!({ "id": 5, "urn": "soundcloud:tracks:5", "title": "t", "user": user });
        let playlist = |tracks: Value| -> Playlist {
            serde_json::from_value(json!({
                "id": 9, "urn": "soundcloud:playlists:9", "title": "p",
                "tracks": tracks, "user": user,
            }))
            .unwrap()
        };
        let out = merged(&playlist(json!([inner])), &playlist(json!([])));
        assert_eq!(out.tracks.len(), 1);
    }
}
