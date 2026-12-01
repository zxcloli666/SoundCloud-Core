use std::fmt;
use std::path::Path;

use serde::Deserialize;
use serde::de::{MapAccess, Visitor};
use serde_json::Value;

use crate::offsets::Offsets;

const FILE: &str = "sc-lyrics-offset.json";
const VERSION: u32 = 1;

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    version: u32,
    state: State,
}

#[derive(Deserialize)]
struct State {
    offsets: Ordered,
}

struct Ordered(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Walk;

        impl<'de> Visitor<'de> for Walk {
            type Value = Ordered;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a map of offsets")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry::<String, Value>()? {
                    entries.push(entry);
                }
                Ok(Ordered(entries))
            }
        }

        deserializer.deserialize_map(Walk)
    }
}

pub(crate) fn import(data_dir: &Path) -> Option<Offsets> {
    let bytes = super::read(data_dir, FILE)?;
    let file: File = match serde_json::from_slice(&bytes) {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!(%error, "[Lyrics] old offset file is unreadable");
            return None;
        }
    };
    if file.version != VERSION {
        tracing::info!(
            version = file.version,
            "[Lyrics] old offset file version is not imported"
        );
        return None;
    }
    let mut offsets = Offsets::default();
    for (urn, value) in file.state.offsets.0 {
        if let Some(seconds) = value.as_f64().filter(|seconds| seconds.is_finite()) {
            offsets.set(&urn, seconds);
        }
    }
    Some(offsets)
}
