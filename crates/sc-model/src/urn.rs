use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use ts_rs::TS;

const URN_PREFIX: &str = "soundcloud:";
const NATIVE_USER_PREFIX: &str = "scd:users:";
const NATIVE_USER_ID_PREFIX: &str = "scd_";
const TRACK_URN_PREFIX: &str = "soundcloud:tracks:";
const TRACK_STORAGE_PREFIX: &str = "soundcloud_tracks_";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum UrnKind {
    Tracks,
    Users,
    Playlists,
    Comments,
}

impl UrnKind {
    pub fn as_str(self) -> &'static str {
        match self {
            UrnKind::Tracks => "tracks",
            UrnKind::Users => "users",
            UrnKind::Playlists => "playlists",
            UrnKind::Comments => "comments",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "tracks" => Some(UrnKind::Tracks),
            "users" => Some(UrnKind::Users),
            "playlists" => Some(UrnKind::Playlists),
            "comments" => Some(UrnKind::Comments),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[ts(type = "string")]
pub struct Urn {
    native: bool,
    kind: UrnKind,
    id: i64,
}

impl Urn {
    pub fn new(kind: UrnKind, id: i64) -> Option<Self> {
        (id > 0).then_some(Urn {
            native: false,
            kind,
            id,
        })
    }

    pub fn native_user(id: i64) -> Option<Self> {
        (id > 0).then_some(Urn {
            native: true,
            kind: UrnKind::Users,
            id,
        })
    }

    pub fn parse(raw: &str) -> Option<Self> {
        if let Some(rest) = raw.strip_prefix(NATIVE_USER_PREFIX) {
            let digits = rest.strip_prefix(NATIVE_USER_ID_PREFIX).unwrap_or(rest);
            let id = canonical_id(digits)?.parse().ok()?;
            return Some(Urn {
                native: true,
                kind: UrnKind::Users,
                id,
            });
        }
        let rest = raw.strip_prefix(URN_PREFIX)?;
        let (name, id) = rest.split_once(':')?;
        let kind = UrnKind::from_name(name)?;
        let id = canonical_id(id)?.parse().ok()?;
        Some(Urn {
            native: false,
            kind,
            id,
        })
    }

    pub fn parse_track(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        match raw.strip_prefix(TRACK_URN_PREFIX) {
            Some(id) => track_urn_of(id),
            None if raw.contains(':') => None,
            None => track_urn_of(raw),
        }
    }

    pub fn is_native(&self) -> bool {
        self.native
    }

    pub fn kind(&self) -> UrnKind {
        self.kind
    }

    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn is(&self, kind: UrnKind) -> bool {
        self.kind == kind
    }
}

impl fmt::Display for Urn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.native {
            write!(f, "{NATIVE_USER_PREFIX}{NATIVE_USER_ID_PREFIX}{}", self.id)
        } else {
            write!(f, "{URN_PREFIX}{}:{}", self.kind.as_str(), self.id)
        }
    }
}

impl FromStr for Urn {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Urn::parse(raw).ok_or_else(|| format!("not a urn: {raw:?}"))
    }
}

impl Serialize for Urn {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Urn {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Urn::parse(&raw).ok_or_else(|| de::Error::custom(format!("not a urn: {raw:?}")))
    }
}

fn canonical_id(raw: &str) -> Option<&str> {
    let valid = !raw.starts_with('0')
        && raw.bytes().all(|byte| byte.is_ascii_digit())
        && raw.parse::<i64>().is_ok();
    valid.then_some(raw)
}

fn track_urn_of(id: &str) -> Option<Urn> {
    let id = canonical_id(id)?.parse().ok()?;
    Some(Urn {
        native: false,
        kind: UrnKind::Tracks,
        id,
    })
}

pub fn canonical_track_urn(raw: &str) -> Option<String> {
    Urn::parse_track(raw).map(|urn| urn.to_string())
}

pub fn track_id(urn: &str) -> Option<&str> {
    urn.strip_prefix(TRACK_URN_PREFIX).and_then(canonical_id)
}

