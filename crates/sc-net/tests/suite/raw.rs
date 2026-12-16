use crate::raw_common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use raw_common::{DirectServer, MirrorServer, Reply, closed_base, make_net, sha256_hex};
use sc_net::{RawFetchError, RawFetcher};

#[tokio::test]
async fn mirror_succeeds_when_direct_is_closed_and_records_encoded_path() {
    let dir = tempfile::tempdir().unwrap();
    let mirror = MirrorServer::start().await;
    let dead_direct = closed_base();
    let body = b"hello from mirror";
    let hash = sha256_hex(body);
    let url = format!("{dead_direct}/refs/heads/news-dist/v1/index.json");
    mirror.put_target(&url, Reply::ok(body.to_vec()));

    let fetcher = RawFetcher::new(make_net(dir.path(), &mirror.base), &dead_direct);
    let got = fetcher.fetch(&url, 1024, Some(&hash)).await.unwrap();
    assert_eq!(got, body);
    assert_eq!(
        mirror.requests(),
        vec![format!("/x-target/{}", BASE64.encode(url.as_bytes()))]
    );
}

#[tokio::test]
async fn falls_back_to_direct_when_mirror_is_closed_500_or_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let direct = DirectServer::start().await;
    let body = b"trusted direct bytes";
    let hash = sha256_hex(body);
    let path = "refs/heads/news-dist/v1/index.json";
    direct.put(path, Reply::ok(body.to_vec()));
    let url = format!("{}/{path}", direct.base);

    let closed_mirror = closed_base();
    let fetcher = RawFetcher::new(make_net(dir.path(), &closed_mirror), &direct.base);
    assert_eq!(fetcher.fetch(&url, 1024, Some(&hash)).await.unwrap(), body);

    let mirror = MirrorServer::start().await;
    mirror.put_target(&url, Reply::status(500));
    let fetcher_500 = RawFetcher::new(make_net(dir.path(), &mirror.base), &direct.base);
    assert_eq!(
        fetcher_500.fetch(&url, 1024, Some(&hash)).await.unwrap(),
        body
    );

    mirror.put_target(&url, Reply::ok(b"tampered bytes".to_vec()));
    let fetcher_corrupt = RawFetcher::new(make_net(dir.path(), &mirror.base), &direct.base);
    assert_eq!(
        fetcher_corrupt
            .fetch(&url, 1024, Some(&hash))
            .await
            .unwrap(),
        body
    );
    assert!(
        mirror
            .requests()
            .contains(&format!("/x-target/{}", BASE64.encode(url.as_bytes())))
    );
}

#[tokio::test]
async fn rejects_oversized_non_2xx_and_hash_mismatch_on_both_paths() {
    let dir = tempfile::tempdir().unwrap();
    let direct = DirectServer::start().await;
    let mirror = MirrorServer::start().await;

    let advertised_url = format!("{}/big-header", direct.base);
    let big_header = Reply {
        status: 200,
        body: vec![b'a'; 2048],
        advertised_len: Some(2048),
        chunked: false,
    };
    direct.put("big-header", big_header.clone());
    mirror.put_target(&advertised_url, big_header);

    let streamed_url = format!("{}/big-chunked", direct.base);
    let big_chunked = Reply {
        status: 200,
        body: vec![b'x'; 512],
        advertised_len: None,
        chunked: true,
    };
    direct.put("big-chunked", big_chunked.clone());
    mirror.put_target(&streamed_url, big_chunked);

    let missing_url = format!("{}/missing", direct.base);
    direct.put("missing", Reply::status(404));
    mirror.put_target(&missing_url, Reply::status(503));

    let bad_hash_url = format!("{}/bad-hash", direct.base);
    direct.put("bad-hash", Reply::ok(b"actual".to_vec()));
    mirror.put_target(&bad_hash_url, Reply::ok(b"mirror-actual".to_vec()));

    let fetcher = RawFetcher::new(make_net(dir.path(), &mirror.base), &direct.base);
    assert_eq!(
        fetcher.fetch(&advertised_url, 128, None).await,
        Err(RawFetchError::TooLarge)
    );
    assert_eq!(
        fetcher.fetch(&streamed_url, 128, None).await,
        Err(RawFetchError::TooLarge)
    );
    assert_eq!(
        fetcher.fetch(&missing_url, 128, None).await,
        Err(RawFetchError::Http(404))
    );
    assert_eq!(
        fetcher
            .fetch(&bad_hash_url, 128, Some(&sha256_hex(b"expected")))
            .await,
        Err(RawFetchError::HashMismatch)
    );
}

#[tokio::test]
async fn mirror_url_only_wraps_urls_under_raw_base() {
    let dir = tempfile::tempdir().unwrap();
    let fetcher = RawFetcher::new(
        make_net(dir.path(), "http://127.0.0.1:9999/"),
        "http://127.0.0.1:8080/",
    );
    let url = "http://127.0.0.1:8080/refs/heads/news-dist/v1/index.json";
    assert_eq!(
        fetcher.mirror_url(url),
        Some(format!(
            "http://127.0.0.1:9999/x-target/{}",
            BASE64.encode(url.as_bytes())
        ))
    );
    assert_eq!(fetcher.mirror_url("http://127.0.0.1:80801/other"), None);
    assert_eq!(fetcher.mirror_url("https://example.com/news.json"), None);
}
