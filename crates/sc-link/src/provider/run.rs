use std::sync::Weak;
use std::time::Duration;

use sc_api::Call;
use sc_chat::{LoginBegin, LoginTarget};
use serde::Deserialize;

use super::fail::apply_fail;
use super::sealed::poll_sealed;
use super::view::{ConflictPreviewView, MergePreviewView, ProviderPhase};
use super::{Inner, ProviderAuth};
use crate::channel::Way;
use crate::fail::Fail;

const POLL_INTERVAL: Duration = Duration::from_millis(1200);
const MAX_POLLS: usize = 300;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusWire {
    status: String,
    session_id: Option<String>,
    error: Option<String>,
    merge: Option<MergeWire>,
    conflict: Option<ConflictWire>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeWire {
    sc_user_id: String,
    sc_username: String,
    sc_avatar_url: Option<String>,
    local_likes: i64,
    local_playlists: i64,
    local_followings: i64,
    local_comments: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConflictWire {
    provider: String,
    existing_owner_user_id: String,
    existing_username: Option<String>,
    existing_avatar_url: Option<String>,
    #[serde(default)]
    action: String,
    #[serde(default)]
    blockers: Vec<String>,
}

pub(super) async fn run_provider(weak: Weak<Inner>, turn: u64, provider: String, mode: String) {
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let handle = ProviderAuth(inner);
    let begun = match begin(&handle, &provider, &mode).await {
        Ok(begun) => begun,
        Err(fail) => {
            handle.change(turn, |view| apply_fail(view, fail));
            return;
        }
    };
    let (started, sealed) = begun;

    let browser_failed = handle.0.ctx.opener.open_url(&started.url).is_err();
    if !handle.change(turn, |view| {
        view.phase = ProviderPhase::Waiting;
        view.url = Some(started.url.clone());
        view.login_request_id = Some(started.login_request_id.clone());
        view.browser_failed = browser_failed;
        view.sealed = sealed;
    }) {
        return;
    }

    if sealed {
        poll_sealed(weak, turn, started.login_request_id, mode).await;
        return;
    }

    let request_id = started.login_request_id;
    for _ in 0..MAX_POLLS {
        tokio::time::sleep(POLL_INTERVAL).await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let handle = ProviderAuth(inner);
        if !handle.current(turn) {
            return;
        }
        let Ok(status) = handle
            .0
            .api
            .call::<StatusWire>(
                Call::get("/auth/providers/status")
                    .query("id", &request_id)
                    .quiet(),
            )
            .await
        else {
            continue;
        };

        match status.status.as_str() {
            "pending" | "processing" => continue,
            "completed" => {
                if mode == "login"
                    && let Some(token) = status.session_id.as_deref()
                    && let Err(error) = handle.0.ctx.auth.set_session(token).await
                {
                    handle.change(turn, |view| {
                        view.phase = ProviderPhase::Failed;
                        view.error = Some(error.to_string());
                    });
                    return;
                }
                let _ = handle.0.ctx.auth.refresh_account().await;
                handle.change(turn, |view| {
                    view.phase = ProviderPhase::Done;
                    view.error = None;
                });
                return;
            }
            "merge_pending" => {
                let merge = status.merge.map(|m| MergePreviewView {
                    sc_user_id: m.sc_user_id,
                    sc_username: m.sc_username,
                    sc_avatar_url: m.sc_avatar_url,
                    local_likes: m.local_likes,
                    local_playlists: m.local_playlists,
                    local_followings: m.local_followings,
                    local_comments: m.local_comments,
                });
                handle.change(turn, |view| {
                    view.phase = ProviderPhase::MergePending;
                    view.merge = merge;
                });
                return;
            }
            "conflict" => {
                let conflict = status.conflict.map(|c| ConflictPreviewView {
                    provider: c.provider,
                    existing_owner_user_id: c.existing_owner_user_id,
                    existing_username: c.existing_username,
                    existing_avatar_url: c.existing_avatar_url,
                    action: c.action,
                    blockers: c.blockers,
                });
                handle.change(turn, |view| {
                    view.phase = ProviderPhase::Conflict;
                    view.conflict = conflict;
                    view.error = status.error;
                });
                return;
            }
            _ => {
                handle.change(turn, |view| {
                    view.phase = ProviderPhase::Failed;
                    view.error = status.error.or_else(|| Some("Sign-in failed".to_owned()));
                });
                return;
            }
        }
    }

    if let Some(inner) = weak.upgrade() {
        ProviderAuth(inner).change(turn, |view| {
            view.phase = ProviderPhase::Failed;
            view.error = Some("Sign-in timed out".to_owned());
        });
    }
}

async fn begin(
    handle: &ProviderAuth,
    provider: &str,
    mode: &str,
) -> Result<(LoginBegin, bool), Fail> {
    let channel = &handle.0.ctx.channel;
    match mode {
        "login" => {
            let way = Way::default();
            channel
                .provider_begin(provider, LoginTarget::Fresh, way)
                .await
        }
        "relogin" => {
            let way = Way {
                plain: false,
                sealed_only: true,
            };
            channel
                .provider_begin(provider, LoginTarget::Current, way)
                .await
        }
        _ => Ok((channel.provider_start_plain(provider, mode).await?, false)),
    }
}
