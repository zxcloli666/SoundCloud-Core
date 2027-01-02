mod disk;
pub mod maintenance;

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use futures_util::stream::{FuturesUnordered, StreamExt};
use percent_encoding::percent_decode_str;
use tokio::fs;
use wreq::Method;
use wreq::header::HeaderMap;

pub(crate) use self::disk::spawn_mark_used;
use self::disk::{cache_key, cache_path, write_atomic};
use crate::attempt::Role;
use crate::constants::{is_domain_whitelisted, is_image_upstream};
use crate::edge::{self, Edge, Hop, Tier};
use crate::pro::ProClient;
use crate::proxy::{extract_host, sniff_content_type};
use crate::traced::Tracer;

const SOURCE: &str = "image";
const FOLLOW: bool = false;
pub const DEFAULT_UPSTREAM: &str = "https://images.scnative.dev";
const HEDGE_DELAY: Duration = Duration::from_millis(300);

pub struct ImageResult {
    pub status: u16,
    pub content_type: String,
    pub data: Vec<u8>,
}

#[derive(Clone)]
pub struct ImageCache {
    dir: PathBuf,
    client: wreq::Client,
    pro: ProClient,
    edge: Edge,
    tracer: Tracer,
    upstream: String,
}

impl ImageCache {
    pub fn new(
        dir: PathBuf,
        client: wreq::Client,
        pro: ProClient,
        edge: Edge,
        tracer: Tracer,
        upstream: String,
    ) -> Self {
        Self {
            dir,
            client,
            pro,
            edge,
            tracer,
            upstream,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn upstream(&self) -> &str {
        &self.upstream
    }

    pub async fn handle(&self, encoded: &str) -> ImageResult {
        let payload = match decode_payload(encoded) {
            Ok(p) => p,
            Err(r) => return r,
        };
        let target_url = match payload.first() {
            Some(s) if !s.is_empty() => s.as_str(),
            _ => return text_error(400, b"missing target"),
        };
        self.fetch(target_url, &payload[1..]).await
    }

    pub async fn fetch_default(&self, target_url: &str) -> ImageResult {
        self.fetch_through(target_url, std::slice::from_ref(&self.upstream))
            .await
    }

    pub async fn fetch(&self, target_url: &str, upstreams: &[String]) -> ImageResult {
        if upstreams.is_empty() {
            return text_error(400, b"missing upstream");
        }
        if !upstreams.iter().all(|upstream| is_image_upstream(upstream)) {
            return text_error(403, b"upstream not allowed");
        }
        self.fetch_through(target_url, upstreams).await
    }

    async fn fetch_through(&self, target_url: &str, upstreams: &[String]) -> ImageResult {
        if is_domain_whitelisted(extract_host(target_url)) {
            return text_error(403, b"whitelisted domain");
        }
        if is_relayed_service_url(target_url) {
            let hops = self.edge.plan(target_url);
            return self.fetch_hops(target_url, &hops, false).await;
        }
        let hops = self.edge.expand_upstreams(upstreams);
        self.fetch_hops(target_url, &hops, true).await
    }

    #[cfg(test)]
    pub(crate) async fn fetch_from_hops(&self, target_url: &str, hops: &[Hop]) -> ImageResult {
        self.fetch_hops(target_url, hops, true).await
    }

    pub(crate) async fn fetch_hops(
        &self,
        target_url: &str,
        hops: &[Hop],
        via_proxy: bool,
    ) -> ImageResult {
        let key = cache_key(target_url);
        let path = cache_path(&self.dir, &key);

        if let Ok(data) = fs::read(&path).await {
            if !data.is_empty() {
                tracing::debug!("[ImageCache] HIT  {target_url}");
                spawn_mark_used(path);
                let content_type = sniff_content_type(&data).to_string();
                return ImageResult {
                    status: 200,
                    content_type,
                    data,
                };
            }
            let _ = fs::remove_file(&path).await;
        }

        tracing::debug!("[ImageCache] MISS {target_url}");

        let encoded_for_header = via_proxy.then(|| BASE64.encode(target_url.as_bytes()));
        let (status, data) = self
            .first_delivered(hops, encoded_for_header.as_deref(), &HeaderMap::new())
            .await;

        let content_type = if status == 200 && !data.is_empty() {
            sniff_content_type(&data).to_string()
        } else {
            String::new()
        };

        if status == 200 && !data.is_empty() && content_type.starts_with("image/") {
            let root = self.dir.clone();
            let path_clone = path.clone();
            let data_clone = data.clone();
            tokio::spawn(async move {
                if let Err(e) = write_atomic(&root, &path_clone, &data_clone).await {
                    tracing::warn!("[ImageCache] write failed: {e}");
                }
            });
        }

        ImageResult {
            status,
            content_type,
            data,
        }
    }

    pub async fn relayed(&self, target_url: &str, headers: &HeaderMap) -> (u16, Vec<u8>) {
        if is_relayed_service_url(target_url) {
            let hops = self.edge.plan(target_url);
            return self.first_delivered(&hops, None, headers).await;
        }
        let hops = self
            .edge
            .expand_upstreams(std::slice::from_ref(&self.upstream));
        let target = BASE64.encode(target_url.as_bytes());
        self.first_delivered(&hops, Some(&target), headers).await
    }

    async fn first_delivered(
        &self,
        hops: &[Hop],
        target: Option<&str>,
        headers: &HeaderMap,
    ) -> (u16, Vec<u8>) {
        let mut attempts = FuturesUnordered::new();
        let mut status = 502;
        let mut next = 0;
        while next < hops.len() || !attempts.is_empty() {
            if attempts.is_empty() {
                attempts.push(self.fetch_hop(&hops[next], Role::of_index(next), target, headers));
                next += 1;
            }
            let can_hedge = next < hops.len() && hops[next].tier != Tier::Vpn;
            tokio::select! {
                Some(result) = attempts.next() => match result {
                    Ok(delivered) => return delivered,
                    Err(failed) => status = failed,
                },
                () = tokio::time::sleep(HEDGE_DELAY), if can_hedge => {
                    attempts.push(self.fetch_hop(&hops[next], Role::Hedge, target, headers));
                    next += 1;
                }
            }
        }
        (status, Vec::new())
    }

    async fn fetch_hop(
        &self,
        hop: &Hop,
        role: Role,
        target: Option<&str>,
        headers: &HeaderMap,
    ) -> Result<(u16, Vec<u8>), u16> {
        let (request, flight) = self
            .tracer
            .begin(&self.client, Method::GET, hop, role, SOURCE);
        let request = request.headers(headers.clone());
        let request = match target {
            Some(encoded) => request.header("X-Target", encoded),
            None => request,
        };
        let response = match self.pro.send_for_tier(request, FOLLOW, hop.tier).await {
            Ok(response) => response,
            Err(error) => {
                flight.broke(&error);
                self.edge.note_hop(hop, false);
                return Err(502);
            }
        };
        let status = response.status().as_u16();
        if !self.edge.hop_ok(hop, &response) {
            flight.answered(status, 0);
            return Err(status);
        }
        let data = match response.bytes().await {
            Ok(data) => data,
            Err(error) => {
                flight.broke(&error);
                self.edge.note_hop(hop, false);
                return Err(502);
            }
        };
        flight.answered(status, data.len() as u64);
        self.edge.note_hop(hop, status < 500);
        if status >= 500 {
            return Err(status);
        }
        self.edge.note_hop_delivered(hop, data.len() as u64);
        Ok((status, data.to_vec()))
    }
}

fn is_relayed_service_url(url: &str) -> bool {
    matches!(edge::key_of(url), edge::Key::Service(label) if label != edge::IMAGES)
}

fn text_error(status: u16, body: &[u8]) -> ImageResult {
    ImageResult {
        status,
        content_type: "text/plain".into(),
        data: body.to_vec(),
    }
}

fn decode_payload(encoded: &str) -> Result<Vec<String>, ImageResult> {
    let decoded = percent_decode_str(encoded)
        .decode_utf8()
        .unwrap_or_default();
    let bytes = BASE64
        .decode(decoded.as_bytes())
        .map_err(|_| text_error(400, b"invalid base64"))?;
    serde_json::from_slice(&bytes).map_err(|_| text_error(400, b"invalid payload"))
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::edge::Tier;

    #[test]
    fn storage_service_urls_route_through_relays_not_image_proxy() {
        let avatar = "https://storage.scnative.dev/user-media/avatars/scd_1/abc.jpg";
        assert!(is_relayed_service_url(avatar));
        assert!(is_relayed_service_url(
            "https://storage-star.scnative.dev/user-media/banners/scd_1/def.jpg"
        ));
        assert!(!is_relayed_service_url("https://i1.sndcdn.com/a.jpg"));
        assert!(!is_relayed_service_url("https://images.scnative.dev/a.jpg"));

        let edge = Edge::default();
        edge.set_pool(vec!["r1".into(), "r2".into()], Vec::new());
        let hops = edge.plan(avatar);
        assert!(!hops.is_empty());
        assert!(hops.iter().all(|h| h.tier != Tier::Direct));
        assert_eq!(
            hops[0].url,
            "https://storage.r1.relay.scnative.dev/user-media/avatars/scd_1/abc.jpg"
        );
        assert_eq!(
            hops[1].url,
            "https://storage.r2.relay.scnative.dev/user-media/avatars/scd_1/abc.jpg"
        );
    }

    #[tokio::test]
    async fn direct_relayed_service_fetch_omits_x_target_header() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen_x_target = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = seen_x_target.clone();
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let body = jpeg.clone();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 2048];
            while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let head = String::from_utf8_lossy(&raw).to_ascii_lowercase();
            if head.contains("x-target:") {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            let mut reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: image/jpeg\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            )
            .into_bytes();
            reply.extend_from_slice(&body);
            let _ = socket.write_all(&reply).await;
        });

        let root = std::env::temp_dir().join(format!(
            "sc-net-storage-img-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let net =
            crate::Net::new(crate::NetConfig::new(root.join("data"), root.join("cache"))).unwrap();
        let hops = vec![Hop {
            url: format!("http://{addr}/user-media/avatars/scd_1/abc.jpg"),
            tier: Tier::Relay,
            origin: "storage".to_string(),
        }];
        let res = net
            .images()
            .fetch_hops(
                "https://storage.scnative.dev/user-media/avatars/scd_1/abc.jpg",
                &hops,
                false,
            )
            .await;
        assert_eq!(res.status, 200);
        assert_eq!(res.content_type, "image/jpeg");
        assert_eq!(res.data, jpeg);
        assert!(!seen_x_target.load(std::sync::atomic::Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(&root);
    }
}
