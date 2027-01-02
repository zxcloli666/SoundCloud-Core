use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_util::future::Either;
use http::header::{
    AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HeaderValue, LOCATION,
    PROXY_AUTHORIZATION, RANGE, USER_AGENT,
};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body::Body as HttpBody;
use tower::{Layer, Service, ServiceExt};
use tower_http::decompression::{Decompression, DecompressionBody};
use wreq::Body;
use wreq_proto::body::Incoming;

use super::http_wire::BoxError;
use super::manager::VpnManager;
use super::types::{VpnBypass, VpnForce, VpnNoRedirect};

const MAX_REDIRECTS: usize = 10;

#[derive(Clone)]
pub struct VpnLayer {
    manager: VpnManager,
    user_agent: Option<HeaderValue>,
    follow_redirects: bool,
}

#[derive(Clone)]
pub struct VpnService<S> {
    inner: S,
    manager: VpnManager,
    user_agent: Option<HeaderValue>,
    follow_redirects: bool,
}

impl VpnLayer {
    pub fn new(manager: VpnManager, user_agent: Option<&str>, follow_redirects: bool) -> Self {
        let user_agent = user_agent
            .filter(|s| !s.is_empty())
            .and_then(|s| HeaderValue::from_str(s).ok());
        Self {
            manager,
            user_agent,
            follow_redirects,
        }
    }
}

impl<S> Layer<S> for VpnLayer {
    type Service = VpnService<S>;

    fn layer(&self, inner: S) -> VpnService<S> {
        VpnService {
            inner,
            manager: self.manager.clone(),
            user_agent: self.user_agent.clone(),
            follow_redirects: self.follow_redirects,
        }
    }
}

impl<S> Service<Request<Body>> for VpnService<S>
where
    S: Service<
            Request<Body>,
            Response = Response<DecompressionBody<Incoming>>,
            Error = BoxError,
        >,
    S::Future: Send + 'static,
{
    type Response = Response<DecompressionBody<Incoming>>;
    type Error = BoxError;
    type Future = Either<
        S::Future,
        Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>,
    >;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: Request<Body>) -> Self::Future {
        let bypass = req.extensions().get::<VpnBypass>().is_some();
        let forced = req.extensions().get::<VpnForce>().is_some();
        if bypass {
            return Either::Left(self.inner.call(req));
        }
        let active = forced || self.manager.is_active();
        if !active || !self.manager.has_servers() {
            return Either::Left(self.inner.call(req));
        }
        if !forced && !self.manager.allow_loopback() && is_loopback(req.uri()) {
            return Either::Left(self.inner.call(req));
        }

        let manager = self.manager.clone();
        let user_agent = self.user_agent.clone();
        let follow = self.follow_redirects && req.extensions().get::<VpnNoRedirect>().is_none();
        Either::Right(Box::pin(async move {
            dispatch_via_vpn(manager, user_agent, follow, req).await
        }))
    }
}

async fn dispatch_via_vpn(
    manager: VpnManager,
    user_agent: Option<HeaderValue>,
    follow: bool,
    mut req: Request<Body>,
) -> Result<Response<DecompressionBody<Incoming>>, BoxError> {
    if !req.headers().contains_key(USER_AGENT)
        && let Some(ua) = user_agent
    {
        req.headers_mut().insert(USER_AGENT, ua);
    }

    let mut redirects = 0usize;
    loop {
        let orig_uri = req.uri().clone();
        let orig_method = req.method().clone();
        let orig_headers = req.headers().clone();
        let empty_body = req.body().is_end_stream();
        let is_range = req.headers().contains_key(RANGE);

        let mgr = manager.clone();
        let svc = tower::service_fn(move |r: Request<Body>| {
            let mgr = mgr.clone();
            async move { mgr.send_http(r).await }
        });
        let decompressor = if is_range {
            Decompression::new(svc)
                .no_gzip()
                .no_br()
                .no_deflate()
                .no_zstd()
        } else {
            Decompression::new(svc)
                .gzip(true)
                .br(true)
                .deflate(true)
                .zstd(true)
        };
        let resp = decompressor.oneshot(req).await?;

        if !follow || redirects >= MAX_REDIRECTS || !is_redirect(resp.status()) {
            return Ok(resp);
        }
        let Some(location) = resp
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|loc| resolve_location(&orig_uri, loc))
        else {
            return Ok(resp);
        };

        let status = resp.status();
        let next_method = match status {
            StatusCode::SEE_OTHER if orig_method != Method::HEAD => Method::GET,
            StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND if orig_method == Method::POST => {
                Method::GET
            }
            _ => {
                if !empty_body {
                    return Ok(resp);
                }
                orig_method.clone()
            }
        };

        let mut next_req = Request::new(Body::default());
        *next_req.method_mut() = next_method.clone();
        *next_req.uri_mut() = location.clone();
        *next_req.headers_mut() = orig_headers;
        if next_method != orig_method {
            next_req.headers_mut().remove(CONTENT_LENGTH);
            next_req.headers_mut().remove(CONTENT_TYPE);
        }
        if cross_origin(&orig_uri, &location) {
            next_req.headers_mut().remove(AUTHORIZATION);
            next_req.headers_mut().remove(COOKIE);
            next_req.headers_mut().remove(PROXY_AUTHORIZATION);
        }
        req = next_req;
        redirects += 1;
    }
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

fn resolve_location(base: &Uri, location: &str) -> Option<Uri> {
    let base_url = url::Url::parse(&base.to_string()).ok()?;
    let joined = base_url.join(location).ok()?;
    if !matches!(joined.scheme(), "http" | "https") {
        return None;
    }
    joined.as_str().parse::<Uri>().ok()
}

fn cross_origin(a: &Uri, b: &Uri) -> bool {
    a.scheme_str() != b.scheme_str()
        || a.host() != b.host()
        || a.port_u16() != b.port_u16()
}

pub(crate) fn is_loopback(uri: &Uri) -> bool {
    let Some(host) = uri.host() else {
        return false;
    };
    let clean = host.trim_start_matches('[').trim_end_matches(']');
    if clean.eq_ignore_ascii_case("localhost") || clean.ends_with(".localhost") {
        return true;
    }
    clean
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}
