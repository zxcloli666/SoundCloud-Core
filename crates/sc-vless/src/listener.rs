use std::sync::Arc;

use rustls::ServerConfig;
use subtle::ConstantTimeEq;
use tokio::net::TcpStream;
use uuid::Uuid;

use crate::error::VlessError;
use crate::reality::{RealityAcceptResult, RealityServerConfig, accept_reality};
use crate::stream::VlessStream;
use crate::tls::accept_tls;
use crate::transport::BoxStream;
use crate::transport::httpupgrade::accept_httpupgrade;
use crate::transport::tcp::wrap_tcp;
use crate::transport::ws::accept_ws;
use crate::transport::xhttp::{XhttpAcceptOutcome, XhttpSessionHub, accept_xhttp};
use crate::uri::Flow;
use crate::vision::VisionStream;
use crate::wire::{TargetAddr, read_request, write_response};

#[derive(Clone)]
pub enum ServerSecurity {
    Reality(RealityServerConfig),
    Tls(Arc<ServerConfig>),
}

#[derive(Clone, Debug)]
pub enum ServerTransport {
    Tcp,
    Ws { path: String },
    HttpUpgrade { path: String },
    Xhttp { path: String },
}

#[derive(Clone)]
pub struct VlessServerConfig {
    pub security: ServerSecurity,
    pub transport: ServerTransport,
    pub allowed_uuids: Vec<[u8; 16]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthenticatedPeer {
    pub uuid: Uuid,
    pub flow: Flow,
}

pub enum ServerAcceptOutcome {
    Connected {
        peer: AuthenticatedPeer,
        target: TargetAddr,
        port: u16,
        stream: VlessStream,
    },
    DecoyForwarded,
    XhttpUpstreamHandled,
}

#[derive(Clone)]
pub struct VlessServer {
    config: VlessServerConfig,
    xhttp_hub: XhttpSessionHub,
}

impl VlessServer {
    pub fn new(config: VlessServerConfig) -> Self {
        Self {
            config,
            xhttp_hub: XhttpSessionHub::new(),
        }
    }

    pub async fn accept_stream(&self, stream: TcpStream) -> Result<ServerAcceptOutcome, VlessError> {
        let _ = stream.set_nodelay(true);
        let sec_stream: BoxStream = match &self.config.security {
            ServerSecurity::Reality(cfg) => match accept_reality(stream, cfg).await? {
                RealityAcceptResult::Authenticated(s) => Box::new(s),
                RealityAcceptResult::DecoyForwarded => return Ok(ServerAcceptOutcome::DecoyForwarded),
            },
            ServerSecurity::Tls(cfg) => Box::new(accept_tls(stream, cfg.clone()).await?),
        };

        let mut transport_stream: BoxStream = match &self.config.transport {
            ServerTransport::Tcp => wrap_tcp(sec_stream),
            ServerTransport::Ws { path } => Box::new(accept_ws(sec_stream, path).await?),
            ServerTransport::HttpUpgrade { path } => {
                Box::new(accept_httpupgrade(sec_stream, path).await?)
            }
            ServerTransport::Xhttp { path } => {
                match accept_xhttp(sec_stream, path, self.xhttp_hub.clone()).await? {
                    XhttpAcceptOutcome::Session(s) => s,
                    XhttpAcceptOutcome::UpstreamHandled => {
                        return Ok(ServerAcceptOutcome::XhttpUpstreamHandled);
                    }
                }
            }
        };

        let req = read_request(&mut transport_stream).await?;
        if !self.is_uuid_allowed(&req.uuid) {
            return Err(VlessError::InvalidWire("unauthorized vless uuid".into()));
        }
        if req.flow != Flow::None && !matches!(self.config.transport, ServerTransport::Tcp) {
            return Err(VlessError::InvalidWire(
                "vision flow requires tcp transport".into(),
            ));
        }

        write_response(&mut transport_stream).await?;

        let stream = match req.flow {
            Flow::None => VlessStream::from_boxed(transport_stream),
            Flow::XtlsRprxVision => VlessStream::new(VisionStream::new(transport_stream, req.uuid)),
        };

        Ok(ServerAcceptOutcome::Connected {
            peer: AuthenticatedPeer {
                uuid: Uuid::from_bytes(req.uuid),
                flow: req.flow,
            },
            target: req.target,
            port: req.port,
            stream,
        })
    }

    fn is_uuid_allowed(&self, candidate: &[u8; 16]) -> bool {
        let mut matched = false;
        for allowed in &self.config.allowed_uuids {
            if bool::from(allowed.ct_eq(candidate)) {
                matched = true;
            }
        }
        matched
    }
}
