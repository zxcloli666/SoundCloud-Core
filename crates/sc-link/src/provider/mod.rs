mod fail;
mod run;
mod sealed;
mod view;

use std::sync::{Arc, Mutex};

use sc_api::{Api, Call};
use sc_app::Slice;
use sc_rpc::RpcError;
use serde::Deserialize;

use crate::ctx::{Ctx, locked, publish};

pub use view::{
    CompleteMergeArgs, CompleteMergeView, ConflictPreviewView, EnabledProvidersView,
    MergePreviewView, ProviderAuthView, ProviderPhase, ResolveConflictArgs, ResolveConflictView,
    StartProviderArgs,
};

#[derive(Clone)]
pub struct ProviderAuth(pub(super) Arc<Inner>);

pub(super) struct Inner {
    pub(super) ctx: Ctx,
    pub(super) api: Api,
    slice: Slice<ProviderAuthView>,
    enabled_slice: Slice<EnabledProvidersView>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    turn: u64,
    view: ProviderAuthView,
}

#[derive(Deserialize)]
struct EnabledWire {
    providers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompleteMergeWire {
    connected: bool,
    sc_user_id: String,
    enqueued_likes: i64,
    enqueued_playlists: i64,
    enqueued_followings: i64,
    enqueued_comments: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolveConflictWire {
    resolved: bool,
    switched_session_id: Option<String>,
    username: Option<String>,
}

impl ProviderAuth {
    pub(crate) fn new(
        ctx: Ctx,
        api: Api,
        slice: Slice<ProviderAuthView>,
        enabled_slice: Slice<EnabledProvidersView>,
    ) -> Self {
        Self(Arc::new(Inner {
            ctx,
            api,
            slice,
            enabled_slice,
            state: Mutex::default(),
        }))
    }

    pub async fn refresh_enabled(&self) -> EnabledProvidersView {
        match self
            .0
            .api
            .call::<EnabledWire>(Call::get("/auth/providers").quiet())
            .await
        {
            Ok(wire) => {
                let view = EnabledProvidersView {
                    loaded: true,
                    providers: wire.providers,
                };
                publish(&self.0.enabled_slice, &view);
                view
            }
            Err(_) => self.0.enabled_slice.get(),
        }
    }

    pub fn start(&self, args: StartProviderArgs) {
        let mode = args.mode.unwrap_or_else(|| "login".to_owned());
        let provider = args.provider;
        let turn = {
            let mut state = locked(&self.0.state);
            state.turn += 1;
            state.view = ProviderAuthView {
                phase: ProviderPhase::Starting,
                provider: Some(provider.clone()),
                mode: Some(mode.clone()),
                ..ProviderAuthView::default()
            };
            self.show(&state);
            state.turn
        };
        let weak = Arc::downgrade(&self.0);
        self.0.ctx.runtime.spawn(async move {
            run::run_provider(weak, turn, provider, mode).await;
        });
    }

    pub fn view(&self) -> ProviderAuthView {
        locked(&self.0.state).view.clone()
    }

    pub fn connect_soundcloud(&self) {
        self.start(StartProviderArgs {
            provider: "soundcloud".to_owned(),
            mode: Some("link".to_owned()),
        });
    }

    pub fn reopen(&self) {
        let Some(url) = self.0.slice.get().url else {
            return;
        };
        if self.0.ctx.opener.open_url(&url).is_err() {
            let mut state = locked(&self.0.state);
            state.view.browser_failed = true;
            self.show(&state);
        }
    }

    pub fn cancel(&self) {
        let mut state = locked(&self.0.state);
        let sealed = state.view.sealed;
        state.turn += 1;
        state.view = ProviderAuthView::default();
        self.show(&state);
        drop(state);
        if sealed {
            self.0.ctx.channel.cancel();
        }
    }

    pub async fn complete_soundcloud_merge(
        &self,
        args: CompleteMergeArgs,
    ) -> Result<CompleteMergeView, RpcError> {
        let body = serde_json::json!({
            "loginRequestId": args.login_request_id,
            "mode": args.mode,
        });
        let wire = self
            .0
            .api
            .call::<CompleteMergeWire>(
                Call::post("/auth/providers/soundcloud/complete-link").json(&body),
            )
            .await
            .map_err(|error| RpcError::new("sc_merge_failed", error.to_string()))?;
        let _ = self.0.ctx.auth.refresh_account().await;
        self.0.ctx.auth.reload_user();
        self.cancel();
        Ok(CompleteMergeView {
            connected: wire.connected,
            sc_user_id: wire.sc_user_id,
            enqueued_likes: wire.enqueued_likes,
            enqueued_playlists: wire.enqueued_playlists,
            enqueued_followings: wire.enqueued_followings,
            enqueued_comments: wire.enqueued_comments,
        })
    }

    pub async fn resolve_provider_conflict(
        &self,
        args: ResolveConflictArgs,
    ) -> Result<ResolveConflictView, RpcError> {
        let body = serde_json::json!({
            "loginRequestId": args.login_request_id,
        });
        let wire = self
            .0
            .api
            .call::<ResolveConflictWire>(Call::post("/auth/providers/conflict/resolve").json(&body))
            .await
            .map_err(|error| RpcError::new("conflict_resolve_failed", error.to_string()))?;
        let switched = wire
            .switched_session_id
            .as_deref()
            .map(str::trim)
            .filter(|sid| !sid.is_empty());
        if let Some(sid) = switched {
            self.0.ctx.auth.set_session(sid).await?;
        }
        let _ = self.0.ctx.auth.refresh_account().await;
        {
            let mut state = locked(&self.0.state);
            state.turn += 1;
            state.view.phase = ProviderPhase::Done;
            state.view.conflict = None;
            state.view.merge = None;
            state.view.error = None;
            self.show(&state);
        }
        Ok(ResolveConflictView {
            resolved: wire.resolved,
            switched_account: switched.is_some(),
            username: wire.username,
        })
    }

    pub(super) fn current(&self, turn: u64) -> bool {
        locked(&self.0.state).turn == turn
    }

    pub(super) fn change(&self, turn: u64, edit: impl FnOnce(&mut ProviderAuthView)) -> bool {
        let mut state = locked(&self.0.state);
        if state.turn != turn {
            return false;
        }
        edit(&mut state.view);
        self.show(&state);
        true
    }

    fn show(&self, state: &State) {
        publish(&self.0.slice, &state.view);
        let active = matches!(
            state.view.phase,
            ProviderPhase::Starting | ProviderPhase::Waiting
        );
        self.0.ctx.auth.set_oauth_active(active);
    }
}
