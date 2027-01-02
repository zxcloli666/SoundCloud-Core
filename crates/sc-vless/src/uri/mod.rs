mod format;
mod parse;
mod parse_fields;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::VlessError;
use crate::uri::parse::parse_vless_uri;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    Reality,
    Tls,
}

impl Security {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reality => "reality",
            Self::Tls => "tls",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Tcp,
    Xhttp,
    Ws,
    HttpUpgrade,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Xhttp => "xhttp",
            Self::Ws => "ws",
            Self::HttpUpgrade => "httpupgrade",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum XhttpMode {
    #[default]
    Auto,
    StreamOne,
    StreamUp,
    PacketUp,
}

impl XhttpMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::StreamOne => "stream-one",
            Self::StreamUp => "stream-up",
            Self::PacketUp => "packet-up",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flow {
    #[default]
    None,
    XtlsRprxVision,
}

impl Flow {
    pub fn as_str(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::XtlsRprxVision => Some("xtls-rprx-vision"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fingerprint {
    #[default]
    Chrome,
    Firefox,
    Safari,
    Random,
}

impl Fingerprint {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Firefox => "firefox",
            Self::Safari => "safari",
            Self::Random => "random",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct RealityConfig {
    pub public_key: [u8; 32],
    pub short_id: Vec<u8>,
    pub spider_x: String,
    #[zeroize(skip)]
    pub fingerprint: Fingerprint,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TlsConfig {
    pub alpn: Vec<String>,
    pub fingerprint: Option<Fingerprint>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportConfig {
    Tcp,
    Ws {
        path: String,
        host: Option<String>,
    },
    HttpUpgrade {
        path: String,
        host: Option<String>,
    },
    Xhttp {
        path: String,
        host: Option<String>,
        mode: XhttpMode,
        extra: Option<String>,
    },
}

impl TransportConfig {
    pub fn kind(&self) -> Transport {
        match self {
            Self::Tcp => Transport::Tcp,
            Self::Ws { .. } => Transport::Ws,
            Self::HttpUpgrade { .. } => Transport::HttpUpgrade,
            Self::Xhttp { .. } => Transport::Xhttp,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VlessEndpointMeta {
    pub host: String,
    pub port: u16,
    pub security: String,
    pub transport: String,
    pub flow: Option<String>,
    pub sni: Option<String>,
    pub fingerprint: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct VlessEndpoint {
    pub uuid: [u8; 16],
    pub host: String,
    #[zeroize(skip)]
    pub port: u16,
    #[zeroize(skip)]
    pub security: Security,
    pub sni: String,
    #[zeroize(skip)]
    pub flow: Flow,
    pub reality: Option<RealityConfig>,
    #[zeroize(skip)]
    pub tls: Option<TlsConfig>,
    #[zeroize(skip)]
    pub transport: TransportConfig,
    pub remark: Option<String>,
}

impl VlessEndpoint {
    pub fn parse(raw: &str) -> Result<Self, VlessError> {
        parse_vless_uri(raw)
    }

    pub fn uuid(&self) -> Uuid {
        Uuid::from_bytes(self.uuid)
    }

    pub fn transport_kind(&self) -> Transport {
        self.transport.kind()
    }

    pub fn fingerprint(&self) -> Option<Fingerprint> {
        match self.security {
            Security::Reality => self.reality.as_ref().map(|r| r.fingerprint),
            Security::Tls => self.tls.as_ref().and_then(|t| t.fingerprint),
        }
    }
}
