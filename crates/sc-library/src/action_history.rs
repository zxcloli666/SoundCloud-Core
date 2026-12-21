use std::collections::HashSet;

use sc_api::Call;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::library::Library;

pub const ACTION_HISTORY_KEY: &str = "library.action_history";

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct ActionHistoryItem {
    pub id: String,
    pub action: String,
    #[serde(alias = "targetUrn")]
    pub target_urn: String,
    #[serde(alias = "targetTitle")]
    pub target_title: Option<String>,
    #[serde(alias = "secondaryUrn")]
    pub secondary_urn: Option<String>,
    #[serde(alias = "secondaryTitle")]
    pub secondary_title: Option<String>,
    #[serde(alias = "createdAt")]
    pub created_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct ActionHistoryState {
    pub items: Vec<ActionHistoryItem>,
    #[serde(alias = "nextCursor")]
    pub next_cursor: Option<String>,
    pub loading: bool,
    #[serde(alias = "loadingMore")]
    pub loading_more: bool,
    pub loaded: bool,
    pub error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
struct WirePage {
    #[serde(default)]
    items: Vec<ActionHistoryItem>,
    #[serde(default)]
    #[serde(alias = "nextCursor")]
    next_cursor: Option<String>,
}

fn clamp_limit(limit: Option<u32>) -> u32 {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

impl Library {
    pub async fn refresh_action_history(&self, limit: Option<u32>) -> bool {
        if self.me().is_none() {
            self.forget_action_history();
            return false;
        }
        let generation = self.generation();
        self.0.action_history.update(|state| {
            state.loading = true;
            state.error = None;
        });
        let call = Call::get("/me/action-history").query("limit", clamp_limit(limit));
        match self.0.api.call::<WirePage>(call).await {
            Ok(page) => {
                if self.generation() != generation {
                    return false;
                }
                self.0.action_history.set(ActionHistoryState {
                    items: page.items,
                    next_cursor: page.next_cursor,
                    loading: false,
                    loading_more: false,
                    loaded: true,
                    error: None,
                });
                true
            }
            Err(err) => {
                if self.generation() != generation {
                    return false;
                }
                let message = err.to_string();
                self.0.action_history.update(|state| {
                    state.loading = false;
                    state.error = Some(message);
                });
                false
            }
        }
    }

    pub async fn more_action_history(&self, limit: Option<u32>) -> bool {
        if self.me().is_none() {
            return false;
        }
        let cursor = self.0.action_history.read(|state| {
            if state.loading || state.loading_more {
                None
            } else {
                state.next_cursor.clone()
            }
        });
        let Some(cursor) = cursor else {
            return false;
        };
        let generation = self.generation();
        self.0.action_history.update(|state| {
            state.loading_more = true;
            state.error = None;
        });
        let call = Call::get("/me/action-history")
            .query("before", &cursor)
            .query("limit", clamp_limit(limit));
        match self.0.api.call::<WirePage>(call).await {
            Ok(page) => {
                if self.generation() != generation {
                    return false;
                }
                self.0.action_history.update(|state| {
                    let mut seen: HashSet<String> =
                        state.items.iter().map(|item| item.id.clone()).collect();
                    for item in page.items {
                        if seen.insert(item.id.clone()) {
                            state.items.push(item);
                        }
                    }
                    state.next_cursor = page.next_cursor;
                    state.loading_more = false;
                    state.loaded = true;
                    state.error = None;
                });
                true
            }
            Err(err) => {
                if self.generation() != generation {
                    return false;
                }
                let message = err.to_string();
                self.0.action_history.update(|state| {
                    state.loading_more = false;
                    state.error = Some(message);
                });
                false
            }
        }
    }

    pub async fn clear_action_history(&self) -> bool {
        if self.me().is_none() {
            return false;
        }
        let generation = self.generation();
        match self
            .0
            .api
            .call::<IgnoredAny>(Call::delete("/me/action-history"))
            .await
        {
            Ok(_) => {
                if self.generation() != generation {
                    return false;
                }
                self.0.action_history.set(ActionHistoryState {
                    items: Vec::new(),
                    next_cursor: None,
                    loading: false,
                    loading_more: false,
                    loaded: true,
                    error: None,
                });
                true
            }
            Err(err) => {
                if self.generation() != generation {
                    return false;
                }
                let message = err.to_string();
                self.0.action_history.update(|state| {
                    state.error = Some(message);
                });
                false
            }
        }
    }

    pub(crate) fn forget_action_history(&self) {
        if self
            .0
            .action_history
            .read(|state| *state != ActionHistoryState::default())
        {
            self.0.action_history.set(ActionHistoryState::default());
        }
    }

    pub(crate) fn bump_action_history(&self) {
        if !self.0.action_history.read(|state| state.loaded) {
            return;
        }
        let library = self.clone();
        self.0.runtime.spawn(async move {
            library.refresh_action_history(None).await;
        });
    }
}
