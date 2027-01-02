use std::sync::Arc;
use std::time::Duration;

use rustls::RootCertStore;
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::error::VlessError;
use crate::reality::{RealityClientConfig, connect_reality};
use crate::stream::{VlessClientResponseStripper, VlessStream};
use crate::tls::{build_client_config, connect_tls, default_root_store};
use crate::transport::BoxStream;
use crate::transport::httpupgrade::connect_httpupgrade;
use crate::transport::tcp::wrap_tcp;
use crate::transport::ws::connect_ws;
use crate::transport::xhttp::{
    connect_xhttp_packet_up, connect_xhttp_stream_one, connect_xhttp_stream_up,
};
use crate::uri::{Flow, Security, TransportConfig, VlessEndpoint, XhttpMode};
use crate::vision::VisionStream;
use crate::wire::{TargetAddr, VlessRequest, write_request};

#[derive(Clone)]
pub struct VlessDialer {
    roots: Arc<RootCertStore>,
    connect_timeout: Duration,
}

impl Default for VlessDialer {
    fn default() -> Self {
        Self::new()
    }
}

impl VlessDialer {
    pub fn new() -> Self {
        Self {
            roots: Arc::new(default_root_store()),
            connect_timeout: Duration::from_secs(10),
        }
    }

    pub fn with_root_store(roots: RootCertStore) -> Self {
        Self {
            roots: Arc::new(roots),
            connect_timeout: Duration::from_secs(10),
        }
    }

    pub fn with_timeout(mut self, dur: Duration) -> Self {
        self.connect_timeout = dur;
        self
    }

    pub async fn connect(
        &self,
        endpoint: &VlessEndpoint,
        target_host: &str,
        target_port: u16,
    ) -> Result<VlessStream, VlessError> {
        let mut transport_stream = self.open_transport(endpoint).await?;
        let req = VlessRequest {
            uuid: endpoint.uuid,
            flow: endpoint.flow,
            target: TargetAddr::from_host(target_host)?,
            port: target_port,
        };
        write_request(&mut transport_stream, &req).await?;

        let stripped = VlessClientResponseStripper::new(transport_stream);
        match endpoint.flow {
            Flow::None => Ok(VlessStream::new(stripped)),
            Flow::XtlsRprxVision => Ok(VlessStream::new(VisionStream::new(stripped, endpoint.uuid))),
        }
    }

    async fn open_transport(&self, endpoint: &VlessEndpoint) -> Result<BoxStream, VlessError> {
        let http_host = match &endpoint.transport {
            TransportConfig::Ws { host, .. }
            | TransportConfig::HttpUpgrade { host, .. }
            | TransportConfig::Xhttp { host, .. } => host
                .clone()
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| endpoint.sni.clone()),
            TransportConfig::Tcp => endpoint.sni.clone(),
        };

        match &endpoint.transport {
            TransportConfig::Tcp => {
                let sec = self.open_security(endpoint).await?;
                Ok(wrap_tcp(sec))
            }
            TransportConfig::Ws { path, .. } => {
                let sec = self.open_security(endpoint).await?;
                let ws = connect_ws(sec, &http_host, path).await?;
                Ok(Box::new(ws))
            }
            TransportConfig::HttpUpgrade { path, .. } => {
                let sec = self.open_security(endpoint).await?;
                let up = connect_httpupgrade(sec, &http_host, path).await?;
                Ok(Box::new(up))
            }
            TransportConfig::Xhttp { path, mode, .. } => match mode {
                XhttpMode::Auto | XhttpMode::StreamOne => {
                    let sec = self.open_security(endpoint).await?;
                    connect_xhttp_stream_one(sec, &http_host, path).await
                }
                XhttpMode::StreamUp => {
                    let down = self.open_security(endpoint).await?;
                    let up = self.open_security(endpoint).await?;
                    connect_xhttp_stream_up(down, up, &http_host, path).await
                }
                XhttpMode::PacketUp => {
                    let dialer = self.clone();
                    let ep = endpoint.clone();
                    connect_xhttp_packet_up(
                        move || {
                            let d = dialer.clone();
                            let e = ep.clone();
                            async move { d.open_security(&e).await }
                        },
                        http_host,
                        path.clone(),
                    )
                    .await
                }
            },
        }
    }

    async fn open_security(&self, endpoint: &VlessEndpoint) -> Result<BoxStream, VlessError> {
        let addr = format_connect_addr(&endpoint.host, endpoint.port);
        let tcp = timeout(self.connect_timeout, TcpStream::connect(&addr))
            .await
            .map_err(|_| VlessError::Transport(format!("connect timeout to {addr}")))??;
        let _ = tcp.set_nodelay(true);

        match endpoint.security {
            Security::Reality => {
                let r = endpoint
                    .reality
                    .as_ref()
                    .ok_or_else(|| VlessError::RealityAuth("missing reality config".into()))?;
                let alpn = match endpoint.transport {
                    TransportConfig::Tcp => vec!["h2".into(), "http/1.1".into()],
                    _ => vec!["http/1.1".into()],
                };
                let cfg = RealityClientConfig {
                    sni: endpoint.sni.clone(),
                    public_key: r.public_key,
                    short_id: r.short_id.clone(),
                    fingerprint: r.fingerprint,
                    alpn,
                };
                let stream = timeout(self.connect_timeout, connect_reality(tcp, &cfg))
                    .await
                    .map_err(|_| VlessError::RealityAuth("reality handshake timeout".into()))??;
                Ok(Box::new(stream))
            }
            Security::Tls => {
                let alpn = match endpoint.transport {
                    TransportConfig::Tcp => endpoint
                        .tls
                        .as_ref()
                        .map(|t| t.alpn.clone())
                        .unwrap_or_default(),
                    _ => vec!["http/1.1".into()],
                };
                let cfg = build_client_config((*self.roots).clone(), &alpn)?;
                let stream = timeout(self.connect_timeout, connect_tls(tcp, &endpoint.sni, cfg))
                    .await
                    .map_err(|_| VlessError::Tls("tls handshake timeout".into()))??;
                Ok(Box::new(stream))
            }
        }
    }
}

fn format_connect_addr(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}
