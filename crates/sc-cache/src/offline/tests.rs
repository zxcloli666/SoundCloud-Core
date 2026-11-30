use sc_model::Track;
use sc_store::Store;
use serde_json::json;

use super::index::{CollectionKind, CollectionMeta, OfflineIndex, Place};
use super::{legacy, open};

fn track(id: i64) -> Track {
    serde_json::from_value(track_json(id)).unwrap()
}

fn track_json(id: i64) -> serde_json::Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("Track {id}"),
        "duration": 1000,
        "user": {"id": 9, "urn": "soundcloud:users:9", "username": "luma"},
    })
}

fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

fn urns(ids: &[i64]) -> Vec<String> {
    ids.iter().map(|id| urn(*id)).collect()
}

fn meta(title: &str) -> CollectionMeta {
    CollectionMeta {
        kind: CollectionKind::Playlist,
        title: title.into(),
        author: "luma".into(),
        artwork_url: None,
    }
}

#[test]
fn a_new_like_goes_first_and_can_be_placed_and_forgotten() {
    let mut index = OfflineIndex::default();
    for id in [1, 2, 3] {
        index.remember_liked_urn(&urn(id), Some(track(id)));
    }
    assert_eq!(index.liked_urns, urns(&[3, 2, 1]));

    index.place_liked_urn(&urn(1), &Place::Top);
    assert_eq!(index.liked_urns, urns(&[1, 3, 2]));
    index.place_liked_urn(&urn(1), &Place::Bottom);
    assert_eq!(index.liked_urns, urns(&[3, 2, 1]));
    index.place_liked_urn(&urn(3), &Place::After { urn: urn(2) });
    assert_eq!(index.liked_urns, urns(&[2, 3, 1]));
    index.place_liked_urn(&urn(3), &Place::After { urn: urn(99) });
    assert_eq!(index.liked_urns, urns(&[2, 3, 1]));
    index.place_liked_urn(&urn(42), &Place::Top);
    assert_eq!(index.liked_urns, urns(&[2, 3, 1]));

    index.forget_liked_urn(&urn(3));
    assert_eq!(index.liked_urns, urns(&[2, 1]));
}

#[test]
fn a_liked_snapshot_keeps_the_server_order_and_stamps_complete_ones() {
    let mut index = OfflineIndex::default();
    index.remember_liked_urn(&urn(9), None);
    index.remember_liked_tracks(vec![track(1), track(2)], false, false, 10);
    assert_eq!(index.liked_urns, urns(&[1, 2, 9]));
    assert_eq!(index.updated_at, None);

    index.remember_liked_tracks(vec![track(2), track(3)], true, false, 20);
    assert_eq!(index.liked_urns, urns(&[2, 3]));
    assert_eq!(index.updated_at, Some(20));
    assert_eq!(index.tracks_of(&urns(&[3, 1, 77])).len(), 2);
}

#[test]
fn local_tracks_are_not_remembered() {
    let mut index = OfflineIndex::default();
    let mut local = track(5);
    local.urn = "local:tracks:5".into();
    index.remember_tracks(vec![local, track(6)]);
    assert_eq!(index.tracks_by_urn.len(), 1);
}

#[test]
fn leaving_a_collection_frees_only_tracks_nothing_else_keeps() {
    let mut index = OfflineIndex::default();
    index.remember_liked_urn(&urn(1), None);
    index.remember_pinned(&urn(2));
    index.remember_pinned(&urn(2));
    index.remember_collection(
        "playlist:a",
        meta("A"),
        vec![track(1), track(2), track(3), track(4)],
        10,
    );
    index.remember_collection("playlist:b", meta("B"), vec![track(4)], 20);
    assert_eq!(index.pinned_urns, urns(&[2]));

    let freed = index.forget_collection("playlist:a");

    assert_eq!(freed, urns(&[3]));
    assert_eq!(index.kept_urns(), urns(&[2, 4]));
    assert!(index.forget_collection("playlist:none").is_empty());
}

#[test]
fn collections_show_the_newest_first() {
    let mut index = OfflineIndex::default();
    index.remember_collection("playlist:a", meta("A"), vec![track(1)], 10);
    index.remember_collection("album:b", meta("B"), vec![track(2)], 30);
    index.remember_collection("playlist:c", meta("C"), vec![track(3)], 20);
    let order: Vec<String> = index
        .sorted_collections()
        .into_iter()
        .map(|collection| collection.scope)
        .collect();
    assert_eq!(order, ["album:b", "playlist:c", "playlist:a"]);
}

#[test]
fn the_old_index_file_is_read_leniently() {
    let old = json!({
        "likedUrns": [urn(1), urn(2)],
        "tracksByUrn": {
            urn(1): track_json(1),
            urn(2): {"broken": true},
        },
        "updatedAt": 1700,
        "cacheOrder": [urn(2)],
        "pinnedUrns": [urn(1)],
        "collections": {
            "playlist:a": {
                "kind": "playlist", "title": "A", "author": "luma", "artworkUrl": null,
                "scope": "playlist:a", "trackUrns": [urn(1)], "savedAt": 5
            },
            "playlist:bad": {"title": 4},
        },
    });

    let index = legacy::parse(old.to_string().as_bytes()).unwrap();

    assert_eq!(index.liked_urns, urns(&[1, 2]));
    assert_eq!(index.tracks_by_urn.len(), 1);
    assert_eq!(index.updated_at, Some(1700));
    assert_eq!(index.cache_order, urns(&[2]));
    assert_eq!(index.pinned_urns, urns(&[1]));
    assert_eq!(index.collections.len(), 1);
    assert!(legacy::parse(b"not json").is_none());
    assert!(legacy::parse(b"[1]").is_none());
}

#[tokio::test]
async fn the_old_file_is_imported_once_and_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let old = json!({"likedUrns": [urn(1)], "tracksByUrn": {urn(1): track_json(1)}});
    let legacy_file = data.join("offline-index.json");
    std::fs::write(&legacy_file, old.to_string()).unwrap();
    let handle = tokio::runtime::Handle::current();

    let store = Store::new(dir.path().join("store"), handle.clone());
    let doc = open(&store, &data).unwrap();
    assert_eq!(doc.read(|index| index.liked_urns.clone()), urns(&[1]));
    doc.update(|index| index.liked_urns.push(urn(2)));
    doc.flush().await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&legacy_file).unwrap(),
        old.to_string()
    );

    std::fs::write(&legacy_file, json!({"likedUrns": [urn(7)]}).to_string()).unwrap();
    let again = Store::new(dir.path().join("store"), handle);
    let doc = open(&again, &data).unwrap();
    assert_eq!(doc.read(|index| index.liked_urns.clone()), urns(&[1, 2]));
}

#[tokio::test]
async fn without_an_old_file_the_index_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("store"), tokio::runtime::Handle::current());
    let doc = open(&store, &dir.path().join("data")).unwrap();
    assert!(doc.read(|index| index.liked_urns.is_empty() && index.collections.is_empty()));
}
