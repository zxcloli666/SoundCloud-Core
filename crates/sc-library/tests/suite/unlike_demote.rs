use crate::common;

use common::{LIKES_FIRST, Script, get, page, rig, settle, track, urn};
use sc_cache::{CollectionKind, CollectionMeta};
use sc_library::ListKey;

async fn load_likes(rig: &common::Rig, count: usize) {
    let list = rig.library.open(ListKey::Likes);
    let app = rig.app.clone();
    settle(&list.clone(), move || {
        get(&app, &list).is_some_and(|view| {
            view["fetching"] == false && view["items"].as_array().map(Vec::len) == Some(count)
        })
    })
    .await;
}

#[tokio::test]
async fn unlike_demotes_cached_liked_track_not_in_saved_collection() {
    let rig = rig(Script::default().on(LIKES_FIRST, [page([1], false)])).await;
    rig.sign_in().await;
    load_likes(&rig, 1).await;

    let id = urn(1);
    let liked_file = rig
        .dir
        .path()
        .join("cache")
        .join("audio_liked")
        .join("soundcloud_tracks_1.audio");
    let audio_file = rig
        .dir
        .path()
        .join("cache")
        .join("audio")
        .join("soundcloud_tracks_1.audio");
    std::fs::create_dir_all(liked_file.parent().unwrap()).unwrap();
    std::fs::write(&liked_file, vec![0x42u8; 8192]).unwrap();
    rig.cache.refresh_saved();

    assert!(liked_file.exists());
    assert!(!audio_file.exists());
    assert!(rig.cache.is_pinned(&id));

    assert!(rig.library.like(&id, false).await);

    assert!(!liked_file.exists());
    assert!(audio_file.exists());
    assert!(!rig.cache.is_pinned(&id));
    assert!(rig.cache.is_cached(&id));
    assert!(rig.offline_liked().is_empty());
    let inv = rig
        .cache
        .cache_inventory()
        .into_iter()
        .find(|entry| entry.urn == id)
        .expect("track stays in evictable audio cache");
    assert!(!inv.liked);
}

#[tokio::test]
async fn unlike_keeps_cached_liked_track_protected_when_in_saved_collection() {
    let rig = rig(Script::default().on(LIKES_FIRST, [page([2], false)])).await;
    rig.sign_in().await;
    load_likes(&rig, 1).await;

    let id = urn(2);
    let liked_file = rig
        .dir
        .path()
        .join("cache")
        .join("audio_liked")
        .join("soundcloud_tracks_2.audio");
    let audio_file = rig
        .dir
        .path()
        .join("cache")
        .join("audio")
        .join("soundcloud_tracks_2.audio");
    std::fs::create_dir_all(liked_file.parent().unwrap()).unwrap();
    std::fs::write(&liked_file, vec![0x42u8; 8192]).unwrap();
    rig.cache.offline_remember_collection(
        "playlist:p1",
        CollectionMeta {
            kind: CollectionKind::Playlist,
            title: "Saved Set".into(),
            author: "DJ".into(),
            artwork_url: None,
        },
        vec![track(2)],
    );
    rig.cache.refresh_saved();

    assert!(rig.library.like(&id, false).await);

    assert!(liked_file.exists());
    assert!(!audio_file.exists());
    assert!(rig.cache.is_pinned(&id));
    assert!(rig.offline_liked().is_empty());
    let inv = rig
        .cache
        .cache_inventory()
        .into_iter()
        .find(|entry| entry.urn == id)
        .expect("track stays in protected liked cache");
    assert!(inv.liked);
}
