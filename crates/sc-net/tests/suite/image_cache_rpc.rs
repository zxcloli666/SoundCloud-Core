use std::fs::{File, FileTimes};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use sc_app::{App, Body, Config, NoPicker, Opener, PortError, Ports, Request, Window};
use sc_net::file_lru::mark_used;
use sc_net::{ASSET_ROUTE, Net, NetConfig};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::time::Instant;

const UPSTREAM: &str = "https://images.scnative.dev";
const WAIT: Duration = Duration::from_secs(30);

struct NoPorts;

impl Window for NoPorts {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn set_fullscreen(&self, _: bool) -> Result<(), PortError> {
        Ok(())
    }
    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

impl Opener for NoPorts {
    fn open_url(&self, _: &str) -> Result<(), PortError> {
        Ok(())
    }
    fn reveal_path(&self, _: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

fn build_app(root: &Path, upstream: Option<String>) -> (App, Net) {
    let config = Config {
        version: "1.2.3".into(),
        data_dir: root.join("data"),
        cache_dir: root.join("cache"),
    };
    let mut net_config = NetConfig::new(&config.data_dir, &config.cache_dir);
    if let Some(upstream) = upstream {
        net_config.images_upstream = upstream;
    }
    let net = Net::new(net_config).unwrap();
    let ports = Ports {
        window: Arc::new(NoPorts),
        opener: Arc::new(NoPorts),
        picker: Arc::new(NoPicker),
    };
    let app = App::builder(config, Handle::current(), ports)
        .module(|app| sc_net::register(app, &net))
        .build();
    (app, net)
}

fn cache_key(url: &str) -> String {
    hex::encode(Sha256::digest(url.as_bytes()))
}

fn image_bytes(head: &[u8], total_len: usize, fill: u8) -> Vec<u8> {
    let mut bytes = head.to_vec();
    bytes.resize(total_len, fill);
    bytes
}

async fn start_image_server(
    body: Vec<u8>,
    content_type: &'static str,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    tokio::spawn(async move {
        let mut reply = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        reply.extend_from_slice(&body);
        while let Ok((mut socket, _)) = listener.accept().await {
            let reply = reply.clone();
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 2048];
                while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                seen.fetch_add(1, Ordering::SeqCst);
                let _ = socket.write_all(&reply).await;
            });
        }
    });
    (format!("http://{addr}"), hits)
}

async fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        if done() {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn write_aged(path: &Path, size: usize, age_secs: u64) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, vec![0x11u8; size]).unwrap();
    let at = SystemTime::now() - Duration::from_secs(age_secs);
    let times = FileTimes::new().set_accessed(at).set_modified(at);
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(times)
        .unwrap();
}

#[tokio::test]
async fn image_cache_rpcs_and_typescript_schema_are_registered() {
    let root = tempfile::tempdir().unwrap();
    let (app, _net) = build_app(root.path(), None);
    for method in [
        "image_cache.size",
        "image_cache.clear",
        "image_cache.enforce_limit",
    ] {
        assert!(app.has_method(method), "{method} is missing");
    }
    let ts = app.typescript();
    assert!(ts.contains("ImageCacheLimitArgs"), "{ts}");
    assert!(ts.contains("limit_mb: number"), "{ts}");
    assert!(ts.contains("\"image_cache.size\""), "{ts}");
    assert!(ts.contains("\"image_cache.clear\""), "{ts}");
    assert!(ts.contains("\"image_cache.enforce_limit\""), "{ts}");
}

#[tokio::test]
async fn image_cache_size_counts_fetched_images_and_assets_and_skips_tmp_files() {
    let root = tempfile::tempdir().unwrap();
    let png = image_bytes(
        &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
        2048,
        0x42,
    );
    let jpeg = image_bytes(
        &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46],
        1536,
        0x24,
    );
    let (upstream, hits) = start_image_server(png.clone(), "image/png").await;
    let (app, net) = build_app(root.path(), Some(upstream));

    let img_url = "https://i1.sndcdn.com/artworks-1-t500x500.png";
    let fetched = net.fetch_image(img_url).await;
    assert_eq!(fetched.status, 200);
    assert_eq!(fetched.content_type, "image/png");
    assert_eq!(fetched.data, png);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let img_key = cache_key(img_url);
    let shard = net.images().dir().join(&img_key[..2]);
    let img_path = shard.join(&img_key);
    wait_for("image file to land on disk", || {
        std::fs::metadata(&img_path).is_ok_and(|meta| meta.len() == png.len() as u64)
    })
    .await;

    let asset_url = "https://i1.sndcdn.com/wallpaper-1.jpg";
    let assets = net.asset_proxy().assets_dir();
    std::fs::write(assets.join(cache_key(asset_url)), &jpeg).unwrap();
    let encoded = BASE64.encode(serde_json::to_vec(&[asset_url, UPSTREAM]).unwrap());
    let served = app
        .serve(
            ASSET_ROUTE,
            Request {
                path: encoded,
                ..Request::default()
            },
        )
        .await;
    assert_eq!(served.status, 200);
    let Body::Bytes(served_bytes) = served.body else {
        panic!("asset route must return bytes");
    };
    assert_eq!(served_bytes, jpeg);

    std::fs::write(shard.join(".tmp-1-1"), vec![0u8; 500]).unwrap();
    std::fs::write(shard.join(format!("{img_key}.tmp-99-2")), vec![0u8; 600]).unwrap();
    std::fs::write(assets.join(".tmp-2-3"), vec![0u8; 700]).unwrap();

    let size = app.dispatch("image_cache.size", Value::Null).await.unwrap();
    assert_eq!(size, json!((png.len() + jpeg.len()) as u64));
}

