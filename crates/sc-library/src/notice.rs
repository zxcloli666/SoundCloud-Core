use crate::export::ExportStatus;
use crate::reactions::order::OrderList;
use sc_cache::ExportFormat;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
pub const NOTICE_EVENT: &str = "library.notice";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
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
        undo_label: String,
    },
    PlaylistDupesRemoved {
        urn: String,
        message: String,
        undo_label: String,
    },
    CommentDeleted {
        track: String,
        comment: String,
        message: String,
        undo_label: String,
        duration_ms: u32,
    },
    ReleasesReady {
        body: String,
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
        has_file: bool,
    },
}
