use std::path::{Path, PathBuf};

use sc_app::{FileFilter, OpenSpec, PickKind};
use sc_chat::{ChatError, ConvId};
use sc_chat_media::Source;
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::attach_gate::{ChatAttachError, ChatAttachGate};
use crate::attach_ops::{is_image_data, stops_batch};
use crate::backdrop::BACKDROP_KINDS;
use crate::chat::Chat;
use crate::error::rpc_error;

pub(crate) const IMAGE_KINDS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
pub(crate) const ALBUM_MAX: u32 = 10;
pub(crate) const ROOM_ALBUM_MAX: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatSkipReason {
    Type,
    Full,
    Invalid,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatSkip {
    pub name: String,
    pub reason: ChatSkipReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ChatError>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatAttached {
    pub added: Vec<Uuid>,
    pub skipped: Vec<ChatSkip>,
}

pub(crate) fn album_cap(configured: u32, room: bool) -> u32 {
    let cap = if room { ROOM_ALBUM_MAX } else { ALBUM_MAX };
    match configured {
        0 => cap,
        limit => limit.min(cap),
    }
}

pub(crate) fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            IMAGE_KINDS
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

fn skip(name: String, reason: ChatSkipReason, error: Option<ChatError>) -> ChatSkip {
    ChatSkip {
        name,
        reason,
        error,
    }
}

fn path_items(paths: Vec<PathBuf>) -> Vec<(String, Source)> {
    paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            (name, Source::Path(path))
        })
        .collect()
}

impl Chat {
    pub(crate) async fn pick_image(&self, many: bool) -> Result<Vec<PathBuf>, RpcError> {
        let spec = OpenSpec {
            kind: if many {
                PickKind::Files
            } else {
                PickKind::File
            },
            title: None,
            filter: Some(FileFilter::new(None, &IMAGE_KINDS)),
            directory: None,
        };
        Ok(self.0.picker.open(spec).await?)
    }

    pub(crate) async fn pick_backdrop(&self) -> Result<Option<PathBuf>, RpcError> {
        let spec = OpenSpec {
            kind: PickKind::File,
            title: None,
            filter: Some(FileFilter::new(None, &BACKDROP_KINDS)),
            directory: None,
        };
        Ok(self.0.picker.open(spec).await?.into_iter().next())
    }

    pub async fn pick_attachments(&self, conv: ConvId) -> Result<ChatAttached, ChatAttachError> {
        self.attach_gate_typed(conv)?;
        let paths = self
            .pick_image(true)
            .await
            .map_err(|_| ChatAttachError::Error(ChatError::Invalid))?;
        self.attach_typed(conv, path_items(paths), false)
            .await
            .map_err(ChatAttachError::Error)
    }

    pub(crate) async fn attach_pick(&self, conv: ConvId) -> Result<ChatAttached, RpcError> {
        self.pick_attachments(conv).await.map_err(|err| match err {
            ChatAttachError::Gate {
                gate: ChatAttachGate::Locked,
                ..
            } => rpc_error(ChatError::MediaStarRequired),
            ChatAttachError::Gate {
                gate: ChatAttachGate::Paused,
                ..
            } => rpc_error(ChatError::MediaUploadsPaused),
            ChatAttachError::Gate {
                gate: ChatAttachGate::RoomHost,
                ..
            } => rpc_error(ChatError::RoomStarRequired),
            ChatAttachError::Gate { .. } => rpc_error(ChatError::Unavailable),
            ChatAttachError::Error(error) => rpc_error(error),
        })
    }

    pub(crate) async fn attach_paths_typed(
        &self,
        conv: ConvId,
        paths: Vec<PathBuf>,
    ) -> Result<ChatAttached, ChatError> {
        self.attach_typed(conv, path_items(paths), false).await
    }

    pub(crate) async fn attach_data(
        &self,
        conv: ConvId,
        name: String,
        bytes: Vec<u8>,
    ) -> Result<ChatAttached, RpcError> {
        self.attach_gate(conv)?;
        let source = Source::Data {
            name: name.clone(),
            bytes,
        };
        self.attach_typed(conv, vec![(name, source)], true)
            .await
            .map_err(rpc_error)
    }

    async fn attach_typed(
        &self,
        conv: ConvId,
        items: Vec<(String, Source)>,
        append_skipped: bool,
    ) -> Result<ChatAttached, ChatError> {
        let _attaching = self.0.attaching.lock().await;
        let mut done = ChatAttached::default();
        let (mut album, mut left) = {
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or(ChatError::Invalid)?;
            (
                thread.compose.album,
                self.attach_left(&state, conv) as usize,
            )
        };
        let mut jobs = Vec::new();
        for (name, source) in items {
            let valid_type = match &source {
                Source::Path(path) => is_image_path(path),
                Source::Data { name, bytes } => is_image_data(name, bytes),
            };
            if !valid_type {
                done.skipped.push(skip(name, ChatSkipReason::Type, None));
                continue;
            }
            if left == 0 {
                done.skipped.push(skip(name, ChatSkipReason::Full, None));
                continue;
            }
            left -= 1;
            jobs.push((name, source));
        }
        if jobs.is_empty() {
            self.record_skipped(conv, &done.skipped, append_skipped);
            return Ok(done);
        }
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                thread.compose.preparing = jobs.len() as u32;
            }
        }
        self.publish_compose(conv);
        let mut stopped: Option<ChatError> = None;
        let mut remaining = jobs.len() as u32;
        for (name, source) in jobs {
            if let Some(err) = &stopped {
                done.skipped
                    .push(skip(name, ChatSkipReason::Failed, Some(err.clone())));
                continue;
            }
            let res = self
                .0
                .media
                .uploads()
                .attach(conv, album, vec![source])
                .await;
            remaining = remaining.saturating_sub(1);
            match res {
                Ok(views) => {
                    let mut added_now = Vec::new();
                    for view in views {
                        album = Some(view.album);
                        done.added.push(view.id);
                        added_now.push(view.id);
                    }
                    let mut state = self.state();
                    if let Some(thread) = state.threads.get_mut(&conv) {
                        thread.compose.album = album;
                        thread.compose.attached.extend(added_now);
                        thread.compose.preparing = remaining;
                    }
                }
                Err(ChatError::Invalid) => {
                    done.skipped.push(skip(name, ChatSkipReason::Invalid, None));
                    let mut state = self.state();
                    if let Some(thread) = state.threads.get_mut(&conv) {
                        thread.compose.preparing = remaining;
                    }
                }
                Err(error) => {
                    tracing::info!(%error, "chat attachment was not taken");
                    if stops_batch(&error) {
                        remaining = 0;
                        stopped = Some(error.clone());
                    }
                    done.skipped
                        .push(skip(name, ChatSkipReason::Failed, Some(error)));
                    let mut state = self.state();
                    if let Some(thread) = state.threads.get_mut(&conv) {
                        thread.compose.preparing = remaining;
                    }
                }
            }
            self.publish_compose(conv);
        }
        self.record_skipped(conv, &done.skipped, append_skipped);
        Ok(done)
    }
}
