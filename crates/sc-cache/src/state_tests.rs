use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex as AsyncMutex, Notify};

use crate::audio::{MIN_AUDIO_SIZE, is_valid_file};
use crate::cache::ActiveDownload;
use crate::meta::{PlaybackQuality, meta_path, read_meta, write_meta};
use crate::request::Request;
use crate::testing::{cached_clean_file, fixture};
use crate::transcode_flow::upgrades_existing;
use crate::types::Stage;

fn raw_bytes() -> Vec<u8> {
    vec![0u8; MIN_AUDIO_SIZE as usize]
}

#[tokio::test]
async fn only_better_bytes_replace_a_clean_file() {
    let rig = fixture("upgrade");
    let sq = cached_clean_file(&rig.cache, "soundcloud:tracks:3", 180_000).await;

    assert!(upgrades_existing(&sq, PlaybackQuality::Hq));
    assert!(upgrades_existing(&sq, PlaybackQuality::Uq));
    assert!(!upgrades_existing(&sq, PlaybackQuality::Sq));

    let mut meta = read_meta(&sq).unwrap();
    meta.quality = PlaybackQuality::Hq;
    write_meta(&sq, &meta).await;
    assert!(!upgrades_existing(&sq, PlaybackQuality::Hq));
    assert!(upgrades_existing(&sq, PlaybackQuality::Uq));

    meta.quality = PlaybackQuality::Uq;
    write_meta(&sq, &meta).await;
    assert!(!upgrades_existing(&sq, PlaybackQuality::Uq));
}

#[tokio::test]
async fn stamped_duration_drops_a_short_clean_file() {
    let rig = fixture("stamp");
    let cache = &rig.cache;
    let full = cached_clean_file(cache, "soundcloud:tracks:1", 180_000).await;
    let short = cached_clean_file(cache, "soundcloud:tracks:2", 30_000).await;

    cache
        .stamp_expected_duration("soundcloud:tracks:1", Some(181_000))
        .await;
    cache
        .stamp_expected_duration("soundcloud:tracks:2", Some(181_000))
        .await;

    assert_eq!(
        read_meta(&full).unwrap().expected_duration_ms,
        Some(181_000)
    );
    assert!(cache.get_cache_entry("soundcloud:tracks:1").is_some());
    assert!(cache.get_cache_entry("soundcloud:tracks:2").is_none());
    assert!(!short.exists());
}

#[tokio::test]
async fn stamp_reaches_a_raw_file_being_transcoded() {
    let rig = fixture("raw-stamp");
    let cache = &rig.cache;
    let urn = "soundcloud:tracks:3";
    let raw = cache.incoming_file_path(urn);
    std::fs::write(&raw, raw_bytes()).unwrap();
    cache.finalize_incoming(&raw, false, None).await;

    cache.stamp_expected_duration(urn, Some(181_000)).await;

    assert_eq!(read_meta(&raw).unwrap().expected_duration_ms, Some(181_000));
}

#[tokio::test]
async fn pinning_moves_cached_files_to_the_protected_dir() {
    let rig = fixture("pin");
    let cache = &rig.cache;
    let clean = "soundcloud:tracks:6";
    cached_clean_file(cache, clean, 180_000).await;
    let staged = "soundcloud:tracks:7";
    let raw = cache.incoming_file_path(staged);
    std::fs::write(&raw, raw_bytes()).unwrap();
    cache.finalize_incoming(&raw, false, None).await;

    cache.pin_existing(clean).await;
    cache.pin_existing(staged).await;

    assert!(cache.liked_has_file(clean));
    assert!(!cache.file_path(clean).exists());
    assert!(read_meta(&cache.liked_file_path(clean)).is_some());
    assert!(read_meta(&raw).unwrap().liked);
    assert_eq!(cache.saved_urns(), [clean, staged]);
}

#[tokio::test]
async fn saving_during_an_unpinned_download_still_pins_it() {
    let rig = fixture("save-race");
    let cache = rig.cache.clone();
    let urn = "soundcloud:tracks:8";
    let notify = Arc::new(Notify::new());
    let result = Arc::new(AsyncMutex::new(None));
    cache.active.lock().await.insert(
        urn.to_string(),
        ActiveDownload {
            notify: notify.clone(),
            result: result.clone(),
            playback_joined: Arc::new(Notify::new()),
        },
    );
    let preload = {
        let cache = cache.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let raw = cache.incoming_file_path(urn);
            std::fs::write(&raw, raw_bytes()).unwrap();
            cache.finalize_incoming(&raw, false, None).await;
            *result.lock().await = Some(Ok(raw));
            notify.notify_waiters();
            cache.active.lock().await.remove(urn);
        })
    };

    let entry = cache.save_offline(Request::bare(urn), false).await.unwrap();
    preload.await.unwrap();

    assert!(entry.pinned);
    assert!(cache.is_pinned(urn));
}

