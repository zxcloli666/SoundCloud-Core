use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewsStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Error,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewsTone {
    #[default]
    Info,
    Feature,
    Promo,
    Warning,
    Outage,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewsActionStyle {
    Primary,
    #[default]
    Secondary,
    Ghost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewsActionKind {
    Link,
    Route,
    Play,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewsMediaRole {
    Hero,
    Cover,
    Inline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewsInline {
    Text { text: String },
    Bold { text: String },
    Italic { text: String },
    Code { text: String },
    Link { label: String, url: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewsBlock {
    Paragraph {
        inlines: Vec<NewsInline>,
    },
    Heading {
        #[ts(type = "2 | 3")]
        level: u8,
        inlines: Vec<NewsInline>,
    },
    List {
        items: Vec<Vec<NewsInline>>,
    },
    Quote {
        inlines: Vec<NewsInline>,
    },
    Divider,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsMedia {
    pub sha256: String,
    pub role: NewsMediaRole,
    pub url: Option<String>,
    pub width: u32,
    pub height: u32,
    pub alt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsAction {
    pub id: String,
    pub label: String,
    pub style: NewsActionStyle,
    pub kind: NewsActionKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsPreview {
    pub id: String,
    pub title: String,
    pub snippet: String,
    #[ts(type = "number")]
    #[serde(alias = "publishedAt")]
    pub published_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsChannelSlice {
    pub title: String,
    pub unread: u32,
    pub total: u32,
    pub last: Option<NewsPreview>,
    pub status: NewsStatus,
    #[ts(type = "number | null")]
    #[serde(alias = "checkedAt")]
    pub checked_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsMessage {
    pub id: String,
    #[ts(type = "number")]
    #[serde(alias = "publishedAt")]
    pub published_at: u64,
    pub title: String,
    pub summary: Option<String>,
    pub badge: Option<String>,
    pub body: Vec<NewsBlock>,
    pub media: Vec<NewsMedia>,
    pub actions: Vec<NewsAction>,
    pub accent: String,
    pub tone: NewsTone,
    pub read: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsFeedSlice {
    pub items: Vec<NewsMessage>,
    #[serde(alias = "firstUnreadId")]
    pub first_unread_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsAnnouncement {
    pub id: String,
    #[ts(type = "number")]
    #[serde(alias = "publishedAt")]
    pub published_at: u64,
    pub title: String,
    pub summary: Option<String>,
    pub badge: Option<String>,
    pub body: Vec<NewsBlock>,
    pub media: Vec<NewsMedia>,
    pub actions: Vec<NewsAction>,
    pub accent: String,
    pub tone: NewsTone,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsAnnouncementSlice {
    pub item: Option<NewsAnnouncement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsBanner {
    pub id: String,
    pub title: String,
    pub summary: Option<String>,
    pub body: Vec<NewsBlock>,
    pub action: Option<NewsAction>,
    pub accent: String,
    pub tone: NewsTone,
    pub dismissible: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsBannerSlice {
    pub item: Option<NewsBanner>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewsPage {
    Home,
    Moments,
    Search,
    Library,
    #[serde(alias = "librarySection")]
    LibrarySection,
    Offline,
    Discover,
    Recap,
    Chats,
    Settings,
    Track,
    Playlist,
    User,
    Artist,
    Album,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NewsSettingsPlace {
    General,
    Appearance,
    Audio,
    Voice,
    Chats,
    Account,
    Advanced,
    Network,
    Integrations,
    Storage,
    Video,
    Css,
    About,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewsNavigate {
    Page {
        page: NewsPage,
        id: Option<String>,
    },
    Setting {
        category: NewsSettingsPlace,
        focus: Option<String>,
    },
    #[serde(rename_all = "snake_case")]
    Theme {
        #[serde(alias = "themeId")]
        theme_id: String,
    },
    Star,
    #[serde(rename_all = "snake_case")]
    Chat {
        #[serde(alias = "convId")]
        conv_id: String,
    },
    #[serde(alias = "newsChat")]
    NewsChat,
    Room,
    #[serde(alias = "roomsOpen")]
    RoomsOpen,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct NewsRefreshArgs {
    #[serde(default)]
    #[ts(optional)]
    pub manual: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct NewsMarkReadArgs {
    #[serde(default)]
    #[ts(optional)]
    pub ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct NewsIdArgs {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct NewsActArgs {
    #[serde(alias = "itemId")]
    pub item_id: String,
    #[serde(alias = "actionId")]
    pub action_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct NewsActResult {
    pub ok: bool,
    pub error: Option<String>,
}
