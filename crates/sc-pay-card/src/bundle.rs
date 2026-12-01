use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::guard;

const DOMAIN: &[u8] = b"scd-pay-bundle-v2";
pub const CONTRACT: i64 = 2;
pub const SERIAL_FLOOR: i64 = 10_000_000_000;
const ENTRY_LEN: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    CardForm,
    Confirm,
}

impl Flow {
    pub fn as_str(self) -> &'static str {
        match self {
            Flow::CardForm => "card_form",
            Flow::Confirm => "confirm",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bundle {
    pub contract: i64,
    pub serial: i64,
    pub not_after: i64,
    pub kid: String,
    pub entry: String,
    pub flow: Flow,
    pub allowed_hosts: Vec<String>,
    pub page_hosts: Vec<String>,
    pub script: String,
    pub sig: String,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Reject {
    #[error("contract")]
    Contract,
    #[error("unknown_key")]
    UnknownKey,
    #[error("bad_signature")]
    BadSignature,
    #[error("expired")]
    Expired,
    #[error("old_serial")]
    OldSerial,
    #[error("bad_hosts")]
    BadHosts,
    #[error("entry")]
    Entry,
    #[error("params")]
    Params,
    #[error("serial_not_saved")]
    SerialNotSaved,
}

impl Reject {
    pub fn code(&self) -> &'static str {
        match self {
            Reject::Contract => "contract",
            Reject::UnknownKey => "unknown_key",
            Reject::BadSignature => "bad_signature",
            Reject::Expired => "expired",
            Reject::OldSerial => "old_serial",
            Reject::BadHosts => "bad_hosts",
            Reject::Entry => "entry",
            Reject::Params => "params",
            Reject::SerialNotSaved => "serial_not_saved",
        }
    }
}

#[derive(Clone, Default)]
pub struct Keys(Vec<(String, VerifyingKey)>);

impl Keys {
    pub fn parse(csv: &str) -> Self {
        let pairs = csv.split(',').filter_map(|pair| {
            let (kid, key) = pair.trim().split_once(':')?;
            let bytes: [u8; 32] = STANDARD.decode(key.trim()).ok()?.try_into().ok()?;
            Some((
                kid.trim().to_string(),
                VerifyingKey::from_bytes(&bytes).ok()?,
            ))
        });
        Self(pairs.collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn find(&self, kid: &str) -> Option<&VerifyingKey> {
        self.0
            .iter()
            .find(|(known, _)| known == kid)
            .map(|(_, key)| key)
    }
}

impl Bundle {
    pub fn signing_input(&self) -> Vec<u8> {
        let mut out = DOMAIN.to_vec();
        for part in [
            self.contract.to_string().as_bytes(),
            self.serial.to_string().as_bytes(),
            self.not_after.to_string().as_bytes(),
            self.kid.as_bytes(),
            self.entry.as_bytes(),
            self.flow.as_str().as_bytes(),
            self.allowed_hosts.join("\n").as_bytes(),
            self.page_hosts.join("\n").as_bytes(),
            self.script.as_bytes(),
        ] {
            field(&mut out, part);
        }
        out
    }

    fn signed_by(&self, key: &VerifyingKey) -> bool {
        let Ok(bytes) = STANDARD.decode(&self.sig) else {
            return false;
        };
        let Ok(sig) = Signature::from_slice(&bytes) else {
            return false;
        };
        key.verify(&self.signing_input(), &sig).is_ok()
    }
}

fn field(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

pub fn valid_entry(entry: &str) -> bool {
    !entry.is_empty()
        && entry.len() <= ENTRY_LEN
        && entry
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn check(bundle: &Bundle, keys: &Keys, now: i64, highest_serial: i64) -> Result<(), Reject> {
    if bundle.contract != CONTRACT || bundle.serial <= SERIAL_FLOOR {
        return Err(Reject::Contract);
    }
    let key = keys.find(&bundle.kid).ok_or(Reject::UnknownKey)?;
    if !bundle.signed_by(key) {
        return Err(Reject::BadSignature);
    }
    if bundle.not_after <= now {
        return Err(Reject::Expired);
    }
    if bundle.serial < highest_serial {
        return Err(Reject::OldSerial);
    }
    if !valid_entry(&bundle.entry) {
        return Err(Reject::Entry);
    }
    if !guard::valid_host_list(&bundle.allowed_hosts) || !guard::valid_host_list(&bundle.page_hosts)
    {
        return Err(Reject::BadHosts);
    }
    Ok(())
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
pub(crate) mod tests;
