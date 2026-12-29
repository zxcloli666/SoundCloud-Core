use std::sync::{Arc, PoisonError, Weak};
use std::time::Duration;

use sc_api::{ApiError, Call};
use sc_diag::diag::{EventsBody, TriggerKind};
use serde::Deserialize;
use tokio::sync::Notify;
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use crate::bundle::{self, Inputs};
use crate::handle::{DiagHandle, Inner};
use crate::offline;
use crate::queue::{Delivery, FLUSH_AT};
use crate::rpc::DiagReportResult;

pub const FLUSH_INTERVAL: Duration = Duration::from_secs(60);
pub const UPLOAD_TIMEOUT: Duration = Duration::from_secs(20);
pub const NETCHECK_AGE: Duration = Duration::from_secs(30 * 60);

const DIAG_SILENT_STATUSES: &[u16] = &[401, 403, 429];

#[derive(Deserialize)]
struct BundleCreated {
    code: String,
}

pub(crate) fn delivery_for_error(error: &ApiError) -> Delivery {
    match error.status() {
        Some(408 | 429) => Delivery::Failed,
        Some(400..500) => Delivery::Rejected,
        _ => Delivery::Failed,
    }
}

pub(crate) async fn flush_loop(weak: Weak<Inner>, period: Duration, notify: Arc<Notify>) {
    let mut ticker = interval_at(Instant::now() + period, period);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = notify.notified() => {}
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let handle = DiagHandle(inner);
        flush_drain(&handle).await;
    }
}

async fn flush_drain(handle: &DiagHandle) {
    loop {
        let Some(delivery) = flush_once(handle).await else {
            return;
        };
        if delivery == Delivery::Failed || handle.queue_len() < FLUSH_AT {
            return;
        }
    }
}

pub(crate) async fn flush_once(handle: &DiagHandle) -> Option<Delivery> {
    let _guard = handle.0.flushing.lock().await;
    let events = handle
        .0
        .queue
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .next_batch();
    if events.is_empty() {
        return None;
    }
    let body = EventsBody {
        app: handle.app_snapshot(),
        events,
    };
    let call = Call::post("/diag/events")
        .json(&body)
        .quiet()
        .silent(DIAG_SILENT_STATUSES)
        .timeout(handle.0.upload_timeout);
    let delivery = match handle.0.api.bytes(call).await {
        Ok(_) => Delivery::Sent,
        Err(error) => delivery_for_error(&error),
    };
    handle
        .0
        .queue
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .settle(delivery);
    Some(delivery)
}

pub(crate) async fn send_report(
    handle: &DiagHandle,
    trigger: TriggerKind,
) -> Result<DiagReportResult, String> {
    handle.0.net.trace_state().open_debug();
    let attempts = handle.0.net.attempts().oldest_first();
    let netcheck = handle
        .0
        .netcheck
        .as_ref()
        .and_then(|checker| checker.text_within(NETCHECK_AGE));
    let inputs = Inputs {
        app: handle.app_snapshot(),
        session: handle.session_snapshot(&attempts),
        trigger,
        netcheck,
        log_path: Some(handle.0.log_sink.path().to_path_buf()),
    };
    let errors = handle.errors_snapshot();
    let audio_lines = handle.audio_log_lines();
    let bytes = tokio::task::spawn_blocking(move || {
        bundle::build_with_audio(inputs, attempts, errors, audio_lines)
    })
    .await
    .map_err(|error| error.to_string())?;
    let body = String::from_utf8(bytes.clone()).map_err(|error| error.to_string())?;
    let mut call = Call::post("/diag/bundles")
        .quiet()
        .silent(DIAG_SILENT_STATUSES)
        .timeout(handle.0.upload_timeout);
    call.body = Some(body);
    if let Ok(reply) = handle.0.api.bytes(call).await
        && let Ok(created) = serde_json::from_slice::<BundleCreated>(&reply.body)
        && !created.code.is_empty()
    {
        return Ok(DiagReportResult::Code { code: created.code });
    }
    let dir = handle
        .0
        .downloads_dir
        .clone()
        .ok_or_else(|| "no downloads folder".to_string())?;
    let path = tokio::task::spawn_blocking(move || offline::write(&dir, &bytes))
        .await
        .map_err(|error| error.to_string())??;
    handle.remember_saved_file(path.clone());
    Ok(DiagReportResult::File {
        file: path.to_string_lossy().into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use sc_net::NetKind;

    use super::*;

    fn status(code: u16) -> ApiError {
        ApiError::Status {
            status: code,
            body: String::new(),
            retry_after: None,
        }
    }

    #[test]
    fn classifies_429_and_408_as_retryable_and_other_4xx_as_rejected() {
        assert_eq!(delivery_for_error(&status(429)), Delivery::Failed);
        assert_eq!(delivery_for_error(&status(408)), Delivery::Failed);
        assert_eq!(delivery_for_error(&status(400)), Delivery::Rejected);
        assert_eq!(delivery_for_error(&status(413)), Delivery::Rejected);
        assert_eq!(delivery_for_error(&status(422)), Delivery::Rejected);
        assert_eq!(delivery_for_error(&status(500)), Delivery::Failed);
        assert_eq!(delivery_for_error(&status(503)), Delivery::Failed);
        assert_eq!(
            delivery_for_error(&ApiError::Net {
                kind: NetKind::Timeout,
                message: "timeout".into(),
            }),
            Delivery::Failed
        );
    }
}
