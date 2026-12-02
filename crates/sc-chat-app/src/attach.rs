use std::path::{Path, PathBuf};

use sc_app::{FileFilter, OpenSpec, PickKind};
use sc_chat::{ChatError, ConvId, MediaKind};
use sc_chat_media::{Source, parked};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::backdrop::BACKDROP_KINDS;
use crate::chat::Chat;
use crate::compose::closed;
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
#[serde(rename_all = "camelCase")]
pub struct ChatSkip {
    pub name: String,
    pub reason: ChatSkipReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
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

fn image_named(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    ext.is_none_or(|ext| IMAGE_KINDS.contains(&ext.as_str()))
}

fn skip(name: String, reason: ChatSkipReason) -> ChatSkip {
    ChatSkip { name, reason }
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

    pub(crate) async fn attach_pick(&self, conv: ConvId) -> Result<ChatAttached, RpcError> {
        self.attach_gate(conv)?;
        let paths = self.pick_image(true).await?;
        self.attach_paths(conv, paths).await
    }

    pub(crate) async fn attach_paths(
        &self,
        conv: ConvId,
        paths: Vec<PathBuf>,
    ) -> Result<ChatAttached, RpcError> {
        self.attach(conv, path_items(paths)).await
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
        self.attach(conv, vec![(name, source)]).await
    }

    async fn attach(
        &self,
        conv: ConvId,
        items: Vec<(String, Source)>,
    ) -> Result<ChatAttached, RpcError> {
        let _attaching = self.0.attaching.lock().await;
        let (mut album, mut left) = {
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            (
                thread.compose.album,
                self.attach_left(&state, conv) as usize,
            )
        };
        let mut done = ChatAttached::default();
        for (name, source) in items {
            let valid_type = match &source {
                Source::Path(path) => is_image_path(path),
                Source::Data { name, .. } => image_named(name),
            };
            if !valid_type {
                done.skipped.push(skip(name, ChatSkipReason::Type));
                continue;
            }
            if left == 0 {
                done.skipped.push(skip(name, ChatSkipReason::Full));
                continue;
            }
            match self
                .0
                .media
                .uploads()
                .attach(conv, album, vec![source])
                .await
            {
                Ok(views) => {
                    left = left.saturating_sub(views.len());
                    for view in views {
                        album = Some(view.album);
                        done.added.push(view.id);
                    }
                }
                Err(ChatError::Invalid) => done.skipped.push(skip(name, ChatSkipReason::Invalid)),
                Err(error) => {
                    tracing::info!(%error, "chat attachment was not taken");
                    done.skipped.push(skip(name, ChatSkipReason::Failed));
                }
            }
        }
        if !done.added.is_empty() {
            {
                let mut state = self.state();
                if let Some(thread) = state.threads.get_mut(&conv) {
                    thread.compose.album = album;
                    thread.compose.attached.extend(done.added.iter().copied());
                }
            }
            self.publish_compose(conv);
        }
        Ok(done)
    }

    pub(crate) async fn attach_remove(&self, conv: ConvId, id: Uuid) -> Result<(), RpcError> {
        let ours = self
            .state()
            .threads
            .get(&conv)
            .is_some_and(|thread| thread.compose.attached.contains(&id));
        if !ours {
            return Err(RpcError::new(
                "invalid",
                "this attachment is not in the composer",
            ));
        }
        self.0.media.uploads().cancel(id).await.map_err(rpc_error)
    }

    pub(crate) async fn album_cancel(&self, conv: ConvId) -> Result<(), RpcError> {
        let album = {
            let mut state = self.state();
            let compose = &mut state.threads.get_mut(&conv).ok_or_else(closed)?.compose;
            compose.attached.clear();
            compose.album.take()
        };
        self.publish_compose(conv);
        match album {
            Some(album) => self
                .0
                .media
                .uploads()
                .cancel_album(album)
                .await
                .map_err(rpc_error),
            None => Ok(()),
        }
    }

    pub(crate) async fn recover_album(&self, conv: ConvId) {
        let found = self
            .0
            .runtime
            .blocking(move |core| {
                let mut albums: Vec<Uuid> = core
                    .store
                    .uploads()?
                    .into_iter()
                    .filter(|row| row.conversation_id == conv && row.kind == MediaKind::Image)
                    .map(|row| row.album)
                    .collect();
                albums.sort_unstable();
                albums.dedup();
                for album in albums {
                    if parked(&core.store, conv, album)?.is_none() {
                        return Ok(Some((album, core.store.album_uploads(album)?)));
                    }
                }
                Ok(None)
            })
            .await;
        let Ok(Some((album, mut rows))) = found else {
            return;
        };
        rows.sort_by_key(|row| row.position);
        {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            if thread.compose.album.is_some() {
                return;
            }
            thread.compose.album = Some(album);
            thread.compose.attached = rows.iter().map(|row| row.id).collect();
        }
        self.publish_compose(conv);
    }
}
