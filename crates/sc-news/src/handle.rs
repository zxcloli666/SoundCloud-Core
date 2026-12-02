use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_app::{App, Event, Slice, WindowState};
use sc_auth::Auth;
use sc_i18n::Lang;
use sc_net::RawFetcher;
use sc_settings::SettingsHandle;
use sc_store::{Doc, Error as StoreError};
use tokio::runtime::Handle;
use tokio::task::AbortHandle;

use crate::NewsConfig;
use crate::actions::execute_action;
use crate::cache::NewsCache;
use crate::catalog::{NewsActionDef, NewsIndex, NewsKind};
use crate::filter::{PendingMedia, render};
use crate::model::{
    NewsActResult, NewsAnnouncementSlice, NewsBannerSlice, NewsChannelSlice, NewsFeedSlice,
    NewsNavigate, NewsStatus,
};
use crate::store::{self, NewsDoc};
use crate::sync;
use crate::target::TargetContext;
use crate::watch;

pub(crate) struct State {
    pub lang: Lang,
    pub index: Option<NewsIndex>,
    pub status: NewsStatus,
    pub latched: HashSet<String>,
    pub launch_window_open: bool,
    pub cached_media: HashSet<String>,
    pub methods: HashSet<String>,
    pub active_actions: HashMap<String, Vec<NewsActionDef>>,
    pub last_fetch_failed: bool,
    pub last_attempt_mono_ms: Option<u64>,
    pub last_manual_mono_ms: Option<u64>,
    pub tasks: Vec<AbortHandle>,
    pub window_task: Option<AbortHandle>,
    pub media_task: Option<AbortHandle>,
}

pub(crate) struct Inner {
    pub app_version: String,
    pub doc: Doc<NewsDoc>,
    pub settings: SettingsHandle,
    pub auth: Auth,
    pub fetcher: RawFetcher,
    pub cache: NewsCache,
    pub config: NewsConfig,
    pub runtime: Handle,
    pub started_mono_ms: u64,
    pub channel_slice: Slice<NewsChannelSlice>,
    pub feed_slice: Slice<NewsFeedSlice>,
    pub announcement_slice: Slice<NewsAnnouncementSlice>,
    pub banner_slice: Slice<NewsBannerSlice>,
    pub window_slice: Slice<WindowState>,
    pub navigate: Event<NewsNavigate>,
    pub fetch_lock: tokio::sync::Mutex<()>,
    pub state: Mutex<State>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.abort_all();
    }
}

impl Inner {
    pub(crate) fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn abort_all(&self) {
        let mut state = self.lock_state();
        for task in state.tasks.drain(..) {
            task.abort();
        }
        if let Some(task) = state.window_task.take() {
            task.abort();
        }
        if let Some(task) = state.media_task.take() {
            task.abort();
        }
    }

    pub(crate) fn target_context(&self) -> TargetContext {
        let session = self.auth.session();
        let lang = self.lock_state().lang;
        TargetContext {
            app_version: self.app_version.clone(),
            os: self.config.os.clone(),
            lang,
            logged_in: session.logged_in,
            premium: session.premium,
            now_unix_ms: self.config.clock.now_unix_ms(),
        }
    }

    pub(crate) fn republish(self: &Arc<Self>) -> Vec<PendingMedia> {
        let ctx = self.target_context();
        let doc = self.doc.get();
        let views = {
            let mut state = self.lock_state();
            let mut views = render(
                state.index.as_ref(),
                &ctx,
                &doc,
                &state.latched,
                &state.cached_media,
                &state.methods,
                state.status,
            );
            state.active_actions = std::mem::take(&mut views.active_actions);
            views
        };
        watch::arm_window_timer(self, views.next_boundary_ms);
        if self.channel_slice.read(|cur| *cur != views.channel) {
            self.channel_slice.set(views.channel);
        }
        if self.feed_slice.read(|cur| *cur != views.feed) {
            self.feed_slice.set(views.feed);
        }
        if self
            .announcement_slice
            .read(|cur| *cur != views.announcement)
        {
            self.announcement_slice.set(views.announcement);
        }
        if self.banner_slice.read(|cur| *cur != views.banner) {
            self.banner_slice.set(views.banner);
        }
        views.pending_media
    }

    pub(crate) fn on_settings_changed(self: &Arc<Self>) {
        let next = read_lang(&self.settings);
        let changed = {
            let mut state = self.lock_state();
            if state.lang == next {
                false
            } else {
                state.lang = next;
                true
            }
        };
        if changed {
            let pending = self.republish();
            sync::spawn_media_prefetch(self, pending);
        }
    }
}

#[derive(Clone)]
pub struct NewsHandle(pub(crate) Arc<Inner>);

impl NewsHandle {
    pub fn channel(&self) -> NewsChannelSlice {
        self.0.channel_slice.get()
    }

    pub fn feed(&self) -> NewsFeedSlice {
        self.0.feed_slice.get()
    }

    pub fn announcement(&self) -> NewsAnnouncementSlice {
        self.0.announcement_slice.get()
    }

    pub fn banner(&self) -> NewsBannerSlice {
        self.0.banner_slice.get()
    }

    pub async fn refresh(&self, manual: bool) {
        sync::refresh(&self.0, manual, false).await;
    }

    pub fn mark_read(&self, ids: Option<&[String]>) {
        let target_ids: Vec<String> = match ids {
            Some(list) => list.to_vec(),
            None => self
                .0
                .feed_slice
                .get()
                .items
                .into_iter()
                .map(|item| item.id)
                .collect(),
        };
        if store::mark_read(&self.0.doc, &target_ids) {
            self.0.republish();
        }
    }

    pub fn mark_seen(&self, id: &str) {
        let known = self.0.lock_state().index.as_ref().is_some_and(|idx| {
            idx.items
                .iter()
                .any(|item| item.id == id && item.kind == NewsKind::Announce)
        });
        if !known {
            return;
        }
        store::mark_seen(&self.0.doc, id);
    }

    pub fn dismiss(&self, id: &str) {
        let found = self.0.lock_state().index.as_ref().and_then(|idx| {
            idx.items
                .iter()
                .find(|item| item.id == id)
                .map(|item| (item.kind, item.hash.clone(), item.style.dismissible))
        });
        let Some((kind, hash, dismissible)) = found else {
            return;
        };
        let changed = match kind {
            NewsKind::Chat => false,
            NewsKind::Announce => store::dismiss_announce(&self.0.doc, id),
            NewsKind::Banner if dismissible => store::dismiss_banner(&self.0.doc, id, &hash),
            NewsKind::Banner => false,
        };
        if changed {
            let pending = self.0.republish();
            sync::spawn_media_prefetch(&self.0, pending);
        }
    }

    pub async fn act(&self, app: &App, item_id: &str, action_id: &str) -> NewsActResult {
        let action = self
            .0
            .lock_state()
            .active_actions
            .get(item_id)
            .and_then(|list| list.iter().find(|a| a.id == action_id))
            .cloned();
        let Some(action) = action else {
            return NewsActResult {
                ok: false,
                error: Some("action unavailable".to_owned()),
            };
        };
        execute_action(app, &self.0.navigate, &action).await
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.0.doc.flush().await
    }

    pub fn shutdown(&self) {
        self.0.abort_all();
    }
}

pub(crate) fn read_lang(settings: &SettingsHandle) -> Lang {
    settings.read(|s| Lang::parse(s.language.code()))
}
