use std::fmt;

use crate::uri::{RealityConfig, Security, TransportConfig, VlessEndpoint, VlessEndpointMeta};

impl fmt::Debug for RealityConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RealityConfig")
            .field("public_key", &"<redacted>")
            .field("short_id", &"<redacted>")
            .field("spider_x", &self.spider_x)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

impl fmt::Debug for VlessEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VlessEndpoint")
            .field("uuid", &"<redacted>")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("security", &self.security)
            .field("sni", &self.sni)
            .field("flow", &self.flow)
            .field("reality", &self.reality)
            .field("tls", &self.tls)
            .field("transport", &self.transport)
            .field("remark", &self.remark)
            .finish()
    }
}

impl VlessEndpoint {
    pub fn meta(&self) -> VlessEndpointMeta {
        VlessEndpointMeta {
            host: self.host.clone(),
            port: self.port,
            security: self.security.as_str().to_owned(),
            transport: self.transport.kind().as_str().to_owned(),
            flow: self.flow.as_str().map(str::to_owned),
            sni: (!self.sni.is_empty()).then(|| self.sni.clone()),
            fingerprint: self.fingerprint().map(|fp| fp.as_str().to_owned()),
        }
    }

    pub fn masked_uri(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let mut params = vec![
            format!("security={}", self.security.as_str()),
            format!("type={}", self.transport.kind().as_str()),
        ];
        if !self.sni.is_empty() {
            params.push(format!("sni={}", self.sni));
        }
        if let Some(flow) = self.flow.as_str() {
            params.push(format!("flow={flow}"));
        }
        if let Some(fp) = self.fingerprint() {
            params.push(format!("fp={}", fp.as_str()));
        }
        if self.security == Security::Reality {
            params.push("pbk=***".to_owned());
            if self.reality.as_ref().is_some_and(|r| !r.short_id.is_empty()) {
                params.push("sid=***".to_owned());
            }
        }
        match &self.transport {
            TransportConfig::Tcp => {}
            TransportConfig::Ws { path, .. } | TransportConfig::HttpUpgrade { path, .. } => {
                params.push(format!("path={path}"));
            }
            TransportConfig::Xhttp { path, mode, .. } => {
                params.push(format!("path={path}"));
                params.push(format!("mode={}", mode.as_str()));
            }
        }
        format!("vless://***@{host}:{}?{}", self.port, params.join("&"))
    }
}
