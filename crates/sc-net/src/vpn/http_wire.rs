use std::future::Future;
use std::sync::Arc;

use http::header::{CONNECTION, HOST, HeaderValue, TRANSFER_ENCODING, UPGRADE};
use http::{Request, Response, Uri, Version};
use rustls::{ClientConfig, RootCertStore};
use wreq::Body;
use wreq_proto::body::Incoming;
use wreq_proto::conn::http2;

pub(crate) type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone, Copy)]
pub(crate) struct TokioExec;

impl<F> wreq_proto::rt::Executor<F> for TokioExec
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    fn execute(&self, fut: F) {
        tokio::spawn(fut);
    }
}

pub(crate) async fn send_h2(
    sender: &mut http2::SendRequest<Body>,
    req: Request<Body>,
) -> Result<Response<Incoming>, BoxError> {
    sender.ready().await?;
    sender
        .try_send_request(req)
        .await
        .map_err(|err| -> BoxError { Box::new(err.into_error()) })
}

pub(crate) fn target_of(uri: &Uri) -> Result<(bool, String, u16), BoxError> {
    let https = match uri.scheme_str() {
        Some("https") => true,
        Some("http") => false,
        other => return Err(format!("unsupported scheme: {other:?}").into()),
    };
    let host = uri
        .host()
        .ok_or_else(|| -> BoxError { "missing request host".into() })?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let port = uri.port_u16().unwrap_or(if https { 443 } else { 80 });
    Ok((https, host, port))
}

pub(crate) fn prepare_h1(mut req: Request<Body>, host: &str, port: u16, https: bool) -> Request<Body> {
    let pq = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    if let Ok(origin_uri) = pq.parse::<Uri>() {
        *req.uri_mut() = origin_uri;
    }
    *req.version_mut() = Version::HTTP_11;
    if !req.headers().contains_key(HOST) {
        let default_port = if https { 443 } else { 80 };
        let host_value = if host.contains(':') {
            if port == default_port {
                format!("[{host}]")
            } else {
                format!("[{host}]:{port}")
            }
        } else if port == default_port {
            host.to_string()
        } else {
            format!("{host}:{port}")
        };
        if let Ok(val) = HeaderValue::from_str(&host_value) {
            req.headers_mut().insert(HOST, val);
        }
    }
    req
}

pub(crate) fn prepare_h2(mut req: Request<Body>) -> Request<Body> {
    *req.version_mut() = Version::HTTP_2;
    req.headers_mut().remove(HOST);
    req.headers_mut().remove(CONNECTION);
    req.headers_mut().remove(TRANSFER_ENCODING);
    req.headers_mut().remove(UPGRADE);
    req.headers_mut().remove("keep-alive");
    req.headers_mut().remove("proxy-connection");
    req
}

pub(crate) fn default_roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
    roots
}

pub(crate) fn build_tls_config(roots: RootCertStore, alpn: Vec<Vec<u8>>) -> ClientConfig {
    let mut cfg = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("valid ring TLS protocol versions")
    .with_root_certificates(roots)
    .with_no_client_auth();
    cfg.alpn_protocols = alpn;
    cfg
}
