use serde_json::json;

use crate::{Comment, Playlist, PlaylistKind, Sharing, Track, User, UserProfile};

fn user_json() -> serde_json::Value {
    json!({
        "id": 5,
        "urn": "soundcloud:users:5",
        "username": "name",
        "avatar_url": "https://a/b.jpg",
    })
}

#[test]
fn minimal_track_parses() {
    let track: Track = serde_json::from_value(json!({
        "id": 1,
        "urn": "soundcloud:tracks:1",
        "title": "t",
        "duration": 120000,
        "artwork_url": null,
        "user": user_json(),
    }))
    .unwrap();
    assert_eq!(track.artwork_url, None);
    assert_eq!(track.enrichment, None);
    assert_eq!(track.user.username, "name");
}

#[test]
fn full_track_parses_and_ignores_unknown_fields() {
    let track: Track = serde_json::from_value(json!({
        "id": 1,
        "urn": "soundcloud:tracks:1",
        "title": "t",
        "duration": 120000,
        "full_duration": 240000,
        "artwork_url": "https://a",
        "sharing": "public",
        "access": "preview",
        "playback_count": 4000000000u64,
        "user_favorite": true,
        "publisher_metadata": { "isrc": "X", "artist": "ignored" },
        "highlight": { "startMs": 10, "lengthMs": 20 },
        "videos": [{ "kind": "clip", "url": "u", "offsetMs": -5, "loop": false }],
        "_scd_meta": {
            "storage_state": "ok",
            "storage_quality": "hq",
            "index_state": "indexed",
            "enrich_state": "done",
        },
        "enrichment": {
            "state": "done",
            "upload_kind": "original",
            "availability": "wanted",
            "album": { "id": "x", "title": "T", "type": "album", "year": 2020 },
            "future_field": [1, 2],
        },
        "brand_new_backend_field": { "a": 1 },
        "user": user_json(),
    }))
    .unwrap();
    assert_eq!(track.sharing, Some(Sharing::Public));
    assert_eq!(track.playback_count, Some(4_000_000_000));
    assert_eq!(track.highlight.as_ref().unwrap().length_ms, 20);
    let video = &track.videos.as_ref().unwrap()[0];
    assert_eq!(video.offset_ms, -5);
    assert!(!video.r#loop);
    assert_eq!(track.publisher_metadata.unwrap().isrc.as_deref(), Some("X"));
    let meta = track.scd_meta.unwrap();
    assert_eq!(meta.storage_quality, Some(crate::StorageQuality::Hq));
    let album = track.enrichment.unwrap().album.unwrap();
    assert_eq!(album.kind, "album");
    assert_eq!(album.year, Some(2020));
}

#[test]
fn unknown_enum_values_do_not_break_parsing() {
    let track: Track = serde_json::from_value(json!({
        "id": 1,
        "urn": "soundcloud:tracks:1",
        "title": "t",
        "duration": 1,
        "artwork_url": null,
        "sharing": "secret",
        "access": "snippet",
        "enrichment": { "state": "x", "upload_kind": "y", "availability": "later" },
        "_scd_meta": {
            "storage_state": "archived",
            "index_state": "?",
            "enrich_state": "?",
            "storage_quality": "xq",
        },
        "user": user_json(),
    }))
    .unwrap();
    assert_eq!(track.sharing, Some(Sharing::Unknown));
    assert_eq!(
        track.enrichment.unwrap().availability,
        Some(crate::TrackAvailability::Unknown)
    );
    assert_eq!(
        track.scd_meta.unwrap().storage_state,
        crate::StorageState::Unknown
    );
}

#[test]
fn track_round_trips_through_json() {
    let value = json!({
        "id": 1,
        "urn": "soundcloud:tracks:1",
        "title": "t",
        "duration": 5,
        "artwork_url": null,
        "videos": [{ "kind": "clip", "url": "u", "offsetMs": 1, "loop": true }],
        "_scd_meta": {
            "storage_state": "too_long",
            "index_state": "indexed",
            "enrich_state": "pending",
        },
        "user": user_json(),
    });
    let track: Track = serde_json::from_value(value).unwrap();
    let again: Track = serde_json::from_str(&serde_json::to_string(&track).unwrap()).unwrap();
    assert_eq!(track, again);
    let text = serde_json::to_value(&track).unwrap();
    assert_eq!(text["_scd_meta"]["storage_state"], "too_long");
    assert_eq!(text["videos"][0]["offset_ms"], 1);
}

#[test]
fn playlist_parses_with_nested_tracks() {
    let playlist: Playlist = serde_json::from_value(json!({
        "kind": "album",
        "id": 7,
        "urn": "soundcloud:playlists:7",
        "title": "p",
        "description": null,
        "duration": 10,
        "artwork_url": null,
        "genre": "g",
        "tag_list": "",
        "track_count": 1,
        "created_at": "2020-01-01T00:00:00Z",
        "last_modified": "2020-01-01T00:00:00Z",
        "sharing": "public",
        "playlist_type": "album",
        "tracks": [{
            "id": 1, "urn": "soundcloud:tracks:1", "title": "t",
            "duration": 1, "artwork_url": null, "user": user_json(),
        }],
        "user": user_json(),
    }))
    .unwrap();
    assert_eq!(playlist.kind, Some(PlaylistKind::Album));
    assert_eq!(playlist.tracks.len(), 1);
    assert_eq!(playlist.description, None);
}

#[test]
fn playlist_without_tracks_parses() {
    let playlist: Playlist = serde_json::from_value(json!({
        "id": 7,
        "urn": "soundcloud:playlists:7",
        "title": "p",
        "user": user_json(),
    }))
    .unwrap();
    assert!(playlist.tracks.is_empty());
    assert_eq!(playlist.track_count, 0);
}

#[test]
fn comment_parses_with_and_without_timestamp() {
    let base = json!({
        "id": 3,
        "urn": "soundcloud:comments:3",
        "body": "nice",
        "created_at": "2020-01-01T00:00:00Z",
        "track_id": 1,
        "user": user_json(),
    });
    let mut with = base.clone();
    with["timestamp"] = json!(15000);
    assert_eq!(
        serde_json::from_value::<Comment>(with).unwrap().timestamp,
        Some(15000)
    );
    let mut without = base;
    without["timestamp"] = json!(null);
    assert_eq!(
        serde_json::from_value::<Comment>(without)
            .unwrap()
            .timestamp,
        None
    );
}

#[test]
fn user_tolerates_null_optionals_and_extra_fields() {
    let user: User = serde_json::from_value(json!({
        "id": 5,
        "urn": "soundcloud:users:5",
        "username": "n",
        "avatar_url": null,
        "banner_url": null,
        "city": null,
        "followers_count": 12,
        "kind": "user",
    }))
    .unwrap();
    assert_eq!(user.avatar_url, None);
    assert_eq!(user.followers_count, Some(12));
}

#[test]
fn profile_flattens_the_user_fields() {
    let mut value = user_json();
    value["permalink"] = json!("name");
    value["plan"] = json!("Free");
    value["online"] = json!(true);
    value["likes_count"] = json!(3);
    let profile: UserProfile = serde_json::from_value(value).unwrap();
    assert_eq!(profile.user.username, "name");
    assert_eq!(profile.user.likes_count, Some(3));
    assert_eq!(profile.permalink.as_deref(), Some("name"));
    assert_eq!(profile.online, Some(true));
    let back = serde_json::to_value(&profile).unwrap();
    assert_eq!(back["username"], "name");
    assert_eq!(back["plan"], "Free");
}

#[test]
fn profile_parses_artist_status_with_backward_compatible_defaults() {
    let without: UserProfile = serde_json::from_value(user_json()).unwrap();
    assert!(!without.is_artist);
    assert_eq!(without.public_tracks_count, 0);

    let mut with_json = user_json();
    with_json["is_artist"] = json!(true);
    with_json["public_tracks_count"] = json!(4);
    let with: UserProfile = serde_json::from_value(with_json).unwrap();
    assert!(with.is_artist);
    assert_eq!(with.public_tracks_count, 4);

    let back = serde_json::to_value(&with).unwrap();
    assert_eq!(back["is_artist"], true);
    assert_eq!(back["public_tracks_count"], 4);

    use ts_rs::{Config, TS};
    let decl = UserProfile::decl(&Config::default());
    assert!(decl.contains("is_artist: boolean"), "{decl}");
    assert!(decl.contains("public_tracks_count: number"), "{decl}");
}

#[test]
fn missing_required_fields_fail() {
    assert!(serde_json::from_value::<Track>(json!({ "id": 1 })).is_err());
    assert!(serde_json::from_value::<User>(json!({ "id": 1 })).is_err());
}

#[test]
fn ts_declarations_are_generated() {
    use ts_rs::{Config, TS};
    let cfg = Config::default();
    let track = Track::decl(&cfg);
    assert!(track.contains("type Track"), "{track}");
    assert!(track.contains("_scd_meta"), "{track}");
    assert!(crate::Urn::decl(&cfg).contains("string"));
    assert!(crate::display::TrackDisplay::decl(&cfg).contains("artist_names"));
}

#[test]
fn soundcloud_policy_and_access_are_dropped() {
    let track: Track = serde_json::from_value(json!({
        "id": 1,
        "urn": "soundcloud:tracks:1",
        "title": "t",
        "duration": 1,
        "artwork_url": null,
        "access": "blocked",
        "policy": "SNIP",
        "user": user_json(),
    }))
    .unwrap();
    let back = serde_json::to_value(&track).unwrap();
    assert!(back.get("access").is_none());
    assert!(back.get("policy").is_none());
}
