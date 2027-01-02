use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::uri::VlessEndpoint;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VpnTier {
    Free = 0,
    Star = 1,
}

impl VpnTier {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Free),
            1 => Some(Self::Star),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Star => "star",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnServerRecord {
    pub id: Uuid,
    pub name: String,
    pub priority: i32,
    pub tags: Vec<String>,
    pub endpoint: VlessEndpoint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnProfileRecord {
    pub id: Uuid,
    pub name: String,
    pub tier: VpnTier,
    pub priority: i32,
    pub servers: Vec<VpnServerRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnBundle {
    pub version: u64,
    pub issued_at: i64,
    pub expires_at: i64,
    pub tier: VpnTier,
    pub profiles: Vec<VpnProfileRecord>,
}