pub fn track_urn_from_storage_name(name: &str) -> Option<String> {
    name.strip_prefix(TRACK_STORAGE_PREFIX)
        .and_then(track_urn_of)
        .map(|urn| urn.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Urn, UrnKind, canonical_track_urn, track_id, track_urn_from_storage_name};

    #[test]
    fn bare_ids_and_track_urns_meet_in_one_canonical_urn() {
        for raw in [
            "42",
            " 42 ",
            "soundcloud:tracks:42",
            " soundcloud:tracks:42",
        ] {
            assert_eq!(
                canonical_track_urn(raw).as_deref(),
                Some("soundcloud:tracks:42"),
                "{raw:?}"
            );
        }
        assert!(canonical_track_urn("9223372036854775807").is_some());
    }

    #[test]
    fn anything_but_a_track_id_is_rejected() {
        for raw in [
            "",
            "0",
            "042",
            "-4",
            "+4",
            "4a",
            "soundcloud:tracks:",
            "soundcloud:tracks:0",
            "soundcloud:tracks:042",
            "soundcloud:tracks:5:6",
            "soundcloud:users:5",
            "soundcloud:playlists:5",
            "tracks:5",
            "soundcloud_tracks_5",
            "9223372036854775808",
        ] {
            assert_eq!(canonical_track_urn(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn track_id_reads_only_a_canonical_track_urn() {
        assert_eq!(track_id("soundcloud:tracks:42"), Some("42"));
        assert_eq!(track_id("42"), None);
        assert_eq!(track_id("soundcloud:users:42"), None);
        assert_eq!(track_id("soundcloud:tracks:042"), None);
    }

    #[test]
    fn storage_names_decode_only_canonical_track_names() {
        assert_eq!(
            track_urn_from_storage_name("soundcloud_tracks_42").as_deref(),
            Some("soundcloud:tracks:42")
        );
        for name in [
            "42",
            "soundcloud_tracks_042",
            "soundcloud_tracks_",
            "soundcloud_users_42",
            "soundcloud_tracks_42_x",
            "foo_bar",
        ] {
            assert_eq!(track_urn_from_storage_name(name), None, "{name:?}");
        }
    }

    #[test]
    fn urn_parses_every_kind_and_formats_back() {
        for (raw, kind, id) in [
            ("soundcloud:tracks:7", UrnKind::Tracks, 7),
            ("soundcloud:users:123456", UrnKind::Users, 123456),
            ("soundcloud:playlists:9", UrnKind::Playlists, 9),
            ("soundcloud:comments:5", UrnKind::Comments, 5),
        ] {
            let urn: Urn = raw.parse().unwrap();
            assert_eq!(urn.kind(), kind);
            assert_eq!(urn.id(), id);
            assert_eq!(urn.to_string(), raw);
            assert!(urn.is(kind));
        }
    }

    #[test]
    fn urn_rejects_malformed_text() {
        for raw in [
            "",
            "42",
            "soundcloud:tracks",
            "soundcloud:tracks:",
            "soundcloud:tracks:042",
            "soundcloud:tracks:5:6",
            "soundcloud:artists:5",
            "soundcloud:system-playlists:5",
            " soundcloud:tracks:5",
            "SoundCloud:tracks:5",
        ] {
            assert_eq!(Urn::parse(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn urn_new_needs_a_positive_id() {
        assert!(Urn::new(UrnKind::Users, 1).is_some());
        assert!(Urn::new(UrnKind::Users, 0).is_none());
        assert!(Urn::new(UrnKind::Users, -3).is_none());
    }

    #[test]
    fn urn_goes_through_json_as_a_string() {
        let urn = Urn::new(UrnKind::Tracks, 42).unwrap();
        let text = serde_json::to_string(&urn).unwrap();
        assert_eq!(text, "\"soundcloud:tracks:42\"");
        assert_eq!(serde_json::from_str::<Urn>(&text).unwrap(), urn);
        assert!(serde_json::from_str::<Urn>("\"nope\"").is_err());
    }

    #[test]
    fn parse_track_matches_the_canonical_helper() {
        assert_eq!(
            Urn::parse_track(" 42 ").unwrap().to_string(),
            "soundcloud:tracks:42"
        );
        assert_eq!(Urn::parse_track("soundcloud:users:42"), None);
    }
}
