use std::sync::Arc;
use std::time::Duration;

use crate::audio::MIN_AUDIO_SIZE;
use crate::cache::Cache;
use crate::meta::{PlaybackQuality, read_meta};
use crate::ports::Transcoder;
use crate::request::{Ask, Entry, Priority, Request};
use crate::testing::{
    FakeTranscoder, Hit, Reply, Rig, Server, cached_clean_file, fixture_with, server_bases,
};
use crate::types::{ExportFormat, ExportTags, TranscoderState};

const FULL: usize = 200 * 1024;
const URN: &str = "soundcloud:tracks:1";

fn route(hit: &Hit) -> Reply {
    let path = hit.path.split('?').next().unwrap_or_default();
    if path.starts_with("/tracks/") {
        Reply::redirect("/audio.bin")
    } else if path == "/audio.bin" {
        Reply::audio(FULL).header("x-audio-quality", "hq")
    } else {
        Reply::json(404, "{}")
    }
}

async fn media_server() -> Server {
    Server::start(route).await
}

fn rig_over(name: &str, server: &Server, transcoder: Option<Arc<FakeTranscoder>>) -> Rig {
    let transcoder = transcoder.map(|fake| fake as Arc<dyn Transcoder>);
    fixture_with(name, server_bases(server), transcoder)
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("timed out waiting for {what}");
}

fn ask(cache: &Cache, urn: &str) -> Request {
    cache.request_for(urn, &Ask::default(), Priority::Playback, false)
}

#[tokio::test]
async fn a_track_downloads_over_the_api_into_the_raw_folder() {
    let server = media_server().await;
    let rig = rig_over("flow-api", &server, None);
    let cache = &rig.cache;

    let entry = cache.ensure_cached(ask(cache, URN)).await.unwrap();

    assert!(
        entry
            .path
            .starts_with(&*cache.roots.incoming.to_string_lossy())
    );
    assert_eq!(entry.quality, Some(PlaybackQuality::Hq));
    assert!(!entry.pinned);
    assert!(cache.is_cached(URN));
    assert!(cache.downloads.ids().is_empty());
    assert_eq!(server.count("/audio.bin"), 1);

    let again = cache.ensure_cached(ask(cache, URN)).await.unwrap();
    assert_eq!(again.path, entry.path);
    assert_eq!(server.count("/audio.bin"), 1);
}

#[tokio::test]
async fn a_download_shows_its_progress_while_it_runs() {
    let server = Server::start(|hit| {
        let reply = route(hit);
        if hit.path.starts_with("/audio.bin") {
            reply.stall_after(FULL / 2, Duration::from_millis(400))
        } else {
            reply
        }
    })
    .await;
    let rig = rig_over("flow-progress", &server, None);
    let cache = rig.cache.clone();
    let running = {
        let cache = cache.clone();
        tokio::spawn(async move { cache.ensure_cached(ask(&cache, URN)).await })
    };

    until("a progress row", || cache.downloads.get(URN).is_some()).await;
    until("half the bytes", || {
        cache
            .downloads
            .get(URN)
            .is_some_and(|row| row.progress > 0.3)
    })
    .await;
    running.await.unwrap().unwrap();

    assert!(cache.downloads.get(URN).is_none());
}

#[tokio::test]
async fn two_asks_for_one_track_share_a_single_download() {
    let server = Server::start(|hit| {
        let reply = route(hit);
        if hit.path.starts_with("/audio.bin") {
            reply.stall_after(1024, Duration::from_millis(300))
        } else {
            reply
        }
    })
    .await;
    let rig = rig_over("flow-coalesce", &server, None);
    let cache = &rig.cache;
    let background = cache.request_for(URN, &Ask::default(), Priority::Background, false);

    let (first, second) = tokio::join!(
        cache.ensure_cached(ask(cache, URN)),
        cache.ensure_cached(background),
    );

    assert_eq!(first.unwrap().path, second.unwrap().path);
    assert_eq!(server.count("/audio.bin"), 1);
}

