use std::path::Path;
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use sc_app::{App, Body, Config, NoPicker, Opener, PortError, Ports, Request, Response, Window};
use sc_net::{ASSET_ROUTE, IMAGE_ROUTE, Net, NetConfig};
use sha2::{Digest, Sha256};
use tokio::runtime::Handle;

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46];
const UPSTREAM: &str = "https://images.scnative.dev";

struct NoWindow;

impl Window for NoWindow {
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

struct NoOpener;

impl Opener for NoOpener {
    fn open_url(&self, _: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn reveal_path(&self, _: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

fn app(root: &Path) -> App {
    let config = Config {
        version: "1.2.3".into(),
        data_dir: root.join("data"),
        cache_dir: root.join("cache"),
    };
    let net = Net::new(NetConfig::new(&config.data_dir, &config.cache_dir)).unwrap();
    let ports = Ports {
        window: Arc::new(NoWindow),
        opener: Arc::new(NoOpener),
        picker: Arc::new(NoPicker),
    };
    App::builder(config, Handle::current(), ports)
        .module(|app| sc_net::register(app, &net))
        .build()
}

fn key(url: &str) -> String {
    hex::encode(Sha256::digest(url.as_bytes()))
}

fn payload(parts: &[&str]) -> String {
    BASE64.encode(serde_json::to_vec(parts).unwrap())
}

fn asked(path: String) -> Request {
    Request {
        path,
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

fn bytes(response: &Response) -> &[u8] {
    match &response.body {
        Body::Bytes(bytes) => bytes,
        Body::Stream(_) => panic!("image answers are whole"),
    }
}

#[tokio::test]
async fn a_cached_image_is_served_from_disk() {
    let root = tempfile::tempdir().unwrap();
    let app = app(root.path());
    let target = "https://i1.sndcdn.com/artworks-1-t500x500.jpg";
    let key = key(target);
    let dir = root.path().join("data").join("images").join(&key[..2]);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(&key), JPEG).unwrap();

    let response = app
        .serve(IMAGE_ROUTE, asked(payload(&[target, UPSTREAM])))
        .await;
    assert_eq!(response.status, 200);
    assert_eq!(header(&response, "content-type"), Some("image/jpeg"));
    assert_eq!(
        header(&response, "cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(header(&response, "access-control-allow-origin"), None);
    assert_eq!(bytes(&response), JPEG);
}

#[tokio::test]
async fn a_cached_asset_is_served_from_disk() {
    let root = tempfile::tempdir().unwrap();
    let app = app(root.path());
    let target = "https://i1.sndcdn.com/wallpaper.jpg";
    let assets = root.path().join("cache").join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join(key(target)), JPEG).unwrap();

    let response = app
        .serve(ASSET_ROUTE, asked(payload(&[target, UPSTREAM])))
        .await;
    assert_eq!(response.status, 200);
    assert_eq!(header(&response, "content-type"), Some("image/jpeg"));
    assert_eq!(bytes(&response), JPEG);
}

#[tokio::test]
async fn bad_payloads_are_refused_and_not_cached() {
    let root = tempfile::tempdir().unwrap();
    let app = app(root.path());
    let foreign = payload(&["https://i1.sndcdn.com/a.jpg", "https://evil.example/"]);
    let cases = [
        (IMAGE_ROUTE, "!!!not-base64!!!".to_owned(), 400),
        (ASSET_ROUTE, "!!!not-base64!!!".to_owned(), 400),
        (IMAGE_ROUTE, BASE64.encode("{}"), 400),
        (IMAGE_ROUTE, payload(&["https://i1.sndcdn.com/a.jpg"]), 400),
        (IMAGE_ROUTE, foreign.clone(), 403),
        (ASSET_ROUTE, foreign, 403),
        (
            IMAGE_ROUTE,
            payload(&["https://localhost/a.png", UPSTREAM]),
            403,
        ),
    ];
    for (route, path, status) in cases {
        let response = app.serve(route, asked(path.clone())).await;
        assert_eq!(response.status, status, "{route} {path}");
        assert_eq!(header(&response, "content-type"), Some("text/plain"));
        assert_eq!(header(&response, "cache-control"), Some("no-store"));
    }
}

#[tokio::test]
async fn register_provides_the_net() {
    let root = tempfile::tempdir().unwrap();
    let app = app(root.path());
    let net = app.state::<Net>();
    assert!(net.images().dir().ends_with("images"));
}
