use sc_cache::ExportFormat;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::export::ExportStatus;
use crate::reactions::order::OrderList;

pub const NOTICE_EVENT: &str = "library.notice";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LibraryNotice {
    SuperlikeLimit {
        urn: String,
    },
    LinkNeeded {
        relink: bool,
    },
    OrderFailed {
        list: OrderList,
        changed: bool,
    },
    SyncRetryFailed,
    UploadCancelled,
    PlaylistRenamed {
        urn: String,
        title: String,
    },
    PlaylistDeleted {
        urn: String,
    },
    PlaylistArranged {
        urn: String,
        message: String,
        #[serde(rename = "undoLabel")]
        #[ts(rename = "undoLabel")]
        undo_label: String,
    },
    PlaylistDupesRemoved {
        urn: String,
        message: String,
        #[serde(rename = "undoLabel")]
        #[ts(rename = "undoLabel")]
        undo_label: String,
    },
    CommentDeleted {
        track: String,
        comment: String,
        message: String,
        #[serde(rename = "undoLabel")]
        #[ts(rename = "undoLabel")]
        undo_label: String,
        #[serde(rename = "durationMs")]
        #[ts(rename = "durationMs")]
        duration_ms: u32,
    },
    ReleasesReady {
        body: String,
        #[serde(rename = "openLabel")]
        #[ts(rename = "openLabel")]
        open_label: String,
    },
    ExportFinished {
        scope: String,
        title: String,
        format: ExportFormat,
        status: ExportStatus,
        #[ts(type = "number")]
        total: usize,
        #[ts(type = "number")]
        done: usize,
        #[ts(type = "number")]
        failed: usize,
        #[ts(type = "number")]
        skipped: usize,
        #[serde(rename = "hasFile")]
        #[ts(rename = "hasFile")]
        has_file: bool,
    },
}
