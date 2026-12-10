use crate::common;

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use sc_api::testing::{Reply, Server};
use sc_api::{ApiError, Call};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

use common::{rig_at, session};

const HEAD: &str =
    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n";

fn chunk(text: &str) -> String {
    format!("{:x}\r\n{text}\r\n", text.len())
}

async fn read_head(socket: &mut TcpStream) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
        let read = socket.read(&mut buf).await.unwrap_or(0);
        if read == 0 {
            return;
        }
        raw.extend_from_slice(&buf[..read]);
    }
}

async fn raw<F, Fut>(script: F) -> (String, Arc<AtomicUsize>)
where
    F: Fn(TcpStream) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            read_head(&mut socket).await;
            seen.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(script(socket));
        }
    });
    (base, hits)
}

fn ok() -> Reply {
    Reply::json(200, r#"{"ok":true}"#)
}

#[tokio::test]
async fn chunks_arrive_in_order_before_the_server_is_done() {
    let gate = Arc::new(Notify::new());
    let held = gate.clone();
    let (main, _) = raw(move |mut socket| {
        let gate = held.clone();
        async move {
            let _ = socket.write_all(HEAD.as_bytes()).await;
            let _ = socket.write_all(chunk("data: 1\n\n").as_bytes()).await;
            gate.notified().await;
            let _ = socket.write_all(chunk("data: 2\n\n").as_bytes()).await;
            let _ = socket.write_all(b"0\r\n\r\n").await;
        }
    })
    .await;
    let rig = rig_at(&main, &main, &Server::closed().await);
    rig.api.set_session(session(false));

    let mut streaming = rig.api.stream(Call::post("/talk")).await.unwrap();
    assert_eq!(streaming.status, 200);
    let first = tokio::time::timeout(Duration::from_secs(5), streaming.body.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(&first[..], b"data: 1\n\n");
    gate.notify_one();
    let second = streaming.body.next().await.unwrap().unwrap();
    assert_eq!(&second[..], b"data: 2\n\n");
    assert!(streaming.body.next().await.is_none());
}

#[tokio::test]
async fn a_host_that_refuses_before_any_byte_hands_over_to_the_next() {
    let (main, main_hits) = raw(|mut socket| async move {
        let _ = socket.write_all(HEAD.as_bytes()).await;
        let _ = socket.write_all(chunk("data: main\n\n").as_bytes()).await;
        let _ = socket.write_all(b"0\r\n\r\n").await;
    })
    .await;
    let star = Server::closed().await;
    let rig = rig_at(&main, &star, &Server::closed().await);
    rig.api.set_session(session(true));

    let mut streaming = rig.api.stream(Call::post("/talk")).await.unwrap();
    let first = streaming.body.next().await.unwrap().unwrap();

    assert_eq!(&first[..], b"data: main\n\n");
    assert_eq!(main_hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_5xx_before_any_byte_hands_over_to_the_next() {
    let main = Server::start(|_| ok()).await;
    let star = Server::start(|_| Reply::json(503, r#"{"code":"unavailable"}"#)).await;
    let rig = rig_at(&main.base, &star.base, &Server::closed().await);
    rig.api.set_session(session(true));

    let mut streaming = rig.api.stream(Call::get("/talk")).await.unwrap();
    let first = streaming.body.next().await.unwrap().unwrap();

    assert_eq!(&first[..], br#"{"ok":true}"#);
    assert_eq!(star.count("/talk"), 1);
    assert_eq!(main.count("/talk"), 1);
}

#[tokio::test]
async fn a_refusal_comes_as_the_status_error_with_its_body() {
    let main = Server::start(|_| Reply::json(402, r#"{"code":"no_plan"}"#)).await;
    let rig = rig_at(&main.base, &main.base, &Server::closed().await);
    rig.api.set_session(session(false));

    let error = match rig.api.stream(Call::post("/talk")).await {
        Err(error) => error,
        Ok(_) => panic!("a 402 opened a stream"),
    };

    assert_eq!(error.status(), Some(402));
    assert_eq!(error.body(), r#"{"code":"no_plan"}"#);
}

#[tokio::test]
async fn bytes_after_the_first_byte_are_not_replayed_on_another_host() {
    let (star, star_hits) = raw(|mut socket| async move {
        let head = "HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n";
        let _ = socket.write_all(head.as_bytes()).await;
        let _ = socket.write_all(b"data: star\n\n").await;
    })
    .await;
    let main = Server::start(|_| ok()).await;
    let rig = rig_at(&main.base, &star, &Server::closed().await);
    rig.api.set_session(session(true));

    let mut streaming = rig.api.stream(Call::post("/talk")).await.unwrap();
    let first = streaming.body.next().await.unwrap().unwrap();
    assert_eq!(&first[..], b"data: star\n\n");
    let error = streaming.body.next().await.unwrap().unwrap_err();

    assert!(matches!(error, ApiError::Net { .. }), "{error}");
    assert!(streaming.body.next().await.is_none());
    assert_eq!(star_hits.load(Ordering::SeqCst), 1);
    assert!(main.hits().is_empty());
}

#[tokio::test]
async fn a_silent_stream_ends_with_a_timeout_error_after_the_stall() {
    let (main, _) = raw(|mut socket| async move {
        let _ = socket.write_all(HEAD.as_bytes()).await;
        let _ = socket.write_all(chunk("data: 1\n\n").as_bytes()).await;
        tokio::time::sleep(Duration::from_secs(30)).await;
    })
    .await;
    let rig = rig_at(&main, &main, &Server::closed().await);
    rig.api.set_session(session(false));

    let started = Instant::now();
    let call = Call::post("/talk").stall(Duration::from_millis(400));
    let mut streaming = rig.api.stream(call).await.unwrap();
    streaming.body.next().await.unwrap().unwrap();
    let error = streaming.body.next().await.unwrap().unwrap_err();

    assert!(matches!(error, ApiError::Net { .. }), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn dropping_the_stream_cancels_the_server_request() {
    let cut = Arc::new(AtomicBool::new(false));
    let seen = cut.clone();
    let (main, _) = raw(move |mut socket| {
        let seen = seen.clone();
        async move {
            let _ = socket.write_all(HEAD.as_bytes()).await;
            let piece = chunk(&"x".repeat(8192));
            while socket.write_all(piece.as_bytes()).await.is_ok() {}
            seen.store(true, Ordering::SeqCst);
        }
    })
    .await;
    let rig = rig_at(&main, &main, &Server::closed().await);
    rig.api.set_session(session(false));

    let mut streaming = rig.api.stream(Call::post("/talk")).await.unwrap();
    streaming.body.next().await.unwrap().unwrap();
    drop(streaming);

    let waited = Instant::now();
    while !cut.load(Ordering::SeqCst) && waited.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(cut.load(Ordering::SeqCst));
}

#[tokio::test]
async fn bytes_give_status_headers_and_body_in_routing_order() {
    let main =
        Server::start(|_| Reply::json(202, r#"{"id":"t-1"}"#).header("x-voice-revision", "r7"))
            .await;
    let star = Server::start(|_| Reply::html(502, "<html>Bad Gateway</html>")).await;
    let rig = rig_at(&main.base, &star.base, &Server::closed().await);
    rig.api.set_session(session(true));

    let reply = rig.api.bytes(Call::post("/speak")).await.unwrap();

    assert_eq!(reply.status, 202);
    assert_eq!(reply.header("X-Voice-Revision"), Some("r7"));
    assert_eq!(reply.body, br#"{"id":"t-1"}"#);
    assert_eq!(star.count("/speak"), 1);
    assert_eq!(main.count("/speak"), 1);
    assert_eq!(star.hits()[0].header("x-session-id"), Some("star-token"));
}

#[tokio::test]
async fn bytes_keep_a_silent_status_as_the_error() {
    let main = Server::start(|_| Reply::json(404, r#"{"code":"gone"}"#)).await;
    let rig = rig_at(&main.base, &main.base, &Server::closed().await);
    rig.api.set_session(session(false));

    let error = rig
        .api
        .bytes(Call::get("/speak/x").silent(&[404]))
        .await
        .unwrap_err();

    assert_eq!(error.status(), Some(404));
}
