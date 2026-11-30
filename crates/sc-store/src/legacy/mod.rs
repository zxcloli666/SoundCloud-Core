use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::Error;
use crate::migrate::Migrations;

#[derive(Debug, Clone, PartialEq)]
pub struct ZustandDoc {
    pub version: u32,
    pub state: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawZustand {
    #[serde(default)]
    version: u32,
    state: Value,
}

pub fn parse_zustand(bytes: &[u8]) -> Result<ZustandDoc, Error> {
    let raw: RawZustand = serde_json::from_slice(bytes)?;
    Ok(ZustandDoc {
        version: raw.version,
        state: raw.state,
    })
}

pub fn load_zustand_bytes<T: DeserializeOwned>(
    bytes: &[u8],
    migrations: &Migrations,
) -> Result<T, Error> {
    let doc = parse_zustand(bytes)?;
    let (migrated, _) = migrations.apply(doc.version, doc.state)?;
    Ok(serde_json::from_value(migrated)?)
}

pub fn load_zustand_file<T: DeserializeOwned>(
    path: &Path,
    migrations: &Migrations,
) -> Result<Option<T>, Error> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    load_zustand_bytes(&bytes, migrations).map(Some)
}
