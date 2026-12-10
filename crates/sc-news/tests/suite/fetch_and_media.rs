use crate::common;

use std::fs;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use common::{
    DirectServer, MirrorServer, NOW_MS, PNG_BYTES, REV, Rig, TestClock, WEBP_BYTES, closed_base,
    make_index, make_item, sha256_hex, wait_until,
};
use sc_app::{Body, Request};
use sc_news::{NEWS_MEDIA_ROUTE, NEWS_MEDIA_URL_PREFIX};
use serde_json::json;
use tempfile::TempDir;

fn header<'a>(resp: &'a sc_app::Response, name: &str) -> Option<&'a str> {
    resp.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn body_bytes(resp: &sc_app::Response) -> &[u8] {
    match &resp.body {
        Body::Bytes(bytes) => bytes,
        Body::Stream(_) => panic!("news media answers are bytes"),
    }
}

#[tokio::test]
async fn fetches_via_mirror_caches_media_and_serves_route_safely() {
    let dir = TempDir::new().unwrap();
    let mirror = MirrorServer::start().await;
    let dead_direct = closed_base();
    let webp_hash = sha256_hex(WEBP_BYTES);

    let mut item = make_item(
        "launch-hero",
        "announce",
        "2026-12-01T12:00:00Z",
        "launch-hero-v1",
        "Launch hero",
        "Check out the hero.",
    );
    item["media"] = json!([{
        "path": "media/hero.webp",
        "sha256": webp_hash,
        "size": WEBP_BYTES.len(),
        "width": 640,
        "height": 360,
        "role": "hero",
        "alt": { "en": "Hero banner" }
    }]);
    let index = make_index(REV, vec![item], vec![]);

    let idx_url = format!("{dead_direct}/refs/heads/news-dist/v1/index.json");
    let media_url = format!("{dead_direct}/{REV}/news/launch-hero/media/hero.webp");
    mirror.put_target(&idx_url, serde_json::to_vec(&index).unwrap());
    mirror.put_target(&media_url, WEBP_BYTES);

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &dead_direct,
        &mirror.base,
        |cfg| cfg.clock = clock,
        |_| {},
    )
    .await;

    rig.news.refresh(true).await;

    let expected_url = format!("{NEWS_MEDIA_URL_PREFIX}{webp_hash}.webp");
    wait_until("media cached and published", || {
        rig.news
            .announcement()
            .item
            .as_ref()
            .and_then(|a| a.media.first())
            .and_then(|m| m.url.as_deref())
            == Some(expected_url.as_str())
    })
    .await;

    assert!(dir.path().join("news/index.json").exists());
    let media_file = dir.path().join(format!("news/media/{webp_hash}.webp"));
    assert_eq!(fs::read(&media_file).unwrap(), WEBP_BYTES);

    let reqs = mirror.requests();
    assert!(reqs.contains(&format!("/x-target/{}", BASE64.encode(idx_url.as_bytes()))));
    assert!(reqs.contains(&format!(
        "/x-target/{}",
        BASE64.encode(media_url.as_bytes())
    )));

    let ok = rig
        .app
        .serve(
            NEWS_MEDIA_ROUTE,
            Request {
                path: format!("{webp_hash}.webp"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(ok.status, 200);
    assert_eq!(header(&ok, "content-type"), Some("image/webp"));
    assert_eq!(
        header(&ok, "cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(body_bytes(&ok), WEBP_BYTES);

    let traversal = rig
        .app
        .serve(
            NEWS_MEDIA_ROUTE,
            Request {
                path: "../index.json".to_owned(),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(traversal.status, 400);

    let encoded_traversal = rig
        .app
        .serve(
            NEWS_MEDIA_ROUTE,
            Request {
                path: "%2e%2e%2findex.json".to_owned(),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(encoded_traversal.status, 400);

    let unknown = rig
        .app
        .serve(
            NEWS_MEDIA_ROUTE,
            Request {
                path: "not-a-sha.webp".to_owned(),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(unknown.status, 404);

    rig.shutdown().await;
}

#[tokio::test]
async fn direct_fallback_rejects_hash_mismatch_and_spoofed_magic_bytes() {
    let dir = TempDir::new().unwrap();
    let direct = DirectServer::start().await;
    let dead_mirror = closed_base();

    let bad_hash_expected = sha256_hex(b"expected-webp");
    let spoofed_html = b"<html><body>not an image</body></html>";
    let spoofed_hash = sha256_hex(spoofed_html);
    let good_png_hash = sha256_hex(PNG_BYTES);

    let mut item = make_item(
        "media-checks",
        "chat",
        "2026-12-01T10:00:00Z",
        "media-checks-v1",
        "Media checks",
        "Checking media verification.",
    );
    item["media"] = json!([
        {
            "path": "media/wrong.webp",
            "sha256": bad_hash_expected,
            "size": 100,
            "width": 100,
            "height": 100,
            "role": "inline"
        },
        {
            "path": "media/spoof.webp",
            "sha256": spoofed_hash,
            "size": spoofed_html.len(),
            "width": 100,
            "height": 100,
            "role": "inline"
        },
        {
            "path": "media/real.png",
            "sha256": good_png_hash,
            "size": PNG_BYTES.len(),
            "width": 100,
            "height": 100,
            "role": "cover"
        }
    ]);
    direct.set_index(&make_index(REV, vec![item], vec![]));
    direct.put(
        &format!("{REV}/news/media-checks/media/wrong.webp"),
        WEBP_BYTES,
    );
    direct.put(
        &format!("{REV}/news/media-checks/media/spoof.webp"),
        spoofed_html.as_slice(),
    );
    direct.put(
        &format!("{REV}/news/media-checks/media/real.png"),
        PNG_BYTES,
    );

    let clock = TestClock::new(NOW_MS);
    let rig = Rig::start(
        dir.path(),
        "9.1.0",
        &direct.base,
        &dead_mirror,
        |cfg| cfg.clock = clock,
        |_| {},
    )
    .await;
    rig.news.refresh(true).await;

    let good_url = format!("{NEWS_MEDIA_URL_PREFIX}{good_png_hash}.png");
    wait_until("valid png cached", || {
        rig.news
            .feed()
            .items
            .first()
            .and_then(|msg| msg.media.get(2))
            .and_then(|m| m.url.as_deref())
            == Some(good_url.as_str())
    })
    .await;

    let media = &rig.news.feed().items[0].media;
    assert_eq!(media[0].url, None);
    assert_eq!(media[1].url, None);
    assert_eq!(media[2].url.as_deref(), Some(good_url.as_str()));
    assert!(
        !dir.path()
            .join(format!("news/media/{bad_hash_expected}.webp"))
            .exists()
    );
    assert!(
        !dir.path()
            .join(format!("news/media/{spoofed_hash}.webp"))
            .exists()
    );
    assert!(
        dir.path()
            .join(format!("news/media/{good_png_hash}.png"))
            .exists()
    );

    rig.shutdown().await;
}
