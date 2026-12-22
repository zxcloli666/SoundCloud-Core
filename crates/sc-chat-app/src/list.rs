use std::collections::HashSet;

use sc_chat::{
    ChatResult, ConvId, ConversationKind, ConversationSummary, ListFilter, ListQuery, STAR_CHAT_ID,
    is_star_chat,
};
use sc_chat_runtime::LIST_MAX;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::{Chat, State};
use crate::conv::{ChatConv, avatar_media, webhook_media};
use crate::mute::next_lapse;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatList {
    pub filter: ListFilter,
    pub ids: Vec<ConvId>,
    pub more: bool,
    pub loading: bool,
    pub requests: Vec<ConvId>,
    pub public_id: Option<ConvId>,
}

impl Default for ChatList {
    fn default() -> Self {
        Self {
            filter: ListFilter::All,
            ids: Vec::new(),
            more: false,
            loading: false,
            requests: Vec::new(),
            public_id: None,
        }
    }
}

struct Loaded {
    items: Vec<ConversationSummary>,
    more: bool,
    requests: Vec<ConversationSummary>,
}

impl Chat {
    pub(crate) fn set_filter(&self, filter: ListFilter) {
        {
            let mut state = self.state();
            if state.filter == filter {
                return;
            }
            state.filter = filter;
            state.pages = 1;
            state.loading = state.up;
        }
        self.publish_list_head();
        self.0.refresh.notify_one();
    }

    pub(crate) fn list_more(&self) {
        let asked = {
            let mut state = self.state();
            let more = self.0.slices.list.read(|list| list.more);
            if !state.up || !more || state.loading {
                false
            } else {
                state.pages += 1;
                state.loading = true;
                true
            }
        };
        if asked {
            self.publish_list_head();
            self.0.refresh.notify_one();
        }
    }

    pub(crate) async fn refresh_list(&self) {
        let (filter, pages, up) = {
            let state = self.state();
            (state.filter, state.pages, state.up)
        };
        if !up || self.0.runtime.core().is_none() {
            self.clear_list();
            return;
        }
        let loaded = match self.load(filter, pages).await {
            Ok(loaded) => loaded,
            Err(error) => {
                tracing::warn!(%error, "the chat list was not read");
                self.state().loading = false;
                self.publish_list_head();
                return;
            }
        };
        self.publish_loaded(filter, loaded);
    }