#[tokio::test]
async fn enforce_limit_evicts_oldest_keeps_recently_used_and_prunes_empty_shards() {
    let root = tempfile::tempdir().unwrap();
    let (app, net) = build_app(root.path(), None);
    let chunk = 450 * 1024;
    let oldest_shard = net.images().dir().join("aa");
    let oldest = oldest_shard.join("oldest");
    let touched = net.images().dir().join("bb").join("touched");
    let newest = net.asset_proxy().assets_dir().join("newest");
    write_aged(&oldest, chunk, 300);
    write_aged(&touched, chunk, 200);
    write_aged(&newest, chunk, 100);
    mark_used(&touched);

    let dot_tmp = net.images().dir().join("bb").join(".tmp-1-1");
    let ext_tmp = net.asset_proxy().assets_dir().join("partial.tmp-1-2");
    std::fs::write(&dot_tmp, vec![0u8; 800 * 1024]).unwrap();
    std::fs::write(&ext_tmp, vec![0u8; 800 * 1024]).unwrap();

    let noop = app
        .dispatch("image_cache.enforce_limit", json!({"limit_mb": 0}))
        .await
        .unwrap();
    assert_eq!(noop, json!(0));
    assert!(oldest.exists());

    let before = app.dispatch("image_cache.size", Value::Null).await.unwrap();
    assert_eq!(before, json!((chunk * 3) as u64));

    let freed = app
        .dispatch("image_cache.enforce_limit", json!({"limit_mb": 1}))
        .await
        .unwrap();
    assert_eq!(freed, json!(chunk as u64));
    assert!(!oldest.exists());
    assert!(!oldest_shard.exists());
    assert!(touched.exists());
    assert!(newest.exists());
    assert!(dot_tmp.exists());
    assert!(ext_tmp.exists());

    let after = app.dispatch("image_cache.size", Value::Null).await.unwrap();
    assert_eq!(after, json!((chunk * 2) as u64));
}

#[tokio::test]
async fn clear_serializes_with_enforce_preserves_roots_and_allows_subsequent_fetches() {
    let root = tempfile::tempdir().unwrap();
    let png = image_bytes(
        &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
        4096,
        0x42,
    );
    let (upstream, hits) = start_image_server(png.clone(), "image/png").await;
    let (app, net) = build_app(root.path(), Some(upstream));

    for i in 0..6u8 {
        let shard = net.images().dir().join(format!("{i:02x}"));
        write_aged(
            &shard.join(format!("img-{i}")),
            400 * 1024,
            100 + u64::from(i),
        );
    }
    let asset = net.asset_proxy().assets_dir().join("asset-0");
    write_aged(&asset, 400 * 1024, 50);

    let (clear_res, trim_res) = tokio::join!(
        app.dispatch("image_cache.clear", Value::Null),
        app.dispatch("image_cache.enforce_limit", json!({"limit_mb": 1})),
    );
    clear_res.unwrap();
    trim_res.unwrap();

    assert!(net.images().dir().is_dir());
    assert!(net.asset_proxy().assets_dir().is_dir());
    assert_eq!(
        app.dispatch("image_cache.size", Value::Null).await.unwrap(),
        json!(0)
    );

    let target = "https://i1.sndcdn.com/after-clear.png";
    let fetched = net.fetch_image(target).await;
    assert_eq!(fetched.status, 200);
    assert_eq!(fetched.data, png);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let key = cache_key(target);
    let path = net.images().dir().join(&key[..2]).join(&key);
    wait_for("post-clear image write to land", || {
        std::fs::metadata(&path).is_ok_and(|meta| meta.len() == png.len() as u64)
    })
    .await;
    assert_eq!(
        app.dispatch("image_cache.size", Value::Null).await.unwrap(),
        json!(png.len() as u64)
    );
}
