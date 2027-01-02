use std::collections::HashMap;
use std::sync::Mutex;

use http::{Request, Response};
use rustls::pki_types::ServerName;
use tokio_rustls::TlsConnector;
use uuid::Uuid;
use wreq::Body;
use wreq_proto::body::Incoming;
use wreq_proto::conn::{http1, http2};

use super::http_wire::{BoxError, TokioExec, prepare_h1, prepare_h2, send_h2, target_of};
use super::manager::VpnManager;

const MAX_IDLE_H1_PER_KEY: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PoolKey {
    https: bool,
    host: String,
    port: u16,
    server_id: Uuid,
}

#[derive(Default)]
struct PoolState {
    h2: HashMap<PoolKey, http2::SendRequest<Body>>,
    h1: HashMap<PoolKey, Vec<http1::SendRequest<Body>>>,
}

#[derive(Default)]
pub(crate) struct VpnConnPool {
    state: Mutex<PoolState>,
}

impl VpnConnPool {
    pub fn clear(&self) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.h2.clear();
        guard.h1.clear();
    }

    pub async fn send(
        &self,
        manager: &VpnManager,
        req: Request<Body>,
    ) -> Result<Response<Incoming>, BoxError> {
        let (https, host, port) = target_of(req.uri())?;
        if let Some(server_id) = manager.active_server_id() {
            let key = PoolKey {
                https,
                host: host.clone(),
                port,
                server_id,
            };
            if let Some(mut sender) = self.take_h2(&key) {
                let prepared = prepare_h2(req);
                return match send_h2(&mut sender, prepared).await {
                    Ok(resp) => Ok(resp),
                    Err(err) => {
                        self.drop_h2(&key);
                        Err(err)
                    }
                };
            }
            if let Some(mut sender) = self.take_h1(&key)
                && sender.ready().await.is_ok()
            {
                let prepared = prepare_h1(req, &host, port, https);
                return match sender.try_send_request(prepared).await {
                    Ok(resp) => {
                        self.put_h1(key, sender);
                        Ok(resp)
                    }
                    Err(err) => Err(Box::new(err.into_error())),
                };
            }
        }

        let (stream, server_id, _) = manager
            .dial_with_failover(&host, port)
            .await
            .map_err(|err| -> BoxError { Box::new(err) })?;
        let key = PoolKey {
            https,
            host: host.clone(),
            port,
            server_id,
        };

        if https {
            let server_name = ServerName::try_from(host.clone())
                .map_err(|err| -> BoxError { format!("invalid TLS server name: {err}").into() })?;
            let connector = TlsConnector::from(manager.inner_tls());
            let tls_stream = connector.connect(server_name, stream).await?;
            if tls_stream.get_ref().1.alpn_protocol() == Some(b"h2".as_slice()) {
                let (mut sender, conn) = http2::Builder::new(TokioExec)
                    .handshake::<_, Body>(tls_stream)
                    .await?;
                tokio::spawn(async move {
                    let _ = conn.await;
                });
                self.store_h2(key.clone(), sender.clone());
                let prepared = prepare_h2(req);
                match send_h2(&mut sender, prepared).await {
                    Ok(resp) => Ok(resp),
                    Err(err) => {
                        self.drop_h2(&key);
                        Err(err)
                    }
                }
            } else {
                let (mut sender, conn) = http1::Builder::default()
                    .handshake::<_, Body>(tls_stream)
                    .await?;
                tokio::spawn(async move {
                    let _ = conn.await;
                });
                sender.ready().await?;
                let prepared = prepare_h1(req, &host, port, true);
                let resp = sender
                    .try_send_request(prepared)
                    .await
                    .map_err(|err| -> BoxError { Box::new(err.into_error()) })?;
                self.put_h1(key, sender);
                Ok(resp)
            }
        } else {
            let (mut sender, conn) = http1::Builder::default()
                .handshake::<_, Body>(stream)
                .await?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            sender.ready().await?;
            let prepared = prepare_h1(req, &host, port, false);
            let resp = sender
                .try_send_request(prepared)
                .await
                .map_err(|err| -> BoxError { Box::new(err.into_error()) })?;
            self.put_h1(key, sender);
            Ok(resp)
        }
    }

    fn take_h2(&self, key: &PoolKey) -> Option<http2::SendRequest<Body>> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let sender = guard.h2.get(key)?;
        if sender.is_closed() {
            guard.h2.remove(key);
            return None;
        }
        Some(sender.clone())
    }

    fn store_h2(&self, key: PoolKey, sender: http2::SendRequest<Body>) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.h2.insert(key, sender);
    }

    fn drop_h2(&self, key: &PoolKey) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        guard.h2.remove(key);
    }

    fn take_h1(&self, key: &PoolKey) -> Option<http1::SendRequest<Body>> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let list = guard.h1.get_mut(key)?;
        while let Some(sender) = list.pop() {
            if sender.is_ready() {
                return Some(sender);
            }
        }
        None
    }

    fn put_h1(&self, key: PoolKey, sender: http1::SendRequest<Body>) {
        if !sender.is_ready() {
            return;
        }
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let list = guard.h1.entry(key).or_default();
        if list.len() < MAX_IDLE_H1_PER_KEY {
            list.push(sender);
        }
    }
}
