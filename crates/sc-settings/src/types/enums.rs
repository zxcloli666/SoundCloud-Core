use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use ts_rs::TS;

use super::codec::{de_eq_gains, de_opt_finite_f64};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ru,
    Tr,
    Ko,
    Pt,
    Es,
    Fr,
    Uk,
    De,
    Ar,
}

impl Language {
    pub const ALL: [Language; 10] = [
        Language::En,
        Language::Ru,
        Language::Tr,
        Language::Ko,
        Language::Pt,
        Language::Es,
        Language::Fr,
        Language::Uk,
        Language::De,
        Language::Ar,
    ];

    pub fn parse_lossy(raw: &str) -> Self {
        let code = raw.trim().split(['-', '_']).next().unwrap_or_default();
        match code.to_ascii_lowercase().as_str() {
            "en" => Self::En,
            "ru" => Self::Ru,
            "tr" => Self::Tr,
            "ko" => Self::Ko,
            "pt" => Self::Pt,
            "es" => Self::Es,
            "fr" => Self::Fr,
            "uk" => Self::Uk,
            "de" => Self::De,
            "ar" => Self::Ar,
            _ => Self::En,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
            Self::Tr => "tr",
            Self::Ko => "ko",
            Self::Pt => "pt",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::Uk => "uk",
            Self::De => "de",
            Self::Ar => "ar",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum StreamQuality {
    #[default]
    Auto,
    Sq,
    Hq,
    Uq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TS)]
#[ts(type = "0 | 10 | 20 | 30 | 60")]
pub enum SkipStuckAfterSec {
    #[default]
    Off,
    Sec10,
    Sec20,
    Sec30,
    Sec60,
}

impl SkipStuckAfterSec {
    pub const fn as_u16(self) -> u16 {
        match self {
            Self::Off => 0,
            Self::Sec10 => 10,
            Self::Sec20 => 20,
            Self::Sec30 => 30,
            Self::Sec60 => 60,
        }
    }

    pub const fn from_u64(value: u64) -> Option<Self> {
        match value {
            0 => Some(Self::Off),
            10 => Some(Self::Sec10),
            20 => Some(Self::Sec20),
            30 => Some(Self::Sec30),
            60 => Some(Self::Sec60),
            _ => None,
        }
    }
}

impl Serialize for SkipStuckAfterSec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u16(self.as_u16())
    }
}

impl<'de> Deserialize<'de> for SkipStuckAfterSec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u64::deserialize(deserializer)?;
        Self::from_u64(value).ok_or_else(|| {
            de::Error::invalid_value(de::Unexpected::Unsigned(value), &"one of 0, 10, 20, 30, 60")
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CrossfadeCurve {
    #[default]
    EqualPower,
    Linear,
    Smooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomCrossfade {
    Mine,
    #[default]
    Room,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomAccess {
    #[default]
    Private,
    Public,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum SearchPlayback {
    Similar,
    #[default]
    Results,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum LyricsHighlight {
    #[default]
    Word,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum VideoKind {
    Clip,
    Loop,
    Generated,
}

impl VideoKind {
    pub const ALL: [VideoKind; 3] = [VideoKind::Clip, VideoKind::Loop, VideoKind::Generated];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum VideoPlace {
    Cover,
    #[default]
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum TrackSort {
    #[default]
    Default,
    Reverse,
    Released,
    Plays,
    Likes,
    Reposts,
    Title,
    Artist,
    Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PlaylistPlace {
    Start,
    #[default]
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum YmImportOrder {
    #[default]
    Newest,
    Oldest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct EqCustomPreset {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "de_eq_gains")]
    pub gains: [f64; 10],
    #[serde(default, deserialize_with = "de_opt_finite_f64")]
    pub preamp: Option<f64>,
}
