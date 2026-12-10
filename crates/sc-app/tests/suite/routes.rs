use crate::common;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::{TryStreamExt, stream};
use sc_app::{App, Body, Chunks, Request, Response, Span};

const LEN: u8 = 100;

fn files(dir: PathBuf) -> impl FnOnce(&mut sc_app::Builder) {
    move |app| {
        app.route("files", move |_, request: Request| {
            let path = dir.join(&request.path);
            async move { Response::file(&path, "video/mp4", request.header("range")).await }
        });
    }
}

fn echo(app: &mut sc_app::Builder) {
    app.route("echo", |_, request: Request| async move {
        let text = format!(
            "{}|{}|{}",
            request.path,
            request.query,
            request.header("X-Asked").unwrap_or("-")
        );
        Response::bytes("text/plain", text).header("Cache-Control", "no-store")
    });
}

async fn app_with_file() -> (App, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("clip.mp4"), (0..LEN).collect::<Vec<u8>>()).unwrap();
    std::fs::write(dir.path().join("empty.mp4"), b"").unwrap();
    std::fs::create_dir(dir.path().join("folder")).unwrap();
    let app = common::builder(&Arc::default())
        .module(files(dir.path().to_owned()))
        .build();
    (app, dir)
}

fn ranged(path: &str, range: Option<&str>) -> Request {
    Request {
        path: path.to_owned(),
        headers: range
            .map(|range| vec![("range".to_owned(), range.to_owned())])
            .unwrap_or_default(),
        ..Request::default()
    }
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response
        .headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

async fn body(response: Response) -> Vec<u8> {
    match response.body {
        Body::Bytes(bytes) => bytes.to_vec(),
        Body::Stream(chunks) => chunks
            .try_fold(Vec::new(), |mut all, chunk| async move {
                all.extend_from_slice(&chunk);
                Ok(all)
            })
            .await
            .unwrap(),
    }
}

#[tokio::test]
async fn a_module_route_gets_its_path_query_and_headers() {
    let app = common::builder(&Arc::default()).module(echo).build();
    let request = Request {
        path: "a/b c".into(),
        query: "x=1&y=2".into(),
        headers: vec![("x-asked".into(), "yes".into())],
    };
    let response = app.serve("echo", request).await;
    assert_eq!(response.status, 200);
    assert_eq!(header(&response, "content-type"), Some("text/plain"));
    assert_eq!(header(&response, "cache-control"), Some("no-store"));
    assert_eq!(body(response).await, b"a/b c|x=1&y=2|yes");
}

#[tokio::test]
async fn an_unknown_route_is_404() {
    let app = common::builder(&Arc::default()).module(echo).build();
    let response = app.serve("nope", Request::default()).await;
    assert_eq!(response.status, 404);
    assert!(body(response).await.is_empty());
}

#[tokio::test]
async fn a_path_that_climbs_up_never_reaches_the_module() {
    let app = common::builder(&Arc::default()).module(echo).build();
    for path in ["..", "../secret", "a/../../secret", "a\\..\\secret"] {
        let response = app.serve("echo", ranged(path, None)).await;
        assert_eq!(response.status, 400, "{path}");
    }
    let dotted = app.serve("echo", ranged("a..b/..c", None)).await;
    assert_eq!(dotted.status, 200);
}

#[tokio::test]
#[should_panic(expected = "bad route prefix")]
async fn a_route_prefix_is_one_name_segment() {
    common::builder(&Arc::default()).module(|app| {
        app.route("video/hd", |_, _| async { Response::new(200) });
    });
}

#[tokio::test]
#[should_panic(expected = "route echo registered twice")]
async fn a_route_prefix_is_taken_once() {
    common::builder(&Arc::default()).module(echo).module(echo);
}

#[tokio::test]
async fn a_file_without_range_is_whole() {
    let (app, _dir) = app_with_file().await;
    let response = app.serve("files", ranged("clip.mp4", None)).await;
    assert_eq!(response.status, 200);
    assert_eq!(header(&response, "content-type"), Some("video/mp4"));
    assert_eq!(header(&response, "content-length"), Some("100"));
    assert_eq!(header(&response, "accept-ranges"), Some("bytes"));
    assert_eq!(header(&response, "content-range"), None);
    assert_eq!(body(response).await, (0..LEN).collect::<Vec<u8>>());
}

#[tokio::test]
async fn a_file_range_is_206_with_its_slice() {
    let (app, _dir) = app_with_file().await;
    let cases = [
        ("bytes=10-19", "bytes 10-19/100", 10..20),
        ("bytes=90-", "bytes 90-99/100", 90..100),
        ("bytes=-30", "bytes 70-99/100", 70..100),
        ("bytes=95-500", "bytes 95-99/100", 95..100),
    ];
    for (range, content_range, slice) in cases {
        let response = app.serve("files", ranged("clip.mp4", Some(range))).await;
        assert_eq!(response.status, 206, "{range}");
        assert_eq!(header(&response, "content-range"), Some(content_range));
        let count = slice.len().to_string();
        assert_eq!(header(&response, "content-length"), Some(count.as_str()));
        assert_eq!(body(response).await, slice.collect::<Vec<u8>>(), "{range}");
    }
}

#[tokio::test]
async fn several_ranges_or_a_broken_one_get_the_whole_file() {
    let (app, _dir) = app_with_file().await;
    for range in ["bytes=0-1,5-6", "bytes=abc", "items=0-1", "bytes=20-10"] {
        let response = app.serve("files", ranged("clip.mp4", Some(range))).await;
        assert_eq!(response.status, 200, "{range}");
        assert_eq!(body(response).await.len(), 100, "{range}");
    }
}

#[tokio::test]
async fn a_range_past_the_end_is_416() {
    let (app, _dir) = app_with_file().await;
    for range in ["bytes=100-", "bytes=200-300", "bytes=-0"] {
        let response = app.serve("files", ranged("clip.mp4", Some(range))).await;
        assert_eq!(response.status, 416, "{range}");
        assert_eq!(header(&response, "content-range"), Some("bytes */100"));
        assert!(body(response).await.is_empty());
    }
    let empty = app
        .serve("files", ranged("empty.mp4", Some("bytes=0-")))
        .await;
    assert_eq!(empty.status, 416);
    assert_eq!(header(&empty, "content-range"), Some("bytes */0"));
}

#[tokio::test]
async fn an_empty_file_is_an_empty_200() {
    let (app, _dir) = app_with_file().await;
    let response = app.serve("files", ranged("empty.mp4", None)).await;
    assert_eq!(response.status, 200);
    assert_eq!(header(&response, "content-length"), Some("0"));
    assert!(body(response).await.is_empty());
}

#[tokio::test]
async fn a_missing_file_or_a_folder_is_404() {
    let (app, _dir) = app_with_file().await;
    for path in ["missing.mp4", "folder"] {
        let response = app.serve("files", ranged(path, Some("bytes=0-"))).await;
        assert_eq!(response.status, 404, "{path}");
    }
}

#[tokio::test]
async fn a_range_over_many_chunks_reads_every_byte() {
    let (app, dir) = app_with_file().await;
    let data = (0..600_000u32)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<u8>>();
    std::fs::write(dir.path().join("long.mp4"), &data).unwrap();
    let response = app
        .serve("files", ranged("long.mp4", Some("bytes=100000-500000")))
        .await;
    assert_eq!(response.status, 206);
    assert_eq!(
        header(&response, "content-range"),
        Some("bytes 100000-500000/600000")
    );
    assert_eq!(body(response).await, &data[100_000..=500_000]);
}

fn counted(from: u8, to: u8) -> Chunks {
    let chunks = (from..to)
        .collect::<Vec<u8>>()
        .chunks(7)
        .map(|chunk| Ok::<_, io::Error>(Bytes::copy_from_slice(chunk)))
        .collect::<Vec<_>>();
    Box::pin(stream::iter(chunks))
}

#[tokio::test]
async fn a_stream_body_is_sent_as_it_comes() {
    let response = Response::stream("application/octet-stream", counted(0, 50));
    assert_eq!(response.status, 200);
    assert_eq!(header(&response, "content-length"), None);
    assert_eq!(body(response).await, (0..50).collect::<Vec<u8>>());
}

#[tokio::test]
async fn a_stream_can_answer_a_range_of_its_own_source() {
    let span = Span::of(Some("bytes=20-29"), 100).unwrap();
    let start = span.start as u8;
    let end = (span.start + span.count) as u8;
    let response = Response::span(span, "video/mp4", counted(start, end));
    assert_eq!(response.status, 206);
    assert_eq!(header(&response, "content-range"), Some("bytes 20-29/100"));
    assert_eq!(header(&response, "content-length"), Some("10"));
    assert_eq!(body(response).await, (20..30).collect::<Vec<u8>>());
    let refused = Response::unsatisfiable(100);
    assert_eq!(refused.status, 416);
    assert_eq!(header(&refused, "content-range"), Some("bytes */100"));
}
