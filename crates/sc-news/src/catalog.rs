use std::collections::HashMap;

use sc_i18n::Lang;

use crate::model::{
    NewsActionKind, NewsActionStyle, NewsMediaRole, NewsPage, NewsSettingsPlace, NewsTone,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsIndex {
    pub generated_ms: u64,
    pub rev: String,
    pub items: Vec<RawNewsItem>,
    pub revoked: Vec<RevokedNews>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokedNews {
    pub id: String,
    pub hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsKind {
    Chat,
    Announce,
    Banner,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNewsItem {
    pub id: String,
    pub rev: String,
    pub hash: String,
    pub kind: NewsKind,
    pub also_in_chat: bool,
    pub published_at_ms: u64,
    pub priority: u8,
    pub window: Option<NewsWindow>,
    pub target: NewsTarget,
    pub style: NewsStyle,
    pub text: HashMap<Lang, LocalizedText>,
    pub media: Vec<NewsMediaRef>,
    pub actions: Vec<NewsActionDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewsWindow {
    pub from_ms: Option<u64>,
    pub until_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewsTarget {
    pub min_app: Option<String>,
    pub max_app: Option<String>,
    pub star: Option<bool>,
    pub os: Option<Vec<String>>,
    pub strict_lang: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsStyle {
    pub accent: String,
    pub tone: NewsTone,
    pub dismissible: bool,
}

impl Default for NewsStyle {
    fn default() -> Self {
        Self {
            accent: "violet".to_owned(),
            tone: NewsTone::Info,
            dismissible: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalizedText {
    pub title: String,
    pub summary: Option<String>,
    pub body: Option<String>,
    pub badge: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsMediaRef {
    pub path: String,
    pub sha256: String,
    pub size: usize,
    pub width: u32,
    pub height: u32,
    pub role: NewsMediaRole,
    pub alt: Option<HashMap<Lang, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsActionDef {
    pub id: String,
    pub style: NewsActionStyle,
    pub label: HashMap<Lang, String>,
    pub payload: NewsActionPayload,
}

impl NewsActionDef {
    pub fn kind(&self) -> NewsActionKind {
        match &self.payload {
            NewsActionPayload::Link { .. } => NewsActionKind::Link,
            NewsActionPayload::Route(_) => NewsActionKind::Route,
            NewsActionPayload::Play(_) => NewsActionKind::Play,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsActionPayload {
    Link { url: String },
    Route(NewsRouteTarget),
    Play(NewsPlayMedia),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NewsThemeMode {
    #[default]
    View,
    Try,
    Install,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsChatTarget {
    Public,
    News,
    Conv(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsRoomTarget {
    Code(String),
    HostId(String),
    OpenList,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsRouteTarget {
    Page {
        page: NewsPage,
        param: Option<String>,
    },
    Setting {
        category: NewsSettingsPlace,
        focus: Option<String>,
    },
    Theme {
        theme_id: String,
        mode: NewsThemeMode,
    },
    Star {
        intent: Option<String>,
        plan: Option<String>,
        offer_id: Option<String>,
    },
    Chat(NewsChatTarget),
    Room(NewsRoomTarget),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsStationTarget {
    Home,
    Cluster(String),
    SimilarUrn(String),
    ArtistId(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsPlayMedia {
    Track { urn: String },
    Playlist { urn: String, shuffle: bool },
    Album { album_id: String, shuffle: bool },
    Station { station: NewsStationTarget },
}
