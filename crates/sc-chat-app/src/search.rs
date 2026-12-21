use sc_chat::{ConvId, Millis, SearchQuery, Seq, UserId};
use sc_chat_runtime::SEARCH_MAX;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;
use crate::segments::{ChatSegment, plain};

const SEARCH_MIN: usize = 2;
const SEARCH_PAGE: u32 = 50;
const DEBOUNCE_MS: u64 = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatSearchState {
    #[default]
    Idle,
    Searching,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatHit {
    pub conv: ConvId,
    pub seq: Seq,
    pub at: Millis,
    pub author: UserId,
    pub snippet: Vec<ChatSegment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatSearch {
    pub query: String,
    pub conv: Option<ConvId>,
    pub state: ChatSearchState,
    pub hits: Vec<ChatHit>,
    pub more: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Asked {
    turn: u64,
    query: String,
    conv: Option<ConvId>,
    limit: u32,
}

impl Chat {
    pub(crate) fn search(&self, query: String, conv: Option<ConvId>) {
        let short = query.trim().chars().count() < SEARCH_MIN;
        let turn = {
            let mut state = self.state();
            let asked = &mut state.search;
            if asked.query == query && asked.conv == conv {
                return;
            }
            asked.turn += 1;
            asked.query = query.clone();
            asked.conv = conv;
            asked.limit = SEARCH_PAGE;
            let shown = if short {
                ChatSearchState::Idle
            } else {
                ChatSearchState::Searching
            };
            self.set_search(ChatSearch {
                query,
                conv,
                state: shown,
                hits: Vec::new(),
                more: false,
            });
            asked.turn
        };
        if short {
            return;
        }
        let weak = self.weak();
        let clock = self.0.clock.clone();
        self.0.handle.spawn(async move {
            clock.sleep(DEBOUNCE_MS).await;
            if let Some(inner) = weak.upgrade() {
                Chat(inner).run_search(turn).await;
            }
        });
    }

    pub(crate) async fn search_more(&self) {
        let turn = {
            let mut state = self.state();
            let asked = &mut state.search;
            let (more, searching) = self
                .0
                .slices
                .search
                .read(|search| (search.more, search.state == ChatSearchState::Searching));
            if !more || searching || asked.limit >= SEARCH_MAX {
                return;
            }
            asked.limit = (asked.limit + SEARCH_PAGE).min(SEARCH_MAX);
            asked.turn += 1;
            self.0
                .slices
                .search
                .update(|search| search.state = ChatSearchState::Searching);
            asked.turn
        };
        self.run_search(turn).await;
    }

    async fn run_search(&self, turn: u64) {
        let (text, conv, limit) = {
            let state = self.state();
            let asked = &state.search;
            if asked.turn != turn {
                return;
            }
            (asked.query.clone(), asked.conv, asked.limit)
        };
        let found = self
            .0
            .runtime
            .search(SearchQuery {
                text: text.clone(),
                conversation_id: conv,
                limit,
            })
            .await;
        let view = match found {
            Ok(hits) => ChatSearch {
                query: text,
                conv,
                state: ChatSearchState::Done,
                more: hits.len() as u32 >= limit && limit < SEARCH_MAX,
                hits: hits
                    .into_iter()
                    .map(|hit| ChatHit {
                        conv: hit.conversation_id,
                        seq: hit.seq,
                        at: hit.ts,
                        author: hit.sender,
                        snippet: plain(&hit.snippet),
                    })
                    .collect(),
            },
            Err(error) => {
                tracing::info!(%error, "chat search failed");
                ChatSearch {
                    query: text,
                    conv,
                    state: ChatSearchState::Failed,
                    hits: Vec::new(),
                    more: false,
                }
            }
        };
        let state = self.state();
        if state.search.turn == turn {
            self.set_search(view);
        }
    }

    fn set_search(&self, view: ChatSearch) {
        let slice = &self.0.slices.search;
        if slice.read(|current| *current != view) {
            slice.set(view);
        }
    }

    pub(crate) fn forget_search(&self) {
        let mut state = self.state();
        let turn = state.search.turn + 1;
        state.search = Asked {
            turn,
            ..Asked::default()
        };
        self.set_search(ChatSearch::default());
    }
}
