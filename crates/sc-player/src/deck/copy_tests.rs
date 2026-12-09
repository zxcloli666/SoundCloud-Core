use std::collections::HashSet;

use sc_model::Track;
use sc_model::display::fold_name;
use serde_json::{Value, json};

use super::copy::{Song, pick, same_song};

fn upload(id: i64, title: &str, username: &str, duration: u32, plays: u64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": title,
        "duration": duration,
        "playback_count": plays,
        "user": { "id": id, "urn": format!("soundcloud:users:{id}"), "username": username },
    }))
    .unwrap()
}

fn with(mut track: Track, patch: Value) -> Track {
    let mut value = serde_json::to_value(&track).unwrap();
    for (key, field) in patch.as_object().unwrap() {
        value[key] = field.clone();
    }
    track = serde_json::from_value(value).unwrap();
    track
}

fn song(title: &str, artist: &str, credited: &[&str]) -> Song {
    let mut words: HashSet<String> = ["feat", "ft", "x", "and", "with", "vs", "the"]
        .iter()
        .map(|word| word.to_string())
        .collect();
    for name in credited {
        words.extend(fold_name(name).split(' ').map(str::to_owned));
    }
    Song {
        title: fold_name(title),
        artist: fold_name(artist),
        credited: words,
    }
}

#[test]
fn a_reupload_by_another_account_with_the_artist_in_the_title_is_the_same_song() {
    let candidate = upload(2, "Artist - Song (Official Audio)", "fan", 200_000, 10);
    assert!(same_song(&candidate, &song("Song", "Artist", &["Artist"])));
}

#[test]
fn extra_words_in_the_title_make_another_song() {
    let candidate = upload(2, "Artist - Song Remix", "fan", 200_000, 10);
    assert!(!same_song(&candidate, &song("Song", "Artist", &["Artist"])));
}

#[test]
fn credited_artists_may_stand_around_the_title() {
    let candidate = upload(2, "Artist feat. Guest - Song", "fan", 200_000, 10);
    assert!(same_song(
        &candidate,
        &song("Song", "Artist", &["Artist", "Guest"])
    ));
}

#[test]
fn the_artist_must_be_named_somewhere() {
    let candidate = upload(2, "Song", "fan", 200_000, 10);
    assert!(!same_song(&candidate, &song("Song", "Artist", &["Artist"])));
    let own = upload(3, "Song", "Artist", 200_000, 10);
    assert!(same_song(&own, &song("Song", "Artist", &["Artist"])));
}

#[test]
fn the_closest_length_wins_then_the_most_played() {
    let original = upload(1, "Song", "Artist", 200_000, 0);
    let wanted = song("Song", "Artist", &["Artist"]);
    let far = upload(2, "Artist - Song", "a", 202_500, 900);
    let near = upload(3, "Artist - Song", "b", 200_400, 5);
    let near_popular = upload(4, "Artist - Song", "c", 199_600, 50);
    let picked = pick(&original, &wanted, [far, near, near_popular].into_iter()).unwrap();
    assert_eq!(picked.id, 4);
}

#[test]
fn too_long_and_the_original_itself_are_never_picked() {
    let original = upload(1, "Song", "Artist", 200_000, 0);
    let wanted = song("Song", "Artist", &["Artist"]);
    let itself = original.clone();
    let long = upload(3, "Artist - Song", "b", 260_000, 10);
    let candidates = [itself, long].into_iter();
    assert!(pick(&original, &wanted, candidates).is_none());
}

#[test]
fn a_soundcloud_snip_flag_does_not_keep_a_copy_out() {
    let original = upload(1, "Song", "Artist", 200_000, 0);
    let wanted = song("Song", "Artist", &["Artist"]);
    let flagged = with(
        upload(2, "Artist - Song", "a", 200_000, 10),
        json!({ "policy": "SNIP", "access": "preview" }),
    );
    let picked = pick(&original, &wanted, [flagged].into_iter()).unwrap();
    assert_eq!(picked.id, 2);
}
