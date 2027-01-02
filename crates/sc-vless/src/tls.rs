use std::sync::Arc;

#[cfg(feature = "client")]
use rustls::pki_types::ServerName;
#[cfg(feature = "client")]
use rustls::{ClientConfig, RootCertStore};
#[cfg(feature = "server")]
use rustls::ServerConfig;
use tokio::io::{AsyncRead, AsyncWrite};
#[cfg(feature = "server")]
use tokio_rustls::TlsAcceptor;
#[cfg(feature = "client")]
use tokio_rustls::TlsConnector;

use crate::error::VlessError;

#[cfg(feature = "client")]
pub fn default_root_store() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
    roots
}

#[cfg(feature = "client")]
pub fn build_client_config(
    roots: RootCertStore,
    alpn: &[String],
) -> Result<Arc<ClientConfig>, VlessError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| VlessError::Tls(e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    if !alpn.is_empty() {
        cfg.alpn_protocols = alpn.iter().map(|p| p.as_bytes().to_vec()).collect();
    }
    Ok(Arc::new(cfg))
}

#[cfg(feature = "client")]
pub async fn connect_tls<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    sni: &str,
    config: Arc<ClientConfig>,
) -> Result<tokio_rustls::client::TlsStream<S>, VlessError> {
    let server_name = ServerName::try_from(sni.to_owned())
        .map_err(|_| VlessError::Tls(format!("invalid tls sni: {sni}")))?;
    let connector = TlsConnector::from(config);
    connector
        .connect(server_name, stream)
        .await
        .map_err(|e| VlessError::Tls(e.to_string()))
}

#[cfg(feature = "server")]
pub async fn accept_tls<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    config: Arc<ServerConfig>,
) -> Result<tokio_rustls::server::TlsStream<S>, VlessError> {
    let acceptor = TlsAcceptor::from(config);
    acceptor
        .accept(stream)
        .await
        .map_err(|e| VlessError::Tls(e.to_string()))
}
