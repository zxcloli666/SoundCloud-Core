use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Error;

#[derive(Serialize)]
struct EnvelopeRef<'a, T: ?Sized> {
    version: u32,
    value: &'a T,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawEnvelope {
    pub(crate) version: u32,
    pub(crate) value: Value,
}

pub(crate) fn encode<T: Serialize>(version: u32, value: &T) -> Result<Vec<u8>, Error> {
    Ok(serde_json::to_vec(&EnvelopeRef { version, value })?)
}

pub(crate) fn decode_raw(bytes: &[u8]) -> Result<RawEnvelope, Error> {
    Ok(serde_json::from_slice(bytes)?)
}