    async fn load(&self, filter: ListFilter, pages: usize) -> ChatResult<Loaded> {
        let mut items = Vec::new();
        let mut cursor = None;
        for _ in 0..pages {
            let page = self
                .0
                .runtime
                .conversations(ListQuery {
                    filter,
                    cursor: cursor.take(),
                    limit: LIST_MAX,
                })
                .await?;
            items.extend(page.items);
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        let requests = match filter {
            ListFilter::Requests => items.clone(),
            _ => {
                self.0
                    .runtime
                    .conversations(ListQuery {
                        filter: ListFilter::Requests,
                        cursor: None,
                        limit: LIST_MAX,
                    })
                    .await?
                    .items
            }
        };
        Ok(Loaded {
            items,
            more: cursor.is_some(),
            requests,
        })
    }

    fn publish_loaded(&self, filter: ListFilter, loaded: Loaded) {
        let now = self.0.clock.now_ms();
        let mut state = self.state();
        if state.filter != filter {
            self.0.refresh.notify_one();
            return;
        }
        let me = self.0.status.borrow().chat.user_id.clone();
        if let Some(found) = loaded
            .items
            .iter()
            .chain(&loaded.requests)
            .find(|summary| summary.kind == ConversationKind::Public)
        {
            state.public = Some(found.clone());
        }
        if let Some(found) = loaded.items.iter().find(|summary| is_star_chat(summary.id)) {
            state.star = Some(found.clone());
        } else if filter == ListFilter::All && !loaded.more {
            state.star = None;
        }
        state.loading = false;
        let public = state.public.clone();
        let star = state.star.clone();
        let listed: Vec<&ConversationSummary> = loaded
            .items
            .iter()
            .filter(|summary| in_list(summary))
            .collect();
        let requests: Vec<&ConversationSummary> = loaded
            .requests
            .iter()
            .filter(|summary| in_list(summary))
            .collect();
        let shown: Vec<&ConversationSummary> = listed
            .iter()
            .chain(&requests)
            .copied()
            .chain(public.as_ref())
            .chain(star.as_ref())
            .collect();
        self.publish_convs(&mut state, &shown, me.as_deref(), now);
        let list = ChatList {
            filter,
            ids: listed.iter().map(|summary| summary.id).collect(),
            more: loaded.more,
            loading: false,
            requests: requests.iter().map(|summary| summary.id).collect(),
            public_id: public.as_ref().map(|summary| summary.id),
        };
        let slice = &self.0.slices.list;
        if slice.read(|current| *current != list) {
            slice.set(list);
        }
        drop(state);
        self.arm_lapse(next_lapse(shown.iter().copied(), now));
    }

    fn publish_convs(
        &self,
        state: &mut State,
        shown: &[&ConversationSummary],
        me: Option<&str>,
        now: i64,
    ) {
        let convs = &self.0.slices.convs;
        let mut kept = HashSet::new();
        for summary in shown {
            if !kept.insert(summary.id.to_string()) {
                continue;
            }
            if let Some(media_id) = avatar_media(summary) {
                state.media.insert(media_id, summary.id);
            }
            let view = ChatConv::of(summary, me, now);
            let id = summary.id.to_string();
            if convs.read(&id, |current| *current != view).unwrap_or(true) {
                convs.set(&id, view);
            }
        }
        for id in convs.ids() {
            if !kept.contains(&id) {
                convs.remove(&id);
            }
        }
    }

    fn publish_list_head(&self) {
        let state = self.state();
        let (filter, loading) = (state.filter, state.loading);
        let slice = &self.0.slices.list;
        if slice.read(|list| list.filter != filter || list.loading != loading) {
            slice.update(|list| {
                if list.filter != filter {
                    list.ids.clear();
                    list.more = false;
                }
                list.filter = filter;
                list.loading = loading;
            });
        }
    }

    fn clear_list(&self) {
        let mut state = self.state();
        state.public = None;
        state.star = None;
        let kept_media: HashSet<uuid::Uuid> = state
            .pictures
            .keys()
            .copied()
            .chain(state.uploads.keys().copied())
            .chain(state.shelf.view.items.iter().map(|i| i.id))
            .chain(
                state
                    .threads
                    .values()
                    .filter_map(|t| t.summary.as_ref().and_then(avatar_media)),
            )
            .chain(
                state
                    .threads
                    .values()
                    .flat_map(|t| webhook_media(&t.window.messages)),
            )
            .collect();
        state.media.retain(|id, _| kept_media.contains(id));
        state.loading = false;
        if let Some(lapse) = state.lapse.take() {
            lapse.timer.abort();
        }
        let convs = &self.0.slices.convs;
        for id in convs.ids() {
            convs.remove(&id);
        }
        let empty = ChatList {
            filter: state.filter,
            ..ChatList::default()
        };
        let slice = &self.0.slices.list;
        if slice.read(|current| *current != empty) {
            slice.set(empty);
        }
    }

    pub(crate) fn forget_conversations(&self, gone: &[ConvId]) {
        let mut state = self.state();
        state.media.retain(|_, conv| !gone.contains(conv));
        if state
            .public
            .as_ref()
            .is_some_and(|public| gone.contains(&public.id))
        {
            state.public = None;
        }
        if gone.contains(&STAR_CHAT_ID) {
            state.star = None;
        }
    }

    pub(crate) fn forget_account(&self) {
        let mut state = self.state();
        state.filter = ListFilter::All;
        state.pages = 1;
        state.public = None;
        state.star = None;
        state.media.clear();
    }
}

fn in_list(summary: &ConversationSummary) -> bool {
    !matches!(
        summary.kind,
        ConversationKind::Room | ConversationKind::Public | ConversationKind::Unknown
    )
}
