use std::path::Path;

use bytes::Bytes;
use futures_util::StreamExt;
use sc_app::{App, Body, Change, Request, Response};
use sc_model::{Track, TrackVideo, User};
use sc_video::{NOW_KEY, SYNC_KEY, Video, VideoCache, VideoNow, VideoSync, file_name};

use crate::common::Harness;

pub fn seed_cached(h: &Harness, url: &str) {
    let cache = h.video.cache();
    std::fs::write(cache.dir().join(file_name(url)), vec![1u8; 64]).unwrap();
}

pub fn track(id: i64, duration_ms: u32, videos: Vec<TrackVideo>) -> Track {
    Track {
        id,
        urn: format!("soundcloud:tracks:{id}"),
        title: format!("Track {id}"),
        duration: duration_ms,
        full_duration: None,
        artwork_url: None,
        permalink_url: None,
        waveform_url: None,
        genre: None,
        tag_list: None,
        description: None,
        language: None,
        release_year: None,
        release_date: None,
        created_at: None,
        last_modified: None,
        sharing: None,
        comment_count: None,
        playback_count: None,
        likes_count: None,
        favoritings_count: None,
        reposts_count: None,
        user_favorite: None,
        user_superlike: None,
        access: None,
        policy: None,
        publisher_metadata: None,
        user: User {
            id: 1,
            urn: "soundcloud:users:1".into(),
            username: "artist".into(),
            avatar_url: None,
            banner_url: None,
            permalink_url: None,
            verified: None,
            country_code: None,
            city: None,
            description: None,
            followers_count: None,
            followings_count: None,
            track_count: None,
            playlist_count: None,
            public_favorites_count: None,
            likes_count: None,
        },
        enrichment: None,
        highlight: None,
        videos: Some(videos),
        scd_meta: None,
    }
}

pub fn vid(kind: &str, url: String, offset_ms: i64, looped: bool) -> TrackVideo {
    TrackVideo {
        kind: kind.into(),
        url,
        offset_ms,
        r#loop: looped,
    }
}

pub async fn wait_now(app: &App, pred: impl Fn(&VideoNow) -> bool) -> VideoNow {
    let mut rx = app.store().bus().subscribe();
    let current = app.state::<Video>().now();
    if pred(&current) {
        return current;
    }
    loop {
        match rx.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == NOW_KEY => {
                let value = app.state::<Video>().now();
                if pred(&value) {
                    return value;
                }
            }
            Ok(_) => {}
            Err(_) => {
                let value = app.state::<Video>().now();
                if pred(&value) {
                    return value;
                }
            }
        }
    }
}

pub async fn wait_sync(app: &App, pred: impl Fn(&VideoSync) -> bool) -> VideoSync {
    let mut rx = app.store().bus().subscribe();
    let current = app.state::<Video>().sync();
    if pred(&current) {
        return current;
    }
    loop {
        match rx.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == SYNC_KEY => {
                let value = app.state::<Video>().sync();
                if pred(&value) {
                    return value;
                }
            }
            Ok(_) => {}
            Err(_) => {
                let value = app.state::<Video>().sync();
                if pred(&value) {
                    return value;
                }
            }
        }
    }
}

pub async fn read_body(response: Response) -> Vec<u8> {
    match response.body {
        Body::Bytes(data) => data.to_vec(),
        Body::Stream(mut chunks) => {
            let mut out = Vec::new();
            while let Some(chunk) = chunks.next().await {
                let bytes: Bytes = chunk.unwrap();
                out.extend_from_slice(&bytes);
            }
            out
        }
    }
}

pub async fn serve_video(app: &App, path: &str, range: Option<&str>) -> Response {
    let headers = range
        .map(|value| vec![("range".into(), value.into())])
        .unwrap_or_default();
    app.serve(
        sc_video::VIDEO_ROUTE,
        Request {
            path: path.into(),
            query: String::new(),
            headers,
        },
    )
    .await
}

pub async fn wait_disk(cache: &VideoCache, pred: impl Fn(&Path) -> bool) {
    let mut rx = cache.commits();
    if pred(cache.dir()) {
        return;
    }
    while rx.changed().await.is_ok() {
        if pred(cache.dir()) {
            return;
        }
    }
}

pub fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}
