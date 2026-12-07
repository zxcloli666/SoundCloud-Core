use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::{Gate, Reply, Server};

async fn get_once(base: &str, path: &str) -> String {
    let addr = base.trim_start_matches("http://");
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut resp = Vec::new();
    let _ = s.read_to_end(&mut resp).await;
    String::from_utf8_lossy(&resp).into_owned()
}

#[tokio::test]
async fn unrecorded_server_serves_without_retaining_hits() {
    let server = Server::start_unrecorded(|_| Reply::json(200, r#"{"ok":true}"#)).await;
    for i in 0..20 {
        let body = get_once(&server.base, &format!("/ping/{i}")).await;
        assert!(body.contains(r#"{"ok":true}"#));
    }
    assert!(server.hits().is_empty());
    assert_eq!(server.count("/ping/0"), 0);
}

#[tokio::test]
async fn server_times_out_hung_reads_and_caps_long_poll() {
    let gate = Gate::closed();
    let held = gate.clone();
    let server = Server::start_inner(
        move |hit| {
            if hit.path == "/poll" {
                Reply::json(200, r#"{"poll":true}"#).until(&held)
            } else {
                Reply::json(200, "{}")
            }
        },
        false,
        Duration::from_millis(60),
        Duration::from_millis(80),
    )
    .await;

    let addr = server.base.trim_start_matches("http://");
    let mut hung = TcpStream::connect(addr).await.unwrap();
    hung.write_all(b"GET /partial HTTP/1.1\r\n").await.unwrap();
    let mut buf = [0u8; 16];
    let closed = tokio::time::timeout(Duration::from_secs(1), hung.read(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(closed, 0);

    let polled = tokio::time::timeout(Duration::from_secs(1), get_once(&server.base, "/poll"))
        .await
        .unwrap();
    assert!(polled.contains(r#"{"poll":true}"#));
}
