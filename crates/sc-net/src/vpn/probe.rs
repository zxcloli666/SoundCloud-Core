use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;

use super::manager::VpnManager;
use super::types::VpnProbeOutcome;
use crate::attempt::millis;

const PROBE_BUDGET: Duration = Duration::from_secs(10);

pub(crate) async fn probe_active(
    manager: &VpnManager,
    host: &str,
    port: u16,
    path: &str,
    use_tls: bool,
) -> Option<VpnProbeOutcome> {
    let started = Instant::now();
    let dial = timeout(PROBE_BUDGET, manager.dial_with_failover(host, port)).await;
    let (stream, _id, server) = match dial {
        Ok(Ok(ok)) => ok,
        Ok(Err(err)) => {
            let meta = manager.active_server_meta()?;
            return Some(VpnProbeOutcome {
                server: meta,
                connect_ms: None,
                tls_ms: None,
                first_byte_ms: None,
                status: None,
                error: Some(err.to_string()),
            });
        }
        Err(_) => {
            let meta = manager.active_server_meta()?;
            return Some(VpnProbeOutcome {
                server: meta,
                connect_ms: None,
                tls_ms: None,
                first_byte_ms: None,
                status: None,
                error: Some("vpn dial timed out".to_string()),
            });
        }
    };
    let connect_ms = Some(millis(started.elapsed()));

    if !use_tls {
        let http_start = Instant::now();
        return Some(match http_head(stream, host, path).await {
            Ok(status) => VpnProbeOutcome {
                server,
                connect_ms,
                tls_ms: None,
                first_byte_ms: Some(millis(http_start.elapsed())),
                status: Some(status),
                error: None,
            },
            Err(err) => VpnProbeOutcome {
                server,
                connect_ms,
                tls_ms: None,
                first_byte_ms: None,
                status: None,
                error: Some(err),
            },
        });
    }

    let tls_start = Instant::now();
    let server_name = match ServerName::try_from(host.to_string()) {
        Ok(name) => name,
        Err(err) => {
            return Some(VpnProbeOutcome {
                server,
                connect_ms,
                tls_ms: None,
                first_byte_ms: None,
                status: None,
                error: Some(format!("invalid server name: {err}")),
            });
        }
    };
    let connector = TlsConnector::from(manager.inner_tls_http1());
    let tls_stream = match timeout(PROBE_BUDGET, connector.connect(server_name, stream)).await {
        Ok(Ok(s)) => s,
        Ok(Err(err)) => {
            return Some(VpnProbeOutcome {
                server,
                connect_ms,
                tls_ms: None,
                first_byte_ms: None,
                status: None,
                error: Some(format!("inner tls failed: {err}")),
            });
        }
        Err(_) => {
            return Some(VpnProbeOutcome {
                server,
                connect_ms,
                tls_ms: None,
                first_byte_ms: None,
                status: None,
                error: Some("inner tls timed out".to_string()),
            });
        }
    };
    let tls_ms = Some(millis(tls_start.elapsed()));
    let http_start = Instant::now();
    match http_head(tls_stream, host, path).await {
        Ok(status) => Some(VpnProbeOutcome {
            server,
            connect_ms,
            tls_ms,
            first_byte_ms: Some(millis(http_start.elapsed())),
            status: Some(status),
            error: None,
        }),
        Err(err) => Some(VpnProbeOutcome {
            server,
            connect_ms,
            tls_ms,
            first_byte_ms: None,
            status: None,
            error: Some(err),
        }),
    }
}

async fn http_head<S>(mut stream: S, host: &str, path: &str) -> Result<u16, String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: sc-netcheck\r\nConnection: close\r\n\r\n"
    );
    timeout(PROBE_BUDGET, stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| "vpn http write timed out".to_string())?
        .map_err(|err| format!("vpn http write failed: {err}"))?;
    let mut buf = [0u8; 512];
    let n = timeout(PROBE_BUDGET, stream.read(&mut buf))
        .await
        .map_err(|_| "vpn http read timed out".to_string())?
        .map_err(|err| format!("vpn http read failed: {err}"))?;
    if n == 0 {
        return Err("vpn http connection closed".to_string());
    }
    let line = String::from_utf8_lossy(&buf[..n]);
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| "vpn http invalid status line".to_string())?;
    Ok(status)
}