#[tokio::test]
async fn demoted_like_returns_to_the_audio_cache() {
    let rig = fixture("demote");
    let cache = &rig.cache;
    let urn = "soundcloud:tracks:6";
    cached_clean_file(cache, urn, 180_000).await;
    assert!(cache.promote_to_liked(urn).await);
    let liked = cache.liked_file_path(urn);
    let mut meta = read_meta(&liked).unwrap();
    meta.liked = true;
    write_meta(&liked, &meta).await;
    let row = || {
        cache
            .cache_inventory()
            .into_iter()
            .find(|entry| entry.urn == urn)
            .unwrap()
    };
    assert!(row().liked);

    assert!(cache.demote_from_liked(urn));

    assert!(!liked.exists());
    assert!(!meta_path(&liked).exists());
    let audio = cache.file_path(urn);
    assert!(is_valid_file(&audio));
    let meta = read_meta(&audio).unwrap();
    assert!(!meta.liked);
    assert_eq!(meta.duration_ms, Some(180_000));
    assert!(!row().liked);
    assert_eq!(cache.liked_cache_size(), 0);

    assert!(cache.promote_to_liked(urn).await);
    assert!(row().liked);
}

#[tokio::test]
async fn demoting_a_missing_file_is_a_no_op() {
    let rig = fixture("demote-missing");
    let cache = &rig.cache;
    let urn = "soundcloud:tracks:7";
    let other = cached_clean_file(cache, "soundcloud:tracks:8", 180_000).await;

    assert!(!cache.demote_from_liked(urn));

    assert!(!cache.file_path(urn).exists());
    assert!(!cache.liked_file_path(urn).exists());
    assert!(is_valid_file(&other));
    assert_eq!(cache.cache_inventory().len(), 1);
}

#[tokio::test]
async fn demote_clears_the_liked_flag_on_a_staged_file() {
    let rig = fixture("demote-staged");
    let cache = &rig.cache;
    let urn = "soundcloud:tracks:9";
    let raw = cache.incoming_file_path(urn);
    std::fs::write(&raw, raw_bytes()).unwrap();
    cache.finalize_incoming(&raw, true, None).await;

    assert!(!cache.demote_from_liked(urn));

    assert!(!read_meta(&raw).unwrap().liked);
}

#[tokio::test]
async fn accepted_preview_is_flagged_as_short() {
    let rig = fixture("accepted-short");
    let cache = &rig.cache;
    let preview = cached_clean_file(cache, "soundcloud:tracks:4", 30_000).await;
    cached_clean_file(cache, "soundcloud:tracks:5", 180_000).await;
    let mut meta = read_meta(&preview).unwrap();
    meta.expected_duration_ms = meta.duration_ms;
    write_meta(&preview, &meta).await;

    let accepted = |urn| cache.get_cache_entry(urn).unwrap().accepted_short;
    assert!(accepted("soundcloud:tracks:4"));
    assert!(!accepted("soundcloud:tracks:5"));
}

#[tokio::test]
async fn the_inventory_marks_clean_and_raw_stages() {
    let rig = fixture("inventory");
    let cache = &rig.cache;
    cached_clean_file(cache, "soundcloud:tracks:1", 180_000).await;
    std::fs::write(cache.incoming_file_path("soundcloud:tracks:2"), raw_bytes()).unwrap();

    let mut stages: Vec<(String, Stage)> = cache
        .cache_inventory()
        .into_iter()
        .map(|entry| (entry.urn, entry.stage))
        .collect();
    stages.sort_by(|a, b| a.0.cmp(&b.0));

    assert_eq!(
        stages,
        [
            ("soundcloud:tracks:1".to_string(), Stage::Clean),
            ("soundcloud:tracks:2".to_string(), Stage::Raw),
        ]
    );
}

#[tokio::test]
async fn non_liked_finalize_preserves_an_existing_pin() {
    let rig = fixture("preserve-pin");
    let cache = &rig.cache;
    let urn = "soundcloud:tracks:10";
    let raw = cache.incoming_file_path(urn);
    std::fs::write(&raw, raw_bytes()).unwrap();
    cache.finalize_incoming(&raw, true, None).await;

    cache.finalize_incoming(&raw, false, Some(180_000)).await;

    let meta = read_meta(&raw).unwrap();
    assert!(meta.liked);
    assert_eq!(meta.expected_duration_ms, Some(180_000));
    assert!(cache.is_pinned(urn));
}