#[tokio::test]
async fn a_ready_transcoder_promotes_the_raw_file_to_the_clean_cache() {
    let server = media_server().await;
    let rig = rig_over("flow-transcode", &server, Some(FakeTranscoder::ready()));
    let cache = &rig.cache;

    cache.ensure_cached(ask(cache, URN)).await.unwrap();
    until("the clean file and its meta", || {
        cache
            .resolve_clean_path(URN)
            .is_some_and(|clean| read_meta(&clean).is_some())
    })
    .await;

    let clean = cache.resolve_clean_path(URN).unwrap();
    assert_eq!(clean, cache.file_path(URN));
    let meta = read_meta(&clean).unwrap();
    assert_eq!(meta.quality, PlaybackQuality::Hq);
    assert_eq!(meta.duration_ms, Some(180_000));
    until("the pipeline to idle", || {
        cache.transcode_status().transcoding == 0
    })
    .await;
}

#[tokio::test]
async fn a_transcode_that_comes_out_short_is_discarded_for_a_retry() {
    let server = media_server().await;
    let transcoder = FakeTranscoder::ready();
    *transcoder.duration_ms.lock().unwrap() = Some(30_000);
    let rig = rig_over("flow-short", &server, Some(transcoder));
    let cache = &rig.cache;
    let ask = Ask {
        duration_ms: Some(180_000),
        ..Ask::default()
    };

    cache
        .ensure_cached(cache.request_for(URN, &ask, Priority::Playback, false))
        .await
        .unwrap();
    until("the pipeline to idle", || {
        cache.transcode_status().transcoding == 0 && !cache.incoming_file_path(URN).exists()
    })
    .await;

    assert!(!cache.is_cached(URN));
}

#[tokio::test]
async fn without_a_transcoder_raw_files_stay_and_the_status_says_so() {
    let server = media_server().await;
    let rig = rig_over("flow-no-transcoder", &server, None);
    let cache = &rig.cache;

    cache.ensure_cached(ask(cache, URN)).await.unwrap();

    let status = cache.transcode_status();
    assert_eq!(status.ffmpeg, TranscoderState::Unavailable);
    assert_eq!((status.incoming, status.clean), (1, 0));
    assert!(!cache.mp3_supported().await);
}

#[tokio::test]
async fn a_transcoder_that_becomes_ready_recovers_the_raw_files() {
    let server = media_server().await;
    let transcoder = FakeTranscoder::in_state(TranscoderState::Preparing);
    let rig = rig_over("flow-recover", &server, Some(transcoder.clone()));
    let cache = &rig.cache;
    cache.ensure_cached(ask(cache, URN)).await.unwrap();
    assert!(cache.resolve_clean_path(URN).is_none());

    transcoder.set_state(TranscoderState::Ready);
    cache.recover_incoming();
    until("the clean file", || cache.resolve_clean_path(URN).is_some()).await;
}

#[tokio::test]
async fn saving_offline_pins_the_track_and_shows_it_in_the_saved_slice() {
    let server = media_server().await;
    let rig = rig_over("flow-save", &server, None);
    let cache = &rig.cache;

    let request = cache.request_for(URN, &Ask::default(), Priority::Playback, true);
    let entry = cache.save_offline(request, false).await.unwrap();

    assert!(entry.pinned);
    assert_eq!(cache.saved.get().urns, [URN]);
    assert_eq!(cache.offline.kept_urns(), [URN]);

    assert!(cache.remove_cached(URN));
    assert!(cache.saved.get().urns.is_empty());
    assert!(cache.offline.kept_urns().is_empty());
}

#[tokio::test]
async fn a_refetch_replaces_the_saved_file() {
    let server = media_server().await;
    let rig = rig_over("flow-refetch", &server, None);
    let cache = &rig.cache;
    for refetch in [false, true] {
        let request = cache.request_for(URN, &Ask::default(), Priority::Playback, true);
        cache.save_offline(request, refetch).await.unwrap();
    }
    assert_eq!(server.count("/audio.bin"), 2);
    assert!(cache.is_pinned(URN));
}

