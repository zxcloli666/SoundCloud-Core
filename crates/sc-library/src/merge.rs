use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(crate) fn merged<T: Serialize + DeserializeOwned + Clone>(known: &T, fresh: &T) -> T {
    let (Ok(Value::Object(mut base)), Ok(Value::Object(patch))) =
        (serde_json::to_value(known), serde_json::to_value(fresh))
    else {
        return fresh.clone();
    };
    for (key, value) in patch {
        let empty_tracks = key == "tracks" && value.as_array().is_some_and(Vec::is_empty);
        if !value.is_null() && !empty_tracks {
            base.insert(key, value);
        }
    }
    serde_json::from_value(Value::Object(base)).unwrap_or_else(|_| fresh.clone())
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
