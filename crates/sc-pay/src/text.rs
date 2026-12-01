use std::collections::BTreeMap;

use sc_i18n::{Lang, plural_suffix, text_with};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayText {
    pub key: String,
    #[ts(type = "number | null")]
    pub count: Option<i64>,
    pub args: BTreeMap<String, String>,
}

impl PayText {
    pub fn plain(key: &str) -> Self {
        Self {
            key: key.to_string(),
            count: None,
            args: BTreeMap::new(),
        }
    }

    pub fn counted(key: &str, count: i64) -> Self {
        Self {
            count: Some(count),
            ..Self::plain(key)
        }
    }

    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.insert(name.to_string(), value.into());
        self
    }

    pub fn render(&self, lang: Lang) -> String {
        let count = self.count.map(|c| c.to_string());
        let key = match self.count {
            Some(c) => format!("{}_{}", self.key, plural_suffix(lang, c.unsigned_abs())),
            None => self.key.clone(),
        };
        let mut args: Vec<(&str, &str)> = self
            .args
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        if let Some(count) = &count {
            args.push(("count", count));
        }
        text_with(lang, &key, &args)
    }
}