#[tokio::test]
async fn a_bulk_run_downloads_pins_and_reports_through_its_slice() {
    let server = media_server().await;
    let rig = rig_over("flow-bulk", &server, None);
    let cache = &rig.cache;
    let entries = ["soundcloud:tracks:1", "soundcloud:tracks:2"]
        .map(|urn| Entry {
            urn: urn.into(),
            ask: Ask::default(),
        })
        .to_vec();
    cache.begin_bulk_cache("likes".into(), 2).unwrap();

    let finished = cache.run_bulk_cache(entries).await.unwrap();

    assert_eq!(
        (finished.done, finished.failed, finished.skipped),
        (2, 0, 0)
    );
    assert_eq!(cache.saved.get().urns.len(), 2);
    let shown = cache.bulk_view.get().finished.unwrap();
    assert_eq!((shown.scope.as_str(), shown.done), ("likes", 2));
}

#[tokio::test]
async fn an_upgrade_fetches_better_bytes_for_a_clean_file() {
    let server = media_server().await;
    let rig = rig_over("flow-upgrade", &server, Some(FakeTranscoder::ready()));
    let cache = &rig.cache;
    cached_clean_file(cache, URN, 180_000).await;

    let upgraded = cache.upgrade_cached(&ask(cache, URN)).await;

    assert!(upgraded);
    until("the better file", || {
        cache
            .resolve_clean_path(URN)
            .and_then(|path| read_meta(&path))
            .is_some_and(|meta| meta.quality == PlaybackQuality::Hq)
    })
    .await;
    assert!(!cache.upgrade_cached(&ask(cache, URN)).await);
}

#[tokio::test]
async fn an_export_goes_through_the_transcoder_and_skips_an_existing_file() {
    let rig = fixture_with(
        "flow-export",
        Default::default(),
        Some(FakeTranscoder::ready() as Arc<dyn Transcoder>),
    );
    let cache = &rig.cache;
    cached_clean_file(cache, URN, 180_000).await;
    let out = rig.dir.path().join("out");
    let tags = ExportTags::default();
    let export = async |name: &str| {
        cache
            .export_to_dir(
                Request::bare(URN),
                &out,
                name,
                None,
                ExportFormat::Mp3,
                &tags,
            )
            .await
    };

    let first = export("01 - A - b.mp3").await.unwrap();
    let second = export("01 - A - b.mp3").await.unwrap();

    assert!(!first.skipped && second.skipped);
    assert!(out.join("01 - A - b.mp3").exists());
    assert!(cache.mp3_supported().await);
    assert!(export("../x.mp3").await.is_err());
}

#[tokio::test]
async fn without_a_transcoder_an_export_keeps_the_source_format() {
    let rig = fixture_with("flow-export-plain", Default::default(), None);
    let cache = &rig.cache;
    cached_clean_file(cache, URN, 180_000).await;
    let dest = rig.dir.path().join("plain.m4a");
    let tags = ExportTags::default();

    cache
        .export_track(Request::bare(URN), &dest, None, ExportFormat::M4a, &tags)
        .await
        .unwrap();
    assert_eq!(std::fs::metadata(&dest).unwrap().len(), MIN_AUDIO_SIZE);

    let mp3 = cache
        .export_track(
            Request::bare(URN),
            &rig.dir.path().join("x.mp3"),
            None,
            ExportFormat::Mp3,
            &tags,
        )
        .await;
    assert!(mp3.unwrap_err().contains("mp3"));
}

#[tokio::test]
async fn a_cover_nobody_serves_fails_without_leaving_a_file() {
    let server = media_server().await;
    let rig = rig_over("flow-cover", &server, None);
    let dest = rig.dir.path().join("cover.jpg");

    let missing = rig
        .cache
        .save_cover(&[server.url("/none.jpg")], &dest)
        .await;

    assert_eq!(missing.unwrap_err(), "Cover is unavailable");
    assert!(!dest.exists());
}

#[tokio::test]
async fn a_failed_chain_reports_its_sources_and_leaves_no_progress_row() {
    let server = Server::start(|_| Reply::json(404, "{}")).await;
    let rig = rig_over("flow-fail", &server, None);
    rig.sign_in(true);
    let cache = &rig.cache;

    let failed = cache.ensure_cached(ask(cache, URN)).await.unwrap_err();

    assert!(failed.contains("api"), "{failed}");
    assert!(cache.downloads.ids().is_empty());
}
