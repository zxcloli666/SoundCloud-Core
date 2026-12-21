use std::collections::BTreeMap;
use std::sync::Weak;

use sc_api::ApiEvent;
use sc_app::Change;
use sc_cache::CacheEvent;
use sc_diag::diag::ErrorKind;
use serde::Deserialize;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::errors::ErrorInput;
use crate::handle::{DiagHandle, Inner};
use crate::redact::cut;
use crate::session::requested_quality;

const PLAYER_NOTICE_EVENT: &str = "player.notice";
const REASON_MAX_CHARS: usize = 80;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
struct PlayerNoticePayload {
    kind: String,
    urn: String,
    #[serde(default)]
    detail: Option<String>,
}

pub(crate) async fn api_loop(weak: Weak<Inner>, mut events: broadcast::Receiver<ApiEvent>) {
    loop {
        match events.recv().await {
            Ok(ApiEvent::RequestFailed {
                service,
                path,
                class,
                message,
                trace,
            }) => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                record_request(&DiagHandle(inner), service, path, class, message, trace);
            }
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

pub(crate) async fn cache_loop(weak: Weak<Inner>, mut events: broadcast::Receiver<CacheEvent>) {
    loop {
        match events.recv().await {
            Ok(CacheEvent::RequestFailed {
                service,
                path,
                class,
                message,
                trace,
            }) => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                record_request(&DiagHandle(inner), service, path, class, message, trace);
            }
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

pub(crate) async fn bus_loop(weak: Weak<Inner>, mut changes: broadcast::Receiver<Change>) {
    loop {
        match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == sc_settings::SLICE_KEY => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let handle = DiagHandle(inner);
                handle.sync_reporting();
            }
            Ok(Change::Event(msg)) if &*msg.name == PLAYER_NOTICE_EVENT => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if let Ok(notice) =
                    serde_json::from_value::<PlayerNoticePayload>((*msg.payload).clone())
                    && notice.kind == "load_error"
                {
                    record_playback(&DiagHandle(inner), notice);
                }
            }
            Ok(_) => {}
            Err(RecvError::Lagged(_)) => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                DiagHandle(inner).sync_reporting();
            }
            Err(RecvError::Closed) => return,
        }
    }
}

fn record_request(
    handle: &DiagHandle,
    service: String,
    path: String,
    class: String,
    message: String,
    trace: String,
) {
    let clean_path = path.split('?').next().unwrap_or(&path).to_string();
    let context = BTreeMap::from([
        ("service".to_string(), service),
        ("path".to_string(), clean_path),
        ("class".to_string(), class),
    ]);
    handle.report_error(ErrorInput {
        kind: ErrorKind::Request,
        message,
        stack: None,
        component_stack: None,
        trace: Some(trace),
        context,
    });
}

fn record_playback(handle: &DiagHandle, notice: PlayerNoticePayload) {
    let reason_full = notice
        .detail
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let quality = requested_quality(
        handle.0.settings.get().stream_quality,
        handle.0.auth.premium(),
    )
    .to_string();
    let context = BTreeMap::from([
        ("urn".to_string(), notice.urn),
        ("quality".to_string(), quality),
        ("reason".to_string(), cut(&reason_full, REASON_MAX_CHARS)),
    ]);
    handle.report_error(ErrorInput {
        kind: ErrorKind::Playback,
        message: reason_full,
        stack: None,
        component_stack: None,
        trace: None,
        context,
    });
}
