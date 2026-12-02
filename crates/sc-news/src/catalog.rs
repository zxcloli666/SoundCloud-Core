use sc_i18n::{Lang, text};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const SHOW_NEWS: bool = true;
pub const DISCORD_NEWS_ID: &str = "discord-server-2025-04";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NewsAccent {
    #[default]
    Violet,
    Amber,
    Sky,
    Emerald,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsDef {
    pub id: &'static str,
    pub title_key: &'static str,
    pub description_key: &'static str,
    pub body_key: &'static str,
    pub accent: NewsAccent,
    pub image: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub enabled: bool,
    pub entries: Vec<NewsDef>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            enabled: SHOW_NEWS,
            entries: vec![NewsDef {
                id: DISCORD_NEWS_ID,
                title_key: "news.discord_title",
                description_key: "news.discord_description",
                body_key: "news.discord_body",
                accent: NewsAccent::Sky,
                image: None,
            }],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NewsItem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub body: String,
    pub accent: NewsAccent,
    pub image: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NewsState {
    pub items: Vec<NewsItem>,
    pub close_label: String,
}

impl Catalog {
    pub fn contains(&self, id: &str) -> bool {
        self.entries.iter().any(|entry| entry.id == id)
    }

    pub fn render(&self, lang: Lang, dismissed: &[String]) -> NewsState {
        let items = if self.enabled {
            self.entries
                .iter()
                .filter(|entry| !dismissed.iter().any(|id| id == entry.id))
                .map(|entry| NewsItem {
                    id: entry.id.to_string(),
                    title: text(lang, entry.title_key),
                    description: text(lang, entry.description_key),
                    body: text(lang, entry.body_key),
                    accent: entry.accent,
                    image: entry.image.map(str::to_string),
                })
                .collect()
        } else {
            Vec::new()
        };
        NewsState {
            items,
            close_label: text(lang, "news.close"),
        }
    }
}
